//! Which compiler it is, for what `amy run` keeps.
#[allow(dead_code)]
#[path = "../build.rs"]
mod build;

use std::fs;
use std::path::Path;

/// A program that another compiler made, or this one with another standard library, must not be taken for its own.
#[test]
fn every_change_makes_another_compiler() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("build-test");
    let _ = fs::remove_dir_all(&root);
    let files = ["crates/one/src/lib.rs", "crates/two/src/deep/more.rs", "std/math.amy", "std/ui/css.amy"].map(|file| root.join(file));
    for file in &files {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "1").unwrap();
    }
    let identity = || build::identity(&root, "here");
    let before = identity();
    for file in &files {
        fs::write(file, "2").unwrap();
        assert_ne!(identity(), before, "{}", file.display());
        fs::write(file, "1").unwrap();
        assert_eq!(identity(), before);
    }
    assert_ne!(build::identity(&root, "elsewhere"), before);
}
