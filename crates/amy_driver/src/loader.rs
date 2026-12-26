//! Reads the files of a program and all that they import, each once.
use amy_ast::intern::{self, Name};
use amy_ast::{ExprKind, Import, Module, Param, TyKind};
use amy_checker::{Entry, Loaded, Program};
use amy_codegen::Mode;
use amy_common::look;
use amy_common::phases::timed;
use amy_common::source::{Diag, Source, Sources, Span};
use amy_common::target::Target;
use amy_parser::{lex, parse, share};
use crate::cache::hash;
use std::collections::{BTreeSet, HashMap};
use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::ops::Range;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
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

/// All files of a program, read and parsed but not checked.
pub struct Files<'a> {
    pub sources: &'a Sources,
    /// What every program can use first, and every file after those it imports. Of a program with one entry file, that is the last.
    pub modules: Vec<Loaded>,
    /// What runs, one after another.
    pub entries: Vec<Entry>,
    /// The standard module for tests, if this is a program of `amy test`.
    tests: Option<usize>,
    /// The text of `INSPECTOR`, which is only parsed if the program needs it.
    inspector: Source,
    target: Target,
}

impl Files<'_> {
    /// Finds out what everything in them means, ready to generate code from, or makes the full error report.
    pub fn check(&self) -> Result<Program, String> {
        let mut program = self.check_as_written()?;
        program.target = self.target;
        timed("again", |found: &usize| format!("{found} functions"), || amy_checker::again::repeat(&mut program, self.sources));
        timed("stack", |placed: &usize| format!("{placed} arrays"), || amy_checker::stack::place(&mut program));
        Ok(program)
    }

    pub fn check_as_written(&self) -> Result<Program, String> {
        timed("check*", |_| String::new(), || self.checked()).map_err(|errors| {
            let columns = look::columns();
            errors.iter().map(|d| self.sources.report(d, columns)).collect::<Vec<_>>().join("\n")
        })
    }

    /// The same, with the mistakes as they are.
    pub fn checked(&self) -> Result<Program, Vec<Diag>> {
        let inspector = || {
            let module = lex::lex(self.inspector).and_then(|tokens| parse::parse(&tokens)).expect("the library is right");
            Loaded { module: module.into(), imports: Vec::new(), source: self.inspector, standard: true }
        };
        amy_checker::check(&self.modules, self.sources, &self.entries, self.tests, inspector)
    }

    /// The path and text of every file, with those of the standard library.
    pub fn texts(&self) -> impl Iterator<Item = (&str, &'static str)> {
        self.modules.iter().map(|loaded| (self.sources.path(loaded.source), loaded.source.text))
    }

    /// Makes LLVM IR, or the full error report. `generate` is one of the functions of `amy_codegen`.
    pub fn compile<G>(&self, mode: Mode, generate: impl FnOnce(&Program, &Sources, Mode) -> G) -> Result<G, String> {
        let mut program = self.check()?;
        // Tests and pages go on after the top level, and whoever looks for leaks or at the memory wants to see it freed.
        if matches!(mode, Mode::Fast | Mode::Quick) && self.tests.is_none() && !self.target.web() {
            timed("end", |left: &usize| format!("{left} variables"), || amy_checker::end::leave(&mut program, self.sources));
        }
        Ok(timed("generate*", |_| String::new(), || generate(&program, self.sources, mode)))
    }
}

/// Two paths lead to the same file if these are equal: its folder, the device and the number there. That is less work for
/// the system than the `identity`, which an editor needs instead, as it has files that are not on the disk yet. For a
/// standard module, it is only a path that no file has.
type Key = (PathBuf, u64, u64);

/// What a program is made of besides the standard library: for each path that was read, in order, a hash of the text and of
/// which paths before it lead to the same file, since that is one module. An import names one path, and if there is no file,
/// nothing else is looked for. So while all of this is the same, loading the program again would read the same.
pub type Contents = Vec<(String, u64)>;

#[derive(Default)]
struct Hashes {
    /// Each file, and the number of the first path that led there.
    files: HashMap<Key, usize>,
    paths: usize,
}

impl Hashes {
    fn next(&mut self, key: Key, text: &[u8]) -> u64 {
        let file = *self.files.entry(key).or_insert(self.paths);
        self.paths += 1;
        hash(&(file, text))
    }
}

/// Whether reading the files of a program again would lead to the same `Contents`. They are not parsed.
pub fn is_unchanged<'a>(mut contents: impl Iterator<Item = (&'a str, u64)>) -> bool {
    let (mut loader, mut hashes, mut text) = (Loader::default(), Hashes::default(), Vec::new());
    let mut read = |path: &Path| {
        let key = loader.key(path).ok()?;
        // What was read from a pipe is gone. On macOS, that is so for `/dev/stdin` even if it is a file.
        if key.0.starts_with("/dev") || !path.is_file() {
            return None;
        }
        text.clear();
        File::open(path).ok()?.read_to_end(&mut text).ok()?;
        Some(hashes.next(key, &text))
    };
    contents.all(|(path, hash)| read(Path::new(path)) == Some(hash))
}

