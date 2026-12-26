//! Keeps the programs `amy run` has built, so that running one again does not build it again.
use amy_codegen::{Generated, Mode};
use amy_common::look;
use crate::{Input, clang, units};
use crate::loader::{Contents, is_unchanged};
use std::fmt::Write;
use std::fs::{self, File};
use std::hash::{BuildHasher, DefaultHasher, Hash, Hasher, RandomState};
use std::io::Read;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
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
    /// A hash of its IR.
    ir: u64,
    /// Which compiler this is.
    build: &'static str,
}

impl Programs {
    pub fn new(mode: Mode) -> Result<Programs, String> {
        let folder = folder().ok_or_else(|| look::error(NO_HOME))?;
        // Several threads can build at the same time, and so can containers that share the folder, in which processes have the same numbers.
        let unfinished = folder.join(format!("unfinished.{:016x}", RandomState::new().hash_one(())));
        Ok(Programs { mode, folder, unfinished, waiting: None, libraries: Vec::new(), ir: 0, build: env!("AMY_BUILD") })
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
        let _ = fs::remove_file(self.passed());
    }

    /// Where a program is that only this process starts.
    fn passed(&self) -> PathBuf {
        self.unfinished.with_added_extension("passed")
    }

    /// Returns the command that runs what `amy_native` packed. It is good until the next one, or `close`.
    pub fn pass(&self, packed: &[u8]) -> Result<Command, String> {
        let program = self.passed();
        if !program.exists() {
            self.prepare_folder()?;
        }
        // The one from before may only be starting, and still has to find a complete program.
        let written = fs::write(&self.unfinished, packed).and_then(|()| fs::rename(&self.unfinished, &program));
        written.map_err(|e| look::error(&format!("cannot write {}: {e}", program.display())))?;
        self.amy("run-packed", &program)
    }

    fn prepare_folder(&self) -> Result<(), String> {
        fs::create_dir_all(&self.folder).map_err(|e| look::error(&format!("cannot create {}: {e}", self.folder.display())))?;
        delete_unused(&self.folder);
        Ok(())
    }

    /// Whether a program was compiled before.
    pub fn has(&self, Generated { ir, libraries, .. }: &Generated) -> bool {
        is_whole(&self.place(hash(ir), libraries))
    }

    /// `ir` is the hash of it.
    fn place(&self, ir: u64, libraries: &[String]) -> PathBuf {
        let what = (ir, format!("{:?}", self.clang()), clang::link_arguments(libraries), own_libraries(libraries));
        self.folder.join(format!("{:016x}", hash(&what)))
    }

    /// Compiles into `unfinished`. A large program is cut into units, which is several times faster but costs it a few
    /// percent of its speed. So `amy build` only does it with `--quick`, and `amy profile` never.
    fn compile(&mut self, ir: &str) -> Result<(), String> {
        if self.mode == Mode::Fast && units::are_worth_it(ir) {
            self.close();
            let mut linker = if self.in_memory() { clang::merge() } else { self.clang() };
            if units::compile(ir, self.mode, &mut linker, &self.unfinished, &self.unfinished, &self.libraries).is_ok() {
                return Ok(());
            }
        }
        // Someone may have stopped the one that waited.
        let waiting = self.waiting.take().and_then(|mut clang| matches!(clang.try_wait(), Ok(None)).then_some(clang));
        let clang = waiting.map_or_else(|| clang::start(&mut self.clang(), &self.unfinished, &self.libraries), Ok)?;
        clang::finish(clang, ir)
    }

    /// Where it is noted what `input` was made of when it was compiled last. The compiler and the folders are in the name:
    /// reports show paths from the current folder or the home folder. `None` for programs that are always compiled again.
    fn note(&self, input: Input<'_>) -> Option<PathBuf> {
        if self.mode.checks() {
            return None;
        }
        // Its file as well, as cargo can miss a change of its source.
        let compiler = (self.build, version(&std::env::current_exe().ok()?)?);
        let what = (compiler, self.mode as u8, input, std::env::current_dir().ok(), std::env::home_dir());
        Some(self.folder.join(format!("{:016x}.note", hash(&what))))
    }

