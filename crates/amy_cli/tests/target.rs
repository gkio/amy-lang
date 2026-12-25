//! `amy build --target` makes programs for other computers.
mod other;

use other::Other;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Cases for what each processor and system has code of its own for: searching in blocks, stacks of tasks, pages of threads,
/// floats, and the library in assembly.
const CASES: [&str; 12] = ["search_blocks", "bits", "text_search", "group", "parallel_map", "json", "floats", "maps", "packed_bits", "null_in_place", "stack_arrays", "generators_tasks"];

#[test]
fn programs_do_the_same_on_the_other_processor() {
    let Some(other) = Other::new() else { return };
    let cases = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases");
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| while let Some(name) = CASES.get(next.fetch_add(1, Ordering::Relaxed)) {
                let source = cases.join(format!("{name}.amy"));
                let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("other-{name}"));
                let built = Command::new(env!("CARGO_BIN_EXE_amy")).args(["build", &format!("--target={}", other.name)]).arg(&source).arg("-o").arg(&program).output().unwrap();
                assert!(built.status.success(), "{name}: {}", String::from_utf8_lossy(&built.stderr));
                let output = other.command(&program).output().unwrap();
                let text = fs::read_to_string(&source).unwrap();
                let expected: Vec<_> = text.lines().filter_map(|line| line.trim_start().strip_prefix("//= ")).collect();
                let printed = String::from_utf8_lossy(&output.stdout);
                assert!(printed.lines().eq(expected), "{name}: {printed}{}", String::from_utf8_lossy(&output.stderr));
            });
        }
    });
}

#[test]
fn says_what_cannot_be_built() {
    let says = |options: &[&str], wanted: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_amy")).arg("build").args(options).arg("program.amy").output().unwrap();
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(!output.status.success() && said.contains(wanted), "{options:?}: {said}");
    };
    says(&["--target=windows-x64"], "`windows-x64` is no target; there are macos-arm64, macos-x64, linux-arm64, linux-x64, web");
    let far = if cfg!(target_arch = "aarch64") { "--target=linux-x64" } else { "--target=linux-arm64" };
    says(&[far, "--library"], "`--target` is for programs");
    if cfg!(target_os = "linux") {
        says(&["--target=macos-arm64"], "which only a Mac has");
    }
}
