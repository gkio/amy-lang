//! Says whether one program is faster than another, by running both many times in turns without observing them.
//!
//! One build of a program is one sample of all places that its code can have, and those alone can change the time by some
//! percent. So each round has the code elsewhere, and what is left is what the change did.
use super::cause::{self, Evidence};
use super::collect::{self, Collect, Input, Output, watch};
use super::help::SCHEMA;
use super::object::Image;
use super::program::{Alike, EMPTY, Program};
use super::dwarf::Places;
use super::raw::Raw;
use super::recording::{Recording, holders, ms, whole};
use super::system::{Ending, SMALL, Used, signal_name};
use super::tables::rounded;
use super::{Failure, report, store};
use serde_json::{Map, Value, json};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

pub struct Trial<'a> {
    pub programs: [&'a str; 2],
    /// The `amy` that compiles the first one, if it is not this one.
    pub compiler: Option<&'a str>,
    pub args: &'a [&'a str],
    /// None only compares the code.
    pub runs: usize,
    /// What change matters, as a part of the first.
    pub threshold: f64,
    pub limit: Duration,
    /// What each run reads.
    pub input: Input<'a>,
    /// Whether to measure nothing if the first run of each already says that there is nothing to compare.
    pub early: bool,
}

const NAMES: [&str; 2] = ["a", "b"];

/// The number of instructions hardly depends on anything but the program, so much less is a change.
const INSTRUCTIONS: f64 = 0.001;

/// How many executables are linked at the same time.
const LINKERS: usize = 4;

/// The system puts the environment below the end of the stack, so its length decides where the stack of the program begins, and that alone made one
/// program take 143 to 208 million cycles. Linux moves it by itself for each start, macOS only by whole pages. hyperfine does the same.
const ROOM: &str = "AMY_COMPARE_ROOM";
const PAGE: usize = 4096;

/// How much longer the environment is in a round. Both programs get the same, and the rounds are spread over a page whatever their number is.
fn room(round: usize) -> String {
    "x".repeat(round * 2531 % PAGE)
}

/// The first start of a new file takes macOS up to 200 ms longer.
const SLOW_START: bool = cfg!(target_os = "macos");

pub fn compare(trial: &Trial) -> Result<(Recording, Value), Failure> {
    let (_, folder) = store::create(trial.programs[1])?;
    let read = read(trial, &folder);
    let _ = std::fs::remove_dir_all(&folder);
    let (programs, empties) = read?;
    measure(trial, programs.each_ref(), Some(empties))
}

type Read = ([Program; 2], [Option<Result<Program, Failure>>; 2]);

/// Reads both programs, and an empty one as each of the compilers makes it.
fn read(trial: &Trial, folder: &Path) -> Result<Read, Failure> {
    let empty = folder.join("empty.amy");
    std::fs::write(&empty, EMPTY).map_err(|e| Failure::tool(format!("cannot write {}: {e}", empty.display())))?;
    let read = |which: usize, program: &str, place: &str| Program::read(program, trial.compiler.filter(|_| which == 0), &folder.join(place));
    let empty_path = empty.to_string_lossy();
    let (programs, empties) = std::thread::scope(|scope| {
        let programs = [0, 1].map(|which| scope.spawn(move || read(which, trial.programs[which], NAMES[which])));
        let empties = [0, 1].map(|which| scope.spawn({
            let path = &*empty_path;
            move || (trial.runs > 0).then(|| read(which, path, ["empty-a", "empty-b"][which]))
        }));
        (programs.map(|job| job.join().expect("it does not panic")), empties.map(|job| job.join().expect("it does not panic")))
    });
    let [a, b] = programs;
    Ok(([a?, b?], empties))
}