    /// Notes what the last program was made of, so that `unchanged` finds it. Where that fails, only the next start takes longer.
    pub fn remember(&self, input: Input<'_>, contents: &Contents) {
        let Some(place) = self.note(input) else { return };
        let mut note = format!("{:016x} {}", self.ir, self.libraries.join(" "));
        for (path, hash) in contents {
            write!(note, "\0{hash:016x}{path}").expect("a text takes all");
        }
        // It gets its name when it is complete, as programs do.
        let whole = format!("{:016x}{note}", hash(&(&place, &note)));
        if fs::write(&self.unfinished, whole).and_then(|()| fs::rename(&self.unfinished, place)).is_err() {
            let _ = fs::remove_file(&self.unfinished);
        }
    }

    /// The program that `input` was compiled to last, if its files still have the same contents. It reads them all, since the
    /// time of a change can be wrong, but parses nothing.
    pub fn unchanged(&self, input: Input<'_>) -> Option<PathBuf> {
        let number = |text: &str| u64::from_str_radix(text, 16).ok();
        let place = self.note(input)?;
        let mut file = File::open(&place).ok()?;
        let mut whole = String::new();
        file.read_to_string(&mut whole).ok()?;
        let (sum, note) = whole.split_at_checked(16)?;
        if number(sum)? != hash(&(&place, note)) {
            return None;
        }
        let mut parts = note.split('\0');
        let (ir, libraries) = parts.next()?.split_once(' ')?;
        let libraries: Vec<String> = libraries.split_whitespace().map(String::from).collect();
        if !is_unchanged(parts.map(|part| (&part[16..], number(&part[..16]).unwrap_or(0)))) {
            return None;
        }
        let _ = file.set_modified(SystemTime::now());
        Some(self.place(number(ir)?, &libraries)).filter(|program| is_whole(program) && mark_used(program))
    }

    /// Returns the command that runs a program, compiling it only if that was not done yet.
    pub fn program(&mut self, generated: &Generated) -> Result<Command, String> {
        let Generated { ir, libraries, .. } = generated;
        let told = clang::link_arguments(libraries);
        if told != clang::link_arguments(&self.libraries) {
            self.close();
        }
        self.libraries.clone_from(libraries);
        self.ir = hash(ir);
        let program = self.place(self.ir, libraries);
        // A sanitizer's library belongs to one version of clang, which may have been replaced since.
        if self.mode.checks() || !is_whole(&program) || !mark_used(&program) {
            self.prepare_folder()?;
            self.compile(ir)?;
            fs::rename(&self.unfinished, &program).map_err(|e| look::error(&format!("cannot write {}: {e}", program.display())))?;
        }
        self.command(&program)
    }

    /// The command that runs a program which was compiled before.
    pub fn command(&self, program: &Path) -> Result<Command, String> {
        if !self.in_memory() {
            return Ok(Command::new(program));
        }
        self.amy("load", program)
    }

