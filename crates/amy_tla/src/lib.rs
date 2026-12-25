//! `amy tla`: checks what a model claims in every state that it can reach, and shows how it comes to one in which that does
//! not hold. The model is Amy, TLA+ and TLC do the search.
mod facts;
mod machine;
mod model;
mod spec;
pub mod tlc;
mod trace;
mod translate;
mod value;

use amy_checker::{Entry, Program};
use amy_codegen::Mode;
use amy_common::look;
use amy_common::source::{Diag, Source, Sources, Span};
use amy_common::stack::on_big_stack;
use amy_driver::cache::Programs;
use amy_driver::loader::Loader;
use machine::{Machine, Stop};
use model::{lift, Lifted, Model, Rule};
use spec::{Failure, Property, Spec, MODULE};
use std::fmt::Write;
use std::fs;
use std::io::Write as _;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};
use tlc::{End, Search};
use trace::{Step, Tracer};
use value::{Members, Shown};

const USAGE: &str = "usage:
  amy tla [options] <model.tla.amy>              check every state that the model can reach
  amy tla replay <model.tla.amy> [calls...]      run the calls of a trace with the compiled functions
  amy tla export <model.tla.amy> <folder>        write the TLA+ specification and its configuration
  amy tla install                                download TLC, which does the search

  --states <n>     give up after so many different states (1000000)
  --seconds <n>    give up after so many seconds (300)

status: 0 everything holds in all states, 1 something does not, 2 nobody knows
";

const VIOLATION: u8 = 1;
const INCONCLUSIVE: u8 = 2;

/// Runs `amy tla` with these arguments.
pub fn main(args: &[&str]) -> ExitCode {
    let done = on_big_stack(|| match args {
        ["install"] => tlc::install().map(|path| (format!("TLC {} is at {}\n", tlc::VERSION, path.display()), 0)).map_err(|e| look::error(&e)),
        ["export", file, folder] => export(file, Path::new(folder)),
        ["replay", file, calls @ ..] => replay(file, calls),
        ["install" | "export" | "replay", ..] => Err(USAGE.into()),
        _ => Options::read(args).ok_or_else(|| USAGE.to_string()).and_then(|options| check(&options)),
    });
    match done {
        Ok((text, status)) => {
            // Whoever reads this can stop early, as `head` does.
            let _ = std::io::stdout().write_all(text.as_bytes());
            status.into()
        }
        Err(report) => {
            look::show(&report);
            INCONCLUSIVE.into()
        }
    }
}

struct Options<'a> {
    file: &'a str,
    states: u64,
    seconds: u64,
}

impl<'a> Options<'a> {
    fn read(args: &[&'a str]) -> Option<Options<'a>> {
        let mut options = Options { file: "", states: 1_000_000, seconds: 300 };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match *arg {
                "--states" => options.states = args.next()?.parse().ok().filter(|n| *n > 0)?,
                "--seconds" => options.seconds = args.next()?.parse().ok().filter(|n| *n > 0)?,
                file if options.file.is_empty() && !file.starts_with('-') => options.file = file,
                _ => return None,
            }
        }
        // TLC counts with 32 bits as well.
        (!options.file.is_empty() && options.states < i32::MAX as u64).then_some(options)
    }
}

/// A model that was read and checked, and its translation.
struct Context<'a> {
    program: &'a Program,
    sources: &'a Sources,
    source: Source,
    model: Model,
    members: Members,
    spec: Spec,
}

type Done = Result<(String, u8), String>;

/// Reads a model and hands it to `f`.
fn with_model(file: &str, states: u64, f: impl FnOnce(&Context) -> Done) -> Done {
    let path = Path::new(file);
    let text = fs::read_to_string(path).map_err(|e| look::error(&format!("cannot read {file}: {e}")))?;
    let mut lifted = Lifted::default();
    let mut loader = Loader::default();
    let entry = loader.load_changed(path, text, |module| {
        lifted = lift(module)?;
        Ok(())
    })?;
    let files = loader.files(&[Entry::whole(entry)], false)?;
    let program = files.check_as_written()?;
    let members: Members = files.modules.iter().flat_map(|loaded| loaded.module.enums.iter()).map(|e| e.members.iter().map(|(name, _)| *name).collect()).collect();
    let source = files.modules[files.entries[0].file].source;
    let report = |d: Diag| files.sources.report(&d, look::columns());
    let model = Model::of(&program, files.sources, source, &lifted, &members).map_err(report)?;
    if model.rules.is_empty() {
        return Err(look::error("there is nothing to check\nexport a function without parameters that returns a `bool`: it has to be `true` in every state"));
    }
    if model.actions.is_empty() {
        return Err(look::error("nothing happens in this model\nexport a function that changes a variable at the top level"));
    }
    let spec = Spec::of(&program, files.sources, &model, files.sources.path(source), states).map_err(report)?;
    f(&Context { program: &program, sources: files.sources, source, model, members, spec })
}

