//! What one cost takes: the program is built once more without it, and both run in turns.
//!
//! Such programs are wrong as soon as something else happens than in the run before, so they are deleted at once, and nothing
//! but this command can make them. All is done to the LLVM IR of the one program: neither the compiler nor `std/` know of it.
use super::collect::{Output, compiled, folder, watch};
use super::compare::{self, Trial};
use super::help::SCHEMA;
use super::program::{Program, Source};
use super::system::Ending;
use super::Failure;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// How much a program may ask for that gives nothing back.
const MOST: u64 = 4 << 30;

/// The exit status of one that wants more. Nothing in `std/` ends like this.
const TOO_MUCH: i32 = 97;

const ROOMS: &str = include_str!("rooms.c");

#[derive(Clone, Copy, PartialEq, Debug)]
enum Cost {
    Checks,
    Frees,
    Copies,
    Allocations,
    Growth,
}

/// With the name, what it is, and what says more about it.
const COSTS: [(Cost, &str, &str, &str); 5] = [
    (Cost::Checks, "checks", "that an index is inside of its array", "time"),
    (Cost::Frees, "frees", "finding what a value owns and giving it back", "memory"),
    (Cost::Copies, "copies", "copies of texts, and the memory for them", "waste"),
    (Cost::Allocations, "allocations", "finding free memory", "memory"),
    (Cost::Growth, "growth", "moving arrays and texts that are full", "memory"),
];

pub fn without(costs: &str, trial: &Trial, amy: &str) -> Result<Value, Failure> {
    let program = trial.programs[0];
    let mut wanted = Vec::new();
    for name in costs.split(',') {
        let known = COSTS.iter().find(|(_, known, ..)| *known == name);
        wanted.push(*known.ok_or_else(|| Failure::usage(format!("{name:?} cannot be left out; there are {}", COSTS.map(|(_, name, ..)| name).join(","))))?);
    }
    let source = Source::read(program)?;
    let place = folder("runs")?.join(format!("rooms-{}", std::process::id()));
    let made = Programs { ordinary: Program::Made(Box::new(source.made(source.ir.clone(), &[])?)), source, place };
    let rows = wanted.iter().map(|(cost, name, what, _)| {
        let (mut row, said) = made.cost(*cost, trial)?;
        (row["cost"], row["what"]) = (json!(name), json!(what));
        Ok((row, said))
    }).collect::<Result<Vec<_>, Failure>>();
    for end in ["", "notes.o", "knows.o", "program"] {
        let _ = std::fs::remove_file(made.place.with_extension(end));
    }
    let mut rows = rows?;
    let share = |row: &Value| row["share"].as_f64().filter(|_| row["verdict"] == "found").unwrap_or(-1.0);
    rows.sort_by(|(a, _), (b, _)| share(b).total_cmp(&share(a)));
    let command = |collect: &str| {
        let mut argv = vec![amy, "profile", "run", "--collect", collect, program];
        argv.extend(["--"].iter().filter(|_| !trial.args.is_empty()).chain(trial.args));
        json!(argv)
    };
    let next: Vec<Value> = rows.iter().filter(|(row, _)| row["verdict"] == "found").take(2).map(|(row, _)| {
        let (_, name, _, collect) = COSTS.iter().find(|(_, name, ..)| row["cost"] == *name).expect("it is from there");
        json!({ "why": format!("which lines the {name} come from"), "argv": command(collect), "runs_program": true })
    }).collect();
    let mut spots = vec![json!({ "what": "at-most", "fact": "without one cost, clang can often leave out more, so each is the most that could be gained; they overlap and do not add up" })];
    // The same for all, so once is enough.
    for spot in rows.iter().flat_map(|(_, said)| said["blind_spots"].as_array().cloned().unwrap_or_default()) {
        if spot["what"] != "different-result" && spot["what"] != "same-program" && !spots.contains(&spot) {
            spots.push(spot);
        }
    }
    let rows: Vec<Value> = rows.into_iter().map(|(row, _)| row).collect();
    Ok(json!({ "schema": SCHEMA, "kind": "without", "status": "ok", "program": program, "runs_each": trial.runs, "costs": rows, "blind_spots": spots, "next": next }))
}

