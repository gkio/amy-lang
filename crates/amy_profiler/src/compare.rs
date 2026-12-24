//! Says whether one program is faster than another, by running both many times in turns without observing them.
use super::collect::{Input, Output, compiled, folder, watch};
use super::help::SCHEMA;
use super::recording::{Recording, ms, whole};
use super::system::{Ending, SMALL, Used, signal_name};
use super::tables::rounded;
use super::{Failure, Kind, report, store};
use amy_codegen::Mode;
use amy_driver::{cache, clang};
use serde_json::{Value, json};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub struct Trial<'a> {
    pub programs: [&'a str; 2],
    pub args: &'a [&'a str],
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

pub fn compare(trial: &Trial) -> Result<(Recording, Value), Failure> {
    let (name, folder) = store::create(trial.programs[1])?;
    let mut paths = Vec::new();
    for (program, name) in trial.programs.iter().zip(NAMES) {
        paths.push(executable(program, &folder.join(name))?);
    }
    let (paths, made_of): (Vec<PathBuf>, Vec<u64>) = paths.into_iter().unzip();
    let run = |which: usize, output: &Output| -> Result<(Used, bool), Failure> {
        let mut command = Command::new(&paths[which]);
        command.args(trial.args).stdin(trial.input.open()?);
        let (used, timed_out, _) = watch(&mut command, trial.limit, output, None)?;
        Ok((used, timed_out))
    };
    // The first start of a new program takes the system longer, so it does not count. It shows whether both do the same.
    let printed = NAMES.map(|name| folder.join(format!("{name}.stdout")));
    let mut said = json!({ "schema": SCHEMA, "kind": "compare", "run": name, "status": "ok", "a": trial.programs[0], "b": trial.programs[1] });
    let (mut endings, mut first) = (Vec::new(), Vec::new());
    for (which, path) in printed.iter().enumerate() {
        let (used, timed_out) = run(which, &Output::File(path.clone(), true))?;
        if timed_out || matches!(used.ending, Ending::Signal(_)) {
            said["status"] = json!(if timed_out { "timeout" } else { "killed" });
            said["message"] = json!(format!("{} did not come to its end: {}", trial.programs[which], if let Ending::Signal(signal) = used.ending { signal_name(signal) } else { "it took too long".into() }));
            said["hint"] = json!("nothing was compared");
            return finish(said, Vec::new(), &folder, &paths);
        }
        endings.push(used.ending);
        first.push(used.elapsed.map(ms));
    }
    let different = first_difference(&printed);
    printed.iter().for_each(|path| drop(std::fs::remove_file(path)));
    let same = different.is_none() && endings[0] == endings[1];
    let is_one = made_of[0] == made_of[1];
    let runs = if trial.early && (!same || is_one) { 0 } else { trial.runs };
    let mut trials: [Vec<Used>; 2] = Default::default();
    for round in 0..runs {
        // What warms up or slows down over time is the same for both this way.
        for which in if round % 2 == 0 { [0, 1] } else { [1, 0] } {
            let (used, timed_out) = run(which, &Output::Nowhere)?;
            if timed_out || used.ending != endings[which] {
                said["status"] = json!(if timed_out { "timeout" } else { "exited" });
                said["message"] = json!(format!("run {} of {} ended differently than the first: {:?}", round + 1, trial.programs[which], used.ending));
                said["hint"] = json!("only programs that do the same each time can be compared");
                return finish(said, rows(&trials), &folder, &paths);
            }
            trials[which].push(used);
        }
    }
    type Of = fn(&Used) -> Option<f64>;
    let metrics: [(&str, Of); 5] = [
        ("elapsed_ms", |used| used.elapsed.map(|n| n as f64 / 1e6)),
        ("cpu_ms", |used| Some((used.user + used.system) as f64 / 1e6)),
        ("cycles", |used| used.cycles.map(|n| n as f64)),
        ("instructions", |used| used.instructions.map(|n| n as f64)),
        ("peak_resident_bytes", |used| Some(used.resident as f64)),
    ];
    // Next to a large program, a small one counts with the most that it can have had.
    let small = trials.iter().flatten().all(|used| used.small);
    let mut results = Vec::new();
    for (metric, of) in metrics.into_iter().filter(|(metric, _)| !(small && *metric == "peak_resident_bytes")) {
        let [a, b] = [0, 1].map(|which| trials[which].iter().filter_map(of).collect::<Vec<f64>>());
        if runs > 0 && a.len() == runs && b.len() == runs {
            let mut result = judge(a, b, trial.threshold);
            result["metric"] = json!(metric);
            results.push(result);
        }
    }
    let decided = results.iter().take(2).find(|result| result["verdict"] != "inconclusive");
    said["verdict"] = decided.map_or(json!("inconclusive"), |result| result["verdict"].clone());
    said["decided_by"] = decided.map_or(Value::Null, |result| result["metric"].clone());
    let mut spots = Vec::new();
    if !same {
        said["verdict"] = json!("not-comparable");
        let how = different.map_or("the programs end differently".into(), |line| format!("the programs print something else from line {line} on"));
        spots.push(json!({ "what": "different-result", "fact": format!("{how}; one of them is wrong, or they do different work") }));
    }
    if is_one {
        if runs == 0 && same {
            said["verdict"] = json!("unchanged");
        }
        spots.push(json!({ "what": "same-program", "fact": "both are the same code; a change that should be between them is not in there" }));
    }
    if small && runs > 0 {
        spots.push(json!({ "what": "small-program", "fact": SMALL }));
    }
    if said["verdict"] == "regressed" {
        said["status"] = json!("regressed");
    }
    let sum = |of: fn(&Used) -> u64| trials.iter().flatten().map(of).sum::<u64>();
    if sum(|used| used.queued.unwrap_or(0)) * 10 > sum(|used| used.elapsed.unwrap_or(0)) {
        spots.push(json!({ "what": "busy-computer", "fact": "the programs often had to wait for a processor; cpu_ms, cycles and instructions are better than elapsed_ms here" }));
    }
    // A change that only helps from the second run on, because it keeps something, shows here.
    said["first_run_ms"] = json!(first);
    said["runs_each"] = json!(runs);
    said["threshold"] = json!(trial.threshold);
    said["same_result"] = json!(same);
    said["metrics"] = json!(results);
    said["blind_spots"] = json!(spots);
    said["rule"] = json!("improved or regressed: the 95 % interval of the change is on one side of 0 and the change is at least the threshold. unchanged: all of the interval is within the threshold. Otherwise inconclusive; take more runs once, not again and again until it fits");
    finish(said, rows(&trials), &folder, &paths)
}

