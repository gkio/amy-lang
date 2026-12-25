//! The development server in apps/amybuild: its own tests, those of apps/sass, and a browser that watches it take edits.
use std::path::Path;
use std::process::Command;

fn succeeds(command: &mut Command) {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}

#[test]
fn amybuild() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/amybuild");
    succeeds(Command::new(env!("CARGO_BIN_EXE_amy")).arg("test").arg(&app));
    succeeds(Command::new(env!("CARGO_BIN_EXE_amy")).arg("test").arg(app.join("../sass")));
    let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join("amybuild");
    succeeds(Command::new(env!("CARGO_BIN_EXE_amy")).arg("build").arg(app.join("amybuild.amy")).arg("-o").arg(&program));
    // The browser test drives Chrome from Node 22 or newer, which has WebSocket. It says itself if there is no Chrome.
    let node = Command::new("node").arg("-e").arg("process.exit(typeof WebSocket === 'function' ? 0 : 1)").status();
    if !node.is_ok_and(|status| status.success()) {
        eprintln!("skipped the browser: no Node with WebSocket");
        return;
    }
    succeeds(Command::new("node").arg(app.join("test/browser.mjs")).arg(&program));
}