fn write_model(folder: &Path, spec: &Spec, failed: &[Failure], open: &[Property]) -> Result<(), String> {
    let write = |name: String, text: String| fs::write(folder.join(&name), text).map_err(|e| look::error(&format!("cannot write {}: {e}", folder.join(&name).display())));
    write(format!("{MODULE}.tla"), spec.module(failed))?;
    write(format!("{MODULE}.cfg"), spec.config(open))
}

fn export(file: &str, folder: &Path) -> Done {
    with_model(file, Options::read(&[file]).ok_or(USAGE)?.states, |context| {
        fs::create_dir_all(folder).map_err(|e| look::error(&format!("cannot make {}: {e}", folder.display())))?;
        let all: Vec<Property> = context.spec.properties.iter().map(|(property, _)| *property).collect();
        write_model(folder, &context.spec, &[], &all)?;
        let [module, config] = ["tla", "cfg"].map(|end| folder.join(format!("{MODULE}.{end}")).display().to_string());
        Ok((format!("wrote {module} and {config}\n"), 0))
    })
}

/// A folder for TLC that goes away with this.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Scratch, String> {
        // One that was killed leaves its folder behind, and its number can come again.
        let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |now| now.as_nanos());
        let path = std::env::temp_dir().join(format!("amy-tla-{}-{now}", std::process::id()));
        fs::create_dir(&path).map_err(|e| look::error(&format!("cannot make {}: {e}", path.display())))?;
        Ok(Scratch(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn check(options: &Options) -> Done {
    let started = Instant::now();
    with_model(options.file, options.states, |context| {
        let jar = tlc::jar().map_err(|e| look::error(&e))?;
        let scratch = Scratch::new()?;
        let deadline = started + Duration::from_secs(options.seconds);
        let mut open: Vec<Property> = context.spec.properties.iter().map(|(property, _)| *property).collect();
        let mut failed = Vec::new();
        let mut out = String::new();
        // Every search ends at the first violation, which is one with the fewest steps. The next one leaves that out.
        let (search, stopped) = loop {
            write_model(&scratch.0, &context.spec, &failed, &open)?;
            let search = tlc::search(&jar, &scratch.0, MODULE, deadline);
            let found = match &search.end {
                End::Violated(name) if name == spec::LIMIT => {
                    break (search, Some(format!("there are more than {} states; `--states` allows more", options.states)));
                }
                End::Violated(name) => context.spec.properties.iter().find(|(_, other)| other == name).map(|(property, _)| *property),
                End::Deadlock => Some(Property::NoDeadlock),
                End::Complete => break (search, None),
                End::Stopped(why) => {
                    let why = why.clone();
                    break (search, Some(why));
                }
            };
            let Some(found) = found.filter(|found| open.contains(found)) else {
                break (search, Some("TLC found a violation of something that nobody asked for".into()));
            };
            let tracer = context.tracer();
            let steps = match tracer.steps(&search.states).and_then(|steps| tracer.confirm(found, &steps).map(|()| steps)) {
                Ok(steps) => steps,
                Err(why) => break (search, Some(why)),
            };
            context.show_violation(&mut out, options.file, found, &steps);
            if found == Property::NoPanic {
                // There can be more, in other places.
                let Some(site) = steps.last().and_then(|step| step.panicked.as_ref()).map(|(site, _, _)| *site) else {
                    break (search, Some("TLC found a panic where none is".into()));
                };
                failed.push(Failure::Panic(site));
            } else {
                open.retain(|property| *property != found);
                failed.push(Failure::Of(found));
            }
        };
        if let (Some(_), true) = (&stopped, search.states.len() > 1 && !matches!(&search.end, End::Violated(_)))
            && let Ok(steps) = context.tracer().steps(&search.states)
        {
            out += "stopped after\n";
            context.show_steps(&mut out, &steps);
            out.push('\n');
        }
        let status = context.show_summary(&mut out, &search, stopped, &failed, &open, started.elapsed());
        Ok((out, status))
    })
}

impl Context<'_> {
    fn tracer(&self) -> Tracer<'_> {
        Tracer { program: self.program, sources: self.sources, model: &self.model, spec: &self.spec }
    }

    fn shown(&self) -> Shown<'_> {
        Shown { program: self.program, members: &self.members }
    }

    fn at(&self, span: Span) -> String {
        self.sources.position(span).to_string()
    }

    fn name(&self, property: Property) -> String {
        match property {
            Property::Rule(i) => format!("{}()", self.model.rules[i].name),
            Property::Done => "done() answers".into(),
            Property::NoPanic => "no panic".into(),
            Property::NoDeadlock => "no deadlock".into(),
        }
    }

    fn show_violation(&self, out: &mut String, file: &str, property: Property, steps: &[Step]) {
        let rule = match property {
            Property::Rule(i) => Some(&self.model.rules[i]),
            Property::Done => self.model.done.as_ref(),
            Property::NoPanic | Property::NoDeadlock => None,
        };
        let place = rule.map(|rule| rule.span).or_else(|| Some(steps.last()?.panicked.as_ref()?.1));
        let place = place.map_or(String::new(), |span| format!("  {}", self.at(span)));
        let title = match property {
            Property::NoPanic => "panic".into(),
            Property::NoDeadlock => "deadlock".into(),
            _ => self.name(property),
        };
        writeln!(out, "violation  {title}{place}").unwrap();
        self.show_steps(out, steps);
        let state = steps.last().map_or_else(|| self.model.start(), |step| step.state.clone());
        let why = match rule {
            Some(rule) => self.why(rule, &state),
            None if property == Property::NoPanic => String::new(),
            None if self.model.done.is_some() => "nothing can happen any more, and done() is false".into(),
            None => "nothing can happen any more; if that is right, export a function `done` that says so".into(),
        };
        if !why.is_empty() {
            writeln!(out, "   {why}").unwrap();
        }
        let shown = self.shown();
        let calls: String = steps.iter().map(|step| format!(" '{}'", self.tracer().call(step, &shown))).collect();
        writeln!(out, "replay  amy tla replay {file}{calls}\n").unwrap();
    }

    /// What is wrong in this state with something that should hold.
    fn why(&self, rule: &Rule, state: &[value::Value]) -> String {
        let args: Vec<value::Value> = rule.uses.iter().map(|i| state[*i].clone()).collect();
        let mut machine = Machine::new(self.program, self.sources);
        if let Err(stop) = machine.call(rule.function, args.clone())
            && let Stop::Panic(span, what) = *stop
        {
            return format!("{what}  {}", self.at(span));
        }
        match machine.reason(rule.function, &args).filter(|span| self.source.contains(*span)) {
            Some(span) => {
                let text = &self.source.text[(span.lo - self.source.base) as usize..(span.hi - self.source.base) as usize];
                format!("{} is false", text.split_whitespace().collect::<Vec<_>>().join(" "))
            }
            None => format!("{}() is false", rule.name),
        }
    }

    fn show_steps(&self, out: &mut String, steps: &[Step]) {
        let (shown, tracer) = (self.shown(), self.tracer());
        let mut state = self.model.start();
        // The number, the call, what changed, and where.
        let mut rows: Vec<[String; 4]> = Vec::new();
        for (i, variable) in self.model.state.iter().enumerate() {
            let [number, call] = if i == 0 { ["0", "start"] } else { ["", ""] }.map(String::from);
            rows.push([number, call, format!("{} = {}", variable.name, shown.show(&variable.start, variable.ty)), String::new()]);
        }
        for (number, step) in (1..).zip(steps) {
            let mut head = [format!("{number}"), tracer.call(step, &shown)];
            for difference in tracer.differences(&state, step, &shown) {
                let [number, call] = std::mem::take(&mut head);
                let what = format!("{} = {} → {}", difference.name, difference.before, difference.after);
                rows.push([number, call, what, difference.span.map_or(String::new(), |span| self.at(span))]);
            }
            if let Some((_, span, what)) = &step.panicked {
                let [number, call] = std::mem::take(&mut head);
                rows.push([number, call, format!("panic: {what}"), self.at(*span)]);
            }
            state = step.state.clone();
        }
        let widths = [0, 1, 2].map(|i| rows.iter().map(|row| row[i].chars().count()).filter(|width| *width <= 48).max().unwrap_or(0));
        for [number, call, what, place] in &rows {
            let line = format!("{number:<0$}  {call:<1$}  {what:<2$}  {place}", widths[0], widths[1], widths[2]);
            writeln!(out, "{}", line.trim_end()).unwrap();
        }
    }

    fn show_summary(&self, out: &mut String, search: &Search, stopped: Option<String>, failed: &[Failure], open: &[Property], took: Duration) -> u8 {
        let shown = self.shown();
        let names = open.iter().map(|property| match property {
            Property::NoPanic if failed.iter().any(|failure| matches!(failure, Failure::Panic(_))) => "no other panic".into(),
            property => self.name(*property),
        }).collect::<Vec<_>>().join(", ");
        let hidden: Vec<String> = failed.iter().filter(|failure| failure.hides()).map(|failure| match failure {
            Failure::Of(property) => self.name(*property),
            Failure::Panic(_) => unreachable!("nothing comes after a panic"),
        }).collect();
        let mut line = |head: &str, text: &str| writeln!(out, "{head:<12}  {text}").unwrap();
        if stopped.is_some() {
            line("not checked", &names);
        } else if !open.is_empty() {
            line("holds", &names);
        }
        if stopped.is_none() && !hidden.is_empty() {
            line("not checked", &format!("what comes after a state in which {} fails", hidden.join(" or ")));
        }
        for action in self.model.actions.iter().filter(|action| !action.params.is_empty()) {
            let params: Vec<String> = action.params.iter().map(|param| {
                format!("{} in {}", param.name, param.values.iter().map(|value| shown.show(value, param.ty)).collect::<Vec<_>>().join(", "))
            }).collect();
            line("bounds", &format!("{}: {}", action.name, params.join("; ")));
        }
        line("assumed", "each action happens as a whole, one after another, and only actions change the state");
        let Search { generated, distinct, depth, .. } = search;
        line("searched", &format!("{distinct} states, {generated} generated, {depth} deep, in {:.1} s with TLC {}", took.as_secs_f64(), tlc::VERSION));
        match (failed.is_empty(), stopped) {
            (true, None) => {
                line("result", "passed: all of that holds in every state within these bounds");
                0
            }
            (true, Some(why)) => {
                line("result", &format!("inconclusive: {}", why.trim_end().replace('\n', "\n              ")));
                INCONCLUSIVE
            }
            (false, stopped) => {
                let count = failed.len();
                let more = stopped.map_or(String::new(), |why| format!(", and the search did not end: {}", why.trim_end().replace('\n', "\n              ")));
                line("result", &format!("{count} violation{}{more}", if count == 1 { "" } else { "s" }));
                VIOLATION
            }
        }
    }
}

