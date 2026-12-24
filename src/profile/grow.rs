//! Says what grows faster than the input. One run cannot: what is a small part with little input can be all of it with
//! much. Two runs whose loops are counted exactly can, also on a busy computer.
use super::collect::{Collect, Input};
use super::diff::number;
use super::help::{DERIVED, SCHEMA};
use super::recording::{Recording, whole};
use super::tables::rounded;
use super::{Failure, record};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::Duration;

pub struct Sizes<'a> {
    pub program: &'a str,
    /// Of the run with little input, and of the one with much.
    pub args: [&'a [&'a str]; 2],
    pub inputs: [Input<'a>; 2],
    /// How much larger the second input is, if someone said so.
    pub times: Option<f64>,
    pub limit: Duration,
}

/// Work that grows with this power of the input is more than in proportion. Sorting stays below: from 1000 items to
/// 2000, `n log n` has a power of 1.14.
const STEEP: f64 = 1.3;
/// What happens less often than this does not matter yet, and a few more or less would look like growth.
const OFTEN: f64 = 1000.0;
/// Inputs that differ by less say nothing.
const LARGER: f64 = 1.1;
/// How many findings there are at most.
const FINDINGS: usize = 5;
/// Costs that no loop of the program shows.
const COSTS: [&str; 5] = ["allocations", "allocated_bytes", "reads", "read_bytes", "writes"];

/// Something that was counted in both runs.
struct Growth {
    small: f64,
    large: f64,
    power: f64,
    /// How often it would happen with ten times the large input.
    later: f64,
    row: Value,
}

