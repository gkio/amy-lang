//! Runs the pipeline from source file to native binary.
use crate::check::Loaded;
use crate::source::{Diag, Sources, Span};
use crate::{check, codegen, lex, parse};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Compiles the program starting at `path` to LLVM IR, or returns the full error report.
pub fn compile(path: &str, sanitize: bool) -> Result<String, String> {
    let mut loader = Loader { sources: Sources::default(), modules: Vec::new(), loaded: HashMap::new() };
    let loaded = loader.core().and_then(|()| loader.load(Path::new(path), None));
    let result = match loaded {
        Ok(_) => check::check(&loader.modules),
        Err(d) => Err(vec![d]),
    };
    match result {
        Ok(program) => Ok(codegen::generate(&program, &loader.sources, sanitize)),
        Err(errors) => Err(errors.iter().map(|d| loader.sources.report(d)).collect()),
    }
}

/// Loads a file and everything it imports, each file once.
struct Loader {
    sources: Sources,
    /// The core library, then dependencies first, so the entry file ends up last.
    modules: Vec<Loaded>,
    /// `None` while a file's own imports are still loading.
    loaded: HashMap<PathBuf, Option<usize>>,
}

impl Loader {
    fn core(&mut self) -> Result<(), Diag> {
        let source = self.sources.add("std/core.amy", include_str!("../std/core.amy")).expect("a small file");
        let module = lex::lex(source).and_then(|tokens| parse::parse(&tokens))?;
        self.modules.push(Loaded { module, imports: Vec::new() });
        Ok(())
    }

    /// `from` is where the import was written; the entry file has none.
    fn load(&mut self, path: &Path, from: Option<Span>) -> Result<usize, Diag> {
        let fail = |msg: String| Diag::new(from.unwrap_or_default(), msg);
        let unreadable = |e| fail(format!("cannot read {}: {e}", path.display()));
        let canonical = path.canonicalize().map_err(unreadable)?;
        match self.loaded.insert(canonical.clone(), None) {
            Some(Some(id)) => {
                self.loaded.insert(canonical, Some(id));
                return Ok(id);
            }
            Some(None) => return Err(fail(format!("{} imports itself through its imports", path.display()))),
            None => {}
        }
        let source = self.sources.load(&path.to_string_lossy()).map_err(unreadable)?;
        let module = lex::lex(source).and_then(|tokens| parse::parse(&tokens))?;
        let mut imports = Vec::new();
        for import in &module.imports {
            let name = import.path.text();
            if !name.starts_with("./") && !name.starts_with("../") {
                return Err(Diag::new(import.span, format!("there is no standard module \"{name}\"")));
            }
            let file = path.parent().unwrap_or(Path::new("")).join(format!("{name}.amy"));
            imports.push(self.load(&file, Some(import.span))?);
        }
        self.modules.push(Loaded { module, imports });
        let id = self.modules.len() - 1;
        self.loaded.insert(canonical, Some(id));
        Ok(id)
    }
}

/// Optimizes and links `ir` into an executable at `output`.
pub fn link(ir: &str, output: &Path, sanitize: bool) -> Result<(), String> {
    let clang = std::env::var("AMY_CLANG").unwrap_or("clang".into());
    // The module names no target, so clang fills in the host's; that is what the flag accepts.
    // Optimizing first would delete some of the invalid accesses the sanitizer is there to find.
    let mode: &[&str] = if sanitize { &["-O0", "-fsanitize=address"] } else { &["-O3"] };
    let mut child = Command::new(&clang)
        .args(mode)
        .args(["-Wno-override-module", "-x", "ir", "-", "-o"])
        .arg(output)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("error: cannot run `{clang}`: {e}\n"))?;
    let written = child.stdin.take().unwrap().write_all(ir.as_bytes());
    let status = child.wait().map_err(|e| format!("error: {clang}: {e}\n"))?;
    if !status.success() || written.is_err() {
        return Err(format!("error: {clang} rejected the generated code; this is a bug in amy\n"));
    }
    Ok(())
}