/// Runs the calls of a trace as an ordinary program.
fn replay(file: &str, calls: &[&str]) -> Done {
    // Only what a model can have runs, so nothing outside of it changes.
    with_model(file, 1, |_| Ok((String::new(), 0)))?;
    let path = Path::new(file);
    let mut text = fs::read_to_string(path).map_err(|e| look::error(&format!("cannot read {file}: {e}")))?;
    let load = |text: String| {
        let mut lifted = Lifted::default();
        let mut loader = Loader::default();
        let entry = loader.load_changed(path, text, |module| {
            lifted = lift(module)?;
            Ok(())
        })?;
        Ok::<_, String>((loader, entry, lifted))
    };
    let (_, _, lifted) = load(text.clone())?;
    let state: Vec<String> = lifted.variables().map(|name| format!("{name} = ${{JSON.stringify({name})}}")).collect();
    let state = state.join(", ");
    write!(text, "\nprint(`0  start  {state}`)\n").unwrap();
    for (i, call) in (1..).zip(calls) {
        let shown = call.replace('\\', "\\\\").replace('`', "\\`").replace('$', "\\$");
        write!(text, "{call}\nprint(`{i}  {shown}  {state}`)\n").unwrap();
    }
    for name in lifted.questions() {
        writeln!(text, "print(`{name}() is ${{{name}()}}`)").unwrap();
    }
    let (mut loader, entry, _) = load(text)?;
    let files = loader.files(&[Entry::whole(entry)], false)?;
    let program = files.compile(Mode::Quick, amy_codegen::generate)?;
    let mut command = Programs::new(Mode::Quick)?.program(&program)?;
    // Returns only if the program cannot take the place of this process.
    let error = command.exec();
    Err(look::error(&format!("cannot run {}: {error}", command.get_program().display())))
}
