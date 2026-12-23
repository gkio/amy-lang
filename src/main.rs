mod ast;
mod hir;
mod intern;
mod lex;
mod parse;
mod pool;
mod source;
mod types;

use source::Sources;
use std::process::ExitCode;

/// The compiler recurses over syntax trees, whose depth the parser bounds. This is enough stack
/// for that bound even in debug builds.
fn on_big_stack<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        let worker = std::thread::Builder::new().stack_size(256 << 20).spawn_scoped(s, f);
        worker.expect("cannot start compiler thread").join().unwrap_or_else(|p| std::panic::resume_unwind(p))
    })
}

fn main() -> ExitCode {
    on_big_stack(run)
}

fn run() -> ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: skua <file.sk>");
        return ExitCode::from(2);
    };
    let mut sources = Sources::default();
    let source = match sources.load(&path) {
        Ok(source) => source,
        Err(e) => {
            eprintln!("error: {path}: {e}");
            return ExitCode::FAILURE;
        }
    };
    match lex::lex(source).and_then(|tokens| parse::parse(&tokens)) {
        Ok(module) => {
            println!("{} functions, {} statements", module.funcs.len(), module.main.len());
            ExitCode::SUCCESS
        }
        Err(d) => {
            sources.report(&d);
            ExitCode::FAILURE
        }
    }
}
