//! Compares two recordings. Times in them are those of observed programs, so this says where something changed; whether
//! a program got faster is for `compare.rs` to say.
use super::help::SCHEMA;
use super::recording::Recording;
use super::repeat::SUM;
use super::tables::rounded;
use super::{Failure, show, store};
use amy_codegen::debug::STANDARD;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

/// Metrics that should be low, with the change that counts: as a part of the base, and at least this much.
const JUDGED: &[(&str, f64, f64)] = &[
    ("allocations", 0.01, 100.0),
    ("allocated_bytes", 0.01, 65536.0),
    ("reallocations", 0.01, 100.0),
    ("peak_live_bytes", 0.05, 65536.0),
    ("live_at_exit_bytes", 0.01, 1.0),
    ("copies", 0.01, 100.0),
    ("copied_bytes", 0.01, 65536.0),
    ("moved_bytes", 0.05, 65536.0),
    ("reads", 0.01, 10.0),
    ("writes", 0.01, 10.0),
    ("lock_waits", 0.1, 100.0),
    ("runs", 0.01, 100.0),
    ("ir_bytes", 0.01, 1000.0),
    ("executable_bytes", 0.01, 4096.0),
    ("checked_functions", 0.01, 10.0),
];
/// Of these, one more is worse, if every one was recorded and the program had one thread: then only the program and what
/// it reads decide how many there are. Times never get here.
const COUNTED: &[&str] = &["allocations", "allocated_bytes", "reallocations", "peak_live_bytes", "live_at_exit_bytes", "copies", "copied_bytes"];
/// Times count only where watching costs little: these for builds and for runs that were sampled.
const JUDGED_BUILD: (&str, f64, f64) = ("elapsed_ms", 0.1, 10.0);
const JUDGED_TIME: (&str, f64, f64) = ("cpu_ms", 0.1, 5.0);

