//! Windows, and what is in them. Most of it needs no screen: see tests/ui and examples/ui.
use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(target_os = "macos")]
use std::{
    fs::File,
    time::{Duration, Instant},
};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn amy(args: &[&str]) -> (String, Option<i32>) {
    let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
    // The window does not take the keyboard from whoever runs the tests.
    // And each layout is compared with one that knows nothing from before.
    amy.env("XDG_CACHE_HOME", env!("CARGO_TARGET_TMPDIR")).env("AMY_UI_BACKGROUND", "1").env("AMY_UI_CHECK", "1").current_dir(root()).args(args);
    let output = amy.output().unwrap();
    (String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr), output.status.code())
}

/// The same, but a program that takes longer is ended, and the test says what it was doing. Windows sometimes hang (#90), and
/// without this, all that is known is that the whole run was stopped after half an hour.
#[cfg(target_os = "macos")]
fn amy_within(limit: Duration, args: &[&str]) -> (String, Option<i32>) {
    let [out, err] = ["ui.out", "ui.err"].map(|name| Path::new(env!("CARGO_TARGET_TMPDIR")).join(name));
    let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
    amy.env("XDG_CACHE_HOME", env!("CARGO_TARGET_TMPDIR")).env("AMY_UI_BACKGROUND", "1").current_dir(root()).args(args);
    let mut running = amy.stdout(File::create(&out).unwrap()).stderr(File::create(&err).unwrap()).spawn().unwrap();
    let said = || [&out, &err].map(|file| String::from_utf8_lossy(&std::fs::read(file).unwrap()).into_owned()).concat();
    let began = Instant::now();
    loop {
        if let Some(status) = running.try_wait().unwrap() {
            return (said(), status.code());
        }
        if began.elapsed() > limit {
            // `amy run` has become the program by now, so this is its number.
            let stacks = Command::new("sample").args([&running.id().to_string(), "1"]).output().unwrap();
            running.kill().unwrap();
            running.wait().unwrap();
            let stacks = String::from_utf8_lossy(&stacks.stdout);
            panic!("still running after {limit:?}. It said:\n{}\nand was doing this:\n{}", said(), stacks.split("Binary Images").next().unwrap());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn people_can_use_the_controls() {
    let everywhere = ["crates/amy_cli/tests/ui", "examples/ui", "examples/video", "examples/studio"];
    // They ask macOS itself: for the sound of other programs, about files, and what the computer does.
    let here: &[&str] = if cfg!(target_os = "macos") { &["apps/equalizer", "apps/edit", "apps/pr-diff", "apps/stats"] } else { &[] };
    for folder in everywhere.iter().chain(here) {
        let (said, status) = amy(&["test", folder]);
        assert_eq!(status, Some(0), "{said}");
    }
}

/// Opens some windows with a real graphics processor, and checks what they do with memory.
#[test]
#[cfg(target_os = "macos")]
fn windows_open_and_close() {
    let (said, status) = amy_within(Duration::from_secs(60), &["run", "--sanitize", "crates/amy_cli/tests/ui/windows.amy"]);
    if said.contains("ENODEV") {
        eprintln!("skipped: there is no graphics processor");
        return;
    }
    // The frameworks of macOS keep memory for the next window, so there is always something that was not freed.
    let said = said.strip_suffix("error some memory was not freed\n").unwrap_or(&said);
    assert_eq!(said, "true\ntrue\n30\nEBODY: the body failed\n", "{status:?}");
}

/// macOS finds the glyphs of a text once, however often its width changes. What it keeps for that is freed when the text or the
/// screen goes, and never used after that. A library between the program and Core Text counts it.
#[test]
#[cfg(target_os = "macos")]
fn a_text_is_shaped_once_for_all_widths() {
    let [program, counter] = ["ui-widths", "ui-widths.dylib"].map(|name| Path::new(env!("CARGO_TARGET_TMPDIR")).join(name));
    let clang = Command::new("clang")
        .args(["-dynamiclib", "-framework", "CoreText", "-framework", "CoreFoundation", "-o"])
        .args([&counter, &root().join("crates/amy_cli/tests/ui/widths.c")])
        .output()
        .unwrap();
    assert!(clang.status.success(), "{}", String::from_utf8_lossy(&clang.stderr));
    let (said, status) = amy(&["build", "crates/amy_cli/tests/ui/widths.amy", "-o", program.to_str().unwrap()]);
    assert_eq!(status, Some(0), "{said}");
    let output = Command::new(&program).env("DYLD_INSERT_LIBRARIES", &counter).output().unwrap();
    let said = String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr);
    if said.contains("ENODEV") {
        eprintln!("skipped: there is no graphics processor");
        return;
    }
    // Two texts that stay, and one that is another one ten times.
    assert_eq!(said, "made 12, freed 12, used after that 0\n");
}

/// Only programs that open a window need the graphics of the system.
#[test]
fn others_need_no_graphics() {
    let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join("ui-none");
    let source = program.with_extension("amy");
    std::fs::write(&source, "import { Screen, text } from \"ui\"\nlet screen = new Screen(9, 9)\nscreen.show(() => text(\"a\"))\nprint(screen.has(\"a\"))\n").unwrap();
    let (said, status) = amy(&["build", source.to_str().unwrap(), "-o", program.to_str().unwrap()]);
    assert_eq!(status, Some(0), "{said}");
    let bytes = std::fs::read(&program).unwrap();
    for name in ["Metal.framework", "AppKit.framework", "libEGL", "libX11"] {
        assert!(!bytes.windows(name.len()).any(|part| part == name.as_bytes()), "{name}");
    }
}
