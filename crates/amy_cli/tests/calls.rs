//! The largest example, on a small project full of the harder parts of JavaScript. `uses.txt` was compared with what
//! TypeScript says, with `examples/calls/compare.mjs`.
use std::path::{Path, PathBuf};
use std::process::Command;

#[test]
fn finds_what_functions_use() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let program = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("calls");
    for sanitize in [None, Some("--sanitize")] {
        let mut build = Command::new(env!("CARGO_BIN_EXE_amy"));
        build.arg("build").args(sanitize).arg(root.join("../../examples/calls/main.amy")).arg("-o").arg(&program);
        let output = build.output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        for (expected, arguments) in [
            ("uses.txt", &["--list"][..]),
            ("tree.txt", &["App"]),
            ("depth.txt", &["App", "--depth", "2"]),
            ("users.txt", &["square", "--users"]),
            ("class.txt", &["Base"]),
            ("several.txt", &["area"]),
            ("one-of-several.txt", &["shapes.ts:area", "--users"]),
            ("none.txt", &["nothing"]),
        ] {
            let project = root.join("tests/calls/project");
            let output = Command::new(&program).arg(&project).args(arguments).output().unwrap();
            let found = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success(), "{arguments:?}: {}", String::from_utf8_lossy(&output.stderr));
            assert_eq!(found, std::fs::read_to_string(root.join("tests/calls").join(expected)).unwrap(), "{arguments:?}");
        }
    }
}
