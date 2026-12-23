//! Runs the pipeline from source file to native binary.
use crate::ast::{Import, Module};
use crate::check::Loaded;
use crate::codegen::Generated;
use crate::source::{Diag, Source, Sources, Span};
use crate::{check, codegen, lex, look, parse};
use std::collections::HashMap;
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::SystemTime;

/// The files a program was read from, or should have been, each as it was right before that.
pub type Loads = Vec<(PathBuf, Stamp)>;

/// Tells versions of a file apart: when it was changed, its size and its number. `None` if there is no file.
#[derive(PartialEq, Hash)]
pub struct Stamp(Option<(SystemTime, u64, u64)>);

impl Stamp {
    pub fn of(path: &Path) -> Stamp {
        Stamp(path.metadata().ok().and_then(|data| Some((data.modified().ok()?, data.len(), data.ino()))))
    }
}

/// Texts that count instead of what is on the disk, by the `identity` of their files.
pub type Open = HashMap<PathBuf, &'static str>;

/// Compiles the program starting at `path` to LLVM IR, or returns the full error report.
pub fn compile(path: &str, mode: Mode, loads: &mut Loads) -> Result<Generated, String> {
    let mut loader = Loader::default();
    let loaded = loader.read(Path::new(path));
    loads.append(&mut loader.loads);
    match loaded.map_err(|d| vec![d]).and_then(|()| check::check(&loader.modules)) {
        Ok(program) => Ok(codegen::generate(&program, &loader.sources, mode)),
        Err(errors) => {
            let columns = look::columns();
            Err(errors.iter().map(|d| loader.sources.report(d, columns)).collect::<Vec<_>>().join("\n"))
        }
    }
}

/// The standard library, part of the compiler.
const STANDARD: &[(&str, &str)] = &[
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
    ("terminal", include_str!("../std/terminal.amy")),
    #[cfg(target_os = "linux")]
    ("terminal/system", include_str!("../std/terminal/system.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("terminal/system", include_str!("../std/terminal/system.macos.amy")),
    #[cfg(target_os = "linux")]
    ("system/errors", include_str!("../std/system/errors.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("system/errors", include_str!("../std/system/errors.macos.amy")),
];

/// Loads a file and everything it imports, each file once.
#[derive(Default)]
pub struct Loader {
    pub sources: Sources,
    /// What every program can use, then dependencies first, so the entry file ends up last.
    pub modules: Vec<Loaded>,
    /// `None` while a file's own imports are still loading.
    loaded: HashMap<PathBuf, Option<usize>>,
    /// The `identity` of each path so far.
    pub identities: HashMap<PathBuf, PathBuf>,
    pub loads: Loads,
    /// The files that are open in an editor.
    open: Open,
    /// Whether to go on after a mistake, and where in the entry file a name could be missing.
    partly: bool,
    cursor: Option<usize>,
}

impl Loader {
    /// One that takes the texts in `open` for those of their files.
    pub fn with(open: Open) -> Self {
        Loader { open, ..Loader::default() }
    }

    /// Reads the program starting at `path`.
    pub fn read(&mut self, path: &Path) -> Result<(), Diag> {
        for name in check::EVERYWHERE {
            self.standard(name, Span::default())?;
        }
        self.file(path, None).map(|_| ())
    }

    /// Reads as much as there is of a program that someone is still writing. With a `cursor`, a name stands there in
    /// the file at `path`, even if it is empty.
    pub fn read_partly(&mut self, path: &Path, cursor: Option<usize>) -> Result<(), Diag> {
        (self.partly, self.cursor) = (true, cursor);
        self.read(path)
    }

    /// `from` is where the import was written; the entry file has none.
    fn file(&mut self, path: &Path, from: Option<Span>) -> Result<usize, Diag> {
        let unreadable = |e| Diag::new(from.unwrap_or_default(), format!("cannot read {}: {e}", path.display()));
        // Most files are imported many times, and asking the system takes longer than parsing them.
        let canonical = match self.identities.get(path) {
            Some(canonical) => canonical.clone(),
            None => {
                self.loads.push((path.into(), Stamp::of(path)));
                let canonical = identity(path).map_err(unreadable)?;
                self.identities.insert(path.into(), canonical.clone());
                canonical
            }
        };
        match self.loaded.get(&canonical) {
            Some(Some(id)) => return Ok(*id),
            Some(None) => {
                let msg = format!("{} imports itself through its imports", path.display());
                return Err(Diag::new(from.unwrap_or_default(), msg));
            }
            None => {}
        }
        let source = match self.open.get(&canonical) {
            Some(text) => self.sources.open(path, text),
            None => self.sources.load(path),
        };
        self.module(canonical, path.parent().unwrap_or(Path::new("")), source.map_err(unreadable)?, false)
    }

    fn standard(&mut self, name: &str, from: Span) -> Result<usize, Diag> {
        let Some((_, text)) = STANDARD.iter().find(|(n, _)| *n == name) else {
            return Err(Diag::new(from, format!("there is no standard module \"{name}\"")));
        };
        // Not absolute, unlike the paths of files.
        let path = PathBuf::from(format!("std/{name}.amy"));
        if let Some(id) = self.loaded.get(&path) {
            return Ok(id.expect("standard modules do not import each other in circles"));
        }
        let source = self.sources.standard(&path, text).map_err(|e| Diag::new(from, e.to_string()))?;
        self.module(path, Path::new(""), source, true)
    }

    fn module(&mut self, key: PathBuf, folder: &Path, source: Source, standard: bool) -> Result<usize, Diag> {
        self.loaded.insert(key.clone(), None);
        let module = if self.partly {
            // The entry file is the first that is not part of the standard library.
            let cursor = if standard { None } else { self.cursor.take() };
            parse::parse_partly(&lex::lex_partly(source, cursor))
        } else {
            lex::lex(source).and_then(|tokens| parse::parse(&tokens))?
        };
        let mut imports = Vec::new();
        for import in &module.imports {
            let imported = self.import(import, folder);
            imports.push(match imported {
                // Then nothing is known of it.
                Err(_) if self.partly => {
                    self.modules.push(Loaded { module: Module::default(), imports: Vec::new(), source, standard });
                    self.modules.len() - 1
                }
                imported => imported?,
            });
        }
        self.modules.push(Loaded { module, imports, source, standard });
        let id = self.modules.len() - 1;
        self.loaded.insert(key, Some(id));
        Ok(id)
    }

    /// The module that an import in a file of `folder` names.
    fn import(&mut self, import: &Import, folder: &Path) -> Result<usize, Diag> {
        let name = import.path.text();
        if name.starts_with("./") || name.starts_with("../") {
            self.file(&folder.join(format!("{name}.amy")), Some(import.span))
        } else {
            self.standard(name, import.span)
        }
    }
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
}

/// The command that makes an executable from LLVM IR, without the files.
pub fn clang(mode: Mode) -> Command {
    let mut clang = Command::new(std::env::var_os("AMY_CLANG").unwrap_or("clang".into()));
    clang.args(match mode {
        Mode::Fast => &["-O3"][..],
        Mode::Quick => &["-O0", "-mllvm", "-global-isel=0"],
        // Optimizing first would delete some of the invalid accesses the sanitizer is there to find.
        Mode::Sanitized => &["-O0", "-mllvm", "-global-isel=0", "-fsanitize=address"],
    });
    if cfg!(target_os = "macos") {
        // Of its own, the table of calls would take at least 16 KB.
        clang.arg("-Wl,-rename_section,__LLVM_STACKMAPS,__llvm_stackmaps,__DATA_CONST,__stackmaps");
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
