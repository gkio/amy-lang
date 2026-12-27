mod events;
mod watch;

use amy_bundle::Order;
use amy_codegen::{Mode, Generated};
use amy_common::look;
use amy_common::stack::on_big_stack;
use amy_common::target::Target;
use amy_driver::{Input, cache, clang, recorded, units, web};
use amy_driver::loader::Loads;
use amy_system::heap;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use amy_driver::object;
use std::convert::Infallible;
use std::ffi::{CString, OsString};
use std::fmt::Display;
use std::hash::{BuildHasher, RandomState};
use std::io::{ErrorKind, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::ExitCode;

#[global_allocator]
static HEAP: heap::Heap = heap::Heap;

const USAGE: &str = "usage:
  amy -e <code> [args...]          run Amy code once without a source file
  amy run <file.amy> [args...]     compile if anything changed, and run
  amy watch <file.amy> [args...]   run, and again whenever a file of the program changes. It compiles
                                   without optimizing, to start sooner
  amy test [file or folder]        run tests: a file, or every `*.test.amy` in a folder and those inside it
  amy test --one-by-one [folder]   the same, but never two files at the same time, also if they only calculate
  amy bench <file.amy> [args...]   say which of two functions is faster, for programs that import `bench`
  amy build <file.amy> [-o <out>]  compile to a native binary
  amy build --quick <file.amy>     the same, on several processors. A large program is there two to four times sooner,
                                   but can be a few percent slower, so leave it out for what others get
  amy build --wasm <file.amy>      make a folder with a web page that runs the program, for any web server
  amy run --wasm <file.amy>        run it as WebAssembly in Node, which has no windows
  amy record <file.amy> [args...]  run, and keep what the program does often. `amy record --more` adds to it
  amy build --recorded <file.amy>  the same as `build`, but made for what was recorded, which often makes it faster
  amy build --library <file.amy>   compile to a library for C, with the `extern` functions written there
  amy build --app <file.amy>       make an app for the Mac. `file.app.json` can say its name, icon and so on
  amy build --dmg <file.amy>       the same in a disk image, which is what you give to others
  amy ir <file.amy>                print the generated LLVM IR
  amy profile help                 say what a program spends time and memory on, as JSON for coding agents
  amy tla <model.tla.amy>          check what a model claims in every state it can reach, with TLA+
  amy lsp                          answer an editor on standard input and output
  amy help [command]               this text, or only what one command takes
  amy version                      the version, the commit it was built from and the clang that it found

  --sanitize, right after the command, makes the program report invalid memory accesses and
  memory it never freed. It runs slower and is meant for testing `unsafe` code.
  --sanitize=thread makes it report memory that several threads use at once while one changes it.
  --cpu=native, right after `build`, uses all that this processor can do, and --cpu=x86-64-v3 what processors of
  that kind can. The program does not run on older ones. Without it, it runs on every one.
  --target=linux-x64, also right after `build`, makes the program for another computer: linux-arm64, linux-x64,
  macos-arm64 or macos-x64. On a Mac, those for Linux need `zig` as their linker. Linux cannot build for macOS.
  --sign=<certificate>, for `--app` and `--dmg`, says who made the app, and --notarize=<profile> has Apple look at it, so
  that other Macs open it without a warning. `xcrun notarytool store-credentials <profile>` keeps your access to Apple.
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
        ["run-packed", ref program @ ..] if !program.is_empty() => run_packed(program).map(|never| match never {}),
        ["version" | "--version" | "-V"] => {
            println!("{}", version());
            return ExitCode::SUCCESS;
        }
        ["help" | "--help" | "-h"] => {
            print!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        ["help", command] => return help(command, false),
        ["-e", text, ref rest @ ..] => run(Input::Eval(text), mode, rest).map(|never| match never {}),
        ["run", "--wasm", file, ref rest @ ..] if mode == Mode::Fast => {
            let compiled = on_big_stack(|| amy_driver::compile_for(Target::WEB, Input::File(file), mode, &mut Vec::new()));
            compiled.and_then(|compiled| web::run(&compiled, rest)).map(|status| ExitCode::from(status.code().map_or(1, |code| code as u8)))
        }
        ["run", file, ref rest @ ..] => run(Input::File(file), mode, rest).map(|never| match never {}),
        ["watch", file, ref rest @ ..] => watch::watch(file, soon, rest).map(|never| match never {}),
        ["test", ref rest @ ..] if let Some((path, alone)) = tests(rest) => amy_test_runner::test(path, soon, alone),
        ["bench", file, ref rest @ ..] => amy_profiler::bench(file, rest),
        ["build", ref options @ ..] => match Build::read(options, mode) {
            Ok(build) => build.run().map(|()| ExitCode::SUCCESS),
            Err(wrong) => {
                look::show(&look::error(&wrong));
                return help("build", true);
            }
        },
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
        [command, ..] => return help(command, true),
        [] => return usage(),
    };
    result.unwrap_or_else(|report| {
        look::show(&report);
        ExitCode::FAILURE
    })
}