/// Runs both in turns. Without empty programs, nobody wants to know why one takes longer.
pub fn measure(trial: &Trial, programs: [&Program; 2], empties: Option<[Option<Result<Program, Failure>>; 2]>) -> Result<(Recording, Value), Failure> {
    let (name, folder) = store::create(trial.programs[1])?;
    let asks_why = empties.is_some();
    let empties = empties.unwrap_or_default();
    let Alike { changes, is_one } = programs[0].alike(programs[1]);
    let same_code = changes.as_ref().map_or(is_one, |changes| changes.none());
    let mut said = json!({ "schema": SCHEMA, "kind": "compare", "run": name, "status": "ok", "a": trial.programs[0], "b": trial.programs[1] });
    trial.compiler.into_iter().for_each(|compiler| said["compiler_of_a"] = json!(compiler));
    changes.iter().for_each(|changes| said["code"] = changes.json());
    if trial.runs == 0 {
        let Some(changes) = &changes else { return Err(Failure::usage("only programs that are compiled here can be compared without running them")) };
        said["verdict"] = json!(if same_code { "unchanged" } else { "not-measured" });
        said["cause"] = cause::of_code(changes, is_one);
        said["runs_each"] = json!(0);
        return finish(said, Vec::new(), &folder);
    }

    // Each round has files of its own, whose names are equally long: also the place of the stack depends on that, see `ROOM`.
    let rounds = if same_code && programs[0].made().is_some() { 0 } else { trial.runs };
    let place = |which: usize, seed: usize| match &programs[which] {
        Program::Made(_) => folder.join(format!("{}{seed:03}", NAMES[which])),
        Program::Executable(path, _) => path.clone(),
    };
    let empties: Vec<Option<PathBuf>> = empties.into_iter().enumerate().map(|(which, program)| {
        let made = programs[which].made().and(program).and_then(Result::ok)?;
        let path = folder.join(format!("{}empty", NAMES[which]));
        made.made()?.link(0, &path).ok()?;
        Some(path)
    }).collect();
    let links: Vec<(usize, usize)> = (0..=rounds).flat_map(|seed| [(0, seed), (1, seed)]).collect();
    together(&links, |(which, seed)| match &programs[which] {
        // The two are different samples, so they do not share a seed.
        Program::Made(made) => made.link(if seed == 0 { 0 } else { (seed * 2 + which) as u64 }, &place(which, seed)),
        Program::Executable(..) => Ok(()),
    })?;

    let start = |path: &Path, args: &[&str], output: &Output, round: usize| -> Result<(Used, bool), Failure> {
        let mut command = Command::new(path);
        command.args(args).stdin(trial.input.open()?).env(ROOM, room(round));
        let (used, timed_out, _) = watch(&mut command, trial.limit, output, None)?;
        Ok((used, timed_out))
    };
    // The first start does not count. It shows whether both do the same.
    let printed = NAMES.map(|name| folder.join(format!("{name}.stdout")));
    let (mut endings, mut exits, mut first) = (Vec::new(), Vec::new(), Vec::new());
    for (which, path) in printed.iter().enumerate() {
        let (used, timed_out) = start(&place(which, 0), trial.args, &Output::File(path.clone(), true), 0)?;
        if timed_out || matches!(used.ending, Ending::Signal(_)) {
            said["status"] = json!(if timed_out { "timeout" } else { "killed" });
            said["message"] = json!(format!("{} did not come to its end: {}", trial.programs[which], if let Ending::Signal(signal) = used.ending { signal_name(signal) } else { "it took too long".into() }));
            said["hint"] = json!("nothing was compared");
            return finish(said, Vec::new(), &folder);
        }
        endings.push(used.ending);
        first.push(used.elapsed.map(ms));
        let Ending::Exit(status) = used.ending else { unreachable!("signals were looked at before") };
        if !asks_why && which == 0 && status != 0 {
            (said["status"], said["message"]) = (json!("exited"), json!(format!("the program ends with exit status {status}; only from one that succeeds can something be left out")));
            return finish(said, Vec::new(), &folder);
        }
        exits.push(status);
    }
    let different = first_difference(&printed);
    printed.iter().for_each(|path| drop(std::fs::remove_file(path)));
    let same = different.is_none() && endings[0] == endings[1];
    let rounds = if trial.early && (!same || is_one) { 0 } else { rounds };
    let mut trials: [Vec<Used>; 2] = Default::default();
    let mut starts: [Vec<Used>; 2] = Default::default();
    if SLOW_START && rounds > 0 {
        empties.iter().flatten().try_for_each(|path| start(path, &[], &Output::Nowhere, 0).map(drop))?;
    }
    for round in 0..rounds {
        // What warms up or slows down over time is the same for both this way.
        let order = if round % 2 == 0 { [0, 1] } else { [1, 0] };
        for which in order.into_iter().filter(|which| SLOW_START && programs[*which].made().is_some()) {
            start(&place(which, round + 1), trial.args, &Output::Nowhere, round)?;
        }
        for which in order {
            let (used, timed_out) = start(&place(which, round + 1), trial.args, &Output::Nowhere, round)?;
            if timed_out || used.ending != endings[which] {
                said["status"] = json!(if timed_out { "timeout" } else { "exited" });
                said["message"] = json!(format!("run {} of {} ended differently than the first: {:?}", round + 1, trial.programs[which], used.ending));
                said["hint"] = json!("only programs that do the same each time can be compared");
                return finish(said, rows(&trials), &folder);
            }
            trials[which].push(used);
        }
        for which in order {
            if let Some(path) = &empties[which] {
                starts[which].push(start(path, &[], &Output::Nowhere, round)?.0);
            }
        }
    }

    type Of = fn(&Used) -> Option<f64>;
    let metrics: [(&str, f64, Of); 7] = [
        ("elapsed_ms", trial.threshold, |used| used.elapsed.map(|n| n as f64 / 1e6)),
        ("cpu_ms", trial.threshold, |used| Some((used.user + used.system) as f64 / 1e6)),
        ("cycles", trial.threshold, |used| used.cycles.map(|n| n as f64)),
        ("instructions", INSTRUCTIONS, |used| used.instructions.map(|n| n as f64)),
        ("page_faults", trial.threshold, |used| Some(used.faults[0] as f64)),
        ("peak_resident_bytes", trial.threshold, |used| Some(used.resident as f64)),
        ("peak_footprint_bytes", trial.threshold, |used| used.footprint.map(|n| n as f64)),
    ];
    // Next to a large program, a small one counts with the most that it can have had.
    let all_small = trials.iter().flatten().all(|used| used.small);
    let mut small = all_small;
    let mut results: Vec<Value> = Vec::new();
    for (metric, threshold, of) in metrics.into_iter().filter(|(metric, ..)| !(all_small && *metric == "peak_resident_bytes")) {
        let [a, b] = [0, 1].map(|which| trials[which].iter().filter_map(of).collect::<Vec<f64>>());
        if rounds > 0 && a.len() == rounds && b.len() == rounds {
            let mut result = judge_rounds(&a, &b, threshold);
            result["metric"] = json!(metric);
            // If that is as much as the other one needs, nobody knows how much less it was.
            if metric == "peak_resident_bytes" && result["verdict"] == "unchanged" && trials.iter().any(|trials| trials.iter().all(|used| used.small)) {
                small = true;
                continue;
            }
            results.push(result);
        }
    }
    let sum = |of: fn(&Used) -> u64| trials.iter().flatten().map(of).sum::<u64>();
    let busy = sum(|used| used.queued.unwrap_or(0)) * 10 > sum(|used| used.elapsed.unwrap_or(0));
    // On a busy computer, the time is mostly that of others.
    let decided = results.iter().take(2).skip(busy as usize).find(|result| result["verdict"] != "inconclusive");
    said["verdict"] = decided.map_or(json!("inconclusive"), |result| result["verdict"].clone());
    said["decided_by"] = decided.map_or(Value::Null, |result| result["metric"].clone());
    let mut spots = Vec::new();
    if rounds > 0 {
        said["parts"] = cause::parts(&trials, &starts);
    }
    if !same {
        (said["verdict"], said["exits"]) = (json!("not-comparable"), json!(exits));
        let how = different.map_or("the programs end differently".into(), |line| format!("the programs print something else from line {line} on"));
        spots.push(json!({ "what": "different-result", "fact": format!("{how}; one of them is wrong, or they do different work") }));
    } else if let Some(changes) = &changes {
        if same_code {
            said["verdict"] = json!("unchanged");
            said["cause"] = cause::of_code(changes, is_one);
        } else if rounds > 0 && asks_why {
            counts(programs, trial, &folder).into_iter().for_each(|counts| said["counts"] = counts);
            let evidence = Evidence { changes, results: &results, parts: &said["parts"], verdict: said["verdict"].as_str().unwrap_or_default(), busy };
            let hot = evidence.asks_where().then(|| hot(trial)).flatten();
            let (what, verdict) = cause::find(&evidence, hot.as_deref());
            (said["cause"], said["verdict"]) = (what, json!(verdict));
        }
    }
    if is_one {
        if rounds == 0 && same {
            said["verdict"] = json!("unchanged");
        }
        spots.push(json!({ "what": "same-program", "fact": "both are the same code; a change that should be between them is not in there" }));
    }
    if small && rounds > 0 {
        spots.push(json!({ "what": "small-program", "fact": SMALL }));
    }
    if rounds > 0 && programs.iter().any(|program| program.made().is_none()) {
        spots.push(json!({ "what": "one-layout", "fact": "an executable has its code at one place, which alone can change the time by some percent; with .amy files, each round has another place" }));
    }
    if rounds > 0 && !results.iter().any(|result| result["metric"] == "instructions") {
        spots.push(json!({ "what": "no-counters", "fact": "this computer does not count instructions and cycles, so a small change of the work is not seen; see `code`" }));
    }
    if said["verdict"] == "regressed" {
        said["status"] = json!("regressed");
    }
    if busy {
        spots.push(json!({ "what": "busy-computer", "fact": "the programs often had to wait for a processor, so only cpu_ms, cycles and instructions count, and not elapsed_ms" }));
    }
    // A change that only helps from the second run on, because it keeps something, shows here.
    said["first_run_ms"] = json!(first);
    said["runs_each"] = json!(rounds);
    said["threshold"] = json!(trial.threshold);
    said["same_result"] = json!(same);
    said["metrics"] = json!(results);
    said["blind_spots"] = json!(spots);
    said["rule"] = json!("improved or regressed: the 95 % interval of the change, from the ratios of all rounds, is on one side of 0 and the change is at least the threshold, which is 0.1 % for instructions. unchanged: all of the interval is within the threshold, or no code that matters changed, see `cause`. Otherwise inconclusive; take more runs once, not again and again until it fits");
    finish(said, rows(&trials), &folder)
}

