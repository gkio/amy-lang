//! Runs the steps from a source file to a program.
pub mod cache;
pub mod clang;
pub mod recorded;
pub mod loader;
mod places;
pub mod units;
pub mod web;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub mod object;

use amy_checker::{Entry, Program};
use amy_codegen::{Mode, Generated};
use amy_common::look;
use amy_common::phases::timed;
use amy_common::source::Sources;
use amy_common::target::Target;
use crate::loader::{Contents, Loader, Loads};
use std::path::Path;

#[derive(Clone, Copy, Hash)]
pub enum Input<'a> {
    File(&'a str),
    Eval(&'a str),
}

/// Compiles the program to LLVM IR, or returns the full error report.
pub fn compile(input: Input<'_>, mode: Mode, loads: &mut Loads) -> Result<Generated, String> {
    compile_for(Target::HERE, input, mode, loads)
}

/// The same for another computer.
pub fn compile_for(target: Target, input: Input<'_>, mode: Mode, loads: &mut Loads) -> Result<Generated, String> {
    let mut loader = Loader::default();
    loader.target = target;
    let generated = generate(&mut loader, input, mode, amy_codegen::generate);
    loads.append(&mut loader.loads);
    generated
}

/// The same for this computer and `amy_native`, which reads the IR in parts and looks for the libraries later. `None` if it does not know something in it.
pub fn compile_for_memory(input: Input<'_>, mode: Mode, loads: &mut Loads, read: impl FnMut(&str) -> bool) -> Result<Option<Generated>, String> {
    let mut loader = Loader::default();
    let generated = generate(&mut loader, input, mode, |program, sources, mode| amy_codegen::generate_for_memory(program, sources, mode, |_| true, read));
    loads.append(&mut loader.loads);
    generated
}

/// The same for this computer, and what the program was made of, if `is_unchanged` can tell.
pub fn compile_noted(input: Input<'_>, mode: Mode) -> Result<(Generated, Option<Contents>), String> {
    let mut loader = Loader::default();
    let generated = generate(&mut loader, input, mode, amy_codegen::generate)?;
    Ok((generated, loader.contents()))
}

fn generate<G>(loader: &mut Loader, input: Input<'_>, mode: Mode, how: impl FnOnce(&Program, &Sources, Mode) -> G) -> Result<G, String> {
    let entry = match input {
        Input::File(path) => loader.load(Path::new(path))?,
        Input::Eval(text) => loader.eval(text).map_err(|d| loader.report(&d))?,
    };
    let files = loader.files(&[Entry::whole(entry)], false)?;
    let mut program = files.check()?;
    // A page goes on after that, and whoever looks for leaks or at the memory wants to see it freed.
    if matches!(mode, Mode::Fast | Mode::Quick) && !program.target.web() {
        timed("end", |left: &usize| format!("{left} variables"), || amy_checker::end::leave(&mut program, files.sources));
    }
    Ok(how(&program, files.sources, mode))
}

/// The same for a library, from which C can call the `extern` functions that are written in the file and in those it imports.
pub fn compile_library(path: &str, mode: Mode) -> Result<Generated, String> {
    let mut loader = Loader::default();
    let mut files = loader.whole(Path::new(path))?;
    files.entries.clear();
    let program = files.check()?;
    if program.for_c.is_empty() {
        return Err(look::error(&format!("{path} has nothing that C could call; write `extern` before a function")));
    }
    Ok(amy_codegen::generate_library(&program, files.sources, mode))
}
