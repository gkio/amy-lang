//! Answers questions about a recording without running anything.
use super::collect::folder;
use super::help::{ANSWER, PHASES, SCHEMA, TABLES, operation};
use super::raw::EVENTS;
use super::recording::{Cost, Recording, ms};
use super::report::{self, share};
use super::tables::Part;
use super::{Failure, Kind, dwarf, object, remarks, store};
use amy_codegen::Mode;
use amy_driver::clang;
use serde_json::{Map, Value, json};
use std::path::Path;
use std::process::{Command, Stdio};

pub struct Question<'a> {
    pub focus: Option<&'a str>,
    pub limit: usize,
    pub offset: usize,
    pub sort: Option<&'a str>,
    pub matching: Option<&'a str>,
}

/// The largest `--limit`.
const MOST: usize = 500;

pub fn show(run: Option<&str>, question: &Question, amy: &str) -> Result<Value, Failure> {
    let Some(run) = run else { return list(question, amy) };
    let (recording, _) = store::load(run)?;
    let Some(focus) = question.focus else {
        if recording.info["kind"] == "compare" {
            let mut said = recording.info;
            said["metrics"] = said["compared"].take();
            ["trials", "identity", "compared", "program"].iter().for_each(|name| drop(said.as_object_mut().expect("it was made as one").remove(*name)));
            return Ok(said);
        }
        return Ok(report::overview(&recording, amy));
    };
    let mut said = json!({ "schema": SCHEMA, "kind": "show", "run": recording.info["run"], "status": "ok", "focus": focus });
    // The profiler saw one allocation in many, and counts each for those.
    if recording.info["collect"] == "time" || recording.info["collect"] == "counts" {
        said["estimated"] = json!(["allocations", "allocated_bytes", "reallocations", "moved_bytes", "frees", "peak_live_bytes", "live_at_exit_bytes", "live_bytes", "temporary_allocations", "freed_elsewhere"]);
    }
    let finding = recording.findings().into_iter().find(|finding| finding["id"] == focus);
    if let Some((what, name)) = focus.split_once(':').filter(|(what, _)| ["ir", "asm"].contains(what)) {
        code(&recording, what, name, question, &mut said)?;
    } else if TABLES.iter().any(|(table, ..)| *table == focus) {
        page(table(&recording, focus)?, question, &recording, amy, &mut said)?;
    } else if let Some(finding) = finding {
        about(&recording, finding, question, &mut said);
    } else if let Some((table, id, _)) = TABLES.iter().find(|(_, id, _)| focus.strip_prefix(id).is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))) {
        let row = self::table(&recording, table)?.into_iter().find(|row| row["id"] == focus).ok_or_else(|| unknown(&recording, focus))?;
        if let ("fn", Some(name)) = (*id, row["function"].as_str()) {
            function(&recording, name, question, &mut said);
        }
        said["row"] = row;
    } else {
        let functions = recording.functions();
        let named = |same: &dyn Fn(&str) -> bool| functions.iter().find(|part| same(&part.frame.function)).map(|part| part.frame.function.clone());
        let name = named(&|name| name == focus).or_else(|| named(&|name| name.contains(focus))).ok_or_else(|| unknown(&recording, focus))?;
        let mut all = rows(&recording, "functions");
        all.retain(|row| row["function"] == name);
        said["rows"] = json!(all);
        function(&recording, &name, question, &mut said);
    }
    Ok(said)
}

fn unknown(recording: &Recording, focus: &str) -> Failure {
    let some: Vec<String> = recording.functions().into_iter().filter(|part| part.frame.layer() == "application").take(5).map(|part| part.frame.function).collect();
    let tables: Vec<&str> = TABLES.iter().map(|(name, ..)| *name).collect();
    Failure { kind: Kind::Usage, message: format!("nothing in this run is called {focus:?}"), hint: format!("use a finding (F1), a row id (fn1), a table ({}) or a function, such as {}", tables.join(", "), some.join(", ")) }
}

