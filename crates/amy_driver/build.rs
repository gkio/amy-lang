//! Tells the compiler which one it is, for the notes of `amy run` in `cache.rs`: two that make different programs of the same
//! source must not take each other's. `AMY_BUILD` is a hash of the source that the compiler is made of, and of the system.
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

fn main() {
    let mut folders: Vec<PathBuf> = fs::read_dir("..").unwrap().map(|entry| entry.unwrap().path().join("src")).filter(|path| path.is_dir()).collect();
    folders.push("../../std".into());
    folders.sort();
    let mut hasher = DefaultHasher::new();
    std::env::var("TARGET").unwrap().hash(&mut hasher);
    for folder in &folders {
        println!("cargo:rerun-if-changed={}", folder.display());
        add(folder, &mut hasher);
    }
    println!("cargo:rustc-env=AMY_BUILD={:016x}", hasher.finish());
}

/// Hashes the names and texts of all files in a folder and those inside of it.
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
