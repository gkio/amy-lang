//! `import { info, debug, warn, error, inspect } from "log"`: what arrives where, and what it looks like.
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Each has a file of its own, since tests that run at the same time build the same programs.
fn build(source: &str, flags: &[&str]) -> PathBuf {
    static BUILT: AtomicUsize = AtomicUsize::new(0);
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("log-{}", BUILT.fetch_add(1, Ordering::Relaxed)));
    let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
    let output = amy.arg("build").args(flags).arg(root.join(source)).arg("-o").arg(&program).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    program
}

fn run(program: &Path, args: &[&str], debug: Option<&str>) -> (String, String, Option<i32>) {
    let mut command = Command::new(program);
    command.args(args).env_remove("AMY_DEBUG");
    if let Some(debug) = debug {
        command.env("AMY_DEBUG", debug);
    }
    let output = command.output().unwrap();
    (String::from_utf8(output.stdout).unwrap(), String::from_utf8(output.stderr).unwrap(), output.status.code())
}

/// What a program writes on standard error if that is a terminal. `script` makes one.
fn on_a_terminal(program: &Path, variables: &[(&str, &str)]) -> String {
    let mut script = Command::new("script");
    if cfg!(target_os = "macos") {
        script.args(["-q", "/dev/null", "sh", "-c"]).arg(format!("'{}' > /dev/null", program.display()));
    } else {
        script.args(["-qec"]).arg(format!("'{}' > /dev/null", program.display())).arg("/dev/null");
    }
    script.env_remove("NO_COLOR").env_remove("AMY_DEBUG").env("TERM", "xterm-256color").envs(variables.iter().copied());
    let output = script.stdin(Stdio::null()).output().unwrap();
    // The terminal starts a line with a return, and `script` shows the end of its input.
    String::from_utf8(output.stdout).unwrap().replace('\r', "").replace("^D\u{8}\u{8}", "")
}

#[test]
fn the_example() {
    let program = build("../../examples/scores.amy", &[]);
    let quiet = "info  Loaded scores\nwarn  Using cached scores\nerror Could not save scores\n";
    let all = "info  Loaded scores\ndebug [8, 13, 21]\nwarn  Using cached scores\nerror Could not save scores\n";
    let printed = "[8, 13, 21]\n";
    for (debug, expected) in [(None, quiet), (Some(""), quiet), (Some("0"), quiet), (Some("1"), all), (Some("yes"), all)] {
        assert_eq!(run(&program, &[], debug), (printed.into(), expected.into(), Some(0)), "{debug:?}");
    }
    let colorful = "\u{1b}[36minfo\u{1b}[0m  Loaded scores
\u{1b}[35mdebug\u{1b}[0m [8, 13, 21]
\u{1b}[1;33mwarn\u{1b}[0m  Using cached scores
\u{1b}[1;31merror\u{1b}[0m Could not save scores
";
    assert_eq!(on_a_terminal(&program, &[("AMY_DEBUG", "1")]), colorful);
    for plain in [("NO_COLOR", "1"), ("TERM", "dumb"), ("TERM", "")] {
        assert_eq!(on_a_terminal(&program, &[plain]), quiet, "{plain:?}");
    }
    assert_ne!(on_a_terminal(&program, &[("NO_COLOR", "")]), quiet, "an empty NO_COLOR has no meaning");
}

fn arguments_once(flags: &[&str]) {
    let program = build("tests/logs/program.amy", flags);
    let printed = "call 1\ncall 2\ncall 3\ncall 4\n";
    let quiet = "info  1\nwarn  3\nerror 4\nas it is \u{1b}[31m\ninfo  \nerror an error that is handled\n";
    assert_eq!(run(&program, &[], None), (printed.into(), quiet.into(), Some(4)));
    let all = "info  1\ndebug 2\nwarn  3\nerror 4\nas it is \u{1b}[31m\ndebug text\n      of two lines \\u{1b}[0m
debug [\"quoted\"]\ninfo  \nerror an error that is handled\n";
    assert_eq!(run(&program, &[], Some("1")), (printed.into(), all.into(), Some(4)));
}

#[test]
fn evaluates_arguments_once() {
    arguments_once(&[]);
}

#[test]
fn evaluates_arguments_once_sanitized() {
    arguments_once(&["--sanitize"]);
}

/// Both outputs in one pipe have everything in the order in which the program wrote it.
#[test]
fn keeps_the_order() {
    let program = build("tests/logs/program.amy", &["--sanitize"]);
    let output = Command::new("sh").arg("-c").arg(format!("'{}' 2>&1", program.display())).env_remove("AMY_DEBUG").output().unwrap();
    let start = "call 1\ninfo  1\ncall 2\ncall 3\nwarn  3\ncall 4\nerror 4\n";
    assert!(String::from_utf8_lossy(&output.stdout).starts_with(start), "{}", String::from_utf8_lossy(&output.stdout));
}

/// A program ends, and does not hang, when nobody reads what it says.
#[test]
fn ends_without_a_reader() {
    let program = build("../../examples/scores.amy", &["--sanitize"]);
    let many = build("tests/logs/program.amy", &[]);
    for (program, args) in [(&program, vec![]), (&many, vec!["many"])] {
        let mut child = Command::new(program).args(args).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
        let mut reader = child.stderr.take().unwrap();
        reader.read_exact(&mut [0; 5]).unwrap();
        drop(reader);
        child.wait().unwrap();
    }
}

fn values(flags: &[&str]) {
    let (out, err, status) = run(&build("tests/logs/values.amy", flags), &[], None);
    assert_eq!((err.as_str(), status), ("", Some(0)));
    let (small, large) = out.split_once("--- large\n").unwrap();
    let expected = include_str!("logs/values.txt");
    assert!(small == expected, "{}", small.lines().zip(expected.lines()).find(|(a, b)| a != b).map_or(String::new(), |(a, b)| format!("{a}\n{b}")));
    let (length, large) = large.split_once('\n').unwrap();
    assert_eq!(length.parse(), Ok(large.len() - 1));
    assert!((6000..=8192).contains(&(large.len() - 1)), "{length}");
    let shown = large.lines().filter(|line| line.starts_with("    \"")).count();
    assert!(large.ends_with(&format!("\n    … cut off\n    … {} more\n  ]\n  … 99 more\n]\n", 100 - shown - 1)), "{large}");
}

#[test]
fn inspects_values() {
    values(&[]);
}

#[test]
fn inspects_values_sanitized() {
    values(&["--sanitize"]);
}

/// Without the module, none of it is in a program, and the values of a disabled `debug` are not formatted.
#[test]
fn costs_nothing_unless_used() {
    let ir = |source: &str| {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("log-ir");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!("{}.amy", source.len()));
        std::fs::write(&path, source).unwrap();
        String::from_utf8(Command::new(env!("CARGO_BIN_EXE_amy")).arg("ir").arg(&path).output().unwrap().stdout).unwrap()
    };
    let without = ir("print([1, 2]);\n");
    for name in ["amy.settings", "_show", "WARN", "AMY_DEBUG"] {
        assert!(!without.contains(name), "{name}");
    }
    let with = ir("import { debug } from \"log\";\ndebug([1, 2]);\n");
    let function = with.split("define internal ").find(|f| f.starts_with("void @\"debug")).expect("debug");
    let (before, after) = function.split_once("br i1").unwrap();
    assert!(before.contains("debugging") && !before.contains("_shown") && after.contains("_shown"), "{function}");
}
