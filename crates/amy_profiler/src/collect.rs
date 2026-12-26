//! Builds a program so that it can be observed, runs it once, and brings back what was seen.
use amy_codegen::{Mode, Counter};
use amy_common::phases::{Phase, recorded, timed};
use amy_common::source::{Position, Span};
use amy_driver::{cache, clang};
use amy_driver::loader::{self, Loader};
use super::outside::{Seen, Watcher};
use super::raw::{COPIES, OBSERVED, Raw, SIGNALS};
use super::system::{self, Ending, Used};
use super::{Failure, Kind, object, path};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

const RUNTIME: &str = include_str!("runtime.c");

/// Allocations are recorded once in this many bytes, unless someone wants all of them. Small ones count as 128 more
/// than they have, so one in about 450 of those is recorded.
const RATE: u64 = 64 << 10;

/// What a program prints is only kept up to here. Nothing stops it from printing more.
const MOST_OUTPUT: u64 = 256 << 20;

/// How long a program that is told to end has for that.
const PATIENCE: Duration = Duration::from_secs(3);

/// What to look at. One run has one of them, since each one costs time where the others look.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Collect {
    Time,
    Path,
    Memory,
    Waste,
    Counts,
    Counters,
    Branches,
    Misses,
    Kernel,
}

impl Collect {
    pub const ALL: [Collect; 9] = [Collect::Time, Collect::Path, Collect::Memory, Collect::Waste, Collect::Counts, Collect::Counters, Collect::Branches, Collect::Misses, Collect::Kernel];

    pub fn name(self) -> &'static str {
        match self {
            Collect::Time => "time",
            Collect::Path => "path",
            Collect::Memory => "memory",
            Collect::Waste => "waste",
            Collect::Counts => "counts",
            Collect::Counters => "counters",
            Collect::Branches => "branches",
            Collect::Misses => "misses",
            Collect::Kernel => "kernel",
        }
    }

    /// Whether each allocation and copy is noted, and not only some of them.
    pub fn is_exact(self) -> bool {
        matches!(self, Collect::Memory | Collect::Waste)
    }

    /// Whether another program looks, see `outside.rs`.
    pub fn is_outside(self) -> bool {
        matches!(self, Collect::Counters | Collect::Branches | Collect::Misses | Collect::Kernel)
    }
}

/// Where what the program prints goes.
pub enum Output {
    /// Into a file. The flag says that it is kept with the profile, and not longer than that.
    File(PathBuf, bool),
    /// To where this command prints as well.
    Shared,
    Nowhere,
}

/// Where what the program reads comes from.
#[derive(Clone, Copy, PartialEq)]
pub enum Input<'a> {
    /// From where this command reads as well.
    Shared,
    Nothing,
    File(&'a str),
}

impl Input<'_> {
    pub fn open(self) -> Result<Stdio, Failure> {
        Ok(match self {
            Input::Shared => Stdio::inherit(),
            Input::Nothing => Stdio::null(),
            Input::File(path) => File::open(path).map_err(|e| Failure::usage(format!("cannot read {path}: {e}")))?.into(),
        })
    }
}

/// A counter, with its place as text.
pub struct Counted {
    pub kind: &'static str,
    pub function: String,
    pub file: String,
    pub line: u32,
    pub column: u32,
}

/// A program that is ready to be observed.
pub struct Built {
    /// The object file, with the debug information.
    pub object: PathBuf,
    executable: PathBuf,
    pub counters: Vec<Counted>,
    /// Why the compiler copies texts of the program, by their places.
    pub copied: Value,
    pub effort: Effort,
    /// Whether `clang` had nothing to do.
    pub cached: bool,
    /// Tells versions of the source apart, with that of everything it imports.
    pub source: u64,
}

/// What building took.
#[derive(Default)]
pub struct Effort {
    pub elapsed: u64,
    pub phases: BTreeMap<&'static str, Phase>,
    pub files: usize,
    pub source_bytes: usize,
    pub library_bytes: usize,
    pub functions: usize,
    pub ir_bytes: usize,
    pub clang: Option<Used>,
    pub object_bytes: u64,
}

pub fn folder(name: &str) -> Result<PathBuf, Failure> {
    let folder = cache::folder().ok_or_else(|| Failure::tool("there is no home directory to keep profiles in, set XDG_CACHE_HOME"))?.join("profile").join(name);
    fs::create_dir_all(&folder).map_err(|e| Failure::tool(format!("cannot create {}: {e}", folder.display())))?;
    Ok(folder)
}

