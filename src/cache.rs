//! Keeps the programs `amy run` has built, so that running one again does not build it again.
use crate::build;
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Programs that nobody ran for this long are deleted. The time is the one Go settled on.
const KEPT: Duration = Duration::from_secs(5 * 24 * 60 * 60);

/// Returns an executable for `ir`, building it only if there is none yet.
pub fn program(ir: &str, sanitize: bool) -> Result<PathBuf, String> {
    let folder = folder().ok_or("error: there is no home directory to keep programs in, set XDG_CACHE_HOME\n")?;
    let mut hasher = DefaultHasher::new();
    (ir, format!("{:?}", build::clang(sanitize))).hash(&mut hasher);
    let program = folder.join(format!("{:016x}", hasher.finish()));
    // The sanitizer's library belongs to one version of clang, which may have been replaced since.
    if !sanitize && mark_used(&program) {
        return Ok(program);
    }
    fs::create_dir_all(&folder).map_err(|e| format!("error: cannot create {}: {e}\n", folder.display()))?;
    delete_unused(&folder);
    // It gets its name when it is complete, since another `amy run` may be looking for it.
    let unfinished = program.with_extension(std::process::id().to_string());
    build::link(ir, &unfinished, sanitize)?;
    fs::rename(&unfinished, &program).map_err(|e| format!("error: cannot write {}: {e}\n", program.display()))?;
    Ok(program)
}

fn folder() -> Option<PathBuf> {
    let caches = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).filter(|path| path.is_absolute());
    let usual = if cfg!(target_os = "macos") { "Library/Caches" } else { ".cache" };
    Some(caches.or_else(|| Some(std::env::home_dir()?.join(usual)))?.join("amy"))
}

/// Returns whether `program` exists.
fn mark_used(program: &Path) -> bool {
    File::open(program).and_then(|file| file.set_modified(SystemTime::now())).is_ok()
}

/// Failing to delete is no reason not to run a program, and the next build tries again.
fn delete_unused(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let used = entry.metadata().and_then(|data| data.modified());
        if used.is_ok_and(|used| used.elapsed().is_ok_and(|ago| ago > KEPT)) {
            let _ = fs::remove_file(entry.path());
        }
    }
}
