//! Runs the pipeline from source file to native binary.
use crate::ast::{Import, Module, Param, TyKind};
use crate::check::{Entry, Loaded, Program};
use crate::codegen::Generated;
use crate::profile::phases::timed;
use crate::source::{Diag, Source, Sources, Span};
use crate::{check, codegen, intern, lex, look, parse};
use std::collections::{BTreeSet, HashMap};
use std::fs::Metadata;
use std::io::{self, Write};
use std::ops::Range;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::SystemTime;

/// The files a program was read from, or should have been, each as it was right before that.
pub type Loads = Vec<(PathBuf, Stamp)>;

/// Tells versions of a file apart: when it was changed, its size and its number. `None` if there is no file.
#[derive(Clone, PartialEq, Hash)]
pub struct Stamp(Option<(SystemTime, u64, u64)>);

impl Stamp {
    pub fn of(path: &Path) -> Stamp {
        Stamp::from(path.metadata().ok().as_ref())
    }

    fn from(data: Option<&Metadata>) -> Stamp {
        Stamp(data.and_then(|data| Some((data.modified().ok()?, data.len(), data.ino()))))
    }
}

/// Texts that count instead of what is on the disk, by the `identity` of their files.
pub type Open = HashMap<PathBuf, &'static str>;

/// Compiles the program starting at `path` to LLVM IR, or returns the full error report.
pub fn compile(path: &str, mode: Mode, loads: &mut Loads) -> Result<Generated, String> {
    let mut loader = Loader::default();
    let entry = loader.load(Path::new(path));
    loads.append(&mut loader.loads);
    let files = loader.files(&[Entry::whole(entry?)], false)?;
    Ok(codegen::generate(&files.check()?, files.sources, mode))
}

/// All files of a program, read and parsed but not checked.
pub struct Files<'a> {
    pub sources: &'a Sources,
    /// What every program can use first, and every file after those it imports. Of a program with one entry file, that is the last.
    pub modules: Vec<Loaded>,
    /// What runs, one after another.
    pub entries: Vec<Entry>,
    /// The standard module for tests, if this is a program of `amy test`.
    tests: Option<usize>,
}

impl Files<'_> {
    /// Finds out what everything in them means, or makes the full error report.
    pub fn check(&self) -> Result<Program, String> {
        timed("check*", |_| String::new(), || check::check(&self.modules, self.sources, &self.entries, self.tests)).map_err(|errors| {
            let columns = look::columns();
            errors.iter().map(|d| self.sources.report(d, columns)).collect::<Vec<_>>().join("\n")
        })
    }

    /// The path and text of every file, with those of the standard library.
    pub fn texts(&self) -> impl Iterator<Item = (&str, &'static str)> {
        self.modules.iter().map(|loaded| (self.sources.path(loaded.source), loaded.source.text))
    }

    /// Makes LLVM IR, or the full error report. `generate` is one of the functions of `codegen.rs`.
    pub fn compile<G>(&self, mode: Mode, generate: impl FnOnce(&Program, &Sources, Mode) -> G) -> Result<G, String> {
        self.check().map(|program| timed("generate*", |_| String::new(), || generate(&program, self.sources, mode)))
    }
}