struct Programs {
    source: Source,
    ordinary: Program,
    /// Where `rooms.c` notes how large arrays become.
    place: PathBuf,
}

impl Programs {
    fn cost(&self, cost: Cost, trial: &Trial) -> Result<(Value, Value), Failure> {
        let made = |ir: String, more: &[PathBuf]| self.source.made(ir, more).map(|made| Program::Made(Box::new(made)));
        let ir = &self.source.ir;
        // Both of two that are compared never give anything back if one of them does not, so the difference is only the cost.
        let (base, other) = match cost {
            Cost::Checks => (None, made(self.unchecked(), &[])?),
            Cost::Frees => (None, made(self.kept(ir, false), &[])?),
            Cost::Copies => (Some(made(self.kept(ir, true), &[])?), made(self.kept(&self.shared(), true), &[])?),
            Cost::Allocations => (Some(made(self.kept(ir, true), &[])?), made(self.cut(), &[])?),
            Cost::Growth => match self.grown(trial)? {
                Ok([base, other]) => (Some(base), other),
                Err(fact) => return Ok((json!({ "verdict": "refused", "fact": fact }), Value::Null)),
            },
        };
        let (_, said) = compare::measure(trial, [base.as_ref().unwrap_or(&self.ordinary), &other], None)?;
        Ok((judged(&said), said))
    }

    /// The program without a look at whether an index is inside of its array.
    fn unchecked(&self) -> String {
        let stops = format!("  call void {}(", self.source.symbol("outside"));
        let lines: Vec<&str> = self.source.ir.lines().collect();
        let mut ir = String::with_capacity(self.source.ir.len());
        for (at, line) in lines.iter().enumerate() {
            let way = line.strip_prefix("  br i1 ").and_then(|way| way.split_once(", label %")).and_then(|(_, ways)| ways.split_once(", label "));
            let passes = way.is_some_and(|(bad, _)| {
                // To the version of a loop that checks each round, or to the end of the program.
                bad.starts_with("slow") || lines.get(at + 1).and_then(|label| label.strip_suffix(':')) == Some(bad) && lines.get(at + 2).is_some_and(|call| call.starts_with(&stops))
            });
            match way.filter(|_| passes) {
                Some((_, good)) => ir.extend(["  br label ", good]),
                None => ir.push_str(line),
            }
            ir.push('\n');
        }
        ir
    }

    /// The program without giving memory back. With `all`, also what `realloc` would free stays, since something else can still
    /// use it.
    fn kept(&self, ir: &str, all: bool) -> String {
        let gives = [self.source.symbol("freeBox"), self.source.symbol("release"), "@amy_giveBack".into(), "@free".into()];
        let drops = |name: &str| ["@drop.", "@dropBox.", "@\"Array.drop:", "@\"Array._dropItems:"].iter().any(|own| name.starts_with(own));
        let mut calls: HashMap<&str, Vec<&str>> = functions(ir).filter(|(name, _)| drops(name)).map(|(name, body)| (name, called(body))).collect();
        // What a value of the program does when it ends has to happen, and so does everything that leads there.
        loop {
            let only: HashSet<&str> = calls.keys().copied().collect();
            let harmless = |name: &&str| only.contains(name) || gives.iter().any(|gives| gives == name) || name.starts_with("@llvm.");
            calls.retain(|_, called| called.iter().all(harmless));
            if calls.len() == only.len() {
                break;
            }
        }
        // Large blocks are then only as large as they have to be, so they cannot grow where they are.
        let waits = self.source.symbol("isKept");
        let mut kept = changed(ir, |name, head, body| match calls.contains_key(name) || gives.iter().any(|gives| gives == name) {
            true => format!("{head}  ret void\n"),
            false if name == waits => format!("{head}  ret i1 false\n"),
            false => format!("{head}{body}"),
        });
        kept = kept.lines().filter(|line| !line.starts_with("  call void @free(")).flat_map(|line| [line, "\n"]).collect();
        for name in ["malloc", "realloc", "aligned_alloc"] {
            kept = kept.replace(&format!(" call ptr @{name}("), &format!(" call ptr @without.{name}("));
        }
        let (size, name) = if cfg!(target_os = "macos") { ("malloc_size", "malloc_size") } else { ("malloc_usable_size", "malloc_usable_size") };
        let again = if all { AGAIN.replace("SIZE", name) } else { "  %new = call ptr @realloc(ptr %old, i64 %size)\n  ret ptr %new\n".into() };
        kept += &KEPT.replace("AGAIN", &again).replace("MOST", &MOST.to_string()).replace("STATUS", &TOO_MUCH.to_string());
        declared(kept, &[("_exit", "void @_exit(i32)"), ("malloc", "ptr @malloc(i64)"), ("realloc", "ptr @realloc(ptr, i64)"), ("aligned_alloc", "ptr @aligned_alloc(i64, i64)"), (size, &format!("i64 @{size}(ptr)"))])
    }

