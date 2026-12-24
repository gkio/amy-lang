mod events;
mod watch;

use amy_codegen::{Mode, Generated};
use amy_common::look;
use amy_common::stack::on_big_stack;
use amy_driver::{Input, cache, clang, recorded};
use amy_driver::loader::Loads;
use amy_system::heap;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use amy_driver::object;
use std::convert::Infallible;
use std::io::{ErrorKind, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[global_allocator]
static HEAP: heap::Heap = heap::Heap;

const USAGE: &str = "usage:
  amy -e <code> [args...]          run Amy code once without a source file
  amy run <file.amy> [args...]     compile if anything changed, and run
  amy watch <file.amy> [args...]   run, and again whenever a file of the program changes. It compiles
                                   without optimizing, to start sooner
  amy test [file or folder]        run tests: a file, or every `*.test.amy` in a folder and those inside it
  amy bench <file.amy> [args...]   say which of two functions is faster, for programs that import `bench`
  amy build <file.amy> [-o <out>]  compile to a native binary
  amy record <file.amy> [args...]  run, and keep what the program does often. `amy record --more` adds to it
  amy build --recorded <file.amy>  the same as `build`, but made for what was recorded, which often makes it faster
  amy ir <file.amy>                print the generated LLVM IR
  amy profile help                 say what a program spends time and memory on, as JSON for coding agents
  amy lsp                          answer an editor on standard input and output

  --sanitize, right after the command, makes the program report invalid memory accesses and
  memory it never freed. It runs slower and is meant for testing `unsafe` code.
  --sanitize=thread makes it report memory that several threads use at once while one changes it.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut args: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
    let mode = match args.get(1) {
        _ if args.first() == Some(&"-e") => Mode::Fast,
        Some(&"--sanitize") => Mode::Sanitized,
        Some(&"--sanitize=thread") => Mode::Races,
        _ => Mode::Fast,
    };
    if mode != Mode::Fast {
        args.remove(1);
    }
    // For programs that are compiled more often than they run for long.
    let soon = if mode == Mode::Fast { Mode::Quick } else { mode };
    let result = match args[..] {
        // Not for people: how `run` and `watch` start what they compiled.
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        ["load", ref program @ ..] if !program.is_empty() => object::run(program).map(|never| match never {}),
        ["-e", text, ref rest @ ..] => run(Input::Eval(text), mode, rest).map(|never| match never {}),
        ["run", file, ref rest @ ..] => run(Input::File(file), mode, rest).map(|never| match never {}),
        ["watch", file, ref rest @ ..] => watch::watch(file, soon, rest).map(|never| match never {}),
        ["test"] => amy_test_runner::test(None, soon),
        ["test", path] if !path.starts_with('-') => amy_test_runner::test(Some(path), soon),
        ["bench", file, ref rest @ ..] => amy_profiler::bench(file, rest),
        ["build", file] => build(file, mode, &PathBuf::from(file).with_extension("")).map(|()| ExitCode::SUCCESS),
        ["build", file, "-o", output] => build(file, mode, Path::new(output)).map(|()| ExitCode::SUCCESS),
        ["build", "--recorded", file] => build_recorded(file, &PathBuf::from(file).with_extension("")),
        ["build", "--recorded", file, "-o", output] => build_recorded(file, Path::new(output)),
        ["record", "--more", file, ref rest @ ..] => record(file, rest, true),
        ["record", file, ref rest @ ..] if !file.starts_with('-') => record(file, rest, false),
        ["profile", ref rest @ ..] => Ok(amy_profiler::main(rest)),
        ["lsp"] | ["lsp", "--stdio"] => Ok(amy_lsp::serve()),
        // Not for people: one of the processes that work for the one above.
        ["lsp", "--worker"] => Ok(on_big_stack(amy_lsp::work)),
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
    on_big_stack(|| amy_driver::compile(Input::File(file), mode, loads))
}

fn build(file: &str, mode: Mode, output: &Path) -> Result<(), String> {
    let Generated { ir, libraries, .. } = compile(file, mode, &mut Vec::new())?;
    clang::finish(clang::start(&mut clang::command(mode), output, &libraries)?, &ir)
}

fn build_recorded(file: &str, output: &Path) -> Result<ExitCode, String> {
    recorded::build(file, &compile(file, Mode::Fast, &mut Vec::new())?, output)?;
    Ok(ExitCode::SUCCESS)
}

fn record(file: &str, args: &[&str], more: bool) -> Result<ExitCode, String> {
    let ended = recorded::record(&compile(file, Mode::Fast, &mut Vec::new())?, args, more)?;
    Ok(ExitCode::from(ended.code().map_or(1, |code| code as u8)))
}

fn run(input: Input<'_>, mode: Mode, args: &[&str]) -> Result<Infallible, String> {
    let compiled = on_big_stack(|| amy_driver::compile(input, mode, &mut Vec::new()))?;
    let mut program = cache::Programs::new(mode)?.program(&compiled)?;
    // Returns only if the program cannot take the place of this process.
    let error = program.args(args).exec();
    Err(look::error(&format!("cannot run {}: {error}", program.get_program().display())))
}