fn list(question: &Question, amy: &str) -> Result<Value, Failure> {
    let runs = folder("runs")?;
    let all = store::by_age(&runs);
    let mut rows = Vec::new();
    for (name, _) in all.iter().skip(question.offset).take(question.limit.min(50)) {
        let Ok((recording, _)) = store::load(name) else {
            rows.push(json!({ "run": name, "status": "damaged" }));
            continue;
        };
        let info = &recording.info;
        rows.push(json!({ "run": name, "of": info["kind"], "program": info["program"], "collect": info["collect"], "status": info["status"], "elapsed_ms": info["metrics"]["elapsed_ms"] }));
    }
    Ok(json!({ "schema": SCHEMA, "kind": "list", "status": "ok", "total_rows": all.len(), "rows": rows, "next": [{ "why": "the overview of one", "argv": [amy, "profile", "show", all.first().map_or("RUN", |(name, _)| name)], "runs_program": false }] }))
}

/// Puts the asked part of `rows` into the answer, as many as fit.
fn page(mut rows: Vec<Value>, question: &Question, recording: &Recording, amy: &str, said: &mut Value) -> Result<(), Failure> {
    if let Some(text) = question.matching {
        rows.retain(|row| row.to_string().contains(text));
    }
    if let Some(metric) = question.sort {
        if !rows.is_empty() && rows.iter().all(|row| !row[metric].is_number()) {
            let names: Vec<&String> = rows[0].as_object().into_iter().flatten().filter(|(_, value)| value.is_number()).map(|(name, _)| name).collect();
            return Err(Failure { kind: Kind::Usage, message: format!("no row has the metric {metric:?}"), hint: format!("sort by one of these: {}", names.into_iter().map(String::as_str).collect::<Vec<_>>().join(", ")) });
        }
        // Rows that are the same in this keep their order.
        rows.sort_by(|a, b| b[metric].as_f64().unwrap_or(0.0).total_cmp(&a[metric].as_f64().unwrap_or(0.0)));
    }
    let total = rows.len();
    let mut shown: Vec<Value> = rows.into_iter().skip(question.offset).take(question.limit.min(MOST)).collect();
    // What the command for the rest needs, with the longest path and pattern that there can be, comes on top.
    let room = ANSWER - 1024 - amy.len().min(2048) - question.matching.map_or(0, str::len).min(4096);
    while json!(shown).to_string().len() > room && shown.len() > 1 {
        shown.pop();
    }
    if json!(shown).to_string().len() > room {
        shown.iter_mut().for_each(report::shorten);
    }
    let until = question.offset + shown.len();
    said["total_rows"] = json!(total);
    said["rows"] = json!(shown);
    if until < total {
        let (limit, offset) = (question.limit.to_string(), until.to_string());
        let mut argv = vec![amy, "profile", "show", recording.info["run"].as_str().unwrap_or("latest"), "--focus", said["focus"].as_str().unwrap_or_default(), "--limit", &limit, "--offset", &offset];
        argv.extend(question.sort.iter().flat_map(|sort| ["--sort", sort]));
        argv.extend(question.matching.iter().flat_map(|text| ["--match", text]));
        let argv = json!(argv);
        said["next"] = json!([{ "why": "the rows after these", "argv": argv, "runs_program": false }]);
    }
    Ok(())
}

/// The same as `rows`, also for the table that takes a while.
fn table(recording: &Recording, name: &str) -> Result<Vec<Value>, Failure> {
    if name == "remarks" { remarks::rows(recording) } else { Ok(rows(recording, name)) }
}

