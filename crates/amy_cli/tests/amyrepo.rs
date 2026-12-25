//! AmyRepo in apps/amyrepo: its own tests.
use std::path::Path;
use std::process::Command;

#[test]
fn amyrepo() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/amyrepo");
    let output = Command::new(env!("CARGO_BIN_EXE_amy")).arg("test").arg(&app).output().unwrap();
    assert!(output.status.success(), "{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}
