//! Compiles the units of a large program, and keeps the object file of each. So after an edit, `clang` only gets the units that the
//! edit changed, and the program is still the one that compiling everything makes.
//!
//! The name of a kept file is a hash of all that decides what is in it: the text of the unit, and what `clang` says it would do with
//! it. The file ends with a hash of its contents. Whatever does not fit is compiled again.
use crate::cache;
use crate::clang;
use crate::places::fill_in;
use amy_codegen::Mode;
pub use amy_codegen::units::are_worth_it;
use amy_codegen::units::{Unit, split};
use amy_common::look;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

/// Compiles a program in units, and has `linker` make `output` of them. `place` is where their files go, without the end of the name. Whatever goes wrong here, such as an object file that this cannot
/// read, compiling it in one piece either works or says what is wrong.
pub fn compile(ir: &str, mode: Mode, linker: &mut Command, place: &Path, output: &Path, libraries: &[String]) -> Result<(), String> {
    // It answers while the program is cut.
    let asked = ask(mode);
    let units = split(ir);
    let kept = Kept { folder: cache::folder(), clang: asked.and_then(answer) };
    let objects: Vec<PathBuf> = (0..units.len()).map(|unit| format!("{}.{unit}.o", place.display()).into()).collect();
    let mut order: Vec<usize> = (0..units.len()).collect();
    // The end has to wait for the largest one, so that does not start last.
    order.sort_by_key(|unit| std::cmp::Reverse(units[*unit].text.len()));
    let (waiting, starting) = (Mutex::new(order.into_iter()), Mutex::new(()));
    let next = || waiting.lock().expect("nothing panics here").next();
    let work = || {
        while let Some(unit) = next() {
            make(mode, &units[unit], &objects[unit], &kept, &starting)?;
        }
        Ok(())
    };
    let processors = std::thread::available_parallelism().map_or(1, |n| n.get());
    let compiled: Result<(), String> = std::thread::scope(|threads| {
        let workers: Vec<_> = (0..processors.min(units.len())).map(|_| threads.spawn(work)).collect();
        // All of them end before the first mistake counts, so none writes a file after the files are deleted.
        let ended: Vec<Result<(), String>> = workers.into_iter().map(|worker| worker.join().expect("nothing panics here")).collect();
        ended.into_iter().collect()
    });
    let made = compiled.and_then(|()| clang::link_all(linker, &objects, output, libraries));
    for object in &objects {
        let _ = fs::remove_file(object);
    }
    made
}

/// Writes the object file of a unit, compiling it only if it is not there yet. Threads start one clang after the other: otherwise, one
/// could get the pipe of another, which would then wait for more to come.
fn make(mode: Mode, unit: &Unit, object: &Path, kept: &Kept, starting: &Mutex<()>) -> Result<(), String> {
    let place = kept.place(&unit.text);
    let mut bytes = match place.as_ref().and_then(|place| take(place)) {
        Some(bytes) => bytes,
        None => {
            let alone = starting.lock().expect("nothing panics here");
            let clang = clang::start(clang::command(mode).arg("-c"), object, &[]);
            drop(alone);
            clang::finish(clang?, &unit.text)?;
            let bytes = fs::read(object).map_err(|e| look::error(&format!("cannot read {}: {e}", object.display())))?;
            if let Some(place) = &place {
                keep(&bytes, place, &object.with_extension("unit"));
            }
            bytes
        }
    };
    if !unit.places.is_empty() {
        fill_in(&mut bytes, &unit.places).ok_or("clang made an object file in which nothing says where calls are")?;
    }
    fs::write(object, bytes).map_err(|e| look::error(&format!("cannot write {}: {e}", object.display())))
}

/// Where the object files are, and what else than the text of a unit decides what is in one. Nothing is kept without both.
struct Kept {
    folder: Option<PathBuf>,
    clang: Option<String>,
}

impl Kept {
    fn place(&self, unit: &str) -> Option<PathBuf> {
        let (folder, clang) = (self.folder.as_ref()?, self.clang.as_ref()?);
        Some(folder.join(format!("{}.unit", digest(&(env!("AMY_BUILD"), clang, unit)))))
    }
}

/// Has clang say what it would do with a unit: its version, and all options for the compiler inside of it, with those that it takes from
/// the environment and from files.
fn ask(mode: Mode) -> Option<Child> {
    let mut clang = clang::command(mode);
    clang.args(["-###", "-c", "-x", "ir", "-", "-o", "unit"]);
    clang.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().ok()
}

/// What it said, and which file the compiler is. `None` if there is any doubt.
fn answer(asked: Child) -> Option<String> {
    let output = asked.wait_with_output().ok().filter(|output| output.status.success())?;
    let said = String::from_utf8(output.stderr).ok()?;
    let compiler = said.lines().find_map(|line| line.trim_start().strip_prefix('"')?.split('"').next())?;
    let file = fs::metadata(compiler).ok()?;
    Some(format!("{said}{:?}", (file.ino(), file.len(), file.mtime(), file.mtime_nsec(), file.ctime(), file.ctime_nsec())))
}

/// Two hashes, since a mistake here would be a wrong program.
fn digest(what: &impl std::hash::Hash) -> String {
    format!("{:016x}{:016x}", cache::hash(&(1, what)), cache::hash(&(2, what)))
}

/// The object file that is kept at `place`, if it is whole.
fn take(place: &Path) -> Option<Vec<u8>> {
    let mut whole = fs::read(place).ok()?;
    let (bytes, sum) = whole.split_last_chunk::<32>()?;
    if *sum != *digest(&(place.file_name(), bytes)).as_bytes() {
        return None;
    }
    whole.truncate(whole.len() - 32);
    cache::mark_used(place);
    Some(whole)
}

/// Keeps an object file at `place`. If that fails, only the next build takes longer.
fn keep(bytes: &[u8], place: &Path, unfinished: &Path) {
    let whole = [bytes, digest(&(place.file_name(), bytes)).as_bytes()].concat();
    // It gets its name when it is complete, since others may be looking for it.
    if fs::write(unfinished, whole).and_then(|()| fs::rename(unfinished, place)).is_err() {
        let _ = fs::remove_file(unfinished);
    }
}
