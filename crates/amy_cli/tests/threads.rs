//! Runs programs with threads in many schedules. Those in `tests/threads` pause where threads can meet, and
//! `AMY_SCHEDULE` decides when. `AMY_SCHEDULES=1000 cargo test --release --test threads` tries more.
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Far above any healthy run, so that one that hangs fails by name.
const TIME_LIMIT: Duration = Duration::from_secs(180);

fn build(name: &str, flags: &[&str]) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/threads").join(name).with_extension("amy");
    let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}{}", flags.concat()));
    let built = Command::new(env!("CARGO_BIN_EXE_amy")).arg("build").args(flags).arg(source).arg("-o").arg(&program).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    program
}

/// The race detector needs parts of the address space for itself. Where it cannot ask Linux to leave them free, as in
/// some containers, it stops at once if they are taken, which is a matter of luck.
fn run(program: &Path, args: &[&str], workers: usize, schedule: usize) -> Result<Output, String> {
    loop {
        let output = run_once(program, args, workers, schedule)?;
        if !String::from_utf8_lossy(&output.stderr).contains("incompatible memory layout") {
            return Ok(output);
        }
    }
}

fn run_once(program: &Path, args: &[&str], workers: usize, schedule: usize) -> Result<Output, String> {
    let mut command = Command::new(program);
    command.args(args).env("AMY_WORKERS", workers.to_string()).env("AMY_SCHEDULE", schedule.to_string());
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let (mut out, mut err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let start = Instant::now();
    // Reads all the time, because a program that reports more than fits into a pipe waits until someone does.
    let status = std::thread::scope(|s| {
        s.spawn(|| out.read_to_end(&mut stdout).unwrap());
        s.spawn(|| err.read_to_end(&mut stderr).unwrap());
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                return Some(status);
            }
            if start.elapsed() > TIME_LIMIT {
                child.kill().unwrap();
                child.wait().unwrap();
                return None;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    match status {
        Some(status) => Ok(Output { status, stdout, stderr }),
        None => Err(format!("still running after {TIME_LIMIT:?}: {}", String::from_utf8_lossy(&stderr))),
    }
}

/// Runs a program that prints only "done" if all is well, with one worker, few, and more than there are processors.
fn try_schedules(name: &str, args: &[&str]) {
    let schedules = std::env::var("AMY_SCHEDULES").map_or(60, |n| n.parse().expect("AMY_SCHEDULES is a number"));
    let programs = [build(name, &["--sanitize"]), build(name, &["--sanitize=thread"]), build(name, &[])];
    let (next, failures) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    let runners = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(4));
    std::thread::scope(|s| {
        for _ in 0..runners {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= schedules || failures.lock().unwrap().len() > 3 {
                    return;
                }
                // More threads than processors, but not so many that all tests together keep a computer from anything else.
                let (program, workers) = (&programs[i % 3], [1, 2, 3, 4, 8, 16][i / 3 % 6]);
                let problem = match run(program, args, workers, i + 1) {
                    Ok(o) if o.status.success() && o.stdout == b"done\n" && o.stderr.is_empty() => continue,
                    Ok(o) => format!("{}\n{}{}", o.status, String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)),
                    Err(e) => e,
                };
                failures.lock().unwrap().push(format!("AMY_WORKERS={workers} AMY_SCHEDULE={} {}: {problem}", i + 1, program.display()));
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn parallel_map() {
    // Few rounds, since it allocates large arrays: a program that checks itself gets each of them from the system.
    try_schedules("parallel", &["10"]);
}

#[test]
fn groups() {
    try_schedules("group", &["20"]);
}

/// Arrays mapped inside of others, also with tasks in between, give what `map` gives: the same results and the same error.
#[test]
fn nested_maps() {
    try_schedules("nested", &["5"]);
}

#[test]
fn tasks_in_any_order() {
    try_schedules("order", &["1"]);
}

/// A few items that take long keep every thread busy at once, from the first item on.
#[test]
fn long_items_begin_together() {
    let program = build("together", &[]);
    for schedule in 1..=20 {
        for workers in [2, 3, 4, 8] {
            let output = run(&program, &[&workers.to_string()], workers, schedule).unwrap_or_else(|e| panic!("{workers} threads, schedule {schedule}: {e}"));
            assert_eq!(String::from_utf8_lossy(&output.stdout), format!("{workers}\n"));
        }
    }
}

/// Each thread has pages of its own for small values, whoever frees them. The system keeps memory for threads that C starts,
/// which the sanitizer would report.
#[test]
fn values_that_other_threads_free() {
    try_schedules("boxes", &[]);
    let program = build("leaving", &[]);
    for schedule in 1..=20 {
        let output = run(&program, &[], 4, schedule).unwrap();
        assert!(output.status.success() && output.stdout == b"done\n", "{output:?}");
    }
}

/// Light tasks wait next to each other. What one sends, another receives once, whoever is cancelled or goes away.
#[test]
fn light_tasks() {
    try_schedules("light", &["1"]);
}

/// The `sleep` that cannot fail lets other light tasks go on too, but not in a function that C calls, and nobody ends it early.
#[test]
fn pauses_of_light_tasks() {
    try_schedules("pauses", &[]);
}

/// Threads share the stacks they are done with, so there are not more and more of them.
#[test]
fn stacks_of_light_tasks() {
    try_schedules("stacks", &["2"]);
    let output = run(&build("stacks", &[]), &["40"], 4, 1).unwrap();
    assert!(output.status.success() && output.stdout == b"done\n", "{output:?}");
}

/// A thread for light tasks that sleeps does not keep the memory that others free for it.
#[test]
fn memory_of_threads_that_sleep() {
    let output = run(&build("reuse", &[]), &[], 4, 1).unwrap();
    assert!(output.status.success() && output.stdout == b"done\n", "{output:?}");
}

/// One at a time gets into a mutex, also if it waits there, and an atomic counts everything.
#[test]
fn shared_values() {
    try_schedules("shared", &["1"]);
}

/// Trees of groups that are cancelled in all ways, also while they grow: everything in them wakes up, and nothing else does.
#[test]
fn cancelled_trees() {
    try_schedules("cancel", &["2"]);
}

/// A group whose time is over ends early, once, and says so. One that ends in time forgets its limit.
#[test]
fn time_limits() {
    try_schedules("limits", &["1"]);
}

/// Connections of a program with itself, also with one thread for all light tasks. Silent ones keep nobody waiting.
#[test]
fn connections() {
    try_schedules("net", &["1"]);
}

/// A task that calculates does not keep others waiting, as long as there are other threads.
#[test]
fn others_go_on_while_one_calculates() {
    let program = build("stuck", &["--sanitize"]);
    for schedule in 1..=9 {
        let file = std::env::temp_dir().join(format!("amy-stuck-{}-{schedule}", std::process::id()));
        let output = run(&program, &[file.to_str().unwrap()], [2, 3, 8][schedule % 3], schedule).unwrap_or_else(|e| panic!("schedule {schedule}: {e}"));
        assert_eq!(output.stdout, b"done\n", "schedule {schedule}: {}", String::from_utf8_lossy(&output.stderr));
    }
}

/// Lines stay whole and in the order of their thread, and none that was printed before the end gets lost.
#[test]
fn prints_whole_lines() {
    for flags in [&[][..], &["--sanitize=thread"]] {
        let program = build("print", flags);
        for (end, status) in [("return", 0), ("quit", 3), ("panic", 101)] {
            for schedule in 1..=5 {
                let output = run(&program, &[end], 4, schedule).unwrap_or_else(|e| panic!("{end}, schedule {schedule}: {e}"));
                let errors = String::from_utf8_lossy(&output.stderr);
                assert_eq!(output.status.code(), Some(status), "{end}, schedule {schedule}: {errors}");
                assert!(!errors.contains("ThreadSanitizer"), "{end}, schedule {schedule}: {errors}");
                let text = String::from_utf8(output.stdout).unwrap();
                let mut next = [0; 6];
                for line in text.lines().filter(|line| *line != "done") {
                    let parts: Vec<_> = line.split(' ').collect();
                    let (thread, i): (usize, usize) = (parts[0].parse().unwrap(), parts[1].parse().unwrap());
                    assert_eq!(i, next[thread], "{end}, schedule {schedule}: thread {thread}");
                    assert_eq!(parts[2], "x".repeat(if i % 40 == 0 { 70000 } else { i % 40 }), "{end}, schedule {schedule}");
                    next[thread] += 1;
                }
                assert!(text.ends_with('\n') && if status == 0 { next == [400; 6] && text.ends_with("\ndone\n") } else { next[3] == 201 }, "{end}: {next:?}");
            }
        }
    }
}

/// A map asks for the random numbers of the hashes whenever it grows. It does not wait for a thread that prints, not even if
/// nobody reads what that one says.
#[test]
fn maps_do_not_wait_for_the_output() {
    let program = build("waiting_output", &[]);
    let file = std::env::temp_dir().join(format!("amy-maps-{}", std::process::id()));
    let child = Command::new(program).arg(&file).stdout(Stdio::piped()).spawn().unwrap();
    let start = Instant::now();
    while !file.exists() && start.elapsed() < TIME_LIMIT {
        std::thread::sleep(Duration::from_millis(1));
    }
    let made = std::fs::remove_file(&file).is_ok();
    let output = child.wait_with_output().unwrap();
    assert!(made && output.status.success() && output.stdout.ends_with(b"\ndone\n"), "made: {made}, {}", output.status);
}

/// Of several threads that make the first map, one finds the random numbers, and all others see both of them.
#[test]
fn first_maps_of_several_threads() {
    let program = build("first_maps", &["--sanitize=thread"]);
    for schedule in 1..=20 {
        let output = run(&program, &[], 8, schedule).unwrap();
        assert_eq!(output.stdout, b"800\n", "{}", String::from_utf8_lossy(&output.stderr));
        assert!(output.status.success() && output.stderr.is_empty(), "{}", String::from_utf8_lossy(&output.stderr));
    }
}

/// Nobody reads for a second. Threads that want to print, or to write what was printed before they sleep, wait without
/// using a processor.
#[test]
fn waiting_for_the_output_costs_nothing() {
    let mut child = Command::new(build("blocked", &[])).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    let mut lines = String::new();
    child.stdout.take().unwrap().read_to_string(&mut lines).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success() && lines.lines().count() == 160_000, "{output:?}");
    let microseconds: u64 = String::from_utf8(output.stderr).unwrap().trim().parse().unwrap();
    // Several seconds if they do not sleep, and less than 0.2 on a computer with far too much to do.
    assert!(microseconds < 500_000, "{microseconds} us of processor time");
}

/// A failure in a task names the line where it was, and an error also the one where it left the group.
#[test]
fn failures_say_where_they_were() {
    let program = build("failures", &["--sanitize"]);
    for (way, message, places) in [
        ("end", "error no luck", &["at fails", "failures.amy:6:", "thrown again", "at main"][..]),
        ("late", "error no luck", &["at fails", "failures.amy:6:", "thrown again", "at main"]),
        ("join", "error no luck", &["at fails", "failures.amy:6:", "thrown again", "at Task.join", "at main"]),
        ("map", "error no luck", &["at fails", "failures.amy:6:", "thrown again", "at parallelMap", "at main"]),
        ("task", "error Index 6 is outside an array of length 3", &["at wrong", "failures.amy:5:", "at arrow function"]),
        ("thread", "error Index 7 is outside an array of length 3", &["at wrong", "failures.amy:5:", "at arrow function"]),
    ] {
        for workers in [1, 4] {
            let output = run(&program, &[way], workers, 1).unwrap();
            let said = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success() && said.starts_with(message), "{way}, {workers} workers: {said}");
            assert!(places.iter().all(|place| said.contains(place)), "{way}, {workers} workers: {said}");
        }
    }
}

/// How many threads run the items of a mapping, and four tasks that each want a thread, for a number of workers. And how many of
/// four tasks another thread took, each after a pause.
#[test]
fn work_runs_on_different_threads() {
    let program = build("distinct", &[]);
    let threads = |workers| String::from_utf8(run(&program, &[], workers, 1).unwrap().stdout).unwrap();
    assert_eq!(threads(1), "1\n4\n0\n");
    // On a busy computer, the others can be done before the last one gets a processor.
    let several: Vec<_> = (0..20).map(|_| threads(4)).take_while(|seen| seen != "4\n4\n4\n").collect();
    assert!(several.len() < 20, "{several:?}");
}

/// Blocks end on all threads while one of them ends the program. What `atEnd` was told to do is done once each, and by nobody else
/// once the end has got to the oldest.
#[test]
fn blocks_that_end_with_the_program() {
    try_schedules("ending", &[]);
}

/// Shows that the race detector sees what Amy code does. Without this, its silence would mean nothing.
#[test]
fn the_race_detector_finds_a_race() {
    for name in ["race", "race_light"] {
        let program = build(name, &["--sanitize=thread"]);
        // On a busy computer, one thread can be done with everything before another one gets a processor.
        let found = (0..10).any(|_| {
            let output = run(&program, &[], 4, 1).unwrap();
            let said = String::from_utf8_lossy(&output.stderr);
            !output.status.success() && said.contains("data race") && said.contains("arrow")
        });
        assert!(found, "{name}");
    }
}
