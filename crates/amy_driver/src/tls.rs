//! The library for HTTPS, which `build.rs` puts into the compiler and the linker wants as a file.
use crate::cache;
use std::fs;
use std::path::PathBuf;

/// What `std/net/tls.amy` calls it.
pub const NAME: &str = "amy_tls";

const LIBRARY: &[u8] = include_bytes!(env!("AMY_TLS"));

/// The folder that has it. Its name says which version that is, so programs that were linked with another one are linked again.
/// Without a folder for such things, or if nothing can be written there, the linker says what it did not find.
pub fn folder() -> PathBuf {
    let folder = cache::folder().unwrap_or_else(std::env::temp_dir).join(format!("tls-{:016x}", cache::hash(&LIBRARY)));
    let file = folder.join(format!("lib{NAME}.a"));
    if !file.metadata().is_ok_and(|data| data.len() == LIBRARY.len() as u64) {
        // Several compilers can do this at once, and each has to find all of it.
        let unfinished = folder.join(std::process::id().to_string());
        let _ = fs::create_dir_all(&folder).and_then(|()| fs::write(&unfinished, LIBRARY)).and_then(|()| fs::rename(&unfinished, &file));
    }
    folder
}