/// What `amy test` should run, and whether no two files at the same time. `None` if that makes no sense.
fn tests<'a>(args: &[&'a str]) -> Option<(Option<&'a str>, bool)> {
    let (alone, args) = args.split_first().filter(|(first, _)| **first == "--one-by-one").map_or((false, args), |(_, rest)| (true, rest));
    match args {
        [] => Some((None, alone)),
        [path] if !path.starts_with('-') => Some((Some(path), alone)),
        _ => None,
    }
}

fn usage() -> ExitCode {
    eprint!("{USAGE}");
    ExitCode::from(2)
}

/// The lines of the usage that are about one command, and the options that it takes. With `wrong`, that is the answer to
/// a call that this program cannot make sense of.
fn help(command: &str, wrong: bool) -> ExitCode {
    let (commands, options) = USAGE.split_once("\n\n").expect("the options come after an empty line");
    let mut lines = Vec::new();
    for line in commands.lines().skip(1) {
        let about = line.strip_prefix("  amy ").is_some_and(|rest| rest.split(' ').next() == Some(command));
        // What does not fit into a line goes on below it.
        if about || line.starts_with("     ") && lines.last().is_some_and(|last: &&str| !last.is_empty()) {
            lines.push(line);
        } else if lines.last().is_some_and(|last| !last.is_empty()) {
            lines.push("");
        }
    }
    let lines: Vec<&str> = lines.into_iter().filter(|line| !line.is_empty()).collect();
    if lines.is_empty() {
        look::show(&look::error(&format!("amy has no command `{command}`; `amy help` lists them")));
        return ExitCode::from(2);
    }
    // All of them are for `build`, and the first three lines for whatever compiles.
    let options = match command {
        "build" => options.to_string(),
        "run" | "watch" | "test" | "ir" => options.lines().take(3).map(|line| format!("{line}\n")).collect(),
        _ => String::new(),
    };
    let text = format!("usage:\n{}\n{}{options}", lines.join("\n"), if options.is_empty() { "" } else { "\n" });
    if wrong {
        eprint!("{text}");
        return ExitCode::from(2);
    }
    print!("{text}");
    ExitCode::SUCCESS
}

/// The number of this version, the commit it was built from, and the clang that programs are built with.
fn version() -> String {
    let commit = match env!("AMY_COMMIT") {
        "" => String::new(),
        commit => format!(" ({commit})"),
    };
    let clang = clang::command(Mode::Fast);
    let program = clang.get_program().to_string_lossy().into_owned();
    let found = std::process::Command::new(&program).arg("--version").output().ok().filter(|output| output.status.success());
    let clang = match found {
        Some(output) => format!("{program}: {}", String::from_utf8_lossy(&output.stdout).lines().next().unwrap_or_default()),
        None => format!("{program}: not found, and `amy run`, `test` and `build` need it"),
    };
    format!("amy {}{commit}\n{clang}", env!("CARGO_PKG_VERSION"))
}

fn compile(file: &str, mode: Mode, loads: &mut Loads) -> Result<Generated, String> {
    on_big_stack(|| amy_driver::compile(Input::File(file), mode, loads))
}

/// What `amy build` was asked for.
struct Build<'a> {
    file: &'a str,
    output: Option<&'a Path>,
    mode: Mode,
    /// Not for `run`: a folder with kept programs can be shared with a machine that has another processor.
    cpu: Option<&'a str>,
    target: Target,
    recorded: bool,
    /// In units, see `units.rs`.
    quick: bool,
    kind: Kind,
    identity: Option<&'a str>,
    profile: Option<&'a str>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Program,
    Library,
    App,
    Disk,
}