/// Loads files and everything they import, each only once.
#[derive(Clone, Default)]
pub struct Loader {
    pub sources: Sources,
    pub target: Target,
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
    /// The files that became a part of the program, with what they were when they were read.
    embedded: HashMap<PathBuf, (Stamp, &'static Vec<u8>)>,
    inspector: Option<Source>,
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

    /// One that has read what every program with tests needs, and one of the files if it has no mistake. Threads that start after
    /// this can go on with copies of it.
    pub fn for_tests(file: Option<&Path>) -> Result<Loader, String> {
        let mut loader = Loader::default();
        loader.everywhere().and_then(|_| loader.standard("test", Span::default())).map_err(|d| loader.report(&d))?;
        // Whoever needs a file with a mistake reads it again, and reports it.
        let _ = file.map(|file| loader.load(file));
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

    /// Lets go of a file that `load` or `load_without` returned, unless another one imports it. Whoever loads it again reads it again.
    pub fn forget(&mut self, file: usize) {
        if !self.modules.iter().any(|module| module.imports.contains(&file)) {
            self.loaded.retain(|_, id| *id != Some(file));
            self.modules[file].module = Arc::default();
        }
    }

    /// Reads `text` as if it were in the file at `path`. `change` can still change what it means before anything checks it.
    pub fn load_changed(&mut self, path: &Path, text: String, change: impl FnOnce(&mut Module) -> Result<(), Diag>) -> Result<usize, String> {
        let load = |loader: &mut Self| {
            loader.everywhere()?;
            let source = loader.sources.open(path, text.leak()).map_err(|e| Diag::new(Span::default(), e.to_string()))?;
            let mut module = lex::lex(source).and_then(|tokens| parse::parse(&tokens))?;
            change(&mut module)?;
            loader.add(module, path.parent().unwrap_or(Path::new("")), source, false)
        };
        load(self).map_err(|d| self.report(&d))
    }

    /// What every program can use. In an editor, the program can need more with each letter.
    fn everywhere(&mut self) -> Result<Vec<usize>, Diag> {
        let inspector = self.open.is_some().then_some(amy_checker::INSPECTOR);
        amy_checker::EVERYWHERE.into_iter().chain(inspector).map(|name| self.standard(name, Span::default())).collect()
    }

    pub(crate) fn report(&self, d: &Diag) -> String {
        self.sources.report(d, look::columns())
    }

    fn first(&mut self, path: &Path) -> Result<usize, Diag> {
        self.everywhere()?;
        self.file(path, None)
    }

    pub(crate) fn eval(&mut self, text: &str) -> Result<usize, Diag> {
        self.everywhere()?;
        let name = "<eval>";
        let source = self.sources.open(Path::new(name), text.to_owned().leak()).map_err(|e| Diag::new(Span::default(), e.to_string()))?;
        self.module((name.into(), 0, 0), Path::new(""), source, false)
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

    /// How many bytes the files have that this one imports, without the standard library.
    pub fn size_of_imports(&self, file: usize) -> u64 {
        let imported = self.reached([file]).into_iter().filter(|id| *id != file && !self.modules[*id].standard);
        imported.map(|id| self.modules[id].source.text.len() as u64).sum()
    }

    /// What was read for a program without mistakes. `None` if files are embedded in it: whether they may be depends on more
    /// than what is in them.
    pub fn contents(&self) -> Option<Contents> {
        if !self.embedded.is_empty() {
            return None;
        }
        let mut hashes = Hashes::default();
        let content = |(path, _): &(PathBuf, Stamp)| {
            let key = &self.keys[path];
            let id = self.loaded[key].expect("it was read completely");
            (path.to_string_lossy().into(), hashes.next(key.clone(), self.modules[id].source.text.as_bytes()))
        };
        Some(self.loads.iter().map(content).collect())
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
        // After all others, so that these stay where they are.
        let inspector = match self.inspector {
            Some(source) => source,
            None => {
                let text = amy_std::module(amy_checker::INSPECTOR, self.target.system).expect("every system has it");
                self.sources.standard(&standard_key(amy_checker::INSPECTOR).0, text).map_err(|e| Diag::new(Span::default(), e.to_string()))?
            }
        };
        self.inspector = Some(inspector);
        let used: Vec<usize> = self.reached(entries.iter().map(|entry| entry.file).chain(always.iter().copied())).into_iter().collect();
        let place = |id: &usize| used.binary_search(id).expect("it was reached");
        let modules = used.iter().map(|id| Loaded { imports: self.modules[*id].imports.iter().map(place).collect(), ..self.modules[*id].clone() }).collect();
        let entries = entries.iter().map(|entry| Entry { file: place(&entry.file), ..entry.clone() }).collect();
        Ok(Files { sources: &self.sources, modules, entries, tests: tests.as_ref().map(place), inspector, target: self.target })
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
        let last = text.rfind("import").max(text.rfind("export {")).map_or(0, |last| text[last..].match_indices('"').nth(1).map_or(text.len(), |(quote, _)| last + quote + 1));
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
        let mut module = match module {
            Ok(module) => module,
            Err(d) => return Some(Err(d)),
        };
        if let Err(d) = self.embed(&mut module, path.parent().unwrap_or(Path::new("")))
            && partly.is_none()
        {
            return Some(Err(d));
        }
        if let Err(d) = share::share(&mut module, &|name| self.changes(name))
            && partly.is_none()
        {
            return Some(Err(d));
        }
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
        let text = amy_std::module(name, self.target.system).map_err(|why| Diag::new(from, why))?;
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
    fn add(&mut self, mut module: Module, folder: &Path, source: Source, standard: bool) -> Result<usize, Diag> {
        self.embed(&mut module, folder).or_else(|d| if self.partly { Ok(()) } else { Err(d) })?;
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
        if !standard {
            share::share(&mut module, &|name| self.changes(name)).or_else(|d| if self.partly { Ok(()) } else { Err(d) })?;
        }
        self.modules.push(Loaded { module: module.into(), imports, source, standard });
        Ok(self.modules.len() - 1)
    }

    /// Whether a method with this name says that it changes what it is called on, in any file so far.
    fn changes(&self, name: Name) -> bool {
        let is = |func: &amy_ast::Func| func.name == name && func.params.first().is_some_and(|this| this.mode == amy_ast::Mode::Mut);
        self.modules.iter().any(|loaded| loaded.module.structs.iter().flat_map(|s| &s.methods).chain(loaded.module.extends.iter().flat_map(|e| &e.methods)).any(is))
    }

    /// Puts the contents of files in place of `embedText("./page.html")` and `embedBytes("./logo.png")` in a file of `folder`.
    fn embed(&mut self, module: &mut Module, folder: &Path) -> Result<(), Diag> {
        // What they are called here, and in the library.
        let names = module.imports.iter().filter(|import| import.path.text() == "fs").flat_map(|import| import.names.iter().zip(&import.sources));
        let functions: Vec<_> = names.map(|((name, _), source)| (*name, source.text())).filter(|(_, source)| ["embedText", "embedBytes"].contains(source)).collect();
        if functions.is_empty() {
            return Ok(());
        }
        let ast = &mut module.ast;
        for id in ast.exprs.ids() {
            let ExprKind::Call(callee, args) = ast.exprs[id].kind else { continue };
            let ExprKind::Ident(name) = ast.exprs[callee].kind else { continue };
            // ponytail: also if a parameter has the same name. Ask the checker if anybody ever calls one like that.
            let Some((_, function)) = functions.iter().find(|(here, _)| *here == name) else { continue };
            let mut args = args.ids();
            let (Some(arg), None) = (args.next(), args.next()) else { continue };
            let span = ast.exprs[arg].span;
            let ExprKind::Str(path) = ast.exprs[arg].kind else {
                return Err(Diag::new(span, format!("`{function}` reads the file while compiling, so its path has to be written out, as in `{function}(\"./file\")`")));
            };
            let bytes = self.embedded(path.text(), folder).map_err(|msg| Diag::new(span, msg))?;
            ast.exprs[id].kind = match *function {
                "embedBytes" => ExprKind::Bytes(bytes),
                _ => match str::from_utf8(bytes) {
                    Ok(text) => ExprKind::Str(Name::new(text)),
                    Err(_) => return Err(Diag::new(span, "this file is no UTF-8 text; use `embedBytes`")),
                },
            };
        }
        Ok(())
    }

    /// What is in a file that a file of `folder` embeds. A program can be given to others, so nothing gets into it from outside
    /// of the project: the nearest folder above that has a `.git`, or without one, `folder` itself.
    fn embedded(&mut self, name: &str, folder: &Path) -> Result<&'static Vec<u8>, String> {
        if !name.starts_with("./") && !name.starts_with("../") {
            return Err("this path has to begin with `./` or `../`, as in an import".into());
        }
        let path = folder.join(name);
        let stamp = Stamp::of(&path);
        self.loads.retain(|(known, _)| *known != path);
        self.loads.push((path.clone(), stamp.clone()));
        if let Some((known, bytes)) = self.embedded.get(&path)
            && *known == stamp
        {
            return Ok(bytes);
        }
        let unreadable = |e: io::Error| format!("cannot read {}: {e}", path.display());
        let (file, home) = (path.canonicalize().map_err(unreadable)?, self.folder(&folder.join(".")).map_err(unreadable)?);
        let project = home.ancestors().find(|above| above.join(".git").exists()).unwrap_or(&home);
        if !file.starts_with(project) {
            return Err(format!("{} is outside of the project, which is {}", file.display(), project.display()));
        }
        let bytes: &'static Vec<u8> = Box::leak(Box::new(std::fs::read(&file).map_err(unreadable)?));
        self.embedded.insert(path, (stamp, bytes));
        Ok(bytes)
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
    let calls_back = module.funcs.iter().any(|f| f.for_c || f.params.iter().any(for_c));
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
