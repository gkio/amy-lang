//! `amy profile`: says what a program, or compiling it, spends time and memory on, and where that is in the source.
//!
//! It is made for programs that read it, such as coding agents. Each command prints one JSON object of a bounded size
//! and keeps the rest, so that more questions need no new run. `docs/profiler.md` explains it, and `help.rs` is what
//! all names and numbers are defined by.
mod bench;
mod cause;
mod check;
mod code;
mod collect;
mod compare;
mod compile;
mod diff;
mod dwarf;
mod export;
mod grow;
mod help;
mod object;
mod outside;
mod path;
#[cfg(target_os = "linux")]
mod perf;
mod program;
mod raw;
mod recording;
mod remarks;
mod repeat;
mod report;
mod show;
mod store;
mod system;
mod tables;
mod waste;
mod without;
#[cfg(target_os = "macos")]
mod xctrace;

pub use bench::bench;
use collect::{Collect, Input, Output};
use recording::Recording;
use serde_json::{Value, json};
use show::Question;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

/// Why there is no result. Each has its exit status, see `help.rs`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Tool,
    Usage,
    Build,
}

#[derive(Debug)]
pub struct Failure {
    kind: Kind,
    message: String,
    /// What to do about it.
    hint: String,
}

impl Failure {
    fn new(kind: Kind, message: impl Into<String>) -> Failure {
        Failure { kind, message: message.into(), hint: String::new() }
    }

    /// Something that is not the fault of the program.
    fn tool(message: impl Into<String>) -> Failure {
        Failure::new(Kind::Tool, message)
    }

    fn usage(message: impl Into<String>) -> Failure {
        Failure { kind: Kind::Usage, message: message.into(), hint: "see `amy profile help`".into() }
    }
}

/// How many rows a table shows unless someone asks for more.
const LIMIT: usize = 10;

const TRIAL: &[&str] = &["--runs", "--threshold", "--timeout", "--stdin"];

const FLAGS: &[(&str, &[&str])] = &[
    ("run", &["--collect", "--repeat", "--timeout", "--stdout", "--report"]),
    ("build", &[]),
    ("show", &["--focus", "--limit", "--offset", "--sort", "--match"]),
    ("diff", &["--limit"]),
    ("check", TRIAL),
    ("compare", &["--runs", "--threshold", "--timeout", "--stdin", "--before"]),
    ("without", &["--runs", "--timeout", "--stdin"]),
    ("grow", &["--times", "--timeout", "--stdin"]),
    ("export", &[]),
    ("help", &[]),
];

/// A command line: what stands alone, what follows a flag, and what is for the program.
struct Arguments<'a> {
    plain: Vec<&'a str>,
    flags: Vec<(&'a str, &'a str)>,
    program: &'a [&'a str],
}

impl<'a> Arguments<'a> {
    fn read(command: &str, args: &'a [&'a str]) -> Result<Arguments<'a>, Failure> {
        let Some((_, known)) = FLAGS.iter().find(|(name, _)| *name == command) else {
            return Ok(Arguments { plain: args.to_vec(), flags: Vec::new(), program: &[] });
        };
        let split = args.iter().position(|arg| *arg == "--");
        let (own, program) = split.map_or((args, &[][..]), |at| (&args[..at], &args[at + 1..]));
        let mut read = Arguments { plain: Vec::new(), flags: Vec::new(), program };
        let mut own = own.iter();
        while let Some(arg) = own.next() {
            if !arg.starts_with("--") {
                read.plain.push(arg);
            } else if *arg == "--json" {
                // There is nothing else.
            } else if let Some(flag) = known.iter().find(|flag| *flag == arg) {
                let value = own.next().ok_or_else(|| Failure::usage(format!("{flag} needs a value")))?;
                read.flags.push((flag, value));
            } else {
                let hint = if known.is_empty() { "it has no options".into() } else { format!("it knows {}; what is for the program comes after `--`", known.join(", ")) };
                return Err(Failure { kind: Kind::Usage, message: format!("`{command}` does not know {arg}"), hint });
            }
        }
        Ok(read)
    }

    fn get(&self, flag: &str) -> Option<&'a str> {
        self.flags.iter().rev().find(|(name, _)| *name == flag).map(|(_, value)| *value)
    }

    fn number(&self, flag: &str, otherwise: f64, most: f64) -> Result<f64, Failure> {
        let Some(value) = self.get(flag) else { return Ok(otherwise) };
        value.parse().ok().filter(|n| (0.0..=most).contains(n)).ok_or_else(|| Failure::usage(format!("{flag} takes a number from 0 to {most}, not {value:?}")))
    }

    fn two(&self) -> Result<[&'a str; 2], Failure> {
        self.plain[..].try_into().map_err(|_| Failure::usage(format!("it takes two, not {}", self.plain.len())))
    }

    /// The one thing the command is about.
    fn one(&self, what: &str) -> Result<&'a str, Failure> {
        match self.plain[..] {
            [one] => Ok(one),
            [] => Err(Failure::usage(format!("{what} is missing"))),
            [_, more, ..] => Err(Failure::usage(format!("there is a second {what}, {more:?}; arguments of the program come after `--`"))),
        }
    }
}

