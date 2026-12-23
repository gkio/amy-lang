mod ast;
mod build;
mod check;
mod codegen;
mod hir;
mod intern;
mod layout;
mod lex;
mod parse;
mod pool;
mod source;
mod types;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const USAGE: &str = "usage:
  amy run <file.amy> [args...]     compile and run
  amy build <file.amy> [-o <out>]  compile to a native binary
  amy ir <file.amy>                print the generated LLVM IR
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
    let args: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
    let result = match args[..] {
        ["run", file, ref rest @ ..] => run(file, rest),
        ["build", file] => build(file, &PathBuf::from(file).with_extension("")).map(|()| ExitCode::SUCCESS),
        ["build", file, "-o", output] => build(file, Path::new(output)).map(|()| ExitCode::SUCCESS),
        ["ir", file] => on_big_stack(|| build::compile(file)).map(|ir| {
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

fn build(file: &str, output: &Path) -> Result<(), String> {
    let ir = on_big_stack(|| build::compile(file))?;
    build::link(&ir, output)
}

fn run(file: &str, args: &[&str]) -> Result<ExitCode, String> {
    let program = std::env::temp_dir().join(format!("amy-{}", std::process::id()));
    build(file, &program)?;
    let status = Command::new(&program).args(args).status();
    // The program has finished; failing to clean up must not hide its result.
    let _ = std::fs::remove_file(&program);
    let status = status.map_err(|e| format!("error: cannot run the program: {e}\n"))?;
    Ok(ExitCode::from(status.code().unwrap_or(1) as u8))
}
