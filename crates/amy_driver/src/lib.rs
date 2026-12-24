//! Runs the steps from a source file to a program.
pub mod cache;
pub mod clang;
pub mod recorded;
pub mod loader;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub mod object;

use amy_checker::Entry;
use amy_codegen::{Mode, Generated};
use crate::loader::{Loader, Loads};
use std::path::Path;

pub enum Input<'a> {
    File(&'a str),
    Eval(&'a str),
}

/// Compiles the program to LLVM IR, or returns the full error report.
pub fn compile(input: Input<'_>, mode: Mode, loads: &mut Loads) -> Result<Generated, String> {
    let mut loader = Loader::default();
    let entry = match input {
        Input::File(path) => loader.load(Path::new(path)),
        Input::Eval(text) => loader.eval(text).map_err(|d| loader.report(&d)),
    };
    loads.append(&mut loader.loads);
    let files = loader.files(&[Entry::whole(entry?)], false)?;
    Ok(amy_codegen::generate(&files.check()?, files.sources, mode))
}