pub fn main(args: &[&str]) -> ExitCode {
    // What starts this again the same way.
    let amy = std::env::args().next().unwrap_or("amy".into());
    let command = args.first().copied().unwrap_or("help");
    let result = Arguments::read(command, args.get(1..).unwrap_or_default()).and_then(|args| match command {
        "help" | "--help" | "-h" => match args.plain[..] {
            [] => help::help(None, &amy),
            [about] => help::help(Some(about), &amy),
            _ => Err(Failure::usage("`help` explains one word at a time")),
        },
        // Whoever asked for a file looks there, also for what went wrong.
        "run" => run(&args, &amy).inspect_err(|failure| {
            let _ = args.get("--report").map(|path| save(path, &said_of(failure, &amy)));
        }),
        "build" => compile::build(args.one("program")?).map(|recording| report::overview(&recording, &amy)),
        "show" => {
            let question = Question {
                focus: args.get("--focus"),
                limit: args.number("--limit", LIMIT as f64, 500.0)?.max(1.0) as usize,
                offset: args.number("--offset", 0.0, 1e9)? as usize,
                sort: args.get("--sort"),
                matching: args.get("--match"),
            };
            show::show(if args.plain.is_empty() { None } else { Some(args.one("run")?) }, &question, &amy)
        }
        "diff" => {
            let [base, candidate] = args.two()?;
            diff::diff(base, candidate, args.number("--limit", LIMIT as f64, 50.0)? as usize)
        }
        "export" => {
            let [run, file] = args.two()?;
            let (recording, _) = store::load(run)?;
            let format = export::export(&recording, file)?;
            Ok(json!({ "schema": help::SCHEMA, "kind": "export", "status": "ok", "run": recording.info["run"], "path": file, "format": format }))
        }
        "compare" | "check" => {
            let trial = compare::Trial {
                programs: match args.get("--before") { Some(_) => [args.one("program")?; 2], None => args.two()? },
                compiler: args.get("--before"),
                args: args.program,
                // Fewer than 5 could never prove anything.
                runs: match args.number("--runs", 15.0, 200.0)? as usize { 0 if command == "compare" => 0, runs => runs.max(5) },
                threshold: args.number("--threshold", 2.0, 100.0)? / 100.0,
                limit: Duration::from_secs_f64(args.number("--timeout", 60.0, 86400.0)?),
                input: args.get("--stdin").map_or(Input::Nothing, Input::File),
                early: command == "check",
            };
            if trial.early { check::check(&trial, &amy) } else { compare::compare(&trial).map(|(_, said)| said) }
        }
        "without" => {
            let [costs, program] = args.two()?;
            let limit = Duration::from_secs_f64(args.number("--timeout", 60.0, 86400.0)?);
            let input = args.get("--stdin").map_or(Input::Nothing, Input::File);
            let runs = (args.number("--runs", 9.0, 200.0)? as usize).max(5);
            without::without(costs, &compare::Trial { programs: [program; 2], compiler: None, args: args.program, runs, threshold: 0.02, limit, input, early: true }, &amy)
        }
        "grow" => grow(&args, &amy),
        _ => Err(Failure::usage(format!("there is no command {command:?}; there are run, build, show, check, grow, diff, compare, without, export and help"))),
    });
    let mut said = result.unwrap_or_else(|failure| said_of(&failure, &amy));
    if said["kind"] != "help" {
        report::fit(&mut said, help::ANSWER);
    }
    let status = said["status"].as_str().unwrap_or_default();
    if let Some(status) = said["mirror"].as_i64() {
        return ExitCode::from(status as u8);
    }
    let mut text = String::new();
    write(&said, &mut text);
    // Whoever does not want to read it to the end does not need the rest.
    let _ = std::io::Write::write_all(&mut std::io::stdout(), (text + "\n").as_bytes());
    ExitCode::from(help::exit_of(status))
}