    /// The program with copies of texts that are only one more look at the original. Up to 23 bytes have no memory of their own.
    fn shared(&self) -> String {
        let copies = self.source.symbol("String.clone");
        let whole = copies.replace("clone", "cloneWhole");
        changed(&self.source.ir, |name, head, body| match name == copies {
            true => format!("{}{body}}}\n\n{head}{}", head.replace(&copies, &whole), SHARED.replace("WHOLE", &whole)),
            false => format!("{head}{body}"),
        })
    }

    /// The program that frees nothing, and takes the next bytes of one large block for whatever it needs.
    fn cut(&self) -> String {
        let takes = self.source.symbol("tryBox");
        let ir = changed(&self.kept(&self.source.ir, true), |name, head, body| match name {
            _ if name == takes => format!("{head}{TAKEN}"),
            "@without.malloc" => format!("{head}{CUT_LARGE}"),
            "@without.realloc" => format!("{head}{CUT_AGAIN}"),
            _ => format!("{head}{body}"),
        });
        // On macOS, finding what belongs to a thread takes longer than all the rest.
        ir + &if self.has_threads() { CUT.into() } else { CUT.replace(" thread_local", "") }
    }

    fn has_threads(&self) -> bool {
        self.source.ir.contains("@pthread_create(")
    }

    /// The program whose arrays know how much room they need in the end, or why nobody does. The first one does not use it, but
    /// does as much to find out, so that this is no part of the difference.
    fn grown(&self, trial: &Trial) -> Result<Result<[Program; 2], &'static str>, Failure> {
        if self.has_threads() {
            return Ok(Err("with threads, arrays grow in another order each time, so nobody knows how large each gets"));
        }
        let object = |name: &str, flags: &[&str]| -> Result<PathBuf, Failure> {
            let object = self.place.with_extension(name);
            let mut clang = Command::new(std::env::var_os("AMY_CLANG").unwrap_or("clang".into()));
            clang.args(["-O2", "-c", "-x", "c", "-", "-o"]).arg(&object).arg(format!("-DAMY_ROOMS=\"{}\"", self.place.display())).args(flags);
            clang.stdin(Stdio::piped()).stderr(Stdio::piped());
            compiled(clang.spawn().map_err(|e| Failure::tool(format!("cannot run clang: {e}")))?, ROOMS)?;
            Ok(object)
        };
        let growing = |change: &dyn Fn(&str, &str, &str) -> String| changed(&self.source.ir, |name, head, body| match name.starts_with("@\"grow:") && head.contains(" preserve_mostcc ") {
            true => change(name, head, body),
            false => format!("{head}{body}"),
        });
        let notes = growing(&|name, head, body| {
            let whole = name.replace("grow", "growWhole");
            format!("{}{body}}}\n\n{head}{}", head.replace(name, &whole), NOTES.replace("WHOLE", &whole))
        });
        let program = self.place.with_extension("program");
        self.source.made(notes + "declare void @amy_grown(ptr, i64, ptr, i64)\n", &[object("notes.o", &["-DAMY_NOTE"])?])?.link(0, &program)?;
        let mut command = Command::new(&program);
        command.args(trial.args).stdin(trial.input.open()?);
        let (used, timed_out, _) = watch(&mut command, trial.limit, &Output::Nowhere, None)?;
        if timed_out || used.ending != Ending::Exit(0) {
            return Ok(Err("the run that notes how large each array gets did not come to its end"));
        }
        let knows = object("knows.o", &[])?;
        // Nobody writes to the second half.
        let [plain, large] = ["67108864", "0"].map(|from| {
            let ir = growing(&|_, head, body| format!("{head}entry:\n{}{}", KNOWS.replace("FROM", from), body.trim_start_matches("entry:\n").replace("%p3", "%room")));
            self.source.made(ir + "@amy_rooms = external global ptr\n@amy_known = external global i64\n", std::slice::from_ref(&knows)).map(|made| Program::Made(Box::new(made)))
        });
        Ok(Ok([plain?, large?]))
    }
}