fn finish(said: Value, trials: Vec<Value>, folder: &Path, paths: &[PathBuf]) -> Result<(Recording, Value), Failure> {
    for path in paths.iter().filter(|path| path.starts_with(folder)) {
        let _ = std::fs::remove_file(path);
    }
    let mut info = said.clone();
    info["trials"] = json!(trials);
    info["identity"] = json!({ "compiler": report::compiler(), "clang": report::clang(), "system": std::env::consts::OS, "processor": std::env::consts::ARCH });
    let metrics: serde_json::Map<String, Value> = said["metrics"].as_array().into_iter().flatten().map(|row| (row["metric"].as_str().unwrap_or_default().to_string(), row["b"].clone())).collect();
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

/// An `.amy` file is compiled the ordinary way. Everything else has to run by itself. Also tells different code apart.
fn executable(program: &str, place: &Path) -> Result<(PathBuf, u64), Failure> {
    let path = Path::new(program);
    if path.extension().is_none_or(|extension| extension != "amy") {
        // Without a folder, the system would look for a command of that name.
        let path = path.canonicalize().map_err(|e| Failure::usage(format!("cannot run {program}: {e}")))?;
        let bytes = std::fs::read(&path).map_err(|e| Failure::usage(format!("cannot read {program}: {e}")))?;
        return Ok((path, cache::hash(&bytes)));
    }
    let generated = amy_common::stack::on_big_stack(|| amy_driver::compile(amy_driver::Input::File(program), Mode::Fast, &mut Vec::new())).map_err(|report| Failure::new(Kind::Build, report))?;
    folder("runs")?;
    compiled(clang::start(&mut clang::command(Mode::Fast), place, &generated.libraries).map_err(Failure::tool)?, &generated.ir)?;
    Ok((place.into(), cache::hash(&generated.ir)))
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
    let [low, middle, high] = [differences[outside], median(&differences), differences[differences.len() - 1 - outside]].map(part);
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
    json!({ "a": number(base), "b": number(median(&b)), "a_quartiles": quartiles(&a), "b_quartiles": quartiles(&b), "change": rounded(middle), "change_95": [rounded(low), rounded(high)], "verdict": verdict })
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
    fn medians_and_changes() {
        assert_eq!((median(&[1.0, 2.0, 9.0]), median(&[1.0, 2.0, 4.0, 9.0])), (2.0, 3.0));
        let judged = judge(around(100.0, 1.0), around(90.0, 1.0), 0.02);
        assert_eq!((judged["a"].as_f64(), judged["b"].as_f64(), judged["change"].as_f64()), (Some(100.0), Some(90.0), Some(-0.1)));
    }
}