/// Does all jobs, some at the same time.
fn together<T: Copy + Sync>(jobs: &[T], work: impl Fn(T) -> Result<(), Failure> + Sync) -> Result<(), Failure> {
    let next = AtomicUsize::new(0);
    let one = || std::iter::from_fn(|| jobs.get(next.fetch_add(1, Relaxed))).try_for_each(|job| work(*job));
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..LINKERS.min(jobs.len())).map(|_| scope.spawn(one)).collect();
        workers.into_iter().try_for_each(|worker| worker.join().expect("it does not panic"))
    })
}

/// What both ask the system for, from one more run of each that counts it. `None` if one cannot be counted.
fn counts(programs: [&Program; 2], trial: &Trial, folder: &Path) -> Option<Value> {
    let count = |which: usize| -> Option<Raw> {
        let path = folder.join(format!("{}count", NAMES[which]));
        programs[which].made()?.count(&path).ok().filter(|counts| *counts)?;
        let raw = folder.join(format!("{}raw", NAMES[which]));
        let mut command = Command::new(&path);
        command.args(trial.args).stdin(trial.input.open().ok()?).env("AMY_PROFILE", &raw).env("AMY_PROFILE_RATE", (64 << 10).to_string());
        let (_, timed_out, _) = watch(&mut command, trial.limit, &Output::Nowhere, None).ok()?;
        let read = std::fs::read(&raw).ok().and_then(|bytes| Raw::read(&bytes));
        let _ = std::fs::remove_file(raw);
        read.filter(|raw| !timed_out && raw.end.is_some())
    };
    let [a, b] = [count(0)?, count(1)?];
    let both = |of: &dyn Fn(&Raw) -> u64| json!([whole(of(&a)), whole(of(&b))]);
    let sum = |of: fn(&super::raw::Thread) -> u64| both(&|raw| raw.threads.iter().map(of).sum());
    Some(json!({ "allocations": sum(|t| t.allocations), "reallocations": sum(|t| t.reallocations), "allocated_bytes": sum(|t| t.allocated), "copies": sum(|t| t.copies), "copied_bytes": sum(|t| t.copied), "peak_live_bytes": both(&|raw| raw.peak) }))
}