/// What the comparison of two such programs says about the cost.
fn judged(said: &Value) -> Value {
    let refused = |fact: String| json!({ "verdict": "refused", "fact": fact, "run": said["run"] });
    if said["status"] != "ok" && said["status"] != "regressed" {
        return refused(said["message"].as_str().unwrap_or("the program did not come to its end").into());
    }
    if said["exits"][1] == TOO_MUCH {
        return refused(format!("without giving anything back, it needs more than {} GB; less work would do as well", MOST >> 30));
    }
    if said["same_result"] == false {
        return refused(format!("it does something else without it: {}", said["blind_spots"][0]["fact"].as_str().unwrap_or_default().split(';').next().unwrap_or_default()));
    }
    if said["runs_each"] == 0 {
        return json!({ "verdict": "nothing", "fact": "the machine code is the same without it, so nothing had to run" });
    }
    let metric = |name: &str| said["metrics"].as_array().into_iter().flatten().find(|row| row["metric"] == name);
    let number = |row: &Value, side: &str| row[side].as_f64().unwrap_or(0.0);
    let is_busy = said["blind_spots"].as_array().into_iter().flatten().any(|spot| spot["what"] == "busy-computer");
    let time = metric("elapsed_ms").filter(|_| !is_busy).or(metric("cpu_ms")).unwrap_or(&Value::Null);
    let took = number(time, "a");
    let share = |row: &Value, i: usize| -row["change_95"][i].as_f64().unwrap_or(0.0);
    let saved = -number(time, "change") * took;
    let mut row = json!({
        "metric": time["metric"], "of": time["a"], "at_most_ms": rounded(saved), "share": -number(time, "change"), "share_95": [share(time, 1), share(time, 0)], "run": said["run"],
    });
    let work = metric("instructions");
    if let Some(work) = work {
        row["instructions"] = json!((number(work, "a") - number(work, "b")).round() as i64);
        row["instructions_share"] = json!(-number(work, "change"));
    }
    // Memory that nobody gave back is new to the program each time, and that can cost more than what was left out.
    let more = |part: &str| said["parts"][part][1].as_f64().unwrap_or(0.0) - said["parts"][part][0].as_f64().unwrap_or(0.0);
    let (own, kernel) = (more("own_code_ms"), more("kernel_ms"));
    let faults = metric("page_faults").filter(|faults| faults["verdict"] == "regressed").map_or(0.0, |faults| number(faults, "b") - number(faults, "a"));
    let clear = |row: Option<&Value>, what: &str| row.is_some_and(|row| row["verdict"] == what);
    let (verdict, fact) = if faults > 0.0 && kernel > saved.max(took * said["threshold"].as_f64().unwrap_or(0.02)) {
        row["new_pages_ms"] = json!(rounded(kernel));
        let own = if own < 0.0 { format!("takes {:.1} ms less without it, but", -own) } else { "is not faster without it, and".into() };
        ("unclear", format!("its own code {own} {faults:.0} more new pages cost the kernel {kernel:.1} ms"))
    } else if clear(Some(time), "improved") {
        ("found", format!("it takes at most {saved:.1} of {took:.1} ms"))
    } else if clear(Some(time), "unchanged") || clear(Some(time), "regressed") {
        let less = work.filter(|_| clear(work, "improved")).map_or(String::new(), |work| format!(", although it runs {:.1} % fewer instructions", -100.0 * number(work, "change")));
        ("nothing", format!("the program is not faster without it{less}"))
    } else if clear(work, "improved") {
        ("unclear", "fewer instructions without it, but no clear change of the time; take more --runs once".into())
    } else {
        ("unclear", "no clear change; take more --runs once".into())
    };
    (row["verdict"], row["fact"]) = (json!(verdict), json!(fact));
    row
}

