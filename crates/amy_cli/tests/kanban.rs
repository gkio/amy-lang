//! The board in apps/kanban: its own tests, such as that no change is lost wherever its file ends.
use std::path::Path;
use std::process::Command;

#[test]
fn kanban() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/kanban");
    let output = Command::new(env!("CARGO_BIN_EXE_amy")).arg("test").arg(&app).output().unwrap();
    assert!(output.status.success(), "{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}
