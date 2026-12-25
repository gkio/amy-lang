//! What a program says when it fails, built in each way there is. The programs are in tests/failures.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/failures")
}

fn build(source: &str, name: &str, flags: &[&str]) -> PathBuf {
    let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
    let output = amy.current_dir(root()).arg("build").args(flags).arg(source).arg("-o").arg(&program).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    program
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// What it says on standard error, after checking that everything printed before is on standard output.
fn failure(mut program: Command, how: &str, status: i32) -> String {
    // Otherwise the sanitizer reports a lack of memory before the program can.
    program.args(how.split(' ')).env("ASAN_OPTIONS", "allocator_may_return_null=1");
    let output: Output = program.output().unwrap();
    let (out, err) = (text(&output.stdout), text(&output.stderr));
    assert_eq!(output.status.code(), Some(status), "{how}: {err}");
    assert!(out.starts_with(&format!("before {}\n", how.split(' ').next().unwrap())), "{how}: {out}");
    assert!(!err.contains('\u{1b}'), "{how}: colours without a terminal: {err}");
    err
}

/// The calls in a trace, such as `scoreAt src/scores.amy:3:9`, and what is said about them.
fn calls(report: &str) -> Vec<String> {
    let lines = report.lines().filter_map(|l| l.strip_prefix("  at "));
    lines.map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect()
}

const CHAIN: &str = "error Index 3 is outside an array of length 3
  src/scores.amy:3:9
  3 │ return scores[index];
    │        ^^^^^^^^^^^^^

  at scoreAt  src/scores.amy:3:9
  at bestOf   src/rank.amy:7:19
  at main     main.amy:";

/// Everything that is the same however a program was built.
fn check(start: &dyn Fn() -> Command) {
    let report = failure(start(), "chain", 101);
    assert!(report.starts_with(CHAIN), "{report}");
    assert_eq!(calls(&report).len(), 3, "{report}");

    // Calls of one function in two branches stay apart, although their code is the same.
    let [left, right] = ["left", "right"].map(|how| calls(&failure(start(), how, 101)));
    assert!(left[0].starts_with("choose main.amy:") && right[0].starts_with("choose main.amy:"), "{left:?} {right:?}");
    assert_ne!(left[0], right[0]);

    let arrow = calls(&failure(start(), "arrow", 101));
    let names: Vec<_> = arrow.iter().map(|call| call.split(" main.amy").next().unwrap()).collect();
    assert_eq!(names, ["arrow function", "apply", "main"], "{arrow:?}");
    let kept = calls(&failure(start(), "kept", 101));
    assert!(kept.len() == 2 && kept[0].starts_with("arrow function main.amy:") && kept[1].starts_with("main main.amy:"), "{kept:?}");
    assert!(calls(&failure(start(), "drop", 101))[0].starts_with("Guard.drop main.amy:"));

    let report = failure(start(), "divide", 101);
    assert!(report.starts_with("error Division by zero\n  main.amy:"), "{report}");
    let report = failure(start(), "text 3", 101);
    assert!(report.starts_with("error Index 3 is outside a text of length 3\n  main.amy:"), "{report}");
    // The place shown is the program's, not the library's, which is still in the trace.
    let report = failure(start(), "library 9", 101);
    assert!(report.starts_with("error slice out of bounds\n  main.amy:"), "{report}");
    assert!(calls(&report)[0].contains(" std/core.amy:"), "{report}");

    // Repeated calls are counted, and no trace gets long.
    let report = failure(start(), "down 1000", 101);
    assert!(report.lines().count() < 30, "{report}");
    assert!(report.contains("  1000 times"), "{report}");
    let report = failure(start(), "turns 1000", 101);
    assert!(calls(&report).len() <= 16 && report.contains("\n  and at least 98"), "{report}");
    let report = failure(start(), "often 100", 1);
    assert!(report.lines().count() < 200 && report.contains("\n  thrown again ") && report.contains(" more times\n"), "{report}");
    // Where calls leave no trace, that is said, and the ones that are named are right.
    for how in ["last 1000", "even 1000"] {
        let report = failure(start(), how, 101);
        assert!(report.starts_with("error Index 3 is outside an array of length 3\n  main.amy:"), "{report}");
        assert!(calls(&report).last().unwrap().starts_with("main main.amy:") || report.ends_with(" more calls\n"), "{report}");
        assert!(report.lines().count() < 30, "{report}");
    }

    let report = failure(start(), "throw", 1);
    assert!(report.starts_with("error \"80a\" is no port\n  src/config.amy:4:"), "{report}");
    let names: Vec<_> = calls(&report).iter().map(|call| call.split(' ').next().unwrap().to_string()).collect();
    assert_eq!(names, ["portOf", "load", "main"], "{report}");
    let report = failure(start(), "again", 1);
    assert!(report.contains("\n  thrown again\n"), "{report}");
    assert!(report.starts_with("error \"80a\" is no port\n  src/config.amy:4:"), "{report}");
    let report = failure(start(), "made", 1);
    assert!(report.contains("\n  made at main  main.amy:"), "{report}");
    assert_eq!(failure(start(), "handled", 3), "", "a handled error is not reported");

    // Nothing in a message can look like something else.
    let report = failure(start(), "message", 101);
    let message = "error two\n      lines, \\u{1b}[31mred\\u{1b}[0m, a\\u{d}b, \\u{202e}c and\ttab\n       ERROR  forged\n  main.amy:";
    assert!(report.starts_with(message), "{report}");
    let report = failure(start(), "wide 3", 101);
    let lines: Vec<_> = report.lines().collect();
    assert!(lines[2].contains("日本") && lines[3].trim_end().ends_with('^'), "{report}");
    assert!(failure(start(), "memory", 101).ends_with("error out of memory\n"));
}

#[test]
fn optimized() {
    let program = build("main.amy", "failures-fast", &[]);
    check(&|| Command::new(&program));
    // So many calls would not fit on the stack. Knowing where calls are must not keep them from being loops.
    assert_eq!(failure(Command::new(&program), "loops 10000000", 0), "");
}

#[test]
fn sanitized() {
    let program = build("main.amy", "failures-sanitized", &["--sanitize"]);
    check(&|| Command::new(&program));
    // 1001 of `turns`, and `main`. What starts the program is not one of its calls.
    let report = failure(Command::new(&program), "turns 1000", 101);
    assert!(report.contains("\n  and at least 986 more calls\n"), "{report}");
}

/// `amy run` starts programs from memory on macOS, and from the cache elsewhere.
fn run(source: &str) -> Command {
    let cache = Path::new(env!("CARGO_TARGET_TMPDIR")).join("failures-cache");
    let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
    amy.current_dir(root()).env("XDG_CACHE_HOME", &cache).args(["run", source]);
    amy
}

#[test]
fn from_the_cache() {
    check(&|| run("main.amy"));
}

/// Most errors are caught at once, so one only looks at the latest 128 calls. A panic looks at all of them.
#[test]
fn an_error_looks_at_the_latest_calls() {
    let program = build("dig.amy", "failures-dig", &[]);
    let report = |depth: usize| failure(Command::new(&program), &format!("dig {depth}"), 1);
    let start = "error too deep\n  dig.amy:6:15\n  6 │ if (n == 0) throw new Error(\"too deep\");\n    │             ^^^^^^^^^^^^^^^^^^^^^^^^^^^^\n\n";
    let end = "  calls may be missing, since dig can run as a loop\n";
    assert_eq!(report(126), format!("{start}  at dig   dig.amy:6:15\n  at dig   dig.amy:7:26  126 times\n  at main  dig.amy:11:11\n{end}"));
    assert_eq!(report(5000), format!("{start}  at dig  dig.amy:6:15\n  at dig  dig.amy:7:26  127 times\n  and at least 1 more call\n{end}"));
}

/// A full stack is a failure like others, whatever was going on, and other accesses that are not allowed are not one.
#[test]
fn says_that_the_stack_is_full() {
    // How large the first stack is depends on the computer.
    const FULL: &str = "error Too many calls inside of each other: the stack of ";
    let program = build("deep.amy", "failures-deep", &[]);
    for start in [&|| Command::new(&program), &|| run("deep.amy")] as [&dyn Fn() -> Command; 2] {
        for (how, size, caller) in [("depth", " MB", "main"), ("thread", "8 MB", "arrow function"), ("task", "256 KB", "arrow function"), ("end", " MB", "main")] {
            let report = failure(start(), &format!("{how} 10000000"), 101);
            let place = "deep.amy:13:10\n  13 │ return depth(n - 1) + below.length;\n     │        ^^^^^^^^^^^^\n";
            assert!(report.starts_with(FULL) && report.contains(&format!("{size} is full\n  {place}")), "{how}: {report}");
            let calls = calls(&report);
            assert!(calls[0].starts_with("depth deep.amy:13:10 ") && calls[0].ends_with(" times"), "{how}: {report}");
            assert!(calls[1].starts_with(&format!("{caller} deep.amy:")), "{how}: {report}");
        }
        let report = failure(start(), "walk 1", 101);
        let names: Vec<_> = calls(&report).iter().map(|call| call.split([' ', ':']).next().unwrap().to_string()).collect();
        assert!(["walk", "step", "forEach", "main"].iter().all(|name| names.iter().any(|n| n == name)), "{report}");
        assert!(report.contains("\n  the last ") && report.lines().count() < 20, "{report}");
        let report = failure(start(), "free 10000000", 101);
        assert!(report.starts_with(FULL) && report.contains(" MB is full\n  deep.amy:46:"), "{report}");
        // If the stack is full again while `atEnd` does its work, the message is all there is.
        let report = failure(start(), "twice 10000000", 101);
        assert!(report.starts_with(FULL) && report.ends_with(" MB is full\n") && report.lines().count() == 1, "{report}");
    }
    let output = Command::new(&program).args(["end", "10000000"]).output().unwrap();
    assert_eq!(text(&output.stdout), "before end\nundone, in a text that needs memory\n");
    // Linux puts a page of its own above the stack, at another distance each time. So the first access can also end in SIGBUS,
    // or in nothing.
    for how in [["far", "20000"], ["far", "100000000"], ["sent", "0"]] {
        let output = Command::new(&program).args(how).output().unwrap();
        assert!(output.status.code() != Some(101) && output.stderr.is_empty(), "{how:?}: {output:?}");
    }
}

/// What a command says on a terminal with so many columns, which `script` makes.
fn on_a_terminal(command: &str, columns: usize) -> String {
    let mut script = Command::new("script");
    let command = format!("stty cols {columns}; {command}");
    if cfg!(target_os = "macos") {
        script.args(["-q", "/dev/null", "sh", "-c", &command]);
    } else {
        script.args(["-qec", &command, "/dev/null"]);
    }
    script.current_dir(root()).env_remove("NO_COLOR").env("TERM", "xterm-256color").stdin(std::process::Stdio::null());
    text(&script.output().unwrap().stdout).replace('\r', "").replace("^D\u{8}\u{8}", "")
}

/// Checks that colours end where they should, and returns the text without them.
fn plain(colorful: &str) -> String {
    let mut plain = String::new();
    for line in colorful.lines() {
        let mut parts = line.split("\u{1b}[");
        plain += parts.next().unwrap();
        let mut colored = false;
        for part in parts {
            let (code, rest) = part.split_once('m').unwrap();
            colored = code != "0";
            plain += rest;
        }
        assert!(!colored, "a colour goes on after {line:?}");
        plain.push('\n');
    }
    plain
}

/// The compiler and the programs it makes report in the same way.
#[test]
fn fits_the_terminal() {
    let program = build("main.amy", "failures-terminal", &[]);
    std::fs::write(program.with_extension("amy"), format!("const some: i64 = {} + true;\n", "1 + ".repeat(60).trim_end_matches(" + "))).unwrap();
    let (run, compile) = (format!("'{}' long 5", program.display()), format!("'{}' ir '{}.amy'", env!("CARGO_BIN_EXE_amy"), program.display()));
    for columns in [40, 80, 120, 200] {
        for command in [&run, &compile] {
            let said = on_a_terminal(command, columns);
            let start = said.find("\u{1b}[1;31merror\u{1b}[0m \u{1b}[1m").unwrap_or_else(|| panic!("{said}"));
            let report = plain(&said[start..]);
            let lines: Vec<_> = report.lines().collect();
            let at = lines.iter().position(|line| line.contains(" │ ")).unwrap();
            assert!(lines[at].chars().count() <= columns && lines[at].contains('…'), "{columns}: {report}");
            // The marks are below the text that they are about.
            let mark = lines[at + 1].chars().position(|c| c == '^').unwrap();
            let marked: String = lines[at].chars().skip(mark).take(4).collect();
            assert!(marked == if command == &run { "scor" } else { "true" }, "{columns}: {report}");
        }
    }
}

/// A program knows its source from when it was built. What is in the files later does not matter.
#[test]
fn without_the_source() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("failures-moved");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let (source, program) = (folder.join("gone.amy"), folder.join("gone"));
    std::fs::write(&source, "const xs = [1];\nlet i = 5;\ni += xs[0];\nprint(xs[i]);\n").unwrap();
    let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
    assert!(amy.current_dir(&folder).args(["build", "gone.amy"]).status().unwrap().success());
    let run = || text(&Command::new(&program).current_dir("/").output().unwrap().stderr);
    let before = run();
    assert!(before.contains("  4 │ print(xs[i]);\n"), "{before}");
    std::fs::write(&source, "something else\n").unwrap();
    assert_eq!(run(), before);
    std::fs::remove_file(&source).unwrap();
    assert_eq!(run(), before);
}