/// Which functions of the machine code the new program spends its time in, and which of the source are in there.
fn hot(trial: &Trial) -> Option<Vec<super::recording::Holder>> {
    let program = trial.programs[1];
    let built = collect::build(program, Collect::Time).ok()?;
    let raw = report::output(&store::create(program).ok()?.1);
    let Output::File(raw, _) = raw else { return None };
    let ran = collect::run(&built, trial.args, Collect::Time, trial.limit, trial.input, &Output::Nowhere, &raw).ok()?;
    let _ = raw.parent().map(std::fs::remove_dir);
    let file = std::fs::read(built.described()).ok()?;
    let linked = built.linked().and_then(|path| std::fs::read(path).ok());
    let linked = linked.as_ref().and_then(|bytes| Image::read(bytes));
    let image = Image::read(&file)?;
    let places = Places::read(&image)?;
    Some(holders(&ran.raw?, &image, linked.as_ref(), &places))
}

fn finish(said: Value, trials: Vec<Value>, folder: &Path) -> Result<(Recording, Value), Failure> {
    // All executables that were made for this.
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let _ = std::fs::remove_file(entry.path());
    }
    let mut info = said.clone();
    info["trials"] = json!(trials);
    info["identity"] = json!({ "compiler": report::compiler(), "clang": report::clang(), "system": std::env::consts::OS, "processor": std::env::consts::ARCH });
    let metrics: Map<String, Value> = said["metrics"].as_array().into_iter().flatten().map(|row| (row["metric"].as_str().unwrap_or_default().to_string(), row["b"].clone())).collect();
    (info["compared"], info["metrics"], info["program"]) = (said["metrics"].clone(), json!(metrics), said["b"].clone());
    let recording = Recording { info, frames: Vec::new(), stacks: Vec::new() };
    store::save(folder, &recording)?;
    Ok((recording, said))
}