pub fn diff(base: &str, candidate: &str, limit: usize) -> Result<Value, Failure> {
    let (a, b) = (store::load_or_read(base)?, store::load_or_read(candidate)?);
    let mut said = json!({ "schema": SCHEMA, "kind": "diff", "status": "ok", "base": a.info["run"], "candidate": b.info["run"] });
    for what in ["kind", "collect"] {
        if a.info[what] != b.info[what] {
            said["status"] = json!("incompatible");
            said["message"] = json!(format!("{what} is {} for the base and {} for the candidate", a.info[what], b.info[what]));
            said["hint"] = json!("record both in the same way");
            return Ok(said);
        }
    }
    let identity = |name: &str| (&a.info["identity"][name], &b.info["identity"][name]);
    let different: Vec<&str> = ["source", "compiler", "clang", "system", "processor", "arguments", "output"].into_iter().filter(|name| identity(name).0 != identity(name).1).collect();
    let mut reasons: Vec<String> = [("arguments", "they had other arguments"), ("output", "they printed something else"), ("system", "they ran on other systems"), ("processor", "they ran on other processors")]
        .into_iter().filter(|(name, _)| different.contains(name)).map(|(_, why)| why.into()).collect();
    for (which, recording) in [("base", &a), ("candidate", &b)] {
        if ["timeout", "killed", "partial"].iter().any(|status| recording.info["status"] == *status) {
            reasons.push(format!("the {which} is not complete: {}", recording.info["status"].as_str().unwrap_or_default()));
        }
    }
    if a.info["target"]["exit"] != b.info["target"]["exit"] || a.info["target"]["signal"] != b.info["target"]["signal"] {
        reasons.push("they ended differently".into());
    }
    // Input that nobody named, such as a file, shows in how much was read.
    if a.info["metrics"]["read_bytes"] != b.info["metrics"]["read_bytes"] {
        reasons.push("they read a different number of bytes".into());
    }
    if runs_in(&a) != runs_in(&b) {
        reasons.push("they are of a different number of runs".into());
    }
    let (mut better, mut worse, mut metrics) = (Vec::new(), Vec::new(), Vec::new());
    let time = if a.info["kind"] == "build" { Some(&JUDGED_BUILD) } else { (a.info["collect"] == "time").then_some(&JUDGED_TIME) };
    // Whoever sees one allocation in many only estimates what is held at a time.
    let estimated = |name: &str| !is_counted(&a) && ["peak_live_bytes", "live_at_exit_bytes"].contains(&name);
    let is_exact = [&a, &b].iter().all(|recording| is_counted(recording) && recording.info["metrics"]["threads"] == 1);
    let judged = |name: &str| JUDGED.iter().chain(time).find(|(judged, ..)| *judged == name && !estimated(name));
    for (name, x) in a.info["metrics"].as_object().into_iter().flatten().chain([(&"runs".to_string(), &runs(&a))]) {
        let y = if name == "runs" { runs(&b) } else { b.info["metrics"][name].clone() };
        let (Some(before), Some(after)) = (number(x), number(&y)) else { continue };
        if before == after {
            continue;
        }
        if let Some((_, part, least)) = judged(name)
            && (is_exact && COUNTED.contains(&&**name) || (after - before).abs() >= least.max(part * before))
        {
            if after < before { &mut better } else { &mut worse }.push(name.clone());
        }
        let mut row = changed(before, after);
        row["metric"] = json!(name);
        metrics.push(row);
    }
    metrics.sort_by_key(|row| !better.iter().chain(&worse).any(|name| row["metric"] == **name));
    said["different"] = json!(different);
    said["metrics"] = json!(metrics);
    said["improved"] = json!(better);
    said["worse"] = json!(worse);
    said["verdict"] = json!(match (better.is_empty(), worse.is_empty()) {
        _ if !reasons.is_empty() => "not-comparable",
        (true, true) => "unchanged",
        (false, true) => "improved",
        (true, false) => "regressed",
        (false, false) => "mixed",
    });
    said["judged"] = json!(if is_exact { "exactly" } else { "roughly" });
    if !reasons.is_empty() {
        said["status"] = json!("incompatible");
        said["message"] = json!(reasons.join("; "));
        said["hint"] = json!("record both with the same arguments, input and settings, on the same kind of computer");
        said["not_comparable_because"] = json!(reasons);
    } else if !worse.is_empty() {
        said["status"] = json!("regressed");
    }
    rows(&a, &b, limit, &mut said);
    said["proof"] = json!("times here are from observed runs; `compare` measures ordinary builds");
    Ok(said)
}

/// A number as it is in a report, where large ones are text.
pub fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.parse().ok())
}

/// How often the program ran for the numbers of a recording. Of `--repeat`, one has the sum of all runs.
/// Whether each allocation and copy was noted.
fn is_counted(recording: &Recording) -> bool {
    recording.info["collect"].as_str().is_some_and(|name| ["memory", "waste"].contains(&name))
}

fn runs_in(recording: &Recording) -> Value {
    let repeated = &recording.info["repeated"];
    if repeated["shown"] == SUM { repeated["runs"].clone() } else { json!(1) }
}

fn runs(recording: &Recording) -> Value {
    let rows = recording.info["counts"].as_array().filter(|rows| !rows.is_empty());
    rows.map_or(Value::Null, |rows| json!(rows.iter().filter_map(|row| number(&row["runs"])).sum::<f64>()))
}

/// Nothing is a number of times as large as 0, so then `ratio` is null and `from_zero` says why.
fn changed(before: f64, after: f64) -> Value {
    let whole = |n: f64| if n.fract() == 0.0 && n.abs() < 9e15 { json!(n as i64) } else { json!((n * 1e3).round() / 1e3) };
    let mut row = json!({ "base": whole(before), "candidate": whole(after), "delta": whole(after - before) });
    row["ratio"] = if before == 0.0 { Value::Null } else { json!(rounded(after / before)) };
    if before == 0.0 {
        row["from_zero"] = json!(true);
    }
    row
}

