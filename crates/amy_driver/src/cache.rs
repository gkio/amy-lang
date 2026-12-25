//! Keeps the programs `amy run` has built, so that running one again does not build it again.
use amy_codegen::{Generated, Mode, units};
use amy_common::look;
use crate::clang;
use crate::loader::Stamp;
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

/// Programs that nobody ran for this long are deleted. The time is the one Go settled on.
const KEPT: Duration = Duration::from_secs(5 * 24 * 60 * 60);

/// Where `object.rs` can run object files, there is no need to make executables of them. The sanitizer needs one.
const IN_MEMORY: bool = cfg!(all(target_os = "macos", target_arch = "aarch64"));

pub const NO_HOME: &str = "there is no home directory to keep programs in, set XDG_CACHE_HOME";

/// Turns IR into programs, or finds those it made before.
pub struct Programs {
    mode: Mode,
    folder: PathBuf,
    /// A program gets its name when it is complete, since another `amy run` may be looking for it.
    unfinished: PathBuf,
    /// A clang that has started and waits for IR.
    waiting: Option<Child>,
    /// The libraries of the last program. The clang that waits was told about them.
    libraries: Vec<String>,
}

impl Programs {
    pub fn new(mode: Mode) -> Result<Programs, String> {
        let folder = folder().ok_or_else(|| look::error(NO_HOME))?;
        // Several threads of a process can build at the same time.
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let unfinished = folder.join(format!("unfinished.{}.{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        Ok(Programs { mode, folder, unfinished, waiting: None, libraries: Vec::new() })
    }

    fn in_memory(&self) -> bool {
        IN_MEMORY && !self.mode.checks()
    }

    fn clang(&self) -> Command {
        let mut clang = clang::command(self.mode);
        if self.in_memory() {
            clang.arg("-c");
        }
        clang
    }

    /// Starts clang before there is anything to compile. For most programs, starting it takes as long as its work.
    pub fn prepare(&mut self) -> Result<(), String> {
        if self.waiting.is_none() {
            self.waiting = Some(clang::start(&mut self.clang(), &self.unfinished, &self.libraries)?);
        }
        Ok(())
    }

    /// Has the clang that waits end, which it does when there is nothing to come, and deletes what it made of that.
    pub fn close(&mut self) {
        if let Some(clang) = self.waiting.take() {
            let _ = clang::finish(clang, "");
        }
        let _ = fs::remove_file(&self.unfinished);
    }

    /// Whether a program was compiled before.
    pub fn has(&self, generated: &Generated) -> bool {
        self.place(generated).exists()
    }

    fn place(&self, Generated { ir, libraries, .. }: &Generated) -> PathBuf {
        let what = (ir, format!("{:?}", self.clang()), clang::link_arguments(libraries), own_libraries(libraries));
        self.folder.join(format!("{:016x}", hash(&what)))
    }

    /// Compiles into `unfinished`. A large program is cut into units, which is several times faster but costs it a few
    /// percent of its speed. So `amy build` and `amy profile` do without.
    fn compile(&mut self, ir: &str) -> Result<(), String> {
        let processors = std::thread::available_parallelism().map_or(1, |n| n.get());
        if let Some(units) = (self.mode == Mode::Fast).then(|| units::split(ir, processors)).flatten() {
            self.close();
            let mut linker = if self.in_memory() { clang::merge() } else { self.clang() };
            return clang::finish_units(self.mode, &units, &mut linker, &self.unfinished, &self.libraries);
        }
        // Someone may have stopped the one that waited.
        let waiting = self.waiting.take().and_then(|mut clang| matches!(clang.try_wait(), Ok(None)).then_some(clang));
        let clang = waiting.map_or_else(|| clang::start(&mut self.clang(), &self.unfinished, &self.libraries), Ok)?;
        clang::finish(clang, ir)
    }

    /// Returns the command that runs a program, compiling it only if that was not done yet.
    pub fn program(&mut self, generated: &Generated) -> Result<Command, String> {
        let Generated { ir, libraries, .. } = generated;
        let told = clang::link_arguments(libraries);
        if told != clang::link_arguments(&self.libraries) {
            self.close();
        }
        self.libraries.clone_from(libraries);
        let program = self.place(generated);
        // A sanitizer's library belongs to one version of clang, which may have been replaced since.
        if self.mode.checks() || !mark_used(&program) {
            fs::create_dir_all(&self.folder).map_err(|e| look::error(&format!("cannot create {}: {e}", self.folder.display())))?;
            delete_unused(&self.folder);
            self.compile(ir)?;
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

pub fn hash(what: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    what.hash(&mut hasher);
    hasher.finish()
}

pub fn folder() -> Option<PathBuf> {
    let caches = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).filter(|path| path.is_absolute());
    let usual = if cfg!(target_os = "macos") { "Library/Caches" } else { ".cache" };
    Some(caches.or_else(|| Some(std::env::home_dir()?.join(usual)))?.join("amy"))
}

/// What tells versions of these libraries apart that someone keeps outside of the system, since they can end up inside
/// of a program. Those of the system are updated with it, and stay compatible.
pub fn own_libraries(libraries: &[String]) -> Vec<(Stamp, PathBuf)> {
    if libraries.is_empty() {
        return Vec::new();
    }
    let paths = std::env::var_os("LIBRARY_PATH").unwrap_or_default();
    let folders = std::env::split_paths(&paths).chain([PathBuf::from("/usr/local/lib")]);
    let files = folders.flat_map(|folder| {
        let names = libraries.iter().flat_map(|l| ["a", "so", "dylib", "tbd"].map(|kind| format!("lib{l}.{kind}")));
        names.map(move |name| folder.join(name)).collect::<Vec<_>>()
    });
    files.map(|file| (Stamp::of(&file), file)).collect()
}

/// Returns whether `program` exists.
pub fn mark_used(program: &Path) -> bool {
    File::open(program).and_then(|file| file.set_modified(SystemTime::now())).is_ok()
}

/// Failing to delete is no reason not to run a program, and the next build tries again.
pub fn delete_unused(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let used = entry.metadata().and_then(|data| data.modified());
        if used.is_ok_and(|used| used.elapsed().is_ok_and(|ago| ago > KEPT)) {
            let _ = fs::remove_file(entry.path());
        }
    }
}
