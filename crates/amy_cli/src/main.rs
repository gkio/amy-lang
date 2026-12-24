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
  amy build --library <file.amy>   compile to a library for C, with the `extern` functions written there
  amy ir <file.amy>                print the generated LLVM IR
  amy profile help                 say what a program spends time and memory on, as JSON for coding agents
  amy tla <model.tla.amy>          check what a model claims in every state it can reach, with TLA+
  amy lsp                          answer an editor on standard input and output

  --sanitize, right after the command, makes the program report invalid memory accesses and
  memory it never freed. It runs slower and is meant for testing `unsafe` code.
  --sanitize=thread makes it report memory that several threads use at once while one changes it.
  --cpu=native, right after `build`, uses all that this processor can do, and --cpu=x86-64-v3 what processors of
  that kind can. The program does not run on older ones. Without it, it runs on every one.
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
    // Not for `run`: a folder with kept programs can be shared with a machine that has another processor.
    let cpu = args.get(1).filter(|_| args[0] == "build").and_then(|arg| arg.strip_prefix("--cpu=")).filter(|name| !name.is_empty());
    if cpu.is_some() {
        args.remove(1);
    }
    let library = args.get(1) == Some(&"--library") && args[0] == "build";
    if library {
        args.remove(1);
    }
    let recorded = args.get(1) == Some(&"--recorded") && args[0] == "build";
    if recorded {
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
        ["build", file] => build(file, mode, cpu, library, recorded, &output(file, library)).map(|()| ExitCode::SUCCESS),
        ["build", file, "-o", output] => build(file, mode, cpu, library, recorded, Path::new(output)).map(|()| ExitCode::SUCCESS),
        ["record", "--more", file, ref rest @ ..] => record(file, rest, true),
        ["record", file, ref rest @ ..] if !file.starts_with('-') => record(file, rest, false),
        ["profile", ref rest @ ..] => Ok(amy_profiler::main(rest)),
        ["tla", ref rest @ ..] => Ok(amy_tla::main(rest)),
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

/// Next to `file`, with the name that the system expects.
fn output(file: &str, library: bool) -> PathBuf {
    let path = Path::new(file).with_extension("");
    match path.file_name() {
        Some(name) if library => path.with_file_name(format!("lib{}.{}", name.display(), std::env::consts::DLL_EXTENSION)),
        _ => path,
    }
}

fn build(file: &str, mode: Mode, cpu: Option<&str>, library: bool, recorded: bool, output: &Path) -> Result<(), String> {
    let (compiled, mut clang) = if library {
        (on_big_stack(|| amy_driver::compile_library(file, mode))?, clang::library(mode, output))
    } else {
        (compile(file, mode, &mut Vec::new())?, clang::command(mode))
    };
    if recorded {
        clang.arg(recorded::flag(file, &compiled)?);
    }
    let Generated { ir, libraries, .. } = compiled;
    // On ARM, `-march` takes the version of the architecture.
    clang.args(cpu.map(|name| format!("{}={name}", if cfg!(target_arch = "aarch64") { "-mcpu" } else { "-march" })));
    clang::finish(clang::start(&mut clang, output, &libraries)?, &ir)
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
