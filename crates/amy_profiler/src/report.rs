//! Puts a run into words: the recording that is kept, and the overview of it.
use super::collect::{Built, Collect, Effort, Output, Ran};
use super::dwarf::Places;
use super::help::{OVERVIEW, SCHEMA, UNUSED};
use super::object::Image;
use super::path::PATH;
use super::raw::{Moment, Raw, WASTE};
use super::recording::{Cost, Recording, ms, resolve, whole};
use super::system::{self, Ending};
use super::tables::{ENOUGH, rounded};
use super::{Failure, outside, store, waste};
use amy_driver::cache;
use serde_json::{Map, Value, json};
use std::path::Path;

/// What the first answer about a run has room for.
const FINDINGS: usize = 5;

pub struct Run<'a> {
    pub name: &'a str,
    pub program: &'a str,
    pub args: &'a [&'a str],
    pub collect: Collect,
    pub limit: std::time::Duration,
    pub output: &'a Output,
}

pub fn recording(run: &Run, built: &Built, ran: &Ran) -> Result<Recording, Failure> {
    let file = std::fs::read(built.described()).map_err(|e| Failure::tool(format!("cannot read what clang made: {e}")))?;
    let linked = built.linked().and_then(|path| std::fs::read(path).ok());
    let linked = linked.as_ref().and_then(|bytes| Image::read(bytes));
    let known = Image::read(&file).and_then(|image| Places::read(&image).map(|places| (image, places)));
    let used = &ran.used;
    let mut spots = Vec::new();
    let mut metrics = Map::new();
    let mut put = |name: &str, value: Value| drop(metrics.insert(name.into(), value));
    let (mut frames, mut stacks, mut threads, mut counts) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let process = used.elapsed.unwrap_or(0);
    let (mut lost, mut queued) = (false, used.queued);
    match (&ran.raw, &known) {
        (Some(raw), Some((image, places))) if ran.seen.is_some() => {
            (frames, stacks, _) = resolve(raw, image, linked.as_ref(), places);
            put("elapsed_ms", ms(raw.end.map_or(process, |end| end.saturating_sub(raw.begin))));
            for (name, time) in [("cpu_ms", used.user + used.system), ("user_cpu_ms", used.user), ("system_cpu_ms", used.system)] {
                put(name, ms(time));
            }
            // One sample is a millisecond, so there is something wrong if a program works for so many and has none.
            if run.collect == Collect::Kernel && stacks.is_empty() && used.user + used.system > ENOUGH * 1_000_000 {
                lost = true;
                spots.push(json!({ "what": "no-samples", "fact": "the program was at work, but nobody saw it; another program can be in the way, such as Instruments" }));
            // Virtual machines of macOS only say where the program was.
            } else if run.collect == Collect::Kernel && used.system > ENOUGH * 1_000_000 && !frames.iter().any(|frame| frame.layer() == "kernel") {
                lost = true;
                spots.push(json!({ "what": "no-samples", "fact": "the system worked for the program, but does not say on what, as in a virtual machine" }));
            }
            // Seen on the Macs of GitHub, which are virtual. Without this, it would look as if no call took long.
            if run.collect == Collect::Kernel && !stacks.is_empty() && !frames.iter().any(|frame| frame.layer() == "kernel") && used.system > ENOUGH * 1_000_000 {
                lost = true;
                spots.push(json!({ "what": "no-samples", "fact": "the program was seen, but not what the kernel did for it; some virtual machines do not show that" }));
            }
            for (name, count) in [("voluntary_switches", used.switches[0]), ("involuntary_switches", used.switches[1]), ("page_faults", used.faults[0]), ("disk_page_faults", used.faults[1])] {
                put(name, whole(count));
            }
            match &ran.seen {
                Some(Ok(seen)) => seen.totals.iter().for_each(|(name, number)| put(name, if number.fract() == 0.0 && *number > 1.0 { whole(*number as u64) } else { json!(rounded(*number)) })),
                Some(Err(why)) => {
                    lost = true;
                    spots.push(json!({ "what": "no-counters", "fact": why }));
                }
                None => {}
            }
            if run.collect != Collect::Counters {
                put("samples", whole(stacks.iter().map(|row| row.cost.get("samples")).sum()));
            }
            if raw.end.is_none() {
                spots.push(stopped());
            }
        }
        (Some(raw), Some((image, places))) => {
            let own;
            (frames, stacks, own) = resolve(raw, image, linked.as_ref(), places);
            // One that was stopped has no last word, but the system knows when it was gone.
            let elapsed = raw.end.map_or(process, |end| end.saturating_sub(raw.begin));
            let sum = |of: fn(&super::raw::Thread) -> u64| raw.threads.iter().map(of).sum::<u64>();
            let cpu = sum(|t| t.cpu).saturating_sub(own);
            put("elapsed_ms", ms(elapsed));
            put("startup_ms", ms(process.saturating_sub(elapsed)));
            put("cpu_ms", ms(cpu));
            // What the profiler does in the threads of the program is all its own, and hardly calls the system.
            put("user_cpu_ms", ms(used.user.saturating_sub(raw.own_cpu.saturating_sub(raw.own_system) + own)));
            put("system_cpu_ms", ms(used.system.saturating_sub(raw.own_system)));
            for (i, name) in ["voluntary_switches", "involuntary_switches"].into_iter().enumerate() {
                put(name, whole(used.switches[i].saturating_sub(raw.own_switches[i])));
            }
            queued = queued.or_else(|| raw.threads.iter().map(|t| t.queued).sum());
            for (i, name) in ["page_faults", "disk_page_faults"].into_iter().enumerate() {
                put(name, whole(used.faults[i]));
            }
            if let Some(first) = raw.threads.first() {
                if raw.threads.len() > 1 {
                    put("first_thread_cpu_ms", ms(first.cpu.min(cpu)));
                    if let Some(last) = raw.moments.last().filter(|last| last.busy > 0) {
                        put("parallelism", json!(rounded(last.cpu as f64 / last.busy as f64)));
                        put("idle_ms", ms(elapsed.saturating_sub(last.busy)));
                    }
                }
                put("off_cpu_ms", ms(elapsed.saturating_sub(first.cpu)));
            }
            put("profiler_cpu_ms", ms(raw.own_cpu + own));
            put("samples", whole(stacks.iter().map(|row| row.cost.get("samples")).sum()));
            put("threads", whole(raw.thread_count));
            for (name, value) in [
                ("allocations", sum(|t| t.allocations)), ("allocated_bytes", sum(|t| t.allocated)), ("reallocations", sum(|t| t.reallocations)), ("frees", sum(|t| t.frees)),
                ("peak_live_bytes", raw.peak), ("live_at_exit_bytes", raw.live), ("reads", sum(|t| t.reads)), ("read_bytes", sum(|t| t.read_bytes)),
                ("writes", sum(|t| t.writes)), ("written_bytes", sum(|t| t.written)), ("waits", sum(|t| t.waits)), ("locks", sum(|t| t.locks)), ("lock_waits", sum(|t| t.locks_waited)),
            ] {
                put(name, whole(value));
            }
            for (name, value) in [("io_ms", sum(|t| t.io_time)), ("wait_ms", sum(|t| t.waited)), ("lock_wait_ms", sum(|t| t.lock_time))] {
                put(name, ms(value));
            }
            if run.collect.is_exact() {
                put("copies", whole(sum(|t| t.copies)));
                put("copied_bytes", whole(sum(|t| t.copied)));
            }
            if run.collect == Collect::Waste {
                let mut all = Cost::default();
                stacks.iter().for_each(|row| all.add(&row.cost));
                for name in WASTE.into_iter().filter(|name| !name.contains("entries") && *name != "growing_bytes") {
                    put(name, whole(all.get(name)));
                }
            }
            if run.collect == Collect::Path {
                for name in PATH {
                    put(name, ms(stacks.iter().map(|row| row.cost.get(name)).sum()));
                }
                match &raw.way {
                    None => {
                        lost = true;
                        spots.push(json!({ "what": "no-path", "fact": "nobody knows what the program waited for in the end, since it did not come to one" }));
                    }
                    Some(way) if way.unknown > 0 => spots.push(json!({ "what": "no-path", "fact": format!("it waited so often that only the last {} ms are known; path_ms is of those", ms(elapsed.saturating_sub(way.unknown))) })),
                    Some(_) => {}
                }
            }
            let end = raw.end.unwrap_or(raw.begin + elapsed);
            for (i, t) in raw.threads.iter().enumerate() {
                let until = if t.ended == 0 { end } else { t.ended };
                let mut row = json!({
                    "id": format!("th{}", i + 1), "started_ms": ms(t.started.saturating_sub(raw.begin)), "elapsed_ms": ms(until.saturating_sub(t.started)), "cpu_ms": ms(t.cpu), "samples": t.samples,
                    "allocations": whole(t.allocations), "allocated_bytes": whole(t.allocated), "frees": whole(t.frees), "io_ms": ms(t.io_time), "wait_ms": ms(t.waited),
                    "locks": whole(t.locks), "lock_waits": whole(t.locks_waited), "lock_wait_ms": ms(t.lock_time),
                });
                if let Some(queued) = t.queued {
                    row["queued_ms"] = ms(queued);
                }
                if t.shared_by > 1 {
                    row["shared_by"] = whole(t.shared_by);
                }
                threads.push(row);
            }
            let mut runs: Vec<_> = built.counters.iter().zip(&raw.counts).filter(|(_, runs)| **runs > 0).collect();
            runs.sort_by_key(|(counted, runs)| (std::cmp::Reverse(**runs), &counted.file, counted.line, &counted.function));
            for (i, (counted, runs)) in runs.into_iter().enumerate() {
                let at = super::recording::Frame { function: String::new(), file: counted.file.clone(), line: counted.line, column: counted.column };
                counts.push(json!({ "id": format!("ct{}", i + 1), "what": counted.kind, "function": counted.function, "layer": at.layer(), "at": at.at(), "runs": whole(*runs) }));
            }
            if raw.lost_threads > 0 {
                lost = true;
                spots.push(json!({ "what": "lost", "fact": format!("{} threads began while 256 others ran; they have no samples and share the last row of `threads`, so cpu per place and parallelism are too low", raw.lost_threads) }));
            }
            if run.collect.is_exact() && raw.unknown_frees > 0 {
                spots.push(json!({ "what": "libraries", "fact": format!("{} blocks were allocated or given back inside of libraries, where nobody looks; live_at_exit_bytes can be too high", raw.unknown_frees) }));
            }
            let gone = [("call stacks", raw.lost_stacks), ("blocks", raw.lost_blocks)];
            for (what, count) in gone.into_iter().filter(|(_, count)| *count > 0) {
                lost = true;
                spots.push(json!({ "what": "lost", "fact": format!("{count} {what} had no room; numbers per place are too low, totals are right") }));
            }
            if raw.cut_stacks > 0 {
                spots.push(json!({ "what": "deep-stacks", "fact": format!("{} call stacks were cut at 96 functions; they end with (more)", raw.cut_stacks) }));
            }
            if raw.blind {
                lost = true;
                spots.push(json!({ "what": "no-samples", "fact": "the program could not be sampled; counts are complete" }));
            }
            if raw.end.is_none() {
                spots.push(stopped());
            }
            let own = raw.own_cpu + own;
            if run.collect == Collect::Time && own * 10 > cpu && own > 5_000_000 {
                spots.push(json!({ "what": "watching", "fact": format!("the profiler itself took {} ms, most of it for calls that are watched, such as malloc and read; cpu_ms is without that, elapsed_ms is not", own / 1_000_000) }));
            }
            if raw.unseen * 20 > cpu {
                spots.push(json!({ "what": "paused", "fact": format!("for {} ms of cpu_ms nothing ran, as on a busy virtual machine; shares are of the rest", raw.unseen / 1_000_000) }));
            }
            let samples: u64 = stacks.iter().map(|row| row.cost.get("samples")).sum();
            if run.collect == Collect::Time && (ENOUGH..200).contains(&samples) {
                spots.push(json!({ "what": "few-samples", "fact": format!("{samples} samples; see share_95 before trusting an order") }));
            }
        }
        (None, _) => {
            lost = true;
            put("elapsed_ms", ms(process));
            spots.push(json!({ "what": "no-recording", "fact": "the program ended before its first statement, or its recording could not be written" }));
        }
        (_, None) => return Err(Failure::tool("the debug information that clang made is of an unknown kind")),
    }
    if used.small {
        spots.push(json!({ "what": "small-program", "fact": system::SMALL }));
    // What the profiler keeps about each block is too much of it here.
    } else if run.collect != Collect::Waste {
        put("peak_resident_bytes", whole(used.resident));
    }
    for (name, value) in [("instructions", used.instructions), ("cycles", used.cycles)] {
        if let Some(value) = value {
            put(name, whole(value));
        }
    }
    if let Some(share) = used.fast_share {
        put("fast_core_share", json!(rounded(share)));
    }
    if let Some(energy) = used.energy {
        put("energy_mj", ms(energy));
    }
    if let Some(queued) = queued {
        put("queued_ms", ms(queued));
        if queued * 5 > process && queued > 5_000_000 {
            spots.push(json!({ "what": "busy-computer", "fact": format!("threads, with the profiler's own, were ready but had no processor for {} ms; do not trust wall times", queued / 1_000_000) }));
        }
    }
    let status = match used.ending {
        _ if ran.timed_out => "timeout",
        Ending::Exit(0) if lost => "partial",
        Ending::Exit(0) => "ok",
        Ending::Exit(_) => "exited",
        Ending::Signal(_) => "killed",
    };
    let mut target = match used.ending {
        Ending::Exit(status) => json!({ "exit": status }),
        Ending::Signal(signal) => json!({ "signal": system::signal_name(signal) }),
    };
    if ran.timed_out {
        target["timeout_s"] = json!(run.limit.as_secs_f64());
    }
    let mut printed = Value::Null;
    if let Output::File(path, kept) = run.output {
        let bytes = std::fs::metadata(path).map_or(0, |data| data.len());
        target["stdout"] = json!({ "path": path, "bytes": whole(bytes) });
        if ran.dropped_output > 0 {
            target["stdout"]["dropped_bytes"] = whole(ran.dropped_output);
        }
        // Reading more than this would take longer than it tells.
        if *kept && bytes < 64 << 20 {
            printed = json!(mark(&std::fs::read(path).unwrap_or_default()));
        }
    }
    let mut info = json!({
        "schema": SCHEMA, "kind": "run", "run": run.name, "status": status, "program": run.program, "collect": run.collect.name(), "target": target,
        "build": effort(&built.effort, built.cached), "metrics": metrics, "blind_spots": spots, "threads": threads, "timeline": ran.raw.as_ref().map(timeline), "counts": counts, "object": built.object,
        "identity": {
            "source": format!("{:016x}", built.source), "compiler": compiler(), "clang": clang(), "system": std::env::consts::OS, "processor": std::env::consts::ARCH,
            // Enough to tell that they differ, and too little to tell what they were.
            "arguments": { "count": run.args.len(), "mark": mark(run.args.join("\0").as_bytes()) }, "output": printed,
        },
    });
    if run.collect == Collect::Waste {
        (info["copied"], info["prices"]) = (built.copied.clone(), waste::prices());
    }
    let mut recording = Recording { info, frames, stacks };
    if run.collect == Collect::Waste {
        recording.name_containers();
    }
    Ok(recording)
}

