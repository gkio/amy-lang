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
