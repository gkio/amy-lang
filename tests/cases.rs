//! Compiles and runs every program in `tests/cases`. A file states what it expects:
//! `//= text` is a line of standard output, `//! text` must appear in standard error (and makes
//! failure the expected result), and `//! 12: text` also pins the reported line.
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

fn check(path: &Path) -> Result<(), String> {
    let source = std::fs::read_to_string(path).unwrap();
    let expected = |tag| source.lines().filter_map(move |l| l.trim_start().strip_prefix(tag));
    let output = Command::new(env!("CARGO_BIN_EXE_amy")).arg("run").arg(path).output().unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    let wanted: String = expected("//= ").map(|l| format!("{l}\n")).collect();
    if stdout != wanted {
        return Err(format!("stdout was:\n{stdout}expected:\n{wanted}stderr:\n{stderr}"));
    }
    let mut fails = false;
    for text in expected("//! ") {
        fails = true;
        let (line, text) = match text.split_once(": ") {
            Some((line, text)) if line.parse::<u32>().is_ok() => (format!(".amy:{line}"), text),
            _ => (String::new(), text),
        };
        if !stderr.contains(text) || !stderr.contains(&line) {
            return Err(format!("expected `{text}` {line} in stderr:\n{stderr}"));
        }
    }
    if output.status.success() == fails {
        return Err(format!("exit status was {}\n{stderr}", output.status));
    }
    assert_single_report(&stderr)
}

/// One mistake must not surface again in every caller.
fn assert_single_report(stderr: &str) -> Result<(), String> {
    match stderr.matches("error: ").count() {
        0 | 1 => Ok(()),
        n => Err(format!("{n} errors for one mistake:\n{stderr}")),
    }
}

#[test]
fn cases() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases");
    let mut paths: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    paths.sort();
    let (next, failures) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    // Each case starts a clang, so leave half the cores free.
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2));
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Err(e) = check(path) {
                        failures.lock().unwrap().push(format!("{}:\n{e}", path.display()));
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{} of {} failed\n\n{}", failures.len(), paths.len(), failures.join("\n"));
}
