//! Runs a program many times, for problems that come and go. Says how much the runs differ, and keeps three things: the
//! worst run, one like most, and what was seen in all of them together.
use super::collect::{self, Built, Collect, Input, Output};
use super::compare::median;
use super::diff::number;
use super::help::EXACT;
use super::recording::{Recording, Sum, whole};
use super::report::{self, Run};
use super::tables::rounded;
use super::{Failure, store, system};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

/// A run is slow if it took this many times as long as the median, and at least this many milliseconds more.
const SLOW: (f64, f64) = (1.5, 1.0);

/// Says nothing that the length of the run does not.
const DULL: &[&str] = &["elapsed_ms", "samples", "startup_ms", "profiler_cpu_ms", "cycles", "instructions"];

/// What `repeated.shown` says of the recording that has the numbers of all runs together.
pub const SUM: &str = "all runs, added up";

/// Metrics that are no amounts, so that their sum means nothing.
const RATIOS: &[&str] = &["parallelism", "fast_core_share"];

/// Gives back the worst run, for `store::save` in `folder`, and keeps the others itself.
pub fn repeat(built: &Built, run: &Run, folder: &Path, times: usize) -> Result<Recording, Failure> {
    let tool = |e: std::io::Error| Failure::tool(format!("cannot keep the runs in {}: {e}", folder.display()));
    let (last, printed) = (folder.join("printed"), folder.join(store::OUTPUT));
    let output = if matches!(run.output, Output::File(..)) { Output::File(last.clone(), true) } else { Output::Nowhere };
    let kept = |number: usize| folder.join(number.to_string());
    let (mut trials, mut sum, mut outputs) = (Vec::new(), Sum::default(), HashSet::new());
    // One that ended badly is worse than any that took long.
    let (mut worst, mut worst_rank) = (0, (false, -1.0));
    let mut ended_well = Vec::new();
    for number in 0..times {
        let ran = collect::run(built, run.args, run.collect, run.limit, Input::Shared, &output, &folder.join("raw"))?;
        let recording = report::recording(&Run { output: &output, ..*run }, built, &ran)?;
        let failed = !["ok", "partial"].iter().any(|status| recording.info["status"] == *status);
        let elapsed = recording.info["metrics"]["elapsed_ms"].as_f64().unwrap_or(0.0);
        if (failed, elapsed) > worst_rank {
            (worst, worst_rank) = (number, (failed, elapsed));
            if last.exists() {
                fs::rename(&last, &printed).map_err(tool)?;
            }
        }
        if !failed {
            ended_well.push((elapsed, number));
        }
        outputs.insert(recording.info["identity"]["output"].to_string());
        let mut trial = json!({ "id": format!("tr{}", number + 1), "ended": ended(&recording.info) });
        trial.as_object_mut().expect("made as one").extend(recording.info["metrics"].as_object().cloned().unwrap_or_default());
        trials.push(trial);
        recording.stacks.iter().for_each(|row| sum.add(row.frames.iter().map(|frame| recording.frames[*frame].clone()), &row.cost));
        // The next can be the worst, and there can be many, so they wait in files.
        fs::write(kept(number), recording.to_json().to_string()).map_err(tool)?;
        if ran.timed_out || system::asked_to_end().is_some() {
            break;
        }
    }
    let _ = fs::remove_file(&last);
    let again = |number: usize| fs::read(kept(number)).ok().and_then(|text| Recording::from_json(serde_json::from_slice(&text).ok()?)).ok_or_else(|| Failure::tool("cannot read a run again that was just written"));

    let mut endings: BTreeMap<&str, usize> = BTreeMap::new();
    trials.iter().filter_map(|trial| trial["ended"].as_str()).for_each(|ending| *endings.entry(ending).or_default() += 1);
    let mut said = json!({ "runs": trials.len(), "asked_for": times, "elapsed_ms": spread(&trials, "elapsed_ms"), "cpu_ms": spread(&trials, "cpu_ms") });
    if endings.len() > 1 {
        said["ended"] = json!(endings);
    }
    if outputs.len() > 1 {
        said["different_outputs"] = json!(outputs.len());
    }
    let keep = |mut recording: Recording, what: &str, said: &Value| -> Result<String, Failure> {
        let (name, folder) = store::create(run.program)?;
        recording.info["run"] = json!(name);
        // Only the output of the worst is there.
        recording.info["target"].as_object_mut().map(|target| target.remove("stdout"));
        recording.info["repeated"] = said.clone();
        recording.info["repeated"]["shown"] = json!(what);
        store::save(&folder, &recording)?;
        Ok(name)
    };
    let mut recording = again(worst)?;
    ended_well.retain(|(_, number)| *number != worst);
    ended_well.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, number)) = ended_well.get(ended_well.len().saturating_sub(1) / 2) {
        said["typical"] = json!(keep(again(*number)?, "one with a time like most", &said)?);
    }
    if run.collect == Collect::Time && trials.len() > 1 {
        let (frames, stacks) = sum.finish();
        let mut info = recording.info.clone();
        (info["metrics"], info["threads"]) = (added(&trials), json!([]));
        info["blind_spots"] = json!([{ "what": "added-up", "fact": "sums over all runs, but peaks and threads are those of the largest run, and parallelism and fast_core_share medians" }]);
        (info["status"], info["target"]) = (json!("ok"), json!({}));
        info.as_object_mut().map(|info| info.remove("timeline"));
        said["all"] = json!(keep(Recording { info, frames, stacks }, SUM, &said)?);
    }
    (0..trials.len()).for_each(|number| drop(fs::remove_file(kept(number))));
    said["shown"] = json!(if worst_rank.0 { "one that ended badly" } else { "the slowest" });
    if !recording.info["target"]["stdout"].is_null() {
        recording.info["target"]["stdout"]["path"] = json!(printed);
    }
    if let Some(finding) = unsteady(&trials, worst) {
        recording.info["unsteady"] = finding;
    }
    (recording.info["repeated"], recording.info["trials"]) = (said, json!(trials));
    Ok(recording)
}