/// The name that a file of the program `from` has as a part of `to`: a program and a changed copy of it have other names
/// or are in other folders, but their functions are the same.
fn counterpart(file: &str, from: &str, to: &str) -> String {
    if file == from {
        return to.into();
    }
    let (Some(old), Some(new)) = (Path::new(from).parent(), Path::new(to).parent()) else { return file.into() };
    if old == new || !file.ends_with(".amy") || file.starts_with(STANDARD) {
        return file.into();
    }
    Path::new(file).strip_prefix(old).map_or(file.into(), |rest| new.join(rest).display().to_string())
}

/// What the cost went to, matched by names that stay the same between runs.
fn rows(a: &Recording, b: &Recording, limit: usize, said: &mut Value) {
    let (table, metric) = match (a.info["kind"].as_str(), a.info["collect"].as_str()) {
        (Some("build"), _) => ("phases", "self_ms"),
        (_, Some("counts")) => ("counts", "runs"),
        _ => ("operations", a.main_cost()),
    };
    // By key: the cost and the samples.
    let program = |recording: &Recording| amy_common::source::shown(Path::new(recording.info["program"].as_str().unwrap_or_default()));
    let (from, to) = (program(b), program(a));
    let by_key = |recording: &Recording| {
        let mut all: BTreeMap<String, [f64; 2]> = BTreeMap::new();
        for row in show::rows(recording, table) {
            let text = |name: &str| row[name].as_str().unwrap_or_default().to_string();
            let key = match table {
                "phases" => text("phase"),
                // Lines move with each edit, so all loops of a function are one.
                "counts" => format!("{}|{}|{}", text("what"), text("at").split(':').take_while(|part| part.parse::<u32>().is_err()).collect::<Vec<_>>().join(":"), text("function")),
                _ => text("key"),
            };
            let key = key.split('|').map(|part| counterpart(part, &from, &to)).collect::<Vec<_>>().join("|");
            let sums = all.entry(key).or_default();
            sums[0] += number(&row[metric]).unwrap_or(0.0);
            sums[1] += number(&row["samples"]).unwrap_or(0.0);
        }
        all
    };
    let (before, after) = (by_key(a), by_key(b));
    let mut rows = Vec::new();
    for key in before.keys().chain(after.keys().filter(|key| !before.contains_key(*key))) {
        let ([x, n], [y, m]) = (before.get(key).copied().unwrap_or_default(), after.get(key).copied().unwrap_or_default());
        if x == y {
            continue;
        }
        let mut row = changed(x, y);
        row["key"] = json!(key);
        row["in"] = json!(if !after.contains_key(key) { "base" } else if !before.contains_key(key) { "candidate" } else { "both" });
        if ["cpu_ms", "wrong_guesses", "load_misses"].contains(&metric) {
            // Two counts of samples that differ by less can be the same.
            row["beyond_sampling_noise"] = json!((n - m).abs() > 1.96 * (n + m).sqrt() && n + m >= 10.0);
        }
        rows.push(((x - y).abs(), row));
    }
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    let rows: Vec<Value> = rows.into_iter().map(|(_, row)| row).collect();
    // The same cost under another name is most likely the same code.
    let only = |side: &str| rows.iter().filter(|row| row["in"] == side).take(20).cloned().collect::<Vec<_>>();
    let mut renamed = Vec::new();
    for old in only("base") {
        let (cost, kind) = (number(&old["base"]).unwrap_or(0.0), |row: &Value| row["key"].as_str().and_then(|key| key.split('|').next()).map(String::from));
        for new in only("candidate") {
            let other = number(&new["candidate"]).unwrap_or(0.0);
            if kind(&old) == kind(&new) && (cost - other).abs() <= 0.25 * cost.max(other) {
                renamed.push(json!({ "base": old["key"], "candidate": new["key"] }));
            }
        }
    }
    renamed.truncate(5);
    said["rows_metric"] = json!(metric);
    said["total_rows"] = json!(rows.len());
    said["rows"] = rows.into_iter().take(limit).collect();
    if !renamed.is_empty() {
        said["maybe_renamed"] = json!(renamed);
    }
}