/// The standard library, part of the compiler.
pub const STANDARD: &[(&str, &str)] = &[
    ("core", include_str!("../std/core.amy")),
    ("audio", include_str!("../std/audio.amy")),
    ("audio/mixer", include_str!("../std/audio/mixer.amy")),
    #[cfg(target_os = "linux")]
    ("audio/system", include_str!("../std/audio/system.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("audio/system", include_str!("../std/audio/system.macos.amy")),
    ("cleanup", include_str!("../std/cleanup.amy")),
    ("cleanup/registry", include_str!("../std/cleanup/registry.amy")),
    ("clock", include_str!("../std/clock.amy")),
    #[cfg(target_os = "linux")]
    ("clock/system", include_str!("../std/clock/system.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("clock/system", include_str!("../std/clock/system.macos.amy")),
    ("fs", include_str!("../std/fs.amy")),
    #[cfg(target_os = "linux")]
    ("fs/system", include_str!("../std/fs/system.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("fs/system", include_str!("../std/fs/system.macos.amy")),
    ("http", include_str!("../std/http.amy")),
    #[cfg(target_os = "linux")]
    ("http/system", include_str!("../std/http/system.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("http/system", include_str!("../std/http/system.macos.amy")),
    ("json", include_str!("../std/json.amy")),
    ("log", include_str!("../std/log.amy")),
    ("math", include_str!("../std/math.amy")),
    ("process", include_str!("../std/process.amy")),
    ("system", include_str!("../std/system.amy")),
    ("tasks", include_str!("../std/tasks.amy")),
    ("terminal", include_str!("../std/terminal.amy")),
    #[cfg(target_os = "linux")]
    ("terminal/system", include_str!("../std/terminal/system.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("terminal/system", include_str!("../std/terminal/system.macos.amy")),
    #[cfg(target_os = "linux")]
    ("system/errors", include_str!("../std/system/errors.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("system/errors", include_str!("../std/system/errors.macos.amy")),
    ("test", include_str!("../std/test.amy")),
    ("channels", include_str!("../std/channels.amy")),
    ("net", include_str!("../std/net.amy")),
    ("net/sockets", include_str!("../std/net/sockets.amy")),
    ("threads", include_str!("../std/threads.amy")),
    ("threads/light", include_str!("../std/threads/light.amy")),
    ("threads/pool", include_str!("../std/threads/pool.amy")),
    #[cfg(target_os = "linux")]
    ("threads/poller", include_str!("../std/threads/poller.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("threads/poller", include_str!("../std/threads/poller.macos.amy")),
    #[cfg(target_os = "linux")]
    ("threads/system", include_str!("../std/threads/system.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("threads/system", include_str!("../std/threads/system.macos.amy")),
];

/// What is in a file of the standard library, by the name that messages give it.
pub fn standard_text(path: &str) -> &'static str {
    let name = path.strip_prefix("std/").and_then(|path| path.strip_suffix(".amy"));
    STANDARD.iter().find(|(known, _)| Some(*known) == name).map_or("", |(_, text)| text)
}

/// Two paths lead to the same file if these are equal: its folder, the device and the number there. That is less work for
/// the system than the `identity`, which an editor needs instead, as it has files that are not on the disk yet. For a
/// standard module, it is only a path that no file has.
type Key = (PathBuf, u64, u64);

/// Loads files and everything they import, each only once.
#[derive(Clone, Default)]
pub struct Loader {
    pub sources: Sources,
    /// What every program can use first, and every file after those it imports.
    modules: Vec<Loaded>,
    /// `None` while a file's own imports are still loading.
    loaded: HashMap<Key, Option<usize>>,
    /// The key of each path so far. Most files are imported many times, and asking the system takes longer than parsing
    /// them.
    keys: HashMap<PathBuf, Key>,
    /// Where folders really are, by the paths that lead there.
    folders: HashMap<PathBuf, PathBuf>,
    pub loads: Loads,
    open: Option<Open>,
    /// Whether to go on after a mistake, and where in the entry file a name could be missing.
    partly: bool,
    cursor: Option<usize>,
}

impl Loader {
    /// One for an editor, that takes the texts in `open` for those of their files.
    pub fn with(open: Open) -> Self {
        Loader { open: Some(open), ..Loader::default() }
    }

    /// One that has read what every program with tests needs. Threads that start after this can go on with copies of it.
    pub fn for_tests() -> Result<Loader, String> {
        let mut loader = Loader::default();
        loader.everywhere().and_then(|_| loader.standard("test", Span::default())).map_err(|d| loader.report(&d))?;
        intern::share();
        Ok(loader)
    }

    /// Reads the file at `path` and returns its number.
    pub fn load(&mut self, path: &Path) -> Result<usize, String> {
        self.first(path).map_err(|d| {
            // Another file may import the same, and should not take that for a circle.
            self.loaded.retain(|_, id| id.is_some());
            self.report(&d)
        })
    }

    /// The same, but it leaves out parts of the text and forgets the file. It is an error if it is part of itself.
    pub fn load_without(&mut self, path: &Path, others: impl FnOnce(&str) -> Vec<Range<usize>>) -> Result<usize, Diag> {
        self.everywhere()?;
        let source = self.sources.load(path).map_err(|e| Diag::new(Span::default(), e.to_string()))?;
        let module = lex::lex_without(source, others(source.text)).and_then(|tokens| parse::parse(&tokens))?;
        self.add(module, path.parent().unwrap_or(Path::new("")), source, false)
    }

    /// What every program can use.
    fn everywhere(&mut self) -> Result<Vec<usize>, Diag> {
        check::EVERYWHERE.into_iter().map(|name| self.standard(name, Span::default())).collect()
    }

    fn report(&self, d: &Diag) -> String {
        self.sources.report(d, look::columns())
    }

    fn first(&mut self, path: &Path) -> Result<usize, Diag> {
        self.everywhere()?;
        self.file(path, None)
    }

    /// Reads the program starting at `path` for an editor.
    pub fn read(&mut self, path: &Path) -> Result<Files<'_>, Diag> {
        let entry = self.first(path)?;
        self.program(&[Entry::whole(entry)], false)
    }

    /// Reads as much as there is of a program that someone is still writing. With a `cursor`, a name stands there in
    /// the file at `path`, even if it is empty.
    pub fn read_partly(&mut self, path: &Path, cursor: Option<usize>) -> Result<Files<'_>, Diag> {
        (self.partly, self.cursor) = (true, cursor);
        self.read(path)
    }

    /// The `identity` of a file that an editor has or that one of its files imports, if it has one.
    pub fn identity<'a>(&'a self, path: &'a Path) -> &'a Path {
        self.keys.get(path).map_or(path, |(identity, ..)| identity)
    }

    /// The numbers of these files and of all that they import.
    pub fn reached(&self, files: impl IntoIterator<Item = usize>) -> BTreeSet<usize> {
        let mut found: Vec<usize> = files.into_iter().collect();
        let mut reached = BTreeSet::from_iter(found.iter().copied());
        while let Some(id) = found.pop() {
            found.extend(self.modules[id].imports.iter().filter(|id| reached.insert(**id)));
        }
        reached
    }

    /// Whether a file adds methods to types, which are there for all files of a program.
    pub fn extends(&self, file: usize) -> bool {
        !self.modules[file].module.extends.is_empty()
    }

    /// The program that starts at `path`.
    pub fn whole(&mut self, path: &Path) -> Result<Files<'_>, String> {
        let entry = self.load(path)?;
        self.files(&[Entry::whole(entry)], false)
    }

    /// The program that runs `entries` one after another. With `tests`, it reports to `amy test`.
    pub fn files(&mut self, entries: &[Entry], tests: bool) -> Result<Files<'_>, String> {
        // Nothing in the standard library is missing.
        self.program(entries, tests).map_err(|d| look::error(&d.msg))
    }

    fn program(&mut self, entries: &[Entry], tests: bool) -> Result<Files<'_>, Diag> {
        let mut always = self.everywhere()?;
        let tests = if tests { Some(self.standard("test", Span::default())?) } else { None };
        always.extend(tests);
        let used: Vec<usize> = self.reached(entries.iter().map(|entry| entry.file).chain(always.iter().copied())).into_iter().collect();
        let place = |id: &usize| used.binary_search(id).expect("it was reached");
        let modules = used.iter().map(|id| Loaded { imports: self.modules[*id].imports.iter().map(place).collect(), ..self.modules[*id].clone() }).collect();
        let entries = entries.iter().map(|entry| Entry { file: place(&entry.file), ..entry.clone() }).collect();
        Ok(Files { sources: &self.sources, modules, entries, tests: tests.as_ref().map(place) })
    }

    /// Reads what every program can use.
    pub fn library(&mut self) -> Vec<Loaded> {
        self.everywhere().expect("the library is right");
        self.modules.clone()
    }

    /// Reads all that a file imports, after `library`. `file` is its identity. Fails if something cannot be read or parsed,
    /// but not because of a mistake in the file itself.
    pub fn imports(&mut self, path: &Path, file: &Path, text: &'static str, open: Open) -> Result<Vec<Loaded>, Diag> {
        let library = self.everywhere()?.into_iter().max().map_or(0, |last| last + 1);
        self.modules.truncate(library);
        self.sources.truncate(library);
        self.loaded.retain(|_, id| id.is_some_and(|id| id < library));
        self.loaded.insert((file.into(), 0, 0), None);
        self.keys.clear();
        self.loads.clear();
        self.open = Some(open);
        // Only for the names of what it imports, so nothing after the last of them matters, except functions of C.
        let last = text.rfind("import").map_or(0, |last| text[last..].match_indices('"').nth(1).map_or(text.len(), |(quote, _)| last + quote + 1));
        let end = if text.contains("extern") { text.len() } else { last };
        let module = parse::parse_partly(&lex::lex_partly(Source { text: &text[..end], base: 0, standard: false }, None));
        for import in &module.imports {
            self.import(import, path.parent().unwrap_or(Path::new("")), false)?;
        }
        for name in unnamed(&module, text, false, true) {
            self.standard(name, Span::default())?;
        }
        Ok(self.modules[library..].to_vec())
    }

    /// A version of the file whose imports were read last. `None` if it imports something else by now. If its text is
    /// taken `partly`, there can be a place where a name is missing.
    pub fn entry(&mut self, path: &Path, text: &'static str, partly: Option<Option<usize>>) -> Option<Result<Loaded, Diag>> {
        // Each module so far has one source, and this one comes after them.
        self.sources.truncate(self.modules.len());
        let source = self.sources.open(path, text).ok()?;
        let module = match partly {
            Some(cursor) => Ok(parse::parse_partly(&lex::lex_partly(source, cursor))),
            None => lex::lex(source).and_then(|tokens| parse::parse(&tokens)),
        };
        let module = match module {
            Ok(module) => module,
            Err(d) => return Some(Err(d)),
        };
        let folder = path.parent().unwrap_or(Path::new(""));
        let named = module.imports.iter().map(|import| match (file_of(import, folder), import.path.text()) {
            (Some(path), _) => *self.loaded.get(self.keys.get(&path)?)?,
            (None, name) if name.contains('/') => None,
            (None, name) => *self.loaded.get(&standard_key(name))?,
        });
        let unnamed = unnamed(&module, text, false, true).map(|name| *self.loaded.get(&standard_key(name))?);
        let imports = named.chain(unnamed).collect::<Option<_>>()?;
        Some(Ok(Loaded { module: module.into(), imports, source, standard: false }))
    }

    /// `from` is where the import was written; the entry file has none.
    fn file(&mut self, path: &Path, from: Option<Span>) -> Result<usize, Diag> {
        let unreadable = |e| Diag::new(from.unwrap_or_default(), format!("cannot read {}: {e}", path.display()));
        let key = match self.keys.get(path) {
            Some(key) => key.clone(),
            None => {
                let key = self.key(path).map_err(unreadable)?;
                self.keys.insert(path.into(), key.clone());
                key
            }
        };
        match self.loaded.get(&key) {
            Some(Some(id)) => return Ok(*id),
            Some(None) => {
                let msg = format!("{} imports itself through its imports", path.display());
                return Err(Diag::new(from.unwrap_or_default(), msg));
            }
            None => {}
        }
        let source = match self.open.as_ref().and_then(|open| open.get(&key.0)) {
            Some(text) => self.sources.open(path, text),
            None => timed("read", |_| path.display().to_string(), || self.sources.load(path)),
        };
        self.module(key, path.parent().unwrap_or(Path::new("")), source.map_err(unreadable)?, false)
    }

    fn key(&mut self, path: &Path) -> io::Result<Key> {
        if self.open.is_some() {
            self.loads.push((path.into(), Stamp::of(path)));
            return Ok((identity(path)?, 0, 0));
        }
        let mut data = path.symlink_metadata();
        let mut place = path.to_path_buf();
        if data.as_ref().is_ok_and(Metadata::is_symlink) {
            data = path.metadata();
            place = path.canonicalize().unwrap_or(place);
        }
        self.loads.push((path.into(), Stamp::from(data.as_ref().ok())));
        let data = data?;
        Ok((self.folder(&place)?, data.dev(), data.ino()))
    }

    /// The folder a file is in.
    fn folder(&mut self, file: &Path) -> io::Result<PathBuf> {
        let folder = file.parent().filter(|folder| !folder.as_os_str().is_empty()).unwrap_or(Path::new("."));
        if let Some(known) = self.folders.get(folder) {
            return Ok(known.clone());
        }
        let found = folder.canonicalize()?;
        self.folders.insert(folder.into(), found.clone());
        Ok(found)
    }

    fn standard(&mut self, name: &str, from: Span) -> Result<usize, Diag> {
        let Some((_, text)) = STANDARD.iter().find(|(n, _)| *n == name) else {
            return Err(Diag::new(from, format!("there is no standard module \"{name}\"")));
        };
        let key = standard_key(name);
        if let Some(id) = self.loaded.get(&key) {
            return Ok(id.expect("standard modules do not import each other in circles"));
        }
        let source = self.sources.standard(&key.0, text).map_err(|e| Diag::new(from, e.to_string()))?;
        self.module(key, Path::new(""), source, true)
    }

    fn module(&mut self, key: Key, folder: &Path, source: Source, standard: bool) -> Result<usize, Diag> {
        self.loaded.insert(key.clone(), None);
        let module = if self.partly {
            // The entry file is the first that is not part of the standard library.
            let cursor = if standard { None } else { self.cursor.take() };
            parse::parse_partly(&lex::lex_partly(source, cursor))
        } else {
            let tokens = timed("lex", |_| self.sources.path(source).to_string(), || lex::lex(source))?;
            timed("parse", |_| self.sources.path(source).to_string(), || parse::parse(&tokens))?
        };
        let id = self.add(module, folder, source, standard)?;
        self.loaded.insert(key, Some(id));
        Ok(id)
    }

    /// Adds a module after those that it imports.
    fn add(&mut self, module: Module, folder: &Path, source: Source, standard: bool) -> Result<usize, Diag> {
        let mut imports = Vec::new();
        for import in &module.imports {
            let imported = self.import(import, folder, standard);
            imports.push(match imported {
                // Then nothing is known of it.
                Err(_) if self.partly => {
                    self.modules.push(Loaded { module: Module::default().into(), imports: Vec::new(), source, standard });
                    self.modules.len() - 1
                }
                imported => imported?,
            });
        }
        for name in unnamed(&module, source.text, standard, self.open.is_some()) {
            imports.push(self.standard(name, Span::default())?);
        }
        self.modules.push(Loaded { module: module.into(), imports, source, standard });
        Ok(self.modules.len() - 1)
    }

    /// The module that an import in a file of `folder` names.
    fn import(&mut self, import: &Import, folder: &Path, standard: bool) -> Result<usize, Diag> {
        let name = import.path.text();
        if let Some(path) = file_of(import, folder) {
            self.file(&path, Some(import.span))
        } else if !standard && name.contains('/') {
            // Parts of the others, which nothing checks the use of.
            Err(Diag::new(import.span, format!("there is no standard module \"{name}\"")))
        } else {
            self.standard(name, import.span)
        }
    }
}

/// The standard modules that a file needs without naming them.
fn unnamed(module: &Module, text: &str, standard: bool, in_editor: bool) -> impl Iterator<Item = &'static str> {
    // A method has no name to import. An editor offers it before anybody has written it.
    let maps = !standard && (in_editor || text.contains(".parallelMap"));
    // C may call a function on any thread.
    let for_c = |p: &Param| p.ty.is_some_and(|t| matches!(t.kind, TyKind::ForC(..)));
    let calls_back = module.funcs.iter().any(|f| f.params.iter().any(for_c));
    maps.then_some("threads").into_iter().chain(calls_back.then_some("threads/pool"))
}

/// The file that an import in a file of `folder` names, unless that is a module of the standard library.
fn file_of(import: &Import, folder: &Path) -> Option<PathBuf> {
    let name = import.path.text();
    (name.starts_with("./") || name.starts_with("../")).then(|| folder.join(format!("{name}.amy")))
}

/// Not absolute, unlike the paths of files.
fn standard_key(name: &str) -> Key {
    (format!("std/{name}.amy").into(), 0, 0)
}

/// The one name of a file, whichever way leads to it. The file itself need not exist.
pub fn identity(path: &Path) -> io::Result<PathBuf> {
    path.canonicalize().or_else(|error| match (path.parent(), path.file_name()) {
        (Some(folder), Some(name)) => Ok(if folder == Path::new("") { Path::new(".") } else { folder }.canonicalize()?.join(name)),
        _ => Err(error),
    })
}

/// What the machine code should be good at.
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Fast,
    /// Is ready up to eight times sooner, and runs 2 to 50 times slower.
    Quick,
    /// Reports invalid memory accesses and leaks.
    Sanitized,
    /// Reports memory that two threads use at the same time although one of them changes it.
    Races,
    /// For `amy profile`: as fast as `Fast`, and says of its code where it comes from.
    Profiled,
    /// The same, but each copy that the library asks for is a call that can be watched, even of a known size.
    Traced,
    /// Like `Profiled`, and counts how often each function and loop runs, which costs some of the speed.
    Counted,
}

impl Mode {
    /// Whether the program checks itself while it runs, with a library of clang.
    pub fn checks(self) -> bool {
        matches!(self, Mode::Sanitized | Mode::Races)
    }

    pub fn is_observed(self) -> bool {
        matches!(self, Mode::Profiled | Mode::Traced | Mode::Counted)
    }

    /// Whether the program should run as fast as it can.
    pub fn is_fast(self) -> bool {
        self == Mode::Fast || self.is_observed()
    }
}

/// The command that makes an executable from LLVM IR, without the files.
pub fn clang(mode: Mode) -> Command {
    let mut clang = Command::new(std::env::var_os("AMY_CLANG").unwrap_or("clang".into()));
    clang.args(match mode {
        Mode::Fast | Mode::Profiled | Mode::Traced | Mode::Counted => &["-O3"][..],
        Mode::Quick => &["-O0", "-mllvm", "-global-isel=0"],
        // Optimizing first would delete some of the invalid accesses the sanitizer is there to find.
        Mode::Sanitized => &["-O0", "-mllvm", "-global-isel=0", "-fsanitize=address"],
        Mode::Races => &["-O0", "-mllvm", "-global-isel=0", "-fsanitize=thread"],
    });
    if cfg!(target_os = "macos") {
        // Of its own, the table of calls would take at least 16 KB.
        clang.arg("-Wl,-rename_section,__LLVM_STACKMAPS,__llvm_stackmaps,__DATA_CONST,__stackmaps");
        // Apple's version of LLVM moves what a program has several times into functions of their own, also out of the
        // busiest loops. Reading JSON took up to a quarter longer.
        clang.args(["-mllvm", "-enable-machine-outliner=never"]);
    }
    if cfg!(target_os = "linux") {
        // LLVM's table of calls has addresses in it. Each start would have to adjust them in a program that can be
        // anywhere, for which the system makes its code writable. Linkers other than GNU's refuse that.
        clang.arg("-no-pie");
    }
    // The module names no target, so clang fills in the host's; that is what the flag accepts.
    clang.arg("-Wno-override-module");
    clang
}

/// What the linker has to be told about them. On macOS, the program itself says it.
pub fn link_arguments(libraries: &[String]) -> Vec<String> {
    let told = if cfg!(target_os = "macos") { &[] } else { libraries };
    told.iter().map(|library| format!("-l{library}")).collect()
}

/// Starts `clang`, which then waits for the IR to make `output` from.
pub fn start(clang: &mut Command, output: &Path, libraries: &[String]) -> Result<Child, String> {
    // The linker takes from a library what it knows by then to be missing, so they come last.
    let command = clang.args(["-x", "ir", "-", "-o"]).arg(output).args(link_arguments(libraries)).stdin(Stdio::piped()).stderr(Stdio::piped());
    command.spawn().map_err(|e| look::error(&format!("cannot run `{}`: {e}", command.get_program().display())))
}

/// Gives `ir` to a started clang and waits until its output is complete.
pub fn finish(mut clang: Child, ir: &str) -> Result<(), String> {
    let written = clang.stdin.take().expect("`start` makes a pipe").write_all(ir.as_bytes());
    let output = clang.wait_with_output().map_err(|e| look::error(&format!("clang: {e}")))?;
    if !output.status.success() || written.is_err() {
        let said = String::from_utf8_lossy(&output.stderr);
        return Err(look::error(&format!("clang could not compile the generated code\n{said}")));
    }
    Ok(())
}

/// Makes an executable of an object file and returns its path. One that is there already is taken.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub fn link(object: &Path) -> Result<PathBuf, String> {
    let object = object.canonicalize().map_err(|e| look::error(&format!("cannot read {}: {e}", object.display())))?;
    let executable = object.with_extension("linked");
    if !executable.exists() {
        let unfinished = object.with_extension(std::process::id().to_string());
        let mut clang = Command::new(std::env::var_os("AMY_CLANG").unwrap_or("clang".into()));
        let status = clang.arg(&object).arg("-o").arg(&unfinished).status().map_err(|e| look::error(&format!("cannot run clang: {e}")))?;
        if !status.success() {
            return Err(look::error(&format!("clang cannot make a program of {}", object.display())));
        }
        std::fs::rename(&unfinished, &executable).map_err(|e| look::error(&format!("cannot write {}: {e}", executable.display())))?;
    }
    Ok(executable)
}