fn rounded(ms: f64) -> f64 {
    (ms * 1e3).round() / 1e3
}

/// Every function in LLVM IR, with its name and what is between its braces.
fn functions(ir: &str) -> impl Iterator<Item = (&str, &str)> {
    ir.split("\ndefine ").skip(1).filter_map(|text| {
        let (head, rest) = text.split_once("{\n")?;
        Some((name(head)?, rest.split_once("\n}\n").map_or(rest, |(body, _)| body)))
    })
}

/// The same IR with other functions: `change` gets the name, the first line and the lines before the last brace.
pub fn changed(ir: &str, mut change: impl FnMut(&str, &str, &str) -> String) -> String {
    let mut parts = ir.split("\ndefine ");
    let mut all = parts.next().unwrap_or_default().to_string();
    for text in parts {
        all.push('\n');
        // Some are on one line.
        let whole = text.split_once('\n').filter(|(head, _)| head.ends_with('{')).and_then(|(head, rest)| Some((name(head)?, head, rest.split_once("\n}\n")?)));
        match whole {
            Some((name, head, (body, rest))) => all.extend([&change(name, &format!("define {head}\n"), &format!("{body}\n")), "}\n", rest]),
            None => all.extend(["define ", text]),
        }
    }
    all
}

/// The name of the function that a line is about, such as `@"push:12"` or `@free`.
fn name(line: &str) -> Option<&str> {
    let text = &line[line.find('@')?..];
    let end = match text.strip_prefix("@\"") {
        Some(quoted) => quoted.find('"')? + 3,
        None => text.find('(')?,
    };
    Some(&text[..end])
}

/// What a function calls. An address stands for itself, as it can be any function.
fn called(body: &str) -> Vec<&str> {
    body.lines().filter(|line| line.contains("call ")).map(|line| name(line).unwrap_or(line)).collect()
}

/// Declares the functions of the system that the program did not use before.
fn declared(mut ir: String, functions: &[(&str, &str)]) -> String {
    for (name, declaration) in functions {
        let is_known = |line: &str| (line.starts_with("declare ") || line.starts_with("define ")) && line.contains(&format!(" @{name}("));
        if !ir.lines().any(is_known) {
            ir += &format!("declare {declaration}\n");
        }
    }
    ir
}

const KEPT: &str = "
@without.asked = internal global i64 0

define internal void @without.count(i64 %size) alwaysinline nounwind {
  %before = load atomic i64, ptr @without.asked monotonic, align 8
  %now = add i64 %before, %size
  store atomic i64 %now, ptr @without.asked monotonic, align 8
  %much = icmp ugt i64 %now, MOST
  br i1 %much, label %stop, label %go
stop:
  call void @_exit(i32 STATUS)
  unreachable
go:
  ret void
}

define internal ptr @without.malloc(i64 %size) nounwind {
  call void @without.count(i64 %size)
  %new = call ptr @malloc(i64 %size)
  ret ptr %new
}

define internal ptr @without.aligned_alloc(i64 %step, i64 %size) nounwind {
  call void @without.count(i64 %size)
  %new = call ptr @aligned_alloc(i64 %step, i64 %size)
  ret ptr %new
}

define internal ptr @without.realloc(ptr %old, i64 %size) nounwind {
  call void @without.count(i64 %size)
AGAIN}
";

const AGAIN: &str = "  %new = call ptr @malloc(i64 %size)
  %had = call i64 @SIZE(ptr %old)
  %less = icmp ult i64 %had, %size
  %length = select i1 %less, i64 %had, i64 %size
  call void @llvm.memcpy.p0.p0.i64(ptr %new, ptr %old, i64 %length, i1 false)
  ret ptr %new
";

/// A text that is a constant looks like this: without room, so that whoever makes it longer copies it first.
const SHARED: &str = "  %is_short = icmp ult i64 %p0.length, 24
  br i1 %is_short, label %short, label %long