/// The first line in which two files differ, counted from 1.
fn first_difference(paths: &[PathBuf; 2]) -> Option<usize> {
    let mut files = paths.each_ref().map(|path| File::open(path).ok().map(BufReader::new));
    for line in 1.. {
        let [a, b] = files.each_mut().map(|file| {
            let mut text = Vec::new();
            let _ = file.as_mut().map(|file| file.read_until(b'\n', &mut text));
            text
        });
        if a != b {
            return Some(line);
        }
        if a.is_empty() {
            break;
        }
    }
    None
}

fn rows(trials: &[Vec<Used>; 2]) -> Vec<Value> {
    let mut rows = Vec::new();
    for (which, trials) in trials.iter().enumerate() {
        for used in trials {
            rows.push(json!({
                "id": format!("tr{}", rows.len() + 1), "of": NAMES[which], "elapsed_ms": used.elapsed.map(ms), "cpu_ms": ms(used.user + used.system), "cycles": used.cycles.map(whole),
                "instructions": used.instructions.map(whole), "peak_resident_bytes": (!used.small).then(|| whole(used.resident)), "queued_ms": used.queued.map(ms),
                "fast_core_share": used.fast_share.map(rounded), "page_faults": used.faults[0], "involuntary_switches": used.switches[1],
            }));
        }
    }
    rows
}

/// Compares numbers that belong together in pairs, one of each program in every round, and of which small ones are good. The
/// change is the median of the averages of any two rounds (Hodges and Lehmann), and its interval the one that belongs to
/// the test of Wilcoxon. What slows down one whole round does not count this way, and neither do a few bad rounds.
fn judge_rounds(a: &[f64], b: &[f64], threshold: f64) -> Value {
    let ratio = |(a, b): (&f64, &f64)| if a == b { 0.0 } else { (b.max(1e-9) / a.max(1e-9)).ln() };
    let rounds: Vec<f64> = a.iter().zip(b).map(ratio).collect();
    let mut averages: Vec<f64> = rounds.iter().enumerate().flat_map(|(i, one)| rounds[i..].iter().map(move |other| (one + other) / 2.0)).collect();
    averages.sort_by(f64::total_cmp);
    let n = rounds.len() as f64;
    let outside = (n * (n + 1.0) / 4.0 - 1.96 * (n * (n + 1.0) * (2.0 * n + 1.0) / 24.0).sqrt()).floor().max(0.0) as usize;
    let change = [averages[outside], median(&averages), averages[averages.len() - 1 - outside]].map(f64::exp_m1);
    let [mut a, mut b] = [a.to_vec(), b.to_vec()];
    [&mut a, &mut b].into_iter().for_each(|side| side.sort_by(f64::total_cmp));
    judged(&a, &b, change, threshold)
}

/// Compares two groups of numbers of which small ones are good. By their order only, since times are not distributed
/// normally: the change is the median of all differences between the groups (Hodges and Lehmann), and its interval
/// is the one that belongs to the test of Mann and Whitney.
pub fn judge(mut a: Vec<f64>, mut b: Vec<f64>, threshold: f64) -> Value {
    a.sort_by(f64::total_cmp);
    b.sort_by(f64::total_cmp);
    let mut differences: Vec<f64> = b.iter().flat_map(|b| a.iter().map(move |a| b - a)).collect();
    differences.sort_by(f64::total_cmp);
    let (n, m) = (a.len() as f64, b.len() as f64);
    let base = median(&a);
    let outside = (n * m / 2.0 - 1.96 * (n * m * (n + m + 1.0) / 12.0).sqrt()).floor().max(0.0) as usize;
    let part = |difference: f64| if base == 0.0 { 0.0 } else { difference / base };
    judged(&a, &b, [differences[outside], median(&differences), differences[differences.len() - 1 - outside]].map(part), threshold)
}

