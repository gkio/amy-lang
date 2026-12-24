//! What there is to know after a change, in one answer: whether the program still does the same, whether it is faster,
//! whether it does less, and what takes the time now.
use super::collect::Collect;
use super::compare::{self, Trial};
use super::help::OVERVIEW;
use super::{Failure, diff, record, report};
use serde_json::{Value, json};

/// How many functions whose counts changed are shown, and how many findings about the new program.
const ROWS: usize = 5;
const FINDINGS: usize = 3;

pub fn check(trial: &Trial, amy: &str) -> Result<Value, Failure> {
    if let Some(program) = trial.programs.iter().find(|program| !program.ends_with(".amy")) {
        return Err(Failure { hint: "`compare` takes executables".into(), ..Failure::usage(format!("{program} is no source, so nobody can look into it")) });
    }
    let (_, mut said) = compare::compare(trial)?;
    said["kind"] = json!("check");
    // What it means is in the help, and all trials are kept with the run.
    said.as_object_mut().expect("it was made as one").retain(|name, _| !["rule", "threshold"].contains(&&**name));
    for row in said["metrics"].as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) {
        row.retain(|name, _| !name.ends_with("_quartiles"));
    }
    if !["ok", "regressed"].iter().any(|status| said["status"] == *status) {
        return Ok(said);
    }
    if said["same_result"] == false {
        said["status"] = json!("incompatible");
        said["message"] = said["blind_spots"][0]["fact"].take();
        said["hint"] = json!("nothing else was measured. If what they print always differs, such as times, leave it out");
        said["blind_spots"] = json!([]);
        return Ok(said);
    }
    if said["runs_each"] == 0 {
        said["meaning"] = said["blind_spots"][0]["fact"].take();
        said["blind_spots"] = json!([]);
        return Ok(said);
    }
    let look = |program: &str, collect| record(program, trial.args, collect, trial.limit, trial.input);
    let [old, new] = trial.programs;
    let runs = [look(old, Collect::Counts)?, look(new, Collect::Counts)?, look(new, Collect::Time)?];
    let [before, after, now] = runs.each_ref().map(|recording| &recording.info["run"]);
    let name = |run: &Value| run.as_str().unwrap_or_default().to_string();
    let changes = diff::diff(&name(before), &name(after), ROWS)?;

    // Not the verdict of `diff`: that it reads less makes two runs hard to compare, but here the results are the same.
    let judged = |side: &str| changes[side].as_array().cloned().unwrap_or_default();
    let (less, more) = (judged("improved"), judged("worse"));
    // Counting takes time, so a program that ends in time by itself can be too slow for it. Half a run is not less work.
    let is_cut = |recording: &super::Recording| ["timeout", "killed"].iter().any(|status| recording.info["status"] == *status);
    let cut = runs.iter().any(is_cut);
    let work = match (less.is_empty(), more.is_empty()) {
        _ if cut => "unknown",
        (true, true) => "same",
        (false, true) => "less",
        (true, false) => "more",
        (false, false) => "mixed",
    };
    said["work"] = json!(work);
    let needs_more = said["metrics"].as_array().into_iter().flatten().any(|row| row["metric"] == "peak_resident_bytes" && row["verdict"] == "regressed");
    let memory = if needs_more { ". It needs more memory, see `metrics`" } else { "" };
    said["meaning"] = json!(format!("{}{memory}", meaning(said["verdict"].as_str().unwrap_or_default(), work)));
    if cut {
        let spot = json!({ "what": "stopped", "fact": "a program did not come to its end while it was observed, which takes longer; give it more time with --timeout, or less work" });
        said["blind_spots"].as_array_mut().expect("it is a list").push(spot);
    }
    said["changed"] = changes["metrics"].as_array().into_iter().flatten().filter(|row| less.iter().chain(&more).any(|name| row["metric"] == *name)).cloned().collect();
    said["rows"] = changes["rows"].clone();
    // That compiling takes long is no news about the change.
    let findings: Vec<Value> = runs[2].findings().into_iter().filter(|finding| finding["kind"] != "build").take(FINDINGS).collect();
    let mut next = vec![json!({ "why": "all that it does more or less often", "argv": [amy, "profile", "diff", before, after, "--limit", "50"], "runs_program": false })];
    if let Some(id) = findings.iter().find(|finding| finding["evidence"].is_array()).map(|finding| &finding["id"]) {
        next.push(json!({ "why": format!("lines, callers and stacks of {} in the new program", id.as_str().unwrap_or_default()), "argv": [amy, "profile", "show", now, "--focus", id], "runs_program": false }));
    }
    if said["verdict"] == "inconclusive" {
        let runs = (trial.runs * 3).min(200).to_string();
        let again = if trial.args.is_empty() { "" } else { "; add `-- ARGS` as in this run" };
        next.push(json!({ "why": format!("more runs, once{again}"), "argv": [amy, "profile", "compare", old, new, "--runs", runs], "runs_program": true }));
    }
    said["findings"] = json!(findings);
    said["findings"].as_array_mut().into_iter().flatten().for_each(report::shorten);
    said["recorded"] = json!({ "old": before, "new": after, "findings": now });
    said["next"] = json!(next);
    // `compare --runs 0` lists all functions that changed, so the least important ones give way first.
    while said.to_string().len() > OVERVIEW && said["code"]["changed"].as_array_mut().is_some_and(|rows| rows.len() > 1 && rows.pop().is_some()) {}
    Ok(said)
}

/// Whether the time and what was counted fit together. A change that helps for another reason than its author thinks,
/// or that never runs, shows here.
fn meaning(time: &str, work: &str) -> &'static str {
    match (time, work) {
        (_, "unknown") => "whether it does less is not known, see blind_spots",
        ("improved", "less") => "faster, and it does less",
        ("improved", "same") => "faster, though it does as much as before; the reason is not in what is counted, such as cheaper steps or another place in memory",
        ("improved", "mixed") => "faster; it does less of some things and more of others, see `changed`",
        ("improved", _) => "faster, though it does more of something; see whether that grows with the input",
        ("regressed", "less") => "slower, though it does less; each step must cost more now",
        ("regressed", "same") => "slower, though it does as much as before; each step must cost more now",
        ("regressed", "mixed") => "slower; it does less of some things and more of others, see `changed`",
        ("regressed", _) => "slower, and it does more of something",
        ("unchanged", "less") => "it does less, but is not faster: what it saves is not what takes the time",
        ("unchanged", "same") => "nothing changed that can be measured with this input; maybe the change is never reached",
        ("unchanged", "mixed") => "it does less of some things and more of others, see `changed`, and takes as long as before",
        ("unchanged", _) => "it does more of something, but that does not take longer with this input",
        (_, "less") => "it does less; whether it is faster is lost in noise",
        (_, "same") => "it does as much as before, and whether it is faster is lost in noise",
        (_, "mixed") => "it does less of some things and more of others, see `changed`; whether it is faster is lost in noise",
        _ => "it does more of something; whether it is slower is lost in noise",
    }
}
