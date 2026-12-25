use std::path::Path;
use std::process::{Command, Output};

fn eval(args: &[&str]) -> Output {
    let dir = env!("CARGO_TARGET_TMPDIR");
    Command::new(env!("CARGO_BIN_EXE_amy"))
        .current_dir(dir)
        .env("XDG_CACHE_HOME", dir)
        .arg("-e")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn runs_inline_code_with_imports_and_arguments() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(dir.join("answer.amy"), "export function answer(): i64 { return 42 }").unwrap();
    let code = r#"import { answer } from "./answer"
import { args, quit } from "process"
print(answer())
print(args()[0])
quit(7)"#;
    let output = eval(&[code, "--sanitize"]);
    assert_eq!(output.status.code(), Some(7), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(output.stdout, b"42\n--sanitize\n");
    assert_eq!(eval(&["print(2 + 3)"]).stdout, b"5\n");
}

#[test]
fn distinguishes_missing_empty_and_invalid_code() {
    assert_eq!(eval(&[]).status.code(), Some(2));
    assert!(eval(&[""]).status.success());
    let error = eval(&["print(1)\nprint(unknown)"]);
    assert_eq!(error.status.code(), Some(1));
    assert!(error.stdout.is_empty());
    assert!(String::from_utf8_lossy(&error.stderr).contains("<eval>:2:"));
}

fn amy(args: &[&str]) -> (Option<i32>, String, String) {
    let dir = env!("CARGO_TARGET_TMPDIR");
    let output = Command::new(env!("CARGO_BIN_EXE_amy")).current_dir(dir).env("XDG_CACHE_HOME", dir).args(args).output().unwrap();
    (output.status.code(), String::from_utf8_lossy(&output.stdout).into_owned(), String::from_utf8_lossy(&output.stderr).into_owned())
}

/// What it is, what a command takes, and what was wrong with a call, instead of the whole usage for each of them.
#[test]
fn says_what_it_is_and_what_was_wrong() {
    let (status, out, _) = amy(&["version"]);
    let mut lines = out.lines();
    assert!(status == Some(0) && lines.next().is_some_and(|line| line.starts_with("amy 0.")) && lines.next().is_some_and(|line| line.contains("clang")), "{out}");
    let (status, out, _) = amy(&["help", "run"]);
    assert!(status == Some(0) && out.contains("amy run <file.amy>") && out.contains("--sanitize") && !out.contains("amy build"), "{out}");
    let (status, _, errors) = amy(&["build", "x.amy", "--nope"]);
    assert!(status == Some(2) && errors.contains("`amy build` has no option `--nope`") && !errors.contains("amy run"), "{errors}");
    let (status, _, errors) = amy(&["frobnicate"]);
    assert!(status == Some(2) && errors.contains("amy has no command `frobnicate`"), "{errors}");
    // The first line of a script is for the system, and the lines keep their numbers.
    std::fs::write(Path::new(env!("CARGO_TARGET_TMPDIR")).join("script.amy"), "#!/usr/bin/env -S amy run\nprint(1)\n").unwrap();
    assert_eq!(amy(&["run", "script.amy"]).1, "1\n");
    std::fs::write(Path::new(env!("CARGO_TARGET_TMPDIR")).join("script.amy"), "#!/usr/bin/env -S amy run\nprint(nothing)\n").unwrap();
    assert!(amy(&["run", "script.amy"]).2.contains("script.amy:2:7"));
}