/// All rows of a table, the largest first.
pub fn rows(recording: &Recording, table: &str) -> Vec<Value> {
    let total = recording.total();
    // Those that only count events have no times.
    let events = EVENTS.contains(&recording.main_cost());
    let metric = if events { recording.main_cost() } else { "cpu_ms" };
    let part_of = |cost: &Cost| share(cost.get(metric), total.get(metric));
    let part = |id: &str, part: Part| {
        let mut row = json!({ "id": id, "function": part.frame.function, "layer": part.frame.layer(), "self_share": part_of(&part.own), "total_share": part_of(&part.total) });
        if !events {
            (row["self_ms"], row["total_ms"]) = (ms(part.own.get(metric)), ms(part.total.get(metric)));
        }
        row.as_object_mut().expect("made as one").extend(report::costs(&part.total, &["cpu_ms"]));
        row
    };
    match table {
        "operations" | "waits" => {
            let mut rows = Vec::new();
            for (i, caused) in recording.causes().into_iter().enumerate() {
                if table == "waits" && ["io_ms", "wait_ms", "lock_wait_ms"].iter().all(|name| caused.cost.get(name) == 0) {
                    continue;
                }
                let mut row = json!({ "id": format!("op{}", i + 1), "key": caused.cause.key(), "operation": caused.cause.operation, "function": caused.cause.function, "at": caused.lines.first().map(|(at, _)| at) });
                if !caused.cause.via.is_empty() {
                    row["via"] = json!(caused.cause.via);
                }
                if let Some((frame, _)) = caused.work.first() {
                    row["done_in"] = json!(format!("{} ({})", frame.function, frame.layer()));
                }
                row[if events { "share" } else { "cpu_share" }] = part_of(&caused.cost);
                row.as_object_mut().expect("made as one").extend(report::costs(&caused.cost, &[]));
                rows.push(row);
            }
            if table == "waits" {
                let waited = |row: &Value| ["io_ms", "wait_ms", "lock_wait_ms"].iter().filter_map(|name| row[name].as_f64()).sum::<f64>();
                rows.sort_by(|a, b| waited(b).total_cmp(&waited(a)));
                rows.iter_mut().enumerate().for_each(|(i, row)| row["id"] = json!(format!("wt{}", i + 1)));
            }
            rows
        }
        "functions" => recording.functions().into_iter().enumerate().map(|(i, p)| {
            let file = p.frame.file.clone();
            let mut row = part(&format!("fn{}", i + 1), p);
            row["file"] = json!(file);
            row
        }).collect(),
        "lines" => recording.lines().into_iter().enumerate().map(|(i, p)| {
            let at = format!("{}:{}", p.frame.file, p.frame.line);
            let mut row = part(&format!("ln{}", i + 1), p);
            row["at"] = json!(at);
            row
        }).collect(),
        "stacks" => recording.stacks.iter().enumerate().map(|(i, stack)| {
            let mut row = json!({ "id": format!("st{}", i + 1), "stack": stack.frames.iter().map(|frame| format!("{} {}", recording.frames[*frame].function, recording.frames[*frame].at())).collect::<Vec<_>>() });
            row.as_object_mut().expect("made as one").extend(report::costs(&stack.cost, &[]));
            row
        }).collect(),
        "findings" => recording.findings(),
        "tree" => recording.tree(),
        "waste" => recording.waste(),
        other => recording.info[other].as_array().cloned().unwrap_or_default(),
    }
}

/// Lists of places with their costs, at most `limit` of each.
fn places(list: &[(String, Cost)], limit: usize) -> Value {
    list.iter().take(limit).map(|(at, cost)| {
        let mut row = Map::from_iter([("at".to_string(), json!(at))]);
        row.extend(report::costs(cost, &[]));
        Value::Object(row)
    }).collect()
}

fn about(recording: &Recording, finding: Value, question: &Question, said: &mut Value) {
    let evidence: Vec<String> = finding["evidence"].as_array().into_iter().flatten().filter_map(|id| Some(id.as_str()?.to_string())).collect();
    if let Some(what) = finding["operation"].as_str().and_then(operation) {
        said["means"] = json!(what.meaning);
        said["change"] = json!({ "application": what.application, "language": what.language });
    }
    if let Some(step) = PHASES.iter().find(|step| finding["what"] == step.name) {
        said["means"] = json!(step.meaning);
        let parts = rows(recording, "compiled").into_iter().filter(|row| row["phase"] == step.name);
        said["slowest"] = parts.take(question.limit.min(50)).collect();
    }
    let number = |prefix: &str| evidence.iter().find_map(|id| id.strip_prefix(prefix)?.parse::<usize>().ok());
    if let Some(caused) = number("op").and_then(|n| recording.causes().into_iter().nth(n - 1)) {
        let limit = question.limit.min(20);
        said["requested_at"] = places(&caused.lines, limit);
        said["called_from"] = places(&caused.callers, limit);
        said["done_in"] = places(&caused.work.iter().map(|(frame, cost)| (format!("{} ({})", frame.function, frame.layer()), *cost)).collect::<Vec<_>>(), limit);
        said["total_stacks"] = json!(caused.stacks.len());
    }
    let tables = ["stacks", "counts", "phases", "compiled", "waste"].map(|table| rows(recording, table));
    said["evidence"] = tables.iter().flatten().filter(|row| evidence.iter().any(|id| row["id"] == **id)).cloned().collect();
    said["finding"] = finding;
}

fn function(recording: &Recording, name: &str, question: &Question, said: &mut Value) {
    let limit = question.limit.min(50);
    let [callers, calls, lines] = recording.around(name);
    said["called_from"] = places(&callers, limit);
    said["calls"] = places(&calls, limit);
    said["lines"] = places(&lines, limit);
    let counts: Vec<Value> = rows(recording, "counts").into_iter().filter(|row| row["function"] == name).take(limit).collect();
    if !counts.is_empty() {
        said["counts"] = json!(counts);
    }
}