/// A failure as an answer.
fn said_of(failure: &Failure, amy: &str) -> Value {
    let status = match failure.kind {
        Kind::Tool => "tool-failure",
        Kind::Usage => "usage",
        Kind::Build => "build-failure",
    };
    let hint = Some(&failure.hint).filter(|hint| !hint.is_empty());
    // The messages of the compiler have no limit, but the first ones are those that matter.
    let message: String = amy_common::look::plain(failure.message.trim_end()).chars().take(3000).collect();
    json!({ "schema": help::SCHEMA, "kind": "error", "status": status, "message": message, "hint": hint, "help": [amy, "profile", "help"] })
}

fn save(path: &str, said: &Value) -> Result<(), Failure> {
    let mut text = String::new();
    write(said, &mut text);
    std::fs::write(path, text + "\n").map_err(|e| Failure::tool(format!("cannot write {path}: {e}")))
}

fn run(args: &Arguments, amy: &str) -> Result<Value, Failure> {
    let program = args.one("program")?;
    let wanted = args.get("--collect").unwrap_or("time");
    let collect = Collect::ALL.into_iter().find(|collect| collect.name() == wanted);
    let collect = collect.ok_or_else(|| Failure::usage(format!("--collect takes {}, not {wanted:?}", Collect::ALL.map(Collect::name).join(", "))))?;
    if let Some(why) = collect.is_outside().then(|| outside::missing(collect)).flatten() {
        return Err(Failure { kind: Kind::Tool, message: format!("{why}. The program did not run"), hint: "`--collect time` works without".into() });
    }
    let limit = Duration::from_secs_f64(args.number("--timeout", 60.0, 86400.0)?);
    let times = args.number("--repeat", 1.0, 100.0)?.max(1.0) as usize;
    let report_to = args.get("--report");
    if times > 1 && (report_to.is_some() || args.get("--stdout").is_some_and(|to| to != "discard")) {
        return Err(Failure { kind: Kind::Usage, message: "--repeat runs the program many times, so its output and status cannot stand for one run".into(), hint: "leave out --report and --stdout FILE; target.stdout has the output of the run that is shown".into() });
    }
    let built = collect::build(program, collect)?;
    let (name, folder) = store::create(program)?;
    let output = match args.get("--stdout") {
        None if report_to.is_some() => Output::Shared,
        None => report::output(&folder),
        Some("discard") => Output::Nowhere,
        Some(path) => Output::File(PathBuf::from(path), false),
    };
    let run = report::Run { name: &name, program, args: args.program, collect, limit, output: &output };
    if times > 1 {
        let recording = repeat::repeat(&built, &run, &folder, times)?;
        store::save(&folder, &recording)?;
        return Ok(report::overview(&recording, amy));
    }
    let ran = collect::run(&built, args.program, collect, limit, Input::Shared, &output, &folder.join("raw"))?;
    let recording = report::recording(&run, &built, &ran)?;
    store::save(&folder, &recording)?;
    let said = report::overview(&recording, amy);
    let Some(path) = report_to else { return Ok(said) };
    save(path, &said)?;
    let status = match ran.used.ending {
        system::Ending::Exit(status) => status,
        system::Ending::Signal(signal) => 128 + signal,
    };
    Ok(json!({ "mirror": status }))
}