fn stopped() -> Value {
    json!({ "what": "stopped", "fact": "the program did not come to its end; all until then is here" })
}

/// What happened between two moments, for each two that follow each other.
fn timeline(raw: &Raw) -> Vec<Value> {
    let start = Moment { when: raw.begin, ..Moment::default() };
    let before = std::iter::once(&start).chain(&raw.moments);
    before.zip(&raw.moments).enumerate().map(|(i, (a, b))| {
        let busy = b.busy - a.busy;
        json!({
            "id": format!("ti{}", i + 1), "from_ms": ms(a.when.saturating_sub(raw.begin)), "until_ms": ms(b.when.saturating_sub(raw.begin)), "cpu_ms": ms(b.cpu - a.cpu), "busy_ms": ms(busy),
            "parallelism": if busy == 0 { json!(0) } else { json!(rounded((b.cpu - a.cpu) as f64 / busy as f64)) },
            "live_bytes": whole(b.live), "allocated_bytes": whole(b.allocated.saturating_sub(a.allocated)),
        })
    }).collect()
}

/// 16 bits of a hash.
fn mark(bytes: &[u8]) -> u16 {
    cache::hash(&bytes) as u16
}

/// Tells versions of this compiler apart.
pub fn compiler() -> String {
    let own = std::env::current_exe().and_then(std::fs::read).map_or(0, |bytes| cache::hash(&bytes));
    format!("{}+{own:016x}", env!("CARGO_PKG_VERSION"))
}