    /// A new process of this compiler, so that a program does not start with the memory of one that compiled.
    fn amy(&self, how: &str, program: &Path) -> Result<Command, String> {
        let mut amy = Command::new(std::env::current_exe().map_err(|e| look::error(&format!("cannot find amy: {e}")))?);
        amy.arg(how).arg(program);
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
pub fn own_libraries(libraries: &[String]) -> Vec<(Option<Version>, PathBuf)> {
    if libraries.is_empty() {
        return Vec::new();
    }
    let paths = std::env::var_os("LIBRARY_PATH").unwrap_or_default();
    let folders = std::env::split_paths(&paths).chain([PathBuf::from("/usr/local/lib")]);
    let files = folders.flat_map(|folder| {
        let names = libraries.iter().flat_map(|l| ["a", "so", "dylib", "tbd"].map(|kind| format!("lib{l}.{kind}")));
        names.map(move |name| folder.join(name)).collect::<Vec<_>>()
    });
    files.map(|file| (version(&file), file)).collect()
}

/// The number of a file, its size, when its contents changed, and when anything about it did. Setting the first time back sets the
/// second one.
type Version = [i64; 6];

fn version(file: &Path) -> Option<Version> {
    let data = file.metadata().ok()?;
    Some([data.ino() as i64, data.len() as i64, data.mtime(), data.mtime_nsec(), data.ctime(), data.ctime_nsec()])
}

/// Whether an object file or an executable is there up to its end, which its first bytes tell. A computer that lost its power
/// can have kept the name of a file, but not all that was in it.
pub fn is_whole(program: &Path) -> bool {
    let mut start = [0; START];
    let read = File::open(program).and_then(|file| Ok((file.read_at(&mut start, 0)?, file.metadata()?.len())));
    read.is_ok_and(|(read, size)| end(&start[..read]).is_some_and(|end| end <= size))
}

/// Room for the commands of a Mach-O file: one for each library, and those of a usual program take 3 KB.
const START: usize = 32 << 10;

/// How long an ELF or a Mach-O file is at least, if it begins like this.
fn end(start: &[u8]) -> Option<u64> {
    let number = |at: usize, size: usize| Some(start.get(at..at + size)?.iter().rev().fold(0, |all, byte| all << 8 | u64::from(*byte)));
    if start.starts_with(b"\x7fELF") {
        // The table of its sections comes last.
        return number(40, 8)?.checked_add(number(58, 2)? * number(60, 2)?).map(|end| end.max(64));
    }
    if number(0, 4)? != 0xfeed_facf {
        return None;
    }
    if start.len() == START && 32 + number(20, 4)? > START as u64 {
        // Too many libraries to look at. Better not to know than to compile it each time.
        return Some(START as u64);
    }
    let (mut at, mut end) = (32, 0);
    for _ in 0..number(16, 4)? {
        end = end.max(match number(at, 4)? {
            // A segment, and the table of names, which is last in an object file.
            0x19 => number(at + 40, 8)?.checked_add(number(at + 48, 8)?)?,
            2 => number(at + 16, 4)? + number(at + 20, 4)?,
            _ => 0,
        });
        at += number(at + 4, 4)?.max(8) as usize;
    }
    Some(end)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::Loader;
    use std::os::unix::fs::symlink;

    /// A program is started without a look at its source only if that would lead to the same program again.
    #[test]
    fn knows_what_is_unchanged() {
        let folder = std::env::temp_dir().join(format!("amy-unchanged-test.{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let [main, one, two] = ["main.amy", "one.amy", "two.amy"].map(|name| folder.join(name));
        let write = |path: &Path, text: &str| {
            fs::write(path, text).unwrap();
            // No time and no size tells these versions apart.
            File::open(path).unwrap().set_modified(SystemTime::UNIX_EPOCH).unwrap();
        };
        write(&main, "import { a } from \"./one\"\nimport { b } from \"./two\"\nprint(a() + b())\n");
        write(&one, "export function a(): i64 { return 1 }\nexport function b(): i64 { return 2 }\n");
        symlink("one.amy", &two).unwrap();

        let mut programs = Programs { mode: Mode::Fast, build: "this", unfinished: folder.join("unfinished"), folder: folder.clone(), waiting: None, libraries: vec!["z".into()], ir: 7 };
        let input = Input::File(main.to_str().unwrap());
        let unchanged = || programs.unchanged(input);
        assert_eq!(unchanged(), None);
        let mut loader = Loader::default();
        loader.load(&main).unwrap();
        programs.remember(input, &loader.contents().unwrap());
        assert_eq!(unchanged(), None, "the program was deleted");
        let program = programs.place(7, &programs.libraries);
        fs::write(&program, "").unwrap();
        assert_eq!(unchanged(), None, "the program is empty");
        fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        assert_eq!(unchanged(), Some(program.clone()));
        assert_eq!(programs.unchanged(Input::Eval("print(1)")), None);
        // The note of another program, under the name of this one.
        fs::copy(programs.note(input).unwrap(), programs.note(Input::Eval("print(1)")).unwrap()).unwrap();
        assert_eq!(programs.unchanged(Input::Eval("print(1)")), None);

        let text = fs::read_to_string(&one).unwrap();
        write(&one, &text.replace('2', "3"));
        assert_eq!(unchanged(), None);
        write(&one, &text);
        assert_eq!(unchanged(), Some(program.clone()));
        // Now the same text is two modules.
        fs::remove_file(&two).unwrap();
        assert_eq!(unchanged(), None);
        write(&two, &text);
        assert_eq!(unchanged(), None);
        fs::remove_file(&two).unwrap();
        symlink("one.amy", &two).unwrap();
        assert_eq!(unchanged(), Some(program));

        let note = programs.note(input).unwrap();
        let whole = fs::read(&note).unwrap();
        for length in 0..whole.len() {
            fs::write(&note, &whole[..length]).unwrap();
            assert_eq!(unchanged(), None, "with {length} bytes of the note");
        }
        fs::write(&note, whole).unwrap();
        assert!(programs.unchanged(input).is_some());
        programs.build = "another";
        assert_eq!(programs.unchanged(input), None);
        (programs.build, programs.mode) = ("this", Mode::Quick);
        assert_eq!(programs.unchanged(input), None);
        fs::remove_dir_all(&folder).unwrap();
    }
}