/// Runs a program once to look at it, and keeps what was seen, but not what it printed.
fn record(program: &str, args: &[&str], collect: Collect, limit: Duration, input: Input) -> Result<Recording, Failure> {
    let built = collect::build(program, collect)?;
    let (name, folder) = store::create(program)?;
    let output = Output::Nowhere;
    let ran = collect::run(&built, args, collect, limit, input, &output, &folder.join("raw"))?;
    let recording = report::recording(&report::Run { name: &name, program, args, collect, limit, output: &output }, &built, &ran)?;
    store::save(&folder, &recording)?;
    Ok(recording)
}

fn grow(args: &Arguments, amy: &str) -> Result<Value, Failure> {
    let program = args.one("program")?;
    let sets: Vec<&[&str]> = args.program.split(|arg| *arg == "--").collect();
    let files: Vec<Input> = args.flags.iter().filter(|(name, _)| *name == "--stdin").map(|(_, path)| Input::File(path)).collect();
    let two = || Failure { hint: "grow FILE.amy -- small.txt -- large.txt, or --stdin small.txt --stdin large.txt".into(), ..Failure::usage("it takes two inputs, a small and a large one") };
    let sizes = grow::Sizes {
        program,
        args: match sets[..] { [same] => [same; 2], [small, large] => [small, large], _ => return Err(two()) },
        inputs: match files[..] { [] => [Input::Nothing; 2], [same] => [same; 2], [small, large] => [small, large], _ => return Err(two()) },
        times: args.get("--times").map(|_| args.number("--times", 0.0, 1e9)).transpose()?,
        limit: Duration::from_secs_f64(args.number("--timeout", 60.0, 86400.0)?),
    };
    if sizes.args[0] == sizes.args[1] && sizes.inputs[0] == sizes.inputs[1] {
        return Err(two());
    }
    if sizes.times.is_some_and(|times| times < 1.1) {
        return Err(Failure::usage("--times says how many times as large the second input is, at least 1.1"));
    }
    grow::grow(&sizes, amy)
}

/// These come first, in this order, so that whoever reads knows what the rest is about. The others are sorted.
const FIRST: &[&str] = &[
    "schema", "kind", "id", "run", "status", "message", "hint", "verdict", "decided_by", "meaning", "work", "input", "cause", "code", "parts", "counts", "small", "large", "base", "candidate", "a", "b", "program", "collect", "run_cache", "start_with", "commands", "target", "repeated", "build", "improved", "worse", "changed", "metrics", "cpu_share", "findings", "more_findings", "blind_spots", "focus", "row", "finding", "operation", "function",
    "metric", "value", "of", "ratio", "share", "share_95", "samples", "requested_by", "via", "done_in", "called_from", "at", "why", "argv",
];

/// JSON on one line. `serde_json` would sort all names.
fn write(value: &Value, text: &mut String) {
    let list = |text: &mut String, open: char, close: char, items: &mut dyn Iterator<Item = (Option<&String>, &Value)>| {
        text.push(open);
        for (i, (name, item)) in items.enumerate() {
            if i > 0 {
                text.push(',');
            }
            if let Some(name) = name {
                text.push_str(&format!("{}:", json!(name)));
            }
            write(item, text);
        }
        text.push(close);
    };
    match value {
        Value::Array(items) => list(text, '[', ']', &mut items.iter().map(|item| (None, item))),
        Value::Object(items) => {
            let mut items: Vec<_> = items.iter().collect();
            items.sort_by_key(|(name, _)| FIRST.iter().position(|first| first == name).unwrap_or(FIRST.len()));
            list(text, '{', '}', &mut items.into_iter().map(|(name, item)| (Some(name), item)));
        }
        other => text.push_str(&other.to_string()),
    }
}
