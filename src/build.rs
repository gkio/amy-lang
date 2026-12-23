//! Runs the pipeline from source file to native binary.
use crate::check::Loaded;
use crate::source::{Diag, Source, Sources, Span};
use crate::{check, codegen, lex, parse};
use std::collections::HashMap;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

/// The files a program was read from, or should have been, each as it was right before that.
pub type Loads = Vec<(PathBuf, Stamp)>;

/// Tells versions of a file apart: when it was changed, its size and its number. `None` if there is no file.
#[derive(PartialEq)]
pub struct Stamp(Option<(SystemTime, u64, u64)>);

impl Stamp {
    pub fn of(path: &Path) -> Stamp {
        Stamp(path.metadata().ok().and_then(|data| Some((data.modified().ok()?, data.len(), data.ino()))))
    }
}

/// Compiles the program starting at `path` to LLVM IR, or returns the full error report.
pub fn compile(path: &str, sanitize: bool, loads: &mut Loads) -> Result<String, String> {
    let mut loader = Loader { sources: Sources::default(), modules: Vec::new(), loaded: HashMap::new(), loads };
    let loaded = loader.standard("core", Span::default()).and_then(|_| loader.file(Path::new(path), None));
    let result = match loaded {
        Ok(_) => check::check(&loader.modules),
        Err(d) => Err(vec![d]),
    };
    match result {
        Ok(program) => Ok(codegen::generate(&program, &loader.sources, sanitize)),
        Err(errors) => Err(errors.iter().map(|d| loader.sources.report(d)).collect()),
    }
}

/// The standard library, part of the compiler. Every program can use `core` without importing it.
const STANDARD: &[(&str, &str)] = &[
    ("core", include_str!("../std/core.amy")),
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
    ("process", include_str!("../std/process.amy")),
    ("system", include_str!("../std/system.amy")),
    #[cfg(target_os = "linux")]
    ("system/errors", include_str!("../std/system/errors.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("system/errors", include_str!("../std/system/errors.macos.amy")),
];

/// Loads a file and everything it imports, each file once.
struct Loader<'a> {
    sources: Sources,
    /// The core library, then dependencies first, so the entry file ends up last.
    modules: Vec<Loaded>,
    /// `None` while a file's own imports are still loading.
    loaded: HashMap<PathBuf, Option<usize>>,
    loads: &'a mut Loads,
}

impl Loader<'_> {
    /// `from` is where the import was written; the entry file has none.
    fn file(&mut self, path: &Path, from: Option<Span>) -> Result<usize, Diag> {
        let unreadable = |e| Diag::new(from.unwrap_or_default(), format!("cannot read {}: {e}", path.display()));
        self.loads.push((path.into(), Stamp::of(path)));
        let canonical = path.canonicalize().map_err(unreadable)?;
        match self.loaded.get(&canonical) {
            Some(Some(id)) => return Ok(*id),
            Some(None) => {
                let msg = format!("{} imports itself through its imports", path.display());
                return Err(Diag::new(from.unwrap_or_default(), msg));
            }
            None => {}
        }
        let source = self.sources.load(&path.to_string_lossy()).map_err(unreadable)?;
        self.module(canonical, path.parent().unwrap_or(Path::new("")), source, false)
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
        let source = self.sources.add(&path.to_string_lossy(), text).map_err(|e| Diag::new(from, e.to_string()))?;
        self.module(path, Path::new(""), source, true)
    }

    fn module(&mut self, key: PathBuf, folder: &Path, source: Source, standard: bool) -> Result<usize, Diag> {
        self.loaded.insert(key.clone(), None);
        let module = lex::lex(source).and_then(|tokens| parse::parse(&tokens))?;
        let mut imports = Vec::new();
        for import in &module.imports {
            let name = import.path.text();
            imports.push(if name.starts_with("./") || name.starts_with("../") {
                self.file(&folder.join(format!("{name}.amy")), Some(import.span))?
            } else {
                self.standard(name, import.span)?
            });
        }
        self.modules.push(Loaded { module, imports, standard });
        let id = self.modules.len() - 1;
        self.loaded.insert(key, Some(id));
        Ok(id)
    }
}

/// The command that makes an executable from LLVM IR, without the files.
pub fn clang(sanitize: bool) -> Command {
    let mut clang = Command::new(std::env::var_os("AMY_CLANG").unwrap_or("clang".into()));
    clang.args(if sanitize {
        // Optimizing first would delete some of the invalid accesses the sanitizer is there to find.
        &["-O0", "-fsanitize=address"][..]
    } else {
        // Without the last option, LLVM runs several rounds at a time of loops it cannot vectorise, and
        // computes how many there will be before each start. Short loops then cost more to start than to run.
        &["-O3", "-mllvm", "-force-target-max-scalar-interleave=1"]
    });
    // The module names no target, so clang fills in the host's; that is what the flag accepts.
    clang.arg("-Wno-override-module");
    clang
}

/// Optimizes and links `ir` into an executable at `output`.
pub fn link(ir: &str, output: &Path, sanitize: bool) -> Result<(), String> {
    let mut clang = clang(sanitize);
    let name = clang.get_program().display().to_string();
    let command = clang.args(["-x", "ir", "-", "-o"]).arg(output).stdin(Stdio::piped());
    let mut child = command.spawn().map_err(|e| format!("error: cannot run `{name}`: {e}\n"))?;
    let written = child.stdin.take().unwrap().write_all(ir.as_bytes());
    let status = child.wait().map_err(|e| format!("error: {name}: {e}\n"))?;
    if !status.success() || written.is_err() {
        return Err(format!("error: {name} rejected the generated code; this is a bug in amy\n"));
    }
    Ok(())
}
