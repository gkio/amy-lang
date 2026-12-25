//! Windows, and what is in them. Most of it needs no screen: see tests/ui and examples/ui.
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn amy(args: &[&str]) -> (String, Option<i32>) {
    let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
    // The window does not take the keyboard from whoever runs the tests.
    amy.env("XDG_CACHE_HOME", env!("CARGO_TARGET_TMPDIR")).env("AMY_UI_BACKGROUND", "1").current_dir(root()).args(args);
    let output = amy.output().unwrap();
    (String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr), output.status.code())
}

#[test]
fn people_can_use_the_controls() {
    let everywhere = ["crates/amy_cli/tests/ui", "examples/ui", "examples/video", "examples/studio"];
    // They ask macOS itself: for the sound of other programs, and about files.
    let here: &[&str] = if cfg!(target_os = "macos") { &["examples/equalizer", "examples/edit"] } else { &[] };
    for folder in everywhere.iter().chain(here) {
        let (said, status) = amy(&["test", folder]);
        assert_eq!(status, Some(0), "{said}");
    }
}

/// Its panel reads macOS, so there is nothing to test it with elsewhere.
#[test]
#[cfg(target_os = "macos")]
fn the_menu_bar_shows_the_system() {
    let (said, status) = amy(&["test", "examples/stats"]);
    assert_eq!(status, Some(0), "{said}");
}

/// Opens some windows with a real graphics processor, and checks what they do with memory.
#[test]
#[cfg(target_os = "macos")]
fn windows_open_and_close() {
    let (said, status) = amy(&["run", "--sanitize", "crates/amy_cli/tests/ui/windows.amy"]);
    if said.contains("ENODEV") {
        eprintln!("skipped: there is no graphics processor");
        return;
    }
    // The frameworks of macOS keep memory for the next window, so there is always something that was not freed.
    let said = said.strip_suffix("error some memory was not freed\n").unwrap_or(&said);
    assert_eq!(said, "true\ntrue\n30\nEBODY: the body failed\n", "{status:?}");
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