/// Has a started clang make something of `input`, and says what that took.
pub fn compiled(mut clang: Child, input: &str) -> Result<Used, Failure> {
    let start = Instant::now();
    let written = clang.stdin.take().map_or(Ok(()), |mut stdin| stdin.write_all(input.as_bytes()));
    let mut said = String::new();
    let _ = clang.stderr.take().map(|mut stderr| stderr.read_to_string(&mut said));
    let mut used = system::collect(&clang).map_err(Failure::tool)?;
    used.elapsed.get_or_insert(start.elapsed().as_nanos() as u64);
    if used.ending != Ending::Exit(0) || written.is_err() {
        return Err(Failure::new(Kind::Build, format!("clang could not compile the generated code: {}", said.trim())));
    }
    Ok(used)
}

/// Runs a command that prints nothing but mistakes.
fn quietly(command: &mut Command) -> Result<Used, Failure> {
    let child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn();
    compiled(child.map_err(|e| Failure::tool(format!("cannot run {}: {e}", command.get_program().display())))?, "")
}

/// Makes a file under a name that says what it was made from, unless it is there.
fn once(path: &Path, make: impl FnOnce(&Path) -> Result<(), Failure>) -> Result<bool, Failure> {
    if cache::is_whole(path) && cache::mark_used(path) {
        return Ok(true);
    }
    let unfinished = path.with_extension(format!("unfinished.{}", std::process::id()));
    make(&unfinished)?;
    fs::rename(&unfinished, path).map_err(|e| Failure::tool(format!("cannot write {}: {e}", path.display())))?;
    Ok(false)
}

pub fn redirected(collect: Collect) -> Vec<&'static str> {
    let copies = if collect.is_exact() { COPIES } else { &[] };
    let signals = if collect == Collect::Path { SIGNALS } else { &[] };
    OBSERVED.iter().chain(copies).chain(signals).copied().collect()
}

/// The object file of `runtime.c`.
pub fn observer(folder: &Path, collect: Collect) -> Result<PathBuf, Failure> {
    let mut clang = Command::new(std::env::var_os("AMY_CLANG").unwrap_or("clang".into()));
    clang.args(["-O2", "-c", "-fno-stack-protector", "-fno-omit-frame-pointer", "-Wno-parentheses", "-x", "c"]);
    // Otherwise they are functions of another library, and their time would count as the program's.
    if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        clang.arg("-mno-outline-atomics");
    }
    // Clang makes calls of these out of loops, and on Linux those would be observed as well.
    clang.args(["-fno-builtin-memcpy", "-fno-builtin-memmove"]);
    if collect.is_exact() {
        clang.arg("-DAMY_COPIES");
    }
    if collect == Collect::Waste {
        clang.arg("-DAMY_WASTE");
    }
    if collect == Collect::Path {
        clang.arg("-DAMY_PATH");
    }
    let path = folder.join(format!("observer-{:016x}.o", cache::hash(&(RUNTIME, format!("{clang:?}")))));
    once(&path, |unfinished| {
        let clang = clang.arg("-").arg("-o").arg(unfinished).stdin(Stdio::piped()).stderr(Stdio::piped()).spawn();
        compiled(clang.map_err(|e| Failure::tool(format!("cannot run clang: {e}")))?, RUNTIME).map(drop)
    })?;
    Ok(path)
}

