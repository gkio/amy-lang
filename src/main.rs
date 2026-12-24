mod ast;
mod build;
mod cache;
mod check;
mod codegen;
mod debug;
mod events;
mod excerpt;
mod heap;
mod hir;
mod intern;
mod layout;
mod lex;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod load;
mod look;
mod lsp;
mod memory;
mod native;
mod parse;
mod places;
mod pool;
mod powers;
mod profile;
mod source;
mod test;
mod types;
mod watch;

use build::{Loads, Mode};
use codegen::Generated;
use std::convert::Infallible;
use std::io::{ErrorKind, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[global_allocator]
static HEAP: heap::Heap = heap::Heap;

const USAGE: &str = "usage:
  amy run <file.amy> [args...]     compile if anything changed, and run
  amy watch <file.amy> [args...]   run, and again whenever a file of the program changes. It compiles
                                   without optimizing, to start sooner
  amy test [file or folder]        run tests: a file, or every `*.test.amy` in a folder and those inside it
  amy build <file.amy> [-o <out>]  compile to a native binary
  amy ir <file.amy>                print the generated LLVM IR
  amy profile help                 say what a program spends time and memory on, as JSON for coding agents
  amy lsp                          answer an editor on standard input and output

  --sanitize, right after the command, makes the program report invalid memory accesses and
  memory it never freed. It runs slower and is meant for testing `unsafe` code.
  --sanitize=thread makes it report memory that several threads use at once while one changes it.
  --cpu=native, right after `build`, uses all that this processor can do, and --cpu=x86-64-v3 what processors of
  that kind can. The program does not run on older ones. Without it, it runs on every one.
";

/// The compiler recurses over syntax trees, whose depth the parser bounds. This is enough stack
/// for that bound even in debug builds.
const STACK: usize = 256 << 20;

fn on_big_stack<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        let worker = std::thread::Builder::new().stack_size(STACK).spawn_scoped(s, f);
        worker.expect("cannot start compiler thread").join().unwrap_or_else(|p| std::panic::resume_unwind(p))
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut args: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
    let mode = match args.get(1) {
        Some(&"--sanitize") => Mode::Sanitized,
        Some(&"--sanitize=thread") => Mode::Races,
        _ => Mode::Fast,
    };
    if mode != Mode::Fast {
        args.remove(1);
    }
    // Not for `run`: a folder with kept programs can be shared with a machine that has another processor.
    let cpu = args.get(1).filter(|_| args[0] == "build").and_then(|arg| arg.strip_prefix("--cpu=")).filter(|name| !name.is_empty());
    if cpu.is_some() {
        args.remove(1);
    }
    // For programs that are compiled more often than they run for long.
    let soon = if mode == Mode::Fast { Mode::Quick } else { mode };
    let result = match args[..] {
        // Not for people: how `run` and `watch` start what they compiled.
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        ["load", ref program @ ..] if !program.is_empty() => load::run(program).map(|never| match never {}),
        ["run", file, ref rest @ ..] => run(file, mode, rest).map(|never| match never {}),
        ["watch", file, ref rest @ ..] => watch::watch(file, soon, rest).map(|never| match never {}),
        ["test"] => test::test(None, soon),
        ["test", path] if !path.starts_with('-') => test::test(Some(path), soon),
        ["build", file] => build(file, mode, cpu, &PathBuf::from(file).with_extension("")).map(|()| ExitCode::SUCCESS),
        ["build", file, "-o", output] => build(file, mode, cpu, Path::new(output)).map(|()| ExitCode::SUCCESS),
        ["profile", ref rest @ ..] => Ok(profile::main(rest)),
        ["lsp"] | ["lsp", "--stdio"] => Ok(lsp::serve()),
        // Not for people: one of the processes that work for the one above.
        ["lsp", "--worker"] => Ok(on_big_stack(lsp::work)),
        ["ir", file] => compile(file, mode, &mut Vec::new()).map(|program| {
            // Whoever reads this can stop early, as `head` does.
            match std::io::stdout().write_all(program.ir.as_bytes()) {
                Err(e) if e.kind() != ErrorKind::BrokenPipe => {
                    look::show(&look::error(&format!("cannot write the generated code: {e}")));
                    ExitCode::FAILURE
                }
                _ => ExitCode::SUCCESS,
            }
        }),
        _ => {
            eprint!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    result.unwrap_or_else(|report| {
        look::show(&report);
        ExitCode::FAILURE
    })
}

fn compile(file: &str, mode: Mode, loads: &mut Loads) -> Result<Generated, String> {
    on_big_stack(|| build::compile(file, mode, loads))
}

fn build(file: &str, mode: Mode, cpu: Option<&str>, output: &Path) -> Result<(), String> {
    let Generated { ir, libraries, .. } = compile(file, mode, &mut Vec::new())?;
    let mut clang = build::clang(mode);
    // On ARM, `-march` takes the version of the architecture.
    clang.args(cpu.map(|name| format!("{}={name}", if cfg!(target_arch = "aarch64") { "-mcpu" } else { "-march" })));
    build::finish(build::start(&mut clang, output, &libraries)?, &ir)
}

fn run(file: &str, mode: Mode, args: &[&str]) -> Result<Infallible, String> {
    let compiled = compile(file, mode, &mut Vec::new())?;
    let mut program = cache::Programs::new(mode)?.program(&compiled)?;
    // Returns only if the program cannot take the place of this process.
    let error = program.args(args).exec();
    Err(look::error(&format!("cannot run {}: {error}", program.get_program().display())))
}