pub fn clang() -> String {
    let output = std::process::Command::new(std::env::var_os("AMY_CLANG").unwrap_or("clang".into())).arg("--version").output();
    output.map(|output| String::from_utf8_lossy(&output.stdout).lines().next().unwrap_or_default().to_string()).unwrap_or_default()
}

pub fn effort(effort: &Effort, cached: bool) -> Value {
    let mut said = json!({ "elapsed_ms": ms(effort.elapsed), "cached": cached });
    if let Some(clang) = &effort.clang {
        said["clang_ms"] = ms(clang.elapsed.unwrap_or(0));
    }
    said
}

/// The first answer about a run, which is never larger than `OVERVIEW` unless its path alone is.
pub fn overview(recording: &Recording, amy: &str) -> Value {
    let info = &recording.info;
    let mut said = Map::new();
    for name in ["schema", "kind", "run", "status", "program", "collect", "run_cache", "target", "repeated", "build", "metrics", "blind_spots"] {
        if let Some(value) = info.get(name) {
            said.insert(name.into(), value.clone());
        }
    }
    let mut said = Value::Object(said);
    // None of anything is not worth the room.
    if let Some(metrics) = said["metrics"].as_object_mut() {
        let always = ["elapsed_ms", "cpu_ms", "samples", "allocations", "live_at_exit_bytes", "useful", "discarded", "processing", "delivery", "wrong_guesses", "load_misses", "store_misses", "tlb_misses"];
        metrics.retain(|name, value| always.contains(&&**name) || *value != json!(0) && *value != json!(0.0));
    }
    if info["kind"] == "run" && info["collect"] == "time" && recording.total().get("samples") >= ENOUGH {
        said["cpu_share"] = json!({
            "requested_by": recording.shares(|row| recording.asked(row).0), "done_in_layer": recording.shares(|row| recording.layer(row).into()), "operation": recording.shares(|row| recording.asked(row).1.into()),
        });
    }
    if info["collect"] == "time" || info["collect"] == "counts" {
        said["estimated"] = json!(["peak_live_bytes", "live_at_exit_bytes"]);
    }
    let mut findings = recording.findings();
    said["next"] = next(recording, &findings, amy);
    let all = findings.len();
    findings.truncate(FINDINGS);
    // Long texts of a program must not push out everything else. The whole ones are one question away.
    findings.iter_mut().for_each(shorten);
    loop {
        said["findings"] = json!(findings);
        if all > findings.len() {
            if said.get("more_findings").is_none() {
                let argv = json!([amy, "profile", "show", info["run"], "--focus", "findings"]);
                said["next"].as_array_mut().expect("it is a list").push(json!({ "why": "all findings", "argv": argv, "runs_program": false }));
            }
            said["more_findings"] = json!(all - findings.len());
        }
        if said.to_string().len() < OVERVIEW {
            return said;
        }
        // What was found is worth more than a choice of commands. The last one may be how to see all findings.
        let last = usize::from(said.get("more_findings").is_some());
        if let Some(next) = said["next"].as_array_mut().filter(|next| findings.len() <= 3 && next.len() > 2) {
            next.remove(next.len() - 1 - last);
            continue;
        }
        if findings.len() <= 1 {
            break;
        }
        // The least important one is the last, but how long compiling took is in `build` anyway.
        findings.remove(findings.iter().position(|finding| finding["kind"] == "build").unwrap_or(findings.len() - 1));
    }
    // Paths can be as long as they like. A command has to stay whole, but one is enough to go on.
    while let Some(next) = said["next"].as_array_mut().filter(|next| next.len() > 1) {
        next.pop();
        if said.to_string().len() < OVERVIEW {
            return said;
        }
    }
    let next = said["next"].take();
    shorten(&mut said);
    said["next"] = next;
    said
}

