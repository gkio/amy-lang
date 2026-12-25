//! Tells the compiler which one it is, for the notes of `amy run` in `cache.rs`: two that make different programs of the same
//! source must not take each other's. A version number is the same for every change in between. When and where the executable was
//! written is in the notes too, but that can be the same for all compilers, as where a build sets all times to 1970.
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

fn main() {
    let root = Path::new("../..");
    for folder in folders(root) {
        println!("cargo:rerun-if-changed={}", folder.display());
    }
    println!("cargo:rustc-env=AMY_BUILD={:016x}", identity(root, &std::env::var("TARGET").unwrap()));
}

/// A hash of the source that the compiler is made of, with the standard library, and of the system it is for.
pub fn identity(root: &Path, target: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    target.hash(&mut hasher);
    folders(root).iter().for_each(|folder| add(folder, &mut hasher));
    hasher.finish()
}

/// Those of all crates, since it is no help to know which of them do not matter. Tests are not in them.
fn folders(root: &Path) -> Vec<PathBuf> {
    let crates = fs::read_dir(root.join("crates")).unwrap().map(|entry| entry.unwrap().path().join("src"));
    let mut folders: Vec<PathBuf> = crates.filter(|path| path.is_dir()).chain([root.join("std")]).collect();
    folders.sort();
    folders
}

fn add(folder: &Path, hasher: &mut DefaultHasher) {
    let mut paths: Vec<PathBuf> = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            add(&path, hasher);
        } else {
            (&path, fs::read(&path).unwrap()).hash(hasher);
        }
    }
}
