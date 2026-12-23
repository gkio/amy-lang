//! Keeps the programs `amy run` has built, so that running one again does not build it again.
use crate::build::{self, Mode};
use crate::look;
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, SystemTime};

/// Programs that nobody ran for this long are deleted. The time is the one Go settled on.
const KEPT: Duration = Duration::from_secs(5 * 24 * 60 * 60);

/// Where `load.rs` can run object files, there is no need to make executables of them. The sanitizer needs one.
const IN_MEMORY: bool = cfg!(all(target_os = "macos", target_arch = "aarch64"));

/// Turns IR into programs, or finds those it made before.
pub struct Programs {
    mode: Mode,
    folder: PathBuf,
    /// A program gets its name when it is complete, since another `amy run` may be looking for it.
    unfinished: PathBuf,
    /// A clang that has started and waits for IR.
    waiting: Option<Child>,
}

impl Programs {
    pub fn new(mode: Mode) -> Result<Programs, String> {
        let folder = folder().ok_or_else(|| look::error("there is no home directory to keep programs in, set XDG_CACHE_HOME"))?;
        let unfinished = folder.join(format!("unfinished.{}", std::process::id()));
        Ok(Programs { mode, folder, unfinished, waiting: None })
    }

    fn in_memory(&self) -> bool {
        IN_MEMORY && self.mode != Mode::Sanitized
    }

    fn clang(&self) -> Command {
        let mut clang = build::clang(self.mode);
        if self.in_memory() {
            clang.arg("-c");
        }
        clang
    }

    /// Starts clang before there is anything to compile. For most programs, starting it takes as long as its work.
    pub fn prepare(&mut self) -> Result<(), String> {
        if self.waiting.is_none() {
            self.waiting = Some(build::start(&mut self.clang(), &self.unfinished)?);
        }
        Ok(())
    }

    /// Has the clang that waits end, which it does when there is nothing to come, and deletes what it made of that.
    pub fn close(&mut self) {
        if let Some(clang) = self.waiting.take() {
            let _ = build::finish(clang, "");
        }
        let _ = fs::remove_file(&self.unfinished);
    }

    /// Returns the command that runs `ir`, compiling it only if that was not done yet.
    pub fn program(&mut self, ir: &str) -> Result<Command, String> {
        let mut hasher = DefaultHasher::new();
        (ir, format!("{:?}", self.clang())).hash(&mut hasher);
        let program = self.folder.join(format!("{:016x}", hasher.finish()));
        // The sanitizer's library belongs to one version of clang, which may have been replaced since.
        if self.mode == Mode::Sanitized || !mark_used(&program) {
            fs::create_dir_all(&self.folder).map_err(|e| look::error(&format!("cannot create {}: {e}", self.folder.display())))?;
            delete_unused(&self.folder);
            // Someone may have stopped the one that waited.
            let waiting = self.waiting.take().and_then(|mut clang| matches!(clang.try_wait(), Ok(None)).then_some(clang));
            let clang = waiting.map_or_else(|| build::start(&mut self.clang(), &self.unfinished), Ok)?;
            build::finish(clang, ir)?;
            fs::rename(&self.unfinished, &program).map_err(|e| look::error(&format!("cannot write {}: {e}", program.display())))?;
        }
        if !self.in_memory() {
            return Ok(Command::new(program));
        }
        // A new process, so that the program does not start with the memory of the compiler.
        let mut amy = Command::new(std::env::current_exe().map_err(|e| look::error(&format!("cannot find amy: {e}")))?);
        amy.arg("load").arg(program);
        Ok(amy)
    }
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
