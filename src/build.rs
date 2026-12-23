//! Runs the pipeline from source file to native binary.
use crate::check::Loaded;
use crate::source::{Diag, Source, Sources, Span};
use crate::{check, codegen, lex, look, parse};
use std::collections::HashMap;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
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
pub fn compile(path: &str, mode: Mode, loads: &mut Loads) -> Result<String, String> {
    let mut loader = Loader { sources: Sources::default(), modules: Vec::new(), loaded: HashMap::new(), loads };
    let everywhere = check::EVERYWHERE.iter().try_for_each(|name| loader.standard(name, Span::default()).map(|_| ()));
    let loaded = everywhere.and_then(|()| loader.file(Path::new(path), None));
    let result = match loaded {
        Ok(_) => check::check(&loader.modules),
        Err(d) => Err(vec![d]),
    };
    match result {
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
    /// What every program can use, then dependencies first, so the entry file ends up last.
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
        let source = self.sources.load(path).map_err(unreadable)?;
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
        let source = self.sources.standard(&path, text).map_err(|e| Diag::new(from, e.to_string()))?;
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
        // Without the last option, LLVM runs several rounds at a time of loops it cannot vectorise, and
        // computes how many there will be before each start. Short loops then cost more to start than to run.
        Mode::Fast => &["-O3", "-mllvm", "-force-target-max-scalar-interleave=1"][..],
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

/// Starts `clang`, which then waits for the IR to make `output` from.
pub fn start(clang: &mut Command, output: &Path) -> Result<Child, String> {
    let command = clang.args(["-x", "ir", "-", "-o"]).arg(output).stdin(Stdio::piped()).stderr(Stdio::piped());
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