pub fn build(program: &str, collect: Collect) -> Result<Built, Failure> {
    let folder = folder("objects")?;
    cache::delete_unused(&folder);
    let start = Instant::now();
    let mode = match collect {
        Collect::Memory => Mode::Traced,
        Collect::Waste => Mode::Sized,
        Collect::Counts => Mode::Counted,
        _ => Mode::Profiled,
    };
    let (made, phases) = amy_common::stack::on_big_stack(|| {
        recorded(|| -> Result<_, String> {
            let mut loader = Loader::default();
            let files = timed("load*", |_| String::new(), || loader.whole(Path::new(program)))?;
            let effort = Effort::of(&files);
            let source = cache::hash(&files.texts().collect::<Vec<_>>());
            let observed = files.compile(mode, |program, sources, mode| {
                let mut observed = amy_codegen::observed(program, sources, mode);
                if collect == Collect::Path {
                    observed.generated.ir = path::watched(&observed.generated.ir, |id| {
                        let span = program.functions.get(id)?.code.span;
                        sources.is_standard(span).then(|| sources.position(span).path.to_string())
                    });
                }
                observed
            })?;
            let place = |span: &Option<Span>| span.map_or((String::new(), 0, 0), |span| {
                let Position { path, row, column } = files.sources.position(span);
                (if files.sources.is_standard(span) { format!("{}{path}", amy_codegen::debug::STANDARD) } else { path.into() }, row as u32, column as u32)
            });
            let counters = observed.counters.iter().map(|Counter { kind, function, place: span }| {
                let (file, line, column) = place(span);
                Counted { kind, function: function.clone(), file, line, column }
            });
            let copied = observed.copied.iter().filter(|(span, _)| !files.sources.is_standard(*span)).map(|(span, why)| {
                let at = |span: Span| {
                    let Position { path, row, column } = files.sources.position(span);
                    format!("{path}:{row}:{column}")
                };
                (at(*span), json!({ "reason": why.reason, "other": why.other.map(at), "can_borrow": why.can_borrow }))
            });
            let copied: Value = copied.collect::<serde_json::Map<_, _>>().into();
            Ok((counters.collect::<Vec<_>>(), copied, observed.functions, observed.generated, effort, source))
        })
    });
    let (counters, copied, functions, generated, mut effort, source) = made.map_err(|report| Failure::new(Kind::Build, report))?;
    (effort.functions, effort.ir_bytes, effort.phases) = (functions, generated.ir.len(), phases);

    let mut clang = clang::command(mode);
    clang.arg("-c");
    let key = cache::hash(&(&generated.ir, format!("{clang:?}"), redirected(collect)));
    let object = folder.join(format!("{key:016x}.o"));
    let cached = once(&object, |unfinished| {
        effort.clang = Some(compiled(clang::start(&mut clang, unfinished, &[]).map_err(Failure::tool)?, &generated.ir)?);
        if cfg!(target_os = "macos") {
            let mut bytes = fs::read(unfinished).map_err(|e| Failure::tool(format!("cannot read what clang made: {e}")))?;
            object::redirect(&mut bytes, &redirected(collect)).ok_or_else(|| Failure::tool("clang made an object file of an unknown kind"))?;
            fs::write(unfinished, bytes).map_err(|e| Failure::tool(format!("cannot write an object file: {e}")))?;
        }
        Ok(())
    })?;
    // For whoever wants to see the code later. It has to stay for as long as the object.
    let ir = object.with_extension("ll");
    if !cache::mark_used(&ir) {
        let _ = fs::write(ir, &generated.ir);
    }
    effort.object_bytes = object.metadata().map_or(0, |data| data.len());
    // Compiled once for all programs, so it is not what this one costs.
    let before = start.elapsed();
    let observer = observer(&folder, collect)?;
    let apart = start.elapsed() - before;
    let executable = object.with_extension(format!("{:08x}", cache::hash(&(&observer, clang::link_arguments(&generated.libraries), cache::own_libraries(&generated.libraries))) as u32));
    once(&executable, |unfinished| {
        // Told to optimize, a linker keeps one of all functions with the same code, and then samples get the wrong name.
        let mut clang = clang::command(Mode::Quick);
        clang.arg(&object).arg(&observer).arg("-o").arg(unfinished);
        if !cfg!(target_os = "macos") {
            clang.args(redirected(collect).iter().map(|name| format!("-Wl,--wrap={name}"))).arg("-lpthread");
        }
        quietly(clang.args(clang::link_arguments(&generated.libraries))).map(drop)
    })?;
    effort.elapsed = (start.elapsed() - apart).as_nanos() as u64;
    Ok(Built { object, executable, counters, copied, effort, cached, source })
}

impl Built {
    /// The executable, if `described` is not that.
    pub fn linked(&self) -> Option<&Path> {
        cfg!(target_os = "macos").then_some(&*self.executable)
    }

    /// The file that has the debug information with the addresses of the program. On macOS, that never gets into an
    /// executable, but the code is there as it is in the object file.
    pub fn described(&self) -> &Path {
        if cfg!(target_os = "macos") { &self.object } else { &self.executable }
    }
}

impl Effort {
    pub fn of(files: &loader::Files) -> Effort {
        let library: usize = files.modules.iter().filter(|loaded| loaded.standard).map(|loaded| loaded.source.text.len()).sum();
        let all: usize = files.texts().map(|(_, text)| text.len()).sum();
        Effort { files: files.modules.len(), source_bytes: all - library, library_bytes: library, ..Effort::default() }
    }
}

/// One run of a program.
pub struct Ran {
    pub used: Used,
    /// Whether it was stopped because it took too long.
    pub timed_out: bool,
    /// `None` if there is nothing: the program never came to its first statement.
    pub raw: Option<Raw>,
    /// What there was to see from outside, or why there was nothing. `None` if nobody was to look from there.
    pub seen: Option<Result<Seen, String>>,
    /// How much it printed that was not kept.
    pub dropped_output: u64,
}