impl<'a> Build<'a> {
    /// Options come first, in any order.
    fn read(mut args: &[&'a str], mode: Mode) -> Result<Build<'a>, String> {
        let mut build = Build { file: "", output: None, mode, cpu: None, target: Target::HERE, recorded: false, quick: false, kind: Kind::Program, identity: None, profile: None };
        while let [option, rest @ ..] = args
            && option.starts_with("--")
        {
            args = rest;
            let kind = match option.split_once('=') {
                Some((name, "")) => return Err(format!("`{name}=` needs a value")),
                Some(("--cpu", name)) => { build.cpu = Some(name); continue }
                Some(("--target", name)) => { build.target = Target::named(name)?; continue }
                Some(("--sign", name)) => { build.identity = Some(name); continue }
                Some(("--notarize", name)) => { build.profile = Some(name); continue }
                None if *option == "--wasm" => { build.target = Target::WEB; continue }
                None if *option == "--recorded" => { build.recorded = true; continue }
                None if *option == "--quick" => { build.quick = true; continue }
                None if *option == "--library" => Kind::Library,
                None if *option == "--app" => Kind::App,
                None if *option == "--dmg" => Kind::Disk,
                _ => return Err(format!("`amy build` has no option `{option}`")),
            };
            if build.kind != Kind::Program {
                return Err("only one of `--library`, `--app` and `--dmg` can be built at once".into());
            }
            build.kind = kind;
        }
        (build.file, build.output) = match *args {
            [file] => (file, None),
            [file, "-o", output] => (file, Some(Path::new(output))),
            [] => return Err("`amy build` needs a file".into()),
            [_, unknown, ..] if unknown != "-o" => return Err(format!("`amy build` has no option `{unknown}`; options come before the file, and `-o <out>` after it")),
            _ => return Err("`-o` needs the name of what to build, and nothing comes after it".into()),
        };
        if build.target != Target::HERE && (build.kind != Kind::Program || build.recorded) {
            return Err("`--target` is for programs, without `--library`, `--app`, `--dmg` and `--recorded`".into());
        }
        if build.quick && (build.target != Target::HERE || build.kind != Kind::Program || mode != Mode::Fast || build.cpu.is_some() || build.recorded) {
            return Err("`--quick` is for programs of this computer, without any other option".into());
        }
        if build.target.web() && (mode != Mode::Fast || build.cpu.is_some()) {
            return Err("programs for the web are built without `--sanitize` and `--cpu`".into());
        }
        build.target.basic &= build.cpu.is_none();
        if build.target.mac() && Target::HERE.linux() {
            return Err("programs for macOS need the libraries of Apple, which only a Mac has".into());
        }
        let app = matches!(build.kind, Kind::App | Kind::Disk);
        // An app runs on its own, without what the sanitizers of this compiler need.
        let fits = if app { mode == Mode::Fast } else { build.identity.is_none() && build.profile.is_none() };
        if !fits {
            return Err(if app { "an app cannot be built with `--sanitize`".into() } else { "`--sign` and `--notarize` are for `--app` and `--dmg`".to_string() });
        }
        Ok(build)
    }

    fn run(&self) -> Result<(), String> {
        let path = Path::new(self.file).with_extension("");
        if self.target.web() {
            let compiled = on_big_stack(|| amy_driver::compile_for(self.target, Input::File(self.file), self.mode, &mut Vec::new()))?;
            return web::build(Path::new(self.file), &compiled, self.output.unwrap_or(&path));
        }
        match (self.kind, self.output) {
            (Kind::App | Kind::Disk, output) => {
                let order = Order { file: Path::new(self.file), disk: self.kind == Kind::Disk, output, identity: self.identity, profile: self.profile };
                amy_bundle::make(&order, |program, more| self.compile(program, more))
            }
            (_, Some(output)) => self.compile(output, &[]),
            // Next to the file, with the name that the system expects.
            (Kind::Library, None) => {
                let name = path.file_name().unwrap_or_default().display();
                self.compile(&path.with_file_name(format!("lib{name}.{}", std::env::consts::DLL_EXTENSION)), &[])
            }
            (Kind::Program, None) => self.compile(&path, &[]),
        }
    }

    /// `more` is for clang.
    fn compile(&self, output: &Path, more: &[OsString]) -> Result<(), String> {
        let is_library = self.kind == Kind::Library;
        let compiled = on_big_stack(|| match is_library {
            true => amy_driver::compile_library(self.file, self.mode),
            false => amy_driver::compile_for(self.target, Input::File(self.file), self.mode, &mut Vec::new()),
        })?;
        let recorded = self.recorded.then(|| recorded::flag(self.file, &compiled)).transpose()?;
        let Generated { ir, libraries, late, .. } = compiled;
        clang::check_target(self.target, &libraries)?;
        let clang = || {
            let mut clang = if is_library { clang::library(self.mode, output) } else { clang::command_for(self.mode, self.target) };
            // On ARM, `-march` takes the version of the architecture.
            clang.args(&recorded).args(self.cpu.map(|name| format!("{}={name}", if self.target.arm { "-mcpu" } else { "-march" })));
            clang
        };
        if self.target.linux() && !Target::HERE.linux() {
            let object = output.with_extension(format!("{}.o", std::process::id()));
            let made = clang::finish(clang::start(clang().arg("-c"), &object, &[])?, &ir);
            let linked = made.and_then(|()| clang::link_with_zig(self.target, &object, output, &libraries));
            let _ = std::fs::remove_file(&object);
            return linked;
        }
        if self.quick && units::are_worth_it(&ir) {
            // Not next to the program, since nobody would delete them there if a signal ends this.
            let folder = std::env::temp_dir().join(format!("amy-build.{:016x}", RandomState::new().hash_one(())));
            std::fs::create_dir(&folder).map_err(|e| look::error(&format!("cannot create {}: {e}", folder.display())))?;
            let made = units::compile(&ir, self.mode, &mut clang(), &folder.join("unit"), output, &libraries);
            let _ = std::fs::remove_dir_all(&folder);
            // Otherwise it is compiled in one piece, which works or says what is wrong.
            if made.is_ok() {
                return Ok(());
            }
        }
        if !late.is_empty() {
            let made = clang::finish(clang::start(clang().args(more).args(clang::late(&late)), output, &libraries)?, &ir);
            if made.is_ok() && clang::loads_late(output) {
                return Ok(());
            }
            // An older linker, or a program for an older macOS. Then the frameworks are loaded at the start.
        }
        clang::finish(clang::start(clang().args(more), output, &libraries)?, &ir)
    }
}

fn record(file: &str, args: &[&str], more: bool) -> Result<ExitCode, String> {
    let ended = recorded::record(&compile(file, Mode::Fast, &mut Vec::new())?, args, more)?;
    Ok(ExitCode::from(ended.code().map_or(1, |code| code as u8)))
}

/// Runs what `amy_native` packed. `args` are the file with that and then the arguments of the program.
fn run_packed(args: &[&str]) -> Result<Infallible, String> {
    let failed = |e: &dyn Display| look::error(&format!("cannot run {}: {e}", args[0]));
    let program = std::fs::read(args[0]).map_err(|e| failed(&e))?;
    let args: Vec<CString> = args.iter().map(|a| CString::new(*a).expect("arguments contain no zero")).collect();
    amy_native::run(program, &args).map_err(|e| failed(&e))
}

fn run(input: Input<'_>, mode: Mode, args: &[&str]) -> Result<Infallible, String> {
    let mut programs = cache::Programs::new(mode)?;
    let mut program = if let Some(program) = programs.unchanged(input) {
        // Nothing was compiled, so there is no memory of the compiler that a new process would be rid of.
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if let Some(program) = program.to_str() {
            return object::run(&[&[program], args].concat());
        }
        programs.command(&program)?
    } else {
        let (compiled, contents) = on_big_stack(|| amy_driver::compile_noted(input, mode))?;
        let program = programs.program(&compiled)?;
        if let Some(contents) = contents {
            programs.remember(input, &contents);
        }
        program
    };
    // Returns only if the program cannot take the place of this process.
    let error = program.args(args).exec();
    Err(look::error(&format!("cannot run {}: {error}", program.get_program().display())))
}