/// Leaves out the end of the longest lists until an answer has at most `most` bytes, and says so.
pub fn fit(said: &mut Value, most: usize) {
    while said.to_string().len() > most {
        let lists = said.as_object_mut().into_iter().flatten().filter_map(|(_, value)| value.as_array_mut()).filter(|list| list.len() > 1);
        let Some(longest) = lists.max_by_key(|list| json!(list).to_string().len()) else {
            shorten(said);
            return;
        };
        longest.truncate(longest.len() / 2);
        said["cut"] = json!("there was too much for one answer; ask for less with --limit, or for one row");
    }
}

pub fn shorten(value: &mut Value) {
    match value {
        Value::String(text) if text.chars().count() > 120 => {
            let start: String = text.chars().take(70).collect();
            let end: Vec<char> = text.chars().rev().take(45).collect();
            *text = format!("{start}...{}", end.into_iter().rev().collect::<String>());
        }
        Value::Array(values) => values.iter_mut().for_each(shorten),
        Value::Object(values) => values.values_mut().for_each(shorten),
        _ => {}
    }
}

/// What is worth asking next, as commands. Those that run the program again say so.
fn next(recording: &Recording, findings: &[Value], amy: &str) -> Value {
    let info = &recording.info;
    let text = |name: &str| info[name].as_str().unwrap_or_default();
    let (run, program) = (text("run"), text("program"));
    let again = if info["identity"]["arguments"]["count"].as_u64().unwrap_or(0) > 0 { "; add `-- ARGS` as in this run" } else { "" };
    let mut next = Vec::new();
    let kind = |kind: &str| findings.iter().any(|finding| finding["kind"] == kind);
    let repeated = &info["repeated"];
    if repeated["typical"].is_string() {
        next.push(json!({ "why": "what this run did more than a typical one", "argv": [amy, "profile", "diff", repeated["typical"], run], "runs_program": false }));
    }
    if repeated["all"].is_string() {
        next.push(json!({ "why": "where time goes in all runs together, with the most samples", "argv": [amy, "profile", "show", repeated["all"]], "runs_program": false }));
    }
    let compile = json!({ "why": "which steps and functions compiling takes its time for", "argv": [amy, "profile", "build", program], "runs_program": false });
    if kind("build") {
        next.push(compile.clone());
    }
    if let Some(id) = findings.iter().find(|finding| finding["evidence"].is_array()).and_then(|finding| finding["id"].as_str()) {
        let why = if info["kind"] == "build" { "the slowest files or functions in" } else { "lines, callers and stacks of" };
        next.push(json!({ "why": format!("{why} {id}"), "argv": [amy, "profile", "show", run, "--focus", id], "runs_program": false }));
    }
    let few = |spot: &Value| spot["what"] == "few-samples";
    if text("collect") == "time" && repeated.is_null() && (kind("unresolved") || info["blind_spots"].as_array().is_some_and(|spots| spots.iter().any(few))) {
        next.push(json!({ "why": format!("more samples, and whether it is always the same; only if it can run many times{again}"), "argv": [amy, "profile", "run", "--repeat", "20", program], "runs_program": true }));
    }
    let mut collect = |why: String, what: &str| next.push(json!({ "why": why + again, "argv": [amy, "profile", "run", "--collect", what, program], "runs_program": true }));
    match text("collect") {
        "time" => {
            let leading = findings.iter().take(3).any(|f| ["implicit-copy", "implicit-drop", "growth", "allocation", "release"].contains(&f["operation"].as_str().unwrap_or_default()));
            if leading {
                collect("exact allocations, copies and what is held, by place".into(), "memory");
            }
            if !leading || kind("unresolved") {
                collect("exact number of calls and loop rounds".into(), "counts");
            }
            let computes = findings.iter().find(|f| f["kind"] == "cpu").is_some_and(|f| f["operation"] == "compute");
            if computes && outside::missing(Collect::Counters).is_none() {
                collect("why the processor needs so many cycles: wrong guesses, memory, or code".into(), "counters");
            }
            let metric = |name: &str| info["metrics"][name].as_f64().unwrap_or(0.0);
            if kind("cpu") && metric("system_cpu_ms") > 0.3 * metric("cpu_ms") && outside::missing(Collect::Kernel).is_none() {
                collect("what the system does inside of the calls".into(), "kernel");
            }
            if kind("unresolved") && !kind("build") {
                next.push(compile);
            }
        }
        "counters" => {
            if let Some(what) = findings.iter().find_map(|finding| UNUSED.iter().find(|unused| finding["kind"] == unused.name)?.lines) {
                collect("which lines that is".into(), what);
            }
            collect("which functions the time goes to".into(), "time");
        }
        "memory" => {
            collect("which room and which copies nobody needed, by line".into(), "waste");
            collect("what this costs in time".into(), "time");
        }
        "waste" | "counts" | "branches" | "misses" | "kernel" | "path" => collect("what this costs in time".into(), "time"),
        _ if info["kind"] == "build" => {
            next.push(json!({ "why": "the slowest files, functions and passes", "argv": [amy, "profile", "show", run, "--focus", "compiled"], "runs_program": false }));
            next.push(json!({ "why": "what the program itself costs", "argv": [amy, "profile", "run", program], "runs_program": true }));
        }
        _ => {}
    }
    json!(next)
}

/// How much of the metric `of` a value is, unless there is nothing.
pub fn share(value: u64, all: u64) -> Value {
    if all == 0 { Value::Null } else { json!(rounded(value as f64 / all as f64)) }
}

/// The path of what a run printed.
pub fn output(folder: &Path) -> Output {
    Output::File(folder.join(store::OUTPUT), true)
}

/// All costs of a row but those that have a name of their own there.
pub fn costs(cost: &Cost, without: &[&str]) -> Map<String, Value> {
    let mut costs = cost.shown();
    costs.retain(|name, _| !without.contains(&&**name));
    costs
}