pub fn run(built: &Built, args: &[&str], collect: Collect, limit: Duration, input: Input, output: &Output, raw: &Path) -> Result<Ran, Failure> {
    let mut command = Command::new(&built.executable);
    command.args(args).stdin(input.open()?).env("AMY_PROFILE", raw);
    command.env("AMY_PROFILE_RATE", if collect.is_exact() { 0 } else { RATE }.to_string());
    let mut watcher = None;
    let mut look = |child: &Child| {
        let failed = |why| Failure { kind: Kind::Tool, message: format!("{why}. The program did not run"), hint: "`--collect time` works without".into() };
        watcher = Some(Watcher::begin(collect, child.id(), raw).map_err(failed)?);
        Ok(())
    };
    let held: Option<Ready> = collect.is_outside().then_some(&mut look);
    if held.is_some() {
        command.env("AMY_PROFILE_HOLD", "1");
    }
    let (used, timed_out, dropped_output) = watch(&mut command, limit, output, held)?;
    let mut seen = watcher.map(Watcher::end);
    let mut noted = fs::read(raw).ok().and_then(|bytes| Raw::read(&bytes));
    if let (Some(Ok(seen)), Some(noted)) = (&mut seen, &mut noted) {
        noted.stacks = std::mem::take(&mut seen.stacks);
    }
    if let Some(noted) = noted.as_mut().filter(|_| collect == Collect::Path) {
        noted.way = path::back(noted);
        for (stack, spent) in noted.way.iter().flat_map(|way| &way.spent) {
            noted.stacks[*stack].values.path = *spent;
        }
    }
    let _ = fs::remove_file(raw);
    Ok(Ran { used, timed_out, raw: noted, seen, dropped_output })
}

/// Gets ready to look at a program that waits for that.
pub type Ready<'a> = &'a mut dyn FnMut(&Child) -> Result<(), Failure>;

/// Runs a command until it ends or the time is over. Says what it used, whether it was stopped, and how much of what
/// it printed is gone. If the program stops itself before it begins, `held` is what it waits for.
pub fn watch(command: &mut Command, limit: Duration, output: &Output, held: Option<Ready>) -> Result<(Used, bool, u64), Failure> {
    let mut kept = None;
    command.stdout(match output {
        Output::Nowhere => Stdio::null(),
        Output::Shared => Stdio::inherit(),
        Output::File(path, _) => {
            // Each `write` goes to the end, also after this has emptied the file.
            let file = File::options().append(true).create(true).open(path).map_err(|e| Failure::tool(format!("cannot write {}: {e}", path.display())))?;
            // Fails for what is no file, such as a terminal, which has nothing to empty.
            let _ = file.set_len(0);
            kept = file.try_clone().ok();
            file.into()
        }
    });
    system::outlive_signals();
    let mut start = Instant::now();
    let counters = system::Counters::next();
    let child = command.spawn().map_err(|e| Failure::tool(format!("cannot run the program: {e}")))?;
    let ready = held.filter(|_| system::stopped(&child)).map(|ready| ready(&child));
    if let Some(Err(failure)) = ready {
        system::send(&child, 9);
        let _ = system::collect(&child);
        return Err(failure);
    }
    let waited = ready.is_some();
    if waited {
        start = Instant::now();
        system::send(&child, system::GO_ON);
    }
    let ended = system::ended(&child);
    let (mut timed_out, mut dropped, mut told) = (false, 0, None);
    while let Err(RecvTimeoutError::Timeout) = ended.recv_timeout(Duration::from_millis(50)) {
        if let (Some(file), Output::File(_, true)) = (&kept, output)
            && let Ok(size) = file.metadata().map(|data| data.len())
            && size > MOST_OUTPUT
        {
            dropped += size;
            let _ = file.set_len(0);
        }
        match told {
            None if start.elapsed() >= limit => {
                timed_out = true;
                told = Some(Instant::now());
                system::send(&child, 15);
            }
            // Asked to end itself, it asks the program.
            None if system::asked_to_end().is_some() => {
                told = Some(Instant::now());
                let signal = system::asked_to_end().unwrap_or(15);
                // Twice can mean something else than once.
                if signal != 2 || !system::in_foreground() {
                    system::send(&child, signal);
                }
            }
            Some(since) if since.elapsed() > PATIENCE => system::send(&child, 9),
            _ => {}
        }
    }
    let elapsed = start.elapsed().as_nanos() as u64;
    let mut used = system::collect(&child).map_err(Failure::tool)?;
    counters.add_to(&mut used);
    // The system counts from the start, also while the program waited for someone to look.
    used.elapsed = used.elapsed.filter(|_| !waited).or(Some(elapsed));
    Ok((used, timed_out, dropped))
}