short:
  call void WHOLE(ptr %ret, ptr %p0, i64 %p0.length)
  ret void
long:
  store ptr %p0, ptr %ret
  %length = getelementptr inbounds i8, ptr %ret, i64 8
  store i64 %p0.length, ptr %length
  %room = getelementptr inbounds i8, ptr %ret, i64 16
  store i64 0, ptr %room
  ret void
";

/// Small boxes need no size, since they never grow where they are.
const TAKEN: &str = "  %pages = call zeroext i1 @amy_hasPages()
  %is_small = icmp sle i64 %p0, 1024
  %is_box = and i1 %pages, %is_small
  br i1 %is_box, label %box, label %block
box:
  %small = call ptr @without.cut(i64 %p0)
  ret ptr %small
block:
  %large = call ptr @without.malloc(i64 %p0)
  ret ptr %large
";

const CUT_LARGE: &str = "  %more = add i64 %size, 16
  %start = call ptr @without.cut(i64 %more)
  store i64 %size, ptr %start
  %new = getelementptr i8, ptr %start, i64 16
  ret ptr %new
";

/// The first time, a map has nothing that it could make larger.
const CUT_AGAIN: &str = "  %new = call ptr @without.malloc(i64 %size)
  %is_none = icmp eq ptr %old, null
  br i1 %is_none, label %none, label %some
none:
  ret ptr %new
some:
  %start = getelementptr i8, ptr %old, i64 -16
  %had = load i64, ptr %start
  %less = icmp ult i64 %had, %size
  %length = select i1 %less, i64 %had, i64 %size
  call void @llvm.memcpy.p0.p0.i64(ptr %new, ptr %old, i64 %length, i1 false)
  ret ptr %new
";

const CUT: &str = "
@without.at = internal thread_local global i64 0
@without.end = internal thread_local global i64 0

define internal ptr @without.cut(i64 %size) alwaysinline nounwind {
  %some = add i64 %size, 15
  %length = and i64 %some, -16
  %at = load i64, ptr @without.at
  %end = load i64, ptr @without.end
  %next = add i64 %at, %length
  %is_full = icmp ugt i64 %next, %end
  br i1 %is_full, label %full, label %fits
full:
  %fresh = call ptr @without.more(i64 %length)
  ret ptr %fresh
fits:
  store i64 %next, ptr @without.at
  %new = inttoptr i64 %at to ptr
  ret ptr %new
}

define internal ptr @without.more(i64 %length) noinline nounwind {
  %is_large = icmp ugt i64 %length, 67108864
  %room = select i1 %is_large, i64 %length, i64 67108864
  call void @without.count(i64 %room)
  %fresh = call ptr @malloc(i64 %room)
  %start = ptrtoint ptr %fresh to i64
  %next = add i64 %start, %length
  %end = add i64 %start, %room
  store i64 %next, ptr @without.at
  store i64 %end, ptr @without.end
  ret ptr %fresh
}
";

const NOTES: &str = "  call preserve_mostcc void WHOLE(ptr %ret, ptr %p0, i64 %p1, i64 %p2, i64 %p3)
  %items = load ptr, ptr %ret
  %at = getelementptr inbounds i8, ptr %ret, i64 8
  %room = load i64, ptr %at
  call void @amy_grown(ptr %p0, i64 %p2, ptr %items, i64 %room)
  ret void
";

/// In front of the code of `grow`, which then uses `%room` in place of `%p3`. Without a jump and without a call, since it is
/// not part of what is measured.
const KNOWS: &str = "  %is_new = icmp sle i64 %p2, 0
  %step = zext i1 %is_new to i64
  %rooms = load ptr, ptr @amy_rooms
  %number = load i64, ptr @amy_known
  %next = add i64 %number, %step
  store i64 %next, ptr @amy_known
  %inside = and i64 %number, 67108863
  %from = add i64 %inside, FROM
  %place = getelementptr inbounds i64, ptr %rooms, i64 %from
  %known = load i64, ptr %place
  %is_larger = icmp sgt i64 %known, %p3
  %is_more = and i1 %is_new, %is_larger
  %room = select i1 %is_more, i64 %known, i64 %p3
";
