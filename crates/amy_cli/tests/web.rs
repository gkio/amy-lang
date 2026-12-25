//! Programs for the web do the same as others: the cases of `cases.rs` run as WebAssembly in Node, if there is one.
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Modules that need something a page does not have.
const NOT_ON_WEB: [&str; 6] = ["audio", "bench", "fs", "http", "net", "terminal"];
/// Cases about something else that is not there.
const OTHERS: [(&str, &str); 8] = [
    ("call_wishes", "calls C"),
    ("clock", "calls C"),
    ("extern_structs", "calls C"),
    ("foreign", "calls C"),
    ("error_deep", "needs more stack than browsers give"),
    ("panic_for_c_parallel", "calls C"),
    ("panic_for_c_thread", "calls C"),
    ("panic_ui_outside", "needs a window"),
];

/// In these, a task waits for one that its thread began earlier, unless each has a thread. A page that may not have any runs them otherwise.
const NEED_THREADS: [&str; 3] = ["channel_events", "group_left_first", "group_limit"];

fn amy(args: &[&str], file: &Path) -> Output {
    run(args, file, 4)
}

/// With so many threads, however many processors there are.
fn run(args: &[&str], file: &Path, threads: usize) -> Output {
    Command::new(env!("CARGO_BIN_EXE_amy")).env("AMY_WORKERS", threads.to_string()).args(args).arg(file).stdin(Stdio::null()).output().unwrap()
}

/// Whether this computer can make such programs and run them.
fn can_run() -> bool {
    let says = |program: &str, what: &str| Command::new(program).arg(what).output().map(|output| String::from_utf8_lossy(&output.stdout).into_owned()).unwrap_or_default();
    says("node", "--version").starts_with('v') && says("clang", "-print-targets").contains("wasm32")
}

fn check(path: &Path) -> Result<(), String> {
    let source = std::fs::read_to_string(path).unwrap();
    check_with(path, &source, 4)?;
    let tasks = ["\"tasks\"", "\"shared\"", "parallelMap"].iter().any(|part| source.contains(part));
    if !tasks || NEED_THREADS.contains(&path.file_stem().unwrap().to_str().unwrap()) {
        return Ok(());
    }
    check_with(path, &source, 1).map_err(|e| format!("with one thread: {e}"))
}

fn check_with(path: &Path, source: &str, threads: usize) -> Result<(), String> {
    let expected = |tag| source.lines().filter_map(move |line| line.trim_start().strip_prefix(tag));
    let output = run(&["run", "--wasm"], path, threads);
    let (printed, said) = (String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    if !printed.lines().eq(expected("//= ")) {
        return Err(format!("printed:\n{printed}{said}"));
    }
    // Nobody can walk through the stack of WebAssembly, so no message says where it happened.
    let messages: Vec<_> = expected("//! ").filter(|text| !text.contains(".amy:")).map(|text| match text.split_once(": ") {
        Some((line, text)) if line.parse::<u32>().is_ok() => text,
        _ => text,
    }).collect();
    match messages.iter().find(|text| !said.contains(**text)) {
        Some(text) => Err(format!("did not say `{text}`:\n{said}")),
        None if output.status.success() != messages.is_empty() => Err(format!("{}\n{said}", output.status)),
        None => Ok(()),
    }
}

#[test]
fn cases_in_node() {
    if !can_run() {
        return;
    }
    let all = std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases")).unwrap().map(|entry| entry.unwrap().path());
    let mut paths: Vec<PathBuf> = all.filter(|path| {
        let name = path.file_stem().unwrap().to_string_lossy();
        // What the compiler rejects, it rejects for all systems, and the sanitizer is not for this one.
        path.is_file() && !name.starts_with("fail_") && !name.starts_with("sanitize_") && !OTHERS.iter().any(|(other, _)| *other == name)
            && !std::fs::read_to_string(path).is_ok_and(|text| NOT_ON_WEB.iter().any(|module| text.contains(&format!("from \"{module}\""))))
    }).collect();
    if let Ok(part) = std::env::var("AMY_CASES") {
        paths.retain(|path| path.to_string_lossy().contains(&part));
    }
    paths.sort();
    let (next, failures) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
                if let Err(e) = check(path) {
                    failures.lock().unwrap().push(format!("{}:\n{e}", path.display()));
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{} of {} failed\n\n{}", failures.len(), paths.len(), failures.join("\n"));
}

#[test]
fn says_what_a_page_cannot_do() {
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("not_on_web.amy");
    std::fs::write(&file, "print(1)\nimport { readFile } from \"fs\"\nprint(try readFile(\"a\"))\n").unwrap();
    let output = amy(&["build", "--wasm"], &file);
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success() && said.contains("programs for the web have no \"fs\": a page cannot open files") && said.contains("not_on_web.amy:2:"), "{said}");
    let output = amy(&["build", "--sanitize", "--wasm"], &file);
    assert!(!output.status.success() && String::from_utf8_lossy(&output.stderr).contains("without `--sanitize` and `--cpu`"));
}

/// The browser says itself if there is none. Only macOS can draw the scene without a page too.
#[test]
fn windows_in_a_browser() {
    let node = Command::new("node").arg("-e").arg("process.exit(typeof WebSocket === 'function' ? 0 : 1)").status();
    if !can_run() || !node.is_ok_and(|status| status.success()) {
        return;
    }
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/web");
    let made = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let mut browser = Command::new("node");
    browser.arg(tests.join("browser.mjs"));
    for (name, file) in [("todo", tests.join("../../../../examples/ui/todo.amy")), ("scene", tests.join("scene.amy")), ("threads", tests.join("threads.amy"))] {
        let folder = made.join(format!("web-{name}"));
        let output = Command::new(env!("CARGO_BIN_EXE_amy")).args(["build", "--wasm"]).arg(file).arg("-o").arg(&folder).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        browser.arg(folder);
    }
    let here = amy(&["run"], &tests.join("scene.amy"));
    if here.status.success() {
        std::fs::write(made.join("scene.txt"), here.stdout).unwrap();
        browser.arg(made.join("scene.txt"));
    }
    let output = browser.output().unwrap();
    assert!(output.status.success(), "{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}
