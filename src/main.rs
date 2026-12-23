mod ast;
mod build;
mod cache;
mod check;
mod codegen;
mod hir;
mod intern;
mod layout;
mod lex;
mod parse;
mod pool;
mod powers;
mod source;
mod types;
mod watch;

use build::Loads;
use std::convert::Infallible;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const USAGE: &str = "usage:
  amy run <file.amy> [args...]     compile if anything changed, and run
  amy watch <file.amy> [args...]   the same, and again whenever a file of the program changes
  amy build <file.amy> [-o <out>]  compile to a native binary
  amy ir <file.amy>                print the generated LLVM IR

  --sanitize, right after the command, makes the program report invalid memory accesses and
  memory it never freed. It runs slower and is meant for testing `unsafe` code.
";

/// The compiler recurses over syntax trees, whose depth the parser bounds. This is enough stack
/// for that bound even in debug builds.
fn on_big_stack<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        let worker = std::thread::Builder::new().stack_size(256 << 20).spawn_scoped(s, f);
        worker.expect("cannot start compiler thread").join().unwrap_or_else(|p| std::panic::resume_unwind(p))
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut args: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
    let sanitize = args.get(1) == Some(&"--sanitize");
    if sanitize {
        args.remove(1);
    }
    let result = match args[..] {
        ["run", file, ref rest @ ..] => run(file, sanitize, rest).map(|never| match never {}),
        ["watch", file, ref rest @ ..] => watch::watch(file, sanitize, rest).map(|never| match never {}),
        ["build", file] => build(file, sanitize, &PathBuf::from(file).with_extension("")).map(|()| ExitCode::SUCCESS),
        ["build", file, "-o", output] => build(file, sanitize, Path::new(output)).map(|()| ExitCode::SUCCESS),
        ["ir", file] => compile(file, sanitize, &mut Vec::new()).map(|ir| {
            print!("{ir}");
            ExitCode::SUCCESS
        }),
        _ => {
            eprint!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    result.unwrap_or_else(|report| {
        eprint!("{report}");
        ExitCode::FAILURE
    })
}

fn compile(file: &str, sanitize: bool, loads: &mut Loads) -> Result<String, String> {
    on_big_stack(|| build::compile(file, sanitize, loads))
}

fn build(file: &str, sanitize: bool, output: &Path) -> Result<(), String> {
    let ir = compile(file, sanitize, &mut Vec::new())?;
    build::link(&ir, output, sanitize)
}

fn run(file: &str, sanitize: bool, args: &[&str]) -> Result<Infallible, String> {
    let ir = compile(file, sanitize, &mut Vec::new())?;
    let program = cache::program(&ir, sanitize)?;
    // Returns only if the program cannot take the place of this process.
    let error = Command::new(&program).args(args).exec();
    Err(format!("error: cannot run {}: {error}\n", program.display()))
}
