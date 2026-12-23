//! Programs that run from memory, without an executable.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// `clang` makes an executable where running from memory does not work.
fn load(object: &Path, clang: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_amy")).env("AMY_CLANG", clang).arg("load").arg(object).output().unwrap()
}

/// Whether the code is optimized decides in which ways it refers to its data and to the system.
fn runs_every_case(level: &str) {
    let folder = folder(&format!("load-test{level}"));
    let mut programs = 0;
    for entry in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        // Those with a mistake in them are for `cases.rs`.
        if !path.is_file() || name.starts_with("sanitize_") || name.starts_with("fail_") {
            continue;
        }
        let ir = Command::new(env!("CARGO_BIN_EXE_amy")).arg("ir").arg(&path).output().unwrap();
        let (text, object) = (folder.join(&name).with_extension("ll"), folder.join(&name).with_extension("o"));
        std::fs::write(&text, ir.stdout).unwrap();
        let mut clang = Command::new("clang");
        clang.args(["-c", level, "-Wno-override-module"]).arg(&text).arg("-o").arg(&object);
        assert!(clang.status().unwrap().success(), "{name}");
        let output = load(&object, "false");
        let source = std::fs::read_to_string(&path).unwrap();
        let expected: String = source.lines().filter_map(|l| l.trim_start().strip_prefix("//= ")).map(|l| format!("{l}\n")).collect();
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected, "{name}: {}", String::from_utf8_lossy(&output.stderr));
        programs += 1;
    }
    assert!(programs > 25, "only {programs} programs ran");
}

#[test]
fn runs_unoptimized_code() {
    runs_every_case("-O0");
}

#[test]
fn runs_optimized_code() {
    runs_every_case("-O3");
}

#[test]
fn makes_an_executable_of_anything_else() {
    let folder = folder("load-test-c");
    let (source, object) = (folder.join("program.c"), folder.join("program.o"));
    // Amy has no functions that run before `main`.
    let program = "#include <stdio.h>
        static int ready;
        __attribute__((constructor)) static void prepare(void) { ready = 42; }
        int main(int count, char **arguments) { printf(\"%d %d\\n\", ready, count); return 3; }";
    std::fs::write(&source, program).unwrap();
    let mut clang = Command::new("clang");
    assert!(clang.args(["-c", "-O0"]).arg(&source).arg("-o").arg(&object).stderr(Stdio::null()).status().unwrap().success());
    let output = load(&object, "clang");
    assert_eq!((output.stdout.as_slice(), output.status.code()), (&b"42 1\n"[..], Some(3)));
    // It is there now.
    assert_eq!(load(&object, "false").stdout, b"42 1\n");

    std::fs::write(folder.join("damaged.o"), &std::fs::read(&object).unwrap()[..200]).unwrap();
    let output = load(&folder.join("damaged.o"), "clang");
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("error: clang cannot make a program of"));
}