fn ended(info: &Value) -> String {
    let target = &info["target"];
    match (info["status"].as_str(), &target["signal"]) {
        (Some("timeout"), _) => "timeout".into(),
        (_, Value::String(signal)) => signal.clone(),
        _ => format!("exit {}", target["exit"]),
    }
}

/// What a metric was in each run, the smallest first.
fn sorted(trials: &[Value], metric: &str) -> Vec<f64> {
    let mut all: Vec<f64> = trials.iter().filter_map(|trial| number(&trial[metric])).collect();
    all.sort_by(f64::total_cmp);
    all
}

fn spread(trials: &[Value], metric: &str) -> Value {
    let all = sorted(trials, metric);
    let (Some(least), Some(most)) = (all.first(), all.last()) else { return Value::Null };
    json!({ "least": least, "quartiles": [all[all.len() / 4], all[all.len() - 1 - all.len() / 4]], "median": rounded(median(&all)), "most": most })
}

/// The metrics of all runs as those of one.
fn added(trials: &[Value]) -> Value {
    let names = trials.iter().filter_map(Value::as_object).flat_map(|trial| trial.iter()).filter(|(_, value)| number(value).is_some()).map(|(name, _)| name);
    names.collect::<HashSet<_>>().into_iter().map(|name| {
        let all = sorted(trials, name);
        let one = if name.starts_with("peak_") || name == "threads" {
            all.last().copied().unwrap_or(0.0)
        } else if RATIOS.contains(&&**name) {
            median(&all)
        } else {
            all.iter().sum()
        };
        (name.clone(), if name.ends_with("_ms") || RATIOS.contains(&&**name) { json!(rounded(one)) } else { whole(one as u64) })
    }).collect::<Map<_, _>>().into()
}

/// The finding that the worst run is not like the others, if so, with the numbers that differ the most.
fn unsteady(trials: &[Value], worst: usize) -> Option<Value> {
    let of = |metric: &str| Some((median(&Some(sorted(trials, metric)).filter(|all| !all.is_empty())?), number(&trials[worst][metric])?));
    let (usual, longest) = of("elapsed_ms")?;
    let is_slow = |elapsed: f64| elapsed > SLOW.0 * usual && elapsed - usual >= SLOW.1;
    if !is_slow(longest) {
        return None;
    }
    let slow = sorted(trials, "elapsed_ms").into_iter().filter(|elapsed| is_slow(*elapsed)).count();
    let mut differs: Vec<(f64, &String, [f64; 2])> = trials[worst].as_object()?.keys().filter(|name| !DULL.contains(&&***name)).filter_map(|name| {
        let (usual, here) = of(name)?;
        // Less than this is not a reason for anything.
        let least = if name.ends_with("_ms") { SLOW.1 } else if name.ends_with("_bytes") { 65536.0 } else { 100.0 };
        ((here - usual).abs() >= least).then(|| ((here.max(1.0) / usual.max(1.0)).ln().abs(), name, [usual, here]))
    }).collect();
    differs.sort_by(|a, b| b.0.total_cmp(&a.0));
    let differs: Map<String, Value> = differs.into_iter().take(5).map(|(_, name, [usual, here])| (name.clone(), json!({ "median": rounded(usual), "here": here }))).collect();
    Some(json!({
        "kind": "unsteady", "metric": "elapsed_ms", "value": longest, "of": "the median", "ratio": rounded(longest / usual), "method": EXACT,
        "fact": format!("{slow} of {} runs took more than {} times the median of {} ms", trials.len(), SLOW.0, rounded(usual)),
        "differs": differs, "evidence": [format!("tr{}", worst + 1)],
        "hypothesis": "threads met in another order, or something was cached in the others",
        "or": "the computer was busy: then queued_ms or involuntary_switches differ, and hardly anything else",
        "check": "`diff` of the typical run and this one says which functions did more; `--focus trials` has all runs",
    }))
}
