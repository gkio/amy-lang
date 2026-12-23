//! Runs the pipeline from source file to native binary.
use crate::source::Sources;
use crate::{check, codegen, lex, parse};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Compiles `path` to LLVM IR, or returns the full error report.
pub fn compile(path: &str) -> Result<String, String> {
    let mut sources = Sources::default();
    let source = sources.load(path).map_err(|e| format!("error: {path}: {e}\n"))?;
    let report = |errors: Vec<_>| errors.iter().map(|d| sources.report(d)).collect::<String>();
    let module = lex::lex(source).and_then(|tokens| parse::parse(&tokens)).map_err(|d| report(vec![d]))?;
    let program = check::check(&module).map_err(report)?;
    Ok(codegen::generate(&program, &sources))
}

/// Optimizes and links `ir` into an executable at `output`.
pub fn link(ir: &str, output: &Path) -> Result<(), String> {
    let clang = std::env::var("AMY_CLANG").unwrap_or("clang".into());
    // The module names no target, so clang fills in the host's; that is what the flag accepts.
    let mut child = Command::new(&clang)
        .args(["-O3", "-Wno-override-module", "-x", "ir", "-", "-o"])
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