pub fn grow(sizes: &Sizes, amy: &str) -> Result<Value, Failure> {
    let look = |i: usize| record(sizes.program, sizes.args[i], Collect::Counts, sizes.limit, sizes.inputs[i]);
    let runs = [look(0)?, look(1)?];
    let [small, large] = &runs;
    let mut said = json!({ "schema": SCHEMA, "kind": "grow", "status": "ok", "program": sizes.program, "small": small.info["run"], "large": large.info["run"] });
    for (which, run) in ["small", "large"].iter().zip(&runs) {
        let status = &run.info["status"];
        // One that always ends with the same exit status, such as `grep`, can do so here.
        if *status != "ok" && *status != "partial" && !(*status == "exited" && small.info["target"] == large.info["target"]) {
            said["status"] = status.clone();
            said["message"] = json!(format!("the run with the {which} input did not end well: {}", run.info["target"]));
            said["hint"] = json!("nothing was compared");
            return Ok(said);
        }
    }
    let metric = |run: &Recording, name: &str| number(&run.info["metrics"][name]).unwrap_or(0.0);
    let read = runs.each_ref().map(|run| metric(run, "read_bytes"));
    let times = match sizes.times {
        Some(times) => times,
        None if read[0] > 0.0 && read[1] / read[0] >= LARGER => read[1] / read[0],
        None => {
            let message = format!("the program read {} and {} bytes, which does not say how much larger the second input is", read[0], read[1]);
            return Err(Failure { hint: "say it with `--times N`, such as 2 for twice as many items".into(), ..Failure::usage(message) });
        }
    };
    let growth = |small: f64, large: f64, row: Value| {
        // What only happens with much input could grow in any way, so nothing is said about it.
        let power = if small > 0.0 && large > 0.0 { (large / small).ln() / times.ln() } else { 1.0 };
        Growth { small, large, power, later: large * 10f64.powf(power), row }
    };
    let before = by_place(small);
    let mut loops: Vec<Growth> = by_place(large).into_iter().map(|(place, (runs, row))| growth(before.get(&place).map_or(0.0, |(runs, _)| *runs), runs, row)).collect();
    loops.sort_by(|a, b| b.later.total_cmp(&a.later));
    // How the library does its part inside says nothing about the program, and changes with each version.
    let is_own = |g: &&Growth| g.row["layer"] == "application";
    let sum = |of: fn(&Growth) -> f64| loops.iter().filter(is_own).map(of).sum::<f64>().max(1.0);
    let (now, later) = (sum(|g| g.large), sum(|g| g.later));
    let is_steep = |g: &&Growth| g.power >= STEEP && g.large >= OFTEN;
    // A function of the library that grows no faster than a loop of the program is most likely what that loop calls.
    let (own, library): (Vec<&Growth>, Vec<&Growth>) = loops.iter().filter(is_steep).partition(is_own);
    let is_cause = |g: &&Growth| !own.iter().any(|own| own.power + 0.05 >= g.power);
    let steep: Vec<&Growth> = own.iter().copied().chain(library.into_iter().filter(is_cause)).collect();
    let finding = |g: &Growth, metric: &str| json!({ "kind": "superlinear", "metric": metric, "small": whole(g.small as u64), "value": whole(g.large as u64), "grew": rounded(g.large / g.small), "power": rounded(g.power), "method": DERIVED });
    let mut findings: Vec<Value> = steep.iter().map(|g| {
        let mut said = finding(g, "runs");
        (said["what"], said["evidence"]) = (g.row["what"].clone(), json!([g.row["id"]]));
        said["requested_by"] = json!({ "function": g.row["function"], "at": g.row["at"] });
        if is_own(g) {
            (said["of"], said["share"], said["share_at_10x"]) = (json!("runs of the program's own loops and functions"), json!(rounded(g.large / now)), json!(rounded(g.later / later)));
        }
        said["hypothesis"] = json!("it goes through everything for each item, such as a search in an array; a Map or sorted items need less");
        said["or"] = json!("the large input differs in more than its size, or the size is not what `input` says");
        said["check"] = json!("`show` the large run with --focus of the function: who calls it, and how often?");
        said
    }).collect();
    let costs: Vec<Growth> = COSTS.iter().map(|name| growth(metric(small, name), metric(large, name), json!(name))).filter(|g| g.large > 0.0).collect();
    findings.extend(costs.iter().filter(is_steep).map(|g| {
        let mut said = finding(g, g.row.as_str().unwrap_or_default());
        said["hypothesis"] = json!("something that grows is copied or read as a whole again and again");
        said["or"] = json!("the large input differs in more than its size, or the size is not what `input` says");
        said["check"] = json!("`run --collect memory` with the large input says which line asks for it");
        said
    }));
    let found = findings.len();
    findings.truncate(FINDINGS);
    findings.iter_mut().enumerate().for_each(|(i, finding)| finding["id"] = json!(format!("F{}", i + 1)));
    if found > findings.len() {
        said["more_findings"] = json!(found - findings.len());
    }
    said["verdict"] = json!(if found > 0 { "superlinear" } else { "in-proportion" });
    said["input"] = json!({ "ratio": rounded(times), "from": if sizes.times.is_some() { "--times" } else { "read_bytes" } });
    said["metrics"] = costs.iter().map(|g| json!({ "metric": g.row, "small": whole(g.small as u64), "large": whole(g.large as u64), "power": if g.small > 0.0 { json!(rounded(g.power)) } else { Value::Null } })).collect();
    let mut spots = vec![json!({ "what": "rounds", "fact": "a round of one loop can cost more than one of another, and work inside of the system's functions is not counted" })];
    let new = loops.iter().filter(|g| g.small == 0.0 && g.large >= OFTEN).count();
    if new > 0 {
        spots.push(json!({ "what": "only-large", "fact": format!("{new} functions or loops ran only with the large input, so how they grow is not known") }));
    }
    if small.info["status"] == "partial" || large.info["status"] == "partial" {
        said["status"] = json!("partial");
        spots.extend([small, large].iter().flat_map(|run| run.info["blind_spots"].as_array().cloned().unwrap_or_default()));
    }
    said["blind_spots"] = json!(spots);
    let mut next = Vec::new();
    if let Some(g) = steep.first() {
        next.push(json!({ "why": "who calls the function that grows most", "argv": [amy, "profile", "show", large.info["run"], "--focus", g.row["function"]], "runs_program": false }));
    }
    next.push(json!({ "why": "how often everything ran in both", "argv": [amy, "profile", "diff", small.info["run"], large.info["run"], "--limit", "50"], "runs_program": false }));
    next.push(json!({ "why": "what takes the time; add `-- ARGS` of the large input", "argv": [amy, "profile", "run", sizes.program], "runs_program": true }));
    (said["findings"], said["next"]) = (json!(findings), json!(next));
    Ok(said)
}

/// How often each function and loop ran, with its row.
fn by_place(recording: &Recording) -> BTreeMap<String, (f64, Value)> {
    let mut all: BTreeMap<String, (f64, Value)> = BTreeMap::new();
    for row in recording.info["counts"].as_array().into_iter().flatten() {
        let place = format!("{}|{}|{}", row["what"], row["function"], row["at"]);
        all.entry(place).or_insert((0.0, row.clone())).0 += number(&row["runs"]).unwrap_or(0.0);
    }
    all
}
