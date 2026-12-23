//! What `atEnd` was told to do is done however a program ends.
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Far above any healthy run, so that one that hangs fails by name.
const TIME_LIMIT: Duration = Duration::from_secs(30);

fn build(name: &str, flags: &[&str]) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cleanup").join(name).with_extension("amy");
    let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("cleanup-{name}{}", flags.concat()));
    let built = Command::new(env!("CARGO_BIN_EXE_amy")).arg("build").args(flags).arg(source).arg("-o").arg(&program).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    program
}

/// The same program, compiled for speed and with checks.
fn programs() -> &'static [PathBuf; 2] {
    static PROGRAMS: OnceLock<[PathBuf; 2]> = OnceLock::new();
    PROGRAMS.get_or_init(|| [build("program", &[]), build("program", &["--sanitize"])])
}

fn run(program: &Path, how: &str) -> (Output, Duration) {
    let mut child = Command::new(program).arg(how).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > TIME_LIMIT {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("{how}: still running after {TIME_LIMIT:?}");
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    (child.wait_with_output().unwrap(), start.elapsed())
}

/// Runs the program, and compares the status, what was printed, and the lines of standard error.
fn ends(how: &str, status: i32, printed: &str, said: &[&str]) {
    for program in programs() {
        let (output, _) = run(program, how);
        let error = String::from_utf8_lossy(&output.stderr).into_owned();
        // The rest of a report is indented.
        let lines: Vec<&str> = error.lines().filter(|l| !l.is_empty() && !l.starts_with("  ")).collect();
        assert_eq!((output.status.code(), lines.as_slice()), (Some(status), said), "{how}: {error}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), printed, "{how}");
    }
}

#[test]
fn normal_ends() {
    ends("end", 0, "printed\nend\n", &["gone", "outermost"]);
    ends("quit", 7, "printed\n", &["gone", "inner", "outermost"]);
    ends("error", 1, "printed\n", &["gone", "a", "outermost", "error failed"]);
}

#[test]
fn panics() {
    ends("panic", 101, "printed\n", &["gone", "inner", "outermost", "error on purpose"]);
    ends("bounds", 101, "printed\n", &["gone", "inner", "outermost", "error Index 6 is outside an array of length 3"]);
    ends("division", 101, "printed\n", &["gone", "inner", "outermost", "error Division by zero"]);
    ends("arrow", 101, "printed\n", &["gone", "inner", "outermost", "error in 1"]);
    ends("thread", 101, "printed\n", &["gone", "inner", "outermost", "error on a thread"]);
}

#[test]
fn a_panic_in_an_action_does_not_keep_the_others_from_running() {
    ends("second", 101, "printed\n", &["gone", "newest", "bad", "last", "outermost", "error main", "error Index 2 is outside an array of length 2"]);
    ends("quit-panics", 101, "printed\n", &["gone", "outermost", "error while quitting"]);
}

#[test]
fn an_action_that_is_under_way_comes_to_its_end() {
    ends("busy", 101, "printed\n", &["gone", "slow begins", "slow ends", "outer", "outermost", "error on a thread"]);
}

#[test]
fn an_action_that_hangs_does_not_hang_the_program() {
    let (output, took) = run(&programs()[0], "hangs");
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.code() == Some(101) && error.ends_with("stuck\nerror hangs\n"), "{output:?}");
    assert!(took < Duration::from_secs(10), "{took:?}");
}

#[test]
fn no_memory_is_a_panic_too() {
    // The sanitizer has its own way to refuse this.
    let (output, _) = run(&programs()[0], "memory");
    assert_eq!(output.status.code(), Some(101));
    assert_eq!(String::from_utf8_lossy(&output.stderr), "gone\ninner\noutermost\nerror out of memory\n");
}

#[test]
fn many_panics_at_once() {
    for round in 0..60 {
        let (output, _) = run(&programs()[usize::from(round % 6 == 0)], "crowd");
        let error = String::from_utf8_lossy(&output.stderr);
        let count = |line: &str| error.lines().filter(|l| *l == line).count();
        assert_eq!((output.status.code(), count("shared"), count("outermost"), count("error crowd")), (Some(101), 1, 1, 1), "round {round}: {error}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "printed\n", "round {round}");
        // Every thread that got that far.
        assert!((1..=16).contains(&count("own")), "round {round}: {error}");
    }
}

/// Programs without anything to do at their end have no trace of all this.
#[test]
fn costs_nothing_unless_used() {
    let source = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cleanup-none.amy");
    std::fs::write(&source, "print(1)\n").unwrap();
    let ir = Command::new(env!("CARGO_BIN_EXE_amy")).arg("ir").arg(&source).output().unwrap();
    let ir = String::from_utf8(ir.stdout).unwrap();
    assert!(ir.contains("@amy_cleanUp(ptr %text, i64 %length) alwaysinline nounwind { ret void }") && !ir.contains("amy.cleanups"));
}
