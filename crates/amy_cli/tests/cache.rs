//! `amy run` builds a program once and then runs it from its cache.
use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime};

#[test]
fn builds_only_what_changed() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cache-test");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(folder.join("amy")).unwrap();
    // Stands in for clang and writes down every time it is called.
    let (clang, calls) = (folder.join("clang"), folder.join("calls"));
    fs::write(&clang, format!("#!/bin/sh\necho called >> '{}'\nexec clang \"$@\"\n", calls.display())).unwrap();
    fs::set_permissions(&clang, fs::Permissions::from_mode(0o755)).unwrap();
    let source = folder.join("program.amy");
    let run = |flags: &[&str]| {
        let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
        amy.env("XDG_CACHE_HOME", &folder).env("AMY_CLANG", &clang).arg("run").args(flags).arg(&source).arg("word");
        let output = amy.output().unwrap();
        assert!(output.stderr.is_empty(), "{}", String::from_utf8_lossy(&output.stderr));
        let built = fs::read_to_string(&calls).unwrap().lines().count();
        (String::from_utf8(output.stdout).unwrap(), output.status.code(), built)
    };
    let program = |text: &str| format!("import {{ args, quit }} from \"process\";\nprint(`{text} ${{args()[0]}}`);\nquit(3);\n");

    let old = folder.join("amy/old");
    File::create(&old).unwrap().set_modified(SystemTime::now() - Duration::from_secs(6 * 24 * 60 * 60)).unwrap();
    fs::write(&source, program("one")).unwrap();
    assert_eq!(run(&[]), ("one word\n".into(), Some(3), 1));
    assert!(!old.exists(), "a program that was not used for six days is still there");
    assert_eq!(run(&[]), ("one word\n".into(), Some(3), 1));

    fs::write(&source, program("two")).unwrap();
    assert_eq!(run(&[]), ("two word\n".into(), Some(3), 2));
    fs::write(&source, program("one")).unwrap();
    assert_eq!(run(&[]), ("one word\n".into(), Some(3), 2));
    assert_eq!(run(&["--sanitize"]), ("one word\n".into(), Some(3), 3));
    assert_eq!(fs::read_dir(folder.join("amy")).unwrap().count(), 3);
}

/// The answer has to be the same, and a recording must never be taken for a program that has changed since.
#[test]
fn builds_with_the_recording_of_the_same_program() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("recorded-test");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let source = folder.join("program.amy");
    let amy = |args: &[&str], rest: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_amy")).env("XDG_CACHE_HOME", &folder).args(args).arg(&source).args(rest).output().unwrap();
        (output.status.code(), String::from_utf8(output.stdout).unwrap(), String::from_utf8(output.stderr).unwrap())
    };
    let program = |step: i64| format!("import {{ args }} from \"process\"\nlet n = 0\nfor (let i = 0; i < 1000; i += {step}) if (i % 7 == 0) n += i\nprint(`${{args().length}} ${{n}}`)\n");
    fs::write(&source, program(1)).unwrap();
    let built = folder.join("built");
    let build = || amy(&["build", "--recorded"], &["-o", built.to_str().unwrap()]);
    let (status, _, why) = build();
    assert!(status == Some(1) && why.contains("no run of this version"), "{why}");
    let (status, printed, why) = amy(&["record"], &["a"]);
    if why.contains("needs `llvm-profdata`") {
        return eprintln!("skipped: {why}");
    }
    assert_eq!((status, printed.as_str(), why.as_str()), (Some(0), "1 71071\n", ""));
    assert_eq!(amy(&["record", "--more"], &[]).0, Some(0));
    assert_eq!(build().0, Some(0));
    assert_eq!(Command::new(&built).output().unwrap().stdout, b"0 71071\n");
    fs::write(&source, program(2)).unwrap();
    assert_eq!(build().0, Some(1));
}