/// What a change means, with its interval around it. Both groups are in order.
fn judged(a: &[f64], b: &[f64], [low, middle, high]: [f64; 3], threshold: f64) -> Value {
    let verdict = if low > -threshold && high < threshold {
        "unchanged"
    } else if high < 0.0 && middle <= -threshold {
        "improved"
    } else if low > 0.0 && middle >= threshold {
        "regressed"
    } else {
        "inconclusive"
    };
    let number = |n: f64| if n >= 1e6 { json!(n.round() as u64) } else { json!((n * 1e3).round() / 1e3) };
    let quartiles = |sorted: &[f64]| [sorted[sorted.len() / 4], sorted[sorted.len() - 1 - sorted.len() / 4]].map(number);
    json!({ "a": number(median(a)), "b": number(median(b)), "a_quartiles": quartiles(a), "b_quartiles": quartiles(b), "change": rounded(middle), "change_95": [rounded(low), rounded(high)], "verdict": verdict })
}

/// Of numbers that are in order, and at least one.
pub fn median(sorted: &[f64]) -> f64 {
    (sorted[(sorted.len() - 1) / 2] + sorted[sorted.len() / 2]) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 15 numbers around `middle` that are at most `spread` away.
    fn around(middle: f64, spread: f64) -> Vec<f64> {
        (0..15).map(|i| middle + spread * (f64::from((i * 7) % 15) / 7.0 - 1.0)).collect()
    }

    #[test]
    fn only_clear_changes_count() {
        let verdict = |a, b| judge(a, b, 0.02)["verdict"].as_str().unwrap().to_string();
        assert_eq!(verdict(around(100.0, 1.0), around(90.0, 1.0)), "improved");
        assert_eq!(verdict(around(100.0, 1.0), around(110.0, 1.0)), "regressed");
        assert_eq!(verdict(around(100.0, 0.5), around(100.2, 0.5)), "unchanged");
        // The same change, lost in noise.
        assert_eq!(verdict(around(100.0, 40.0), around(97.0, 40.0)), "inconclusive");
        // Certain, but too small to matter.
        assert_eq!(verdict(around(100.0, 0.1), around(101.0, 0.1)), "unchanged");
        assert_eq!(judge(vec![0.0; 3], vec![0.0; 3], 0.02)["verdict"], "unchanged");
    }

    #[test]
    fn rounds_belong_together() {
        let verdict = |a: &[f64], b: &[f64], threshold| judge_rounds(a, b, threshold)["verdict"].as_str().unwrap().to_string();
        // The computer got slower and slower, by much more than the change.
        let drift: Vec<f64> = (0..15).map(|i| 100.0 * 1.1f64.powi(i)).collect();
        let times = |ratio: f64| drift.iter().map(|n| n * ratio).collect::<Vec<f64>>();
        assert_eq!([times(1.05), times(0.95), times(1.0)].map(|b| verdict(&drift, &b, 0.02)), ["regressed", "improved", "unchanged"]);
        assert_eq!(judge(drift.clone(), times(1.05), 0.02)["verdict"], "inconclusive");
        // A third of the rounds met a busy computer.
        let busy: Vec<f64> = (0..15).map(|i| if i % 3 == 0 { 200.0 } else { 100.0 }).collect();
        assert!(["unchanged", "inconclusive"].contains(&&*verdict(&[100.0; 15], &busy, 0.02)));
        // Instructions, of which a thousandth is much.
        assert_eq!(verdict(&around(1e8, 1e4), &around(1.002e8, 1e4), 0.001), "regressed");
        assert_eq!(verdict(&[0.0; 5], &[0.0; 5], 0.02), "unchanged");
    }

    #[test]
    fn medians_and_changes() {
        assert_eq!((median(&[1.0, 2.0, 9.0]), median(&[1.0, 2.0, 4.0, 9.0])), (2.0, 3.0));
        let judged = judge(around(100.0, 1.0), around(90.0, 1.0), 0.02);
        assert_eq!((judged["a"].as_f64(), judged["b"].as_f64(), judged["change"].as_f64()), (Some(100.0), Some(90.0), Some(-0.1)));
    }
}