/// The LLVM IR of a function, or the machine code that was made of it.
fn code(recording: &Recording, what: &str, name: &str, question: &Question, said: &mut Value) -> Result<(), Failure> {
    let object = Path::new(recording.info["object"].as_str().unwrap_or_default());
    let gone = |e| Failure { kind: Kind::Tool, message: format!("the code of this run is gone: {e}"), hint: "it is kept for 5 days after its last use; run the program again".into() };
    let ir = std::fs::read_to_string(object.with_extension("ll")).map_err(gone)?;
    // `build` does not keep it, and then names are those in the IR.
    let file = std::fs::read(object).unwrap_or_default();
    let places = object::Image::read(&file).and_then(|image| dwarf::Places::read(&image)).unwrap_or_default();
    let mut symbols: Vec<String> = places.symbols(name).into_iter().map(String::from).collect();
    if symbols.is_empty() {
        symbols.push(name.into());
    }
    let whole = if what == "ir" { ir } else { machine_code(&ir)? };
    let (mut lines, mut found) = (Vec::new(), Vec::new());
    for symbol in &symbols {
        let quoted = [format!("@{symbol}("), format!("@\"{symbol}\"(")];
        let labels = [format!("{symbol}:"), format!("_{symbol}:"), format!("\"{symbol}\":"), format!("\"_{symbol}\":")];
        let begins = |line: &str| if what == "ir" { line.starts_with("define ") && quoted.iter().any(|q| line.contains(q)) } else { labels.iter().any(|label| line.starts_with(label)) };
        let ends = |line: &str| if what == "ir" { line == "}" } else { line.contains(".cfi_endproc") };
        let mut inside = false;
        for line in whole.lines() {
            if begins(line) {
                inside = true;
                found.push(symbol.clone());
            }
            if inside {
                lines.push(line.trim_end());
                inside = !ends(line);
            }
        }
    }
    if lines.is_empty() {
        // LLVM built it into its callers, so that is where its code is.
        let holders: Vec<String> = places.holders(name).iter().take(5).map(|holder| holder.to_string()).collect();
        if let Some(holder) = holders.iter().find(|holder| *holder != name).filter(|_| said["built_into"].is_null()) {
            said["built_into"] = json!(holders);
            return code(recording, what, holder, question, said);
        }
        return Err(Failure { kind: Kind::Usage, message: format!("there is no code for {name:?}"), hint: "`--focus functions` has the names".into() });
    }
    // Ten lines of code say nothing, so more are shown unless someone wants fewer.
    let wanted = if question.limit == super::LIMIT { 200 } else { question.limit };
    let total = lines.len();
    // One line can be a whole table of numbers.
    let start = |line: &str| if line.len() > 2000 { line.chars().take(1000).chain("...".chars()).collect() } else { line.to_string() };
    let mut shown: Vec<String> = lines.into_iter().skip(question.offset).take(wanted).map(start).collect();
    while json!(shown).to_string().len() > ANSWER - 1024 && shown.len() > 1 {
        shown.pop();
    }
    said["symbols"] = json!(found);
    said["method"] = json!("static");
    said["total_lines"] = json!(total);
    said["lines"] = json!(shown);
    if question.offset + shown.len() < total {
        said["more_at_offset"] = json!(question.offset + shown.len());
    }
    Ok(())
}

fn machine_code(ir: &str) -> Result<String, Failure> {
    // As the object was made. Lines about places in the source are left out.
    let mut clang: Command = clang::command(Mode::Profiled);
    let ir: String = ir.lines().filter(|line| !line.contains("!llvm.dbg.cu")).flat_map(|line| [line, "\n"]).collect();
    let mut clang = clang.args(["-S", "-x", "ir", "-", "-o", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| Failure::tool(format!("cannot run clang: {e}")))?;
    let mut input = clang.stdin.take().expect("it is a pipe");
    let writer = std::thread::spawn(move || std::io::Write::write_all(&mut input, ir.as_bytes()));
    let output = clang.wait_with_output().map_err(|e| Failure::tool(format!("clang: {e}")))?;
    let _ = writer.join();
    if !output.status.success() {
        return Err(Failure::tool("clang could not compile the code again"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
