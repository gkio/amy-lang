//! `amy profile build`: what each step of compiling a program costs. Never runs the program.
use super::collect::{Effort, compiled};
use super::help::{EXACT, PHASES, SCHEMA};
use super::object::Image;
use amy_checker::Program;
use amy_codegen::Mode;
use amy_common::phases::{Phase, recorded, timed};
use amy_common::source::{Position, Sources};
use amy_driver::{cache, clang};
use amy_driver::loader::Loader;
use super::recording::{Recording, ms, whole};
use super::system::Used;
use super::tables::rounded;
use super::{Failure, Kind, report, store, system};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Stdio;
use std::time::Instant;

/// What clang needs less time for is not in its report, in microseconds. With everything in it, clang takes 7 % longer
/// instead of 4 %, and the report is as large as a hundred programs.
const GRANULARITY: u32 = 50;

/// How many of `compiled` are kept of each kind.
const KEPT: usize = 100;

pub fn build(program: &str) -> Result<Recording, Failure> {
    let (name, folder) = store::create(program)?;
    let start = Instant::now();
    let (made, mut phases) = amy_common::stack::on_big_stack(|| {
        recorded(|| -> Result<_, String> {
            let mut loader = Loader::default();
            let files = timed("load*", |_| String::new(), || loader.whole(Path::new(program)))?;
            let mut effort = Effort::of(&files);
            let source = cache::hash(&files.texts().collect::<Vec<_>>());
            let mut between = Vec::new();
            let generated = files.compile(Mode::Fast, |program, sources, mode| {
                between = arrays_between(program, sources);
                amy_codegen::generate(program, sources, mode)
            })?;
            effort.ir_bytes = generated.ir.len();
            let there = timed("look up", |_| String::new(), || cache::Programs::new(Mode::Fast).map(|programs| programs.has(&generated)))?;
            Ok((generated, effort, source, there, between))
        })
    });
    let (generated, mut effort, source, there, between) = made.map_err(|report| {
        // Nothing was measured that anybody could ask for.
        let _ = std::fs::remove_dir(&folder);
        Failure::new(Kind::Build, report)
    })?;
    // Reading what clang says about itself and the finished program takes more than compiling a small one.
    let peak = system::own_peak();
    effort.functions = phases.get("generate a function").map_or(0, |phase| phase.count as usize);

    let [object, trace, executable] = ["made.o", "trace.json", "made"].map(|name| folder.join(name));
    let mut clang = clang::command(Mode::Fast);
    clang.arg("-c").arg(format!("-ftime-trace={}", trace.display())).arg(format!("-ftime-trace-granularity={GRANULARITY}"));
    let used = clang::start(&mut clang, &object, &[]).map_err(Failure::tool).and_then(|clang| compiled(clang, &generated.ir));
    let mut spots = Vec::new();
    let clang = match used {
        Ok(used) => used,
        // An older clang knows no such report.
        Err(_) => {
            spots.push(json!({ "what": "no-clang-details", "fact": "this clang cannot say what it spends time on; only its whole is known" }));
            let mut clang = clang::command(Mode::Fast);
            compiled(clang::start(clang.arg("-c"), &object, &[]).map_err(Failure::tool)?, &generated.ir)?
        }
    };
    let details = std::fs::read(&trace).ok().and_then(|text| serde_json::from_slice(&text).ok()).map(|trace| Details::of(&trace));
    if details.is_none() && spots.is_empty() {
        spots.push(json!({ "what": "no-clang-details", "fact": "the report of clang could not be read; only its whole is known" }));
    }
    let details = details.unwrap_or_default();
    let mut linker = clang::command(Mode::Fast);
    linker.arg(&object).arg("-o").arg(&executable).args(clang::link_arguments(&generated.libraries)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let linker = compiled(linker.spawn().map_err(|e| Failure::tool(format!("cannot run clang: {e}")))?, "")?;
    let elapsed = start.elapsed().as_nanos() as u64;
    let size = |path: &Path| path.metadata().map_or(0, |data| data.len());
    let (object_bytes, executable_bytes) = (size(&object), size(&executable));
    let code = std::fs::read(&executable).ok().and_then(|bytes| Image::read(&bytes).map(|image| code_sizes(&image))).unwrap_or_default();
    for file in [&object, &trace, &executable] {
        let _ = std::fs::remove_file(file);
    }

    let outside = |used: &Used, inside: u64| {
        let total = used.elapsed.unwrap_or(0);
        Phase { count: 1, total, own: total.saturating_sub(inside), cpu: used.user + used.system, ..Phase::default() }
    };
    phases.insert("clang", outside(&clang, details.optimize + details.emit));
    phases.insert("link", outside(&linker, 0));
    if details.optimize > 0 {
        for (name, time) in [("optimize", details.optimize), ("machine code", details.emit)] {
            phases.insert(name, Phase { count: 1, total: time, own: time, ..Phase::default() });
        }
    }
    let rows = rows(&phases);
    let (compiled, sizes) = (parts(&mut phases, &details, &generated.ir), by_function(&code, &generated.ir));
    let known: f64 = rows.iter().filter(|row| row["inside"].is_null()).filter_map(|row| row["total_ms"].as_f64()).sum();
    let metrics = json!({
        "elapsed_ms": ms(elapsed), "other_ms": ((elapsed as f64 / 1e6 - known).max(0.0) * 1e3).round() / 1e3,
        "files": effort.files, "source_bytes": effort.source_bytes, "library_bytes": effort.library_bytes, "functions": effort.functions,
        "checked_functions": phases.get("check a function").map_or(0, |phase| phase.count), "ir_bytes": effort.ir_bytes, "object_bytes": object_bytes, "executable_bytes": executable_bytes, "code_bytes": code.values().sum::<u64>(),
        "peak_resident_bytes": whole(peak), "clang_peak_resident_bytes": whole(clang.resident),
    });
    // For whoever asks for the code of a function.
    let _ = std::fs::write(object.with_extension("ll"), &generated.ir);
    let info = json!({
        "schema": SCHEMA, "kind": "build", "run": name, "status": "ok", "program": program, "metrics": metrics, "run_cache": if there { "hit" } else { "miss" },
        "blind_spots": spots, "object": object, "phases": rows, "compiled": compiled, "sizes": sizes, "between": between,
        "identity": { "source": format!("{source:016x}"), "compiler": report::compiler(), "clang": report::clang(), "system": std::env::consts::OS, "processor": std::env::consts::ARCH },
    });
    let recording = Recording { info, frames: Vec::new(), stacks: Vec::new() };
    store::save(&folder, &recording)?;
    Ok(recording)
}

/// What `join.rs` of the checker did with each array that only the next call reads. Those that are still made come first.
fn arrays_between(program: &Program, sources: &Sources) -> Vec<Value> {
    let mut rows: Vec<_> = program.joined.iter().filter(|(span, _)| !sources.is_standard(*span)).map(|(span, why)| {
        let Position { path, row, column } = sources.position(*span);
        (why.is_none(), format!("{path}:{row}:{column}"), why)
    }).collect();
    rows.sort();
    // A generic function has the same ones for each type it is used with.
    rows.dedup();
    rows.into_iter().take(KEPT).enumerate().map(|(i, (gone, at, why))| json!({ "id": format!("be{}", i + 1), "at": at, "array": if gone { "gone" } else { "made" }, "why": why })).collect()
}

/// The steps in their order, those inside of others right after them.
fn rows(phases: &BTreeMap<&str, Phase>) -> Vec<Value> {
    let there = PHASES.iter().filter_map(|about| Some((about, phases.get(about.name)?)));
    there.enumerate().map(|(i, (about, phase))| {
        let mut row = json!({ "id": format!("ph{}", i + 1), "phase": about.name, "total_ms": ms(phase.total), "self_ms": ms(phase.own), "runs": phase.count });
        if !about.inside.is_empty() {
            row["inside"] = json!(about.inside);
        }
        if phase.cpu > 0 {
            row["cpu_ms"] = ms(phase.cpu);
        }
        if phase.held != 0 {
            row["held_bytes"] = json!(phase.held);
        }
        row
    }).collect()
}

/// What clang says about its own work. Times are in nanoseconds.
#[derive(Default)]
struct Details {
    optimize: u64,
    emit: u64,
    /// For each function by its name in the IR: optimizing, and making machine code.
    functions: BTreeMap<String, [u64; 2]>,
    passes: BTreeMap<String, u64>,
}

impl Details {
    fn of(trace: &Value) -> Details {
        let mut details = Details::default();
        for event in trace["traceEvents"].as_array().into_iter().flatten() {
            let (Some(name), Some(time)) = (event["name"].as_str(), event["dur"].as_u64()) else { continue };
            let (time, detail) = (time * 1000, event["args"]["detail"].as_str().unwrap_or_default());
            match name {
                "Optimizer" => details.optimize += time,
                "CodeGenPasses" => details.emit += time,
                // Runs again after a function changed.
                "PassManager<Function>" => details.functions.entry(detail.into()).or_default()[0] += time,
                "OptFunction" => details.functions.entry(detail.into()).or_default()[1] += time,
                // Those have others inside, or stand for what has a name of its own.
                _ if name.contains("Adaptor") || name.contains("PassManager") || name.contains("Wrapper") || name.contains("Repeated") => {}
                _ => {
                    if let Some(pass) = name.strip_prefix("Total ").filter(|name| name.ends_with("Pass") && *name != "RunPass" && *name != "RunLoopPass" && !name.contains('<')) {
                        details.passes.insert(pass.into(), time);
                    }
                }
            }
        }
        details
    }
}

/// What single files, functions and passes cost, the largest of each kind.
fn parts(phases: &mut BTreeMap<&str, Phase>, details: &Details, ir: &str) -> Vec<Value> {
    let sizes = sizes(ir);
    let mut names: HashMap<String, usize> = HashMap::new();
    sizes.keys().for_each(|name| *names.entry(base(name).into()).or_default() += 1);
    let mut all = Vec::new();
    for (step, what) in [("lex", "file"), ("parse", "file"), ("check a function", "function"), ("generate a function", "function")] {
        let items = phases.get_mut(step).map(|phase| std::mem::take(&mut phase.items)).unwrap_or_default();
        // The same function can be checked in several rounds.
        let mut times: BTreeMap<String, u64> = BTreeMap::new();
        items.into_iter().for_each(|(name, time)| *times.entry(name).or_default() += time);
        largest(times.into_iter()).into_iter().for_each(|(name, time)| all.push((time, json!({ "phase": step, "what": what, "name": name }))));
    }
    for (step, i) in [("optimize", 0), ("machine code", 1)] {
        let times = details.functions.iter().map(|(name, times)| (name.clone(), times[i])).filter(|(_, time)| *time > 0);
        for (name, time) in largest(times) {
            let mut row = json!({ "phase": step, "what": "function", "name": if name == TOP { "(top level)" } else { &name } });
            if let Some(lines) = sizes.get(&*name) {
                row["ir_lines"] = json!(lines);
            }
            if let Some(same) = names.get(base(&name)).filter(|same| **same > 1) {
                row["same_name"] = json!(same);
            }
            all.push((time, row));
        }
    }
    largest(details.passes.clone().into_iter()).into_iter().for_each(|(name, time)| all.push((time, json!({ "phase": "optimize", "what": "pass", "name": name }))));
    all.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
    all.into_iter().enumerate().map(|(i, (time, mut row))| {
        (row["id"], row["self_ms"]) = (json!(format!("co{}", i + 1)), ms(time));
        row
    }).collect()
}

/// The name of a function without the number that tells its copies for different types apart.
fn base(name: &str) -> &str {
    name.rsplit_once(['.', ':']).filter(|(_, number)| number.bytes().all(|b| b.is_ascii_digit())).map_or(name, |(base, _)| base)
}

/// How long the machine code of each function in an executable is.
fn code_sizes(image: &Image) -> HashMap<String, u64> {
    let mac = image.code.iter().map(|(_, size, name)| (name.strip_prefix('_').unwrap_or(name), *size));
    // The last one ends with the file as far as anybody knows, and the first symbol on macOS is the start of the file.
    mac.chain(image.functions.iter().map(|(_, size, name)| (*name, *size))).filter(|(name, size)| (1..1 << 32).contains(size) && *name != "_mh_execute_header").map(|(name, size)| (name.into(), size)).collect()
}

/// The largest functions, all copies of one together.
fn by_function(code: &HashMap<String, u64>, ir: &str) -> Vec<Value> {
    let lines = sizes(ir);
    let mut functions: BTreeMap<&str, [u64; 3]> = BTreeMap::new();
    for (name, size) in code {
        let [bytes, copies, ir_lines] = functions.entry(base(name)).or_default();
        (*bytes, *copies, *ir_lines) = (*bytes + size, *copies + 1, *ir_lines + lines.get(&**name).copied().unwrap_or(0) as u64);
    }
    let all: u64 = code.values().sum();
    let mut functions: Vec<_> = functions.into_iter().collect();
    functions.sort_by_key(|(name, [bytes, ..])| (std::cmp::Reverse(*bytes), *name));
    functions.truncate(KEPT);
    functions.into_iter().enumerate().map(|(i, (name, [bytes, copies, ir_lines]))| {
        json!({ "id": format!("sz{}", i + 1), "name": if name == TOP { "(top level)" } else { name }, "code_bytes": bytes, "share": report::share(bytes, all), "same_name": copies, "ir_lines": ir_lines })
    }).collect()
}

/// The statements outside of functions, as the IR calls them.
const TOP: &str = "amy.main";

/// How many lines each function of the IR has.
fn sizes(ir: &str) -> HashMap<&str, usize> {
    let mut sizes = HashMap::new();
    let mut inside = None;
    for line in ir.lines() {
        if let Some((_, name)) = line.strip_prefix("define ").and_then(|rest| rest.split_once('@')) {
            inside = Some(name.strip_prefix('"').and_then(|name| name.split('"').next()).unwrap_or_else(|| name.split('(').next().unwrap_or_default()));
        } else if line == "}" {
            inside = None;
        } else if let Some(name) = inside {
            *sizes.entry(name).or_default() += 1;
        }
    }
    sizes
}

fn largest(times: impl Iterator<Item = (String, u64)>) -> Vec<(String, u64)> {
    let mut times: Vec<_> = times.collect();
    times.sort_by(|a, b| (b.1, &a.0).cmp(&(a.1, &b.0)));
    times.truncate(KEPT);
    times
}

/// The steps that take the longest, and the function that clang needs the most time for.
pub fn findings(info: &Value) -> Vec<Value> {
    let elapsed = info["metrics"]["elapsed_ms"].as_f64().unwrap_or(0.0).max(0.001);
    let of = |table: &str| info[table].as_array().cloned().unwrap_or_default();
    let compiled = of("compiled");
    let mut phases: Vec<Value> = of("phases").into_iter().filter(|row| row["self_ms"].as_f64().unwrap_or(0.0) / elapsed >= 0.05).collect();
    phases.sort_by(|a, b| b["self_ms"].as_f64().unwrap_or(0.0).total_cmp(&a["self_ms"].as_f64().unwrap_or(0.0)));
    phases.into_iter().filter_map(|row| {
        let about = PHASES.iter().find(|about| row["phase"] == about.name)?;
        let mut evidence = vec![row["id"].clone()];
        let part = compiled.iter().find(|part| part["phase"] == row["phase"] && part["what"] != "pass");
        evidence.extend(part.map(|part| part["id"].clone()));
        let mut finding = json!({
            "kind": "phase", "what": about.name, "metric": "self_ms", "value": row["self_ms"], "of": "elapsed_ms", "share": rounded(row["self_ms"].as_f64()? / elapsed), "method": EXACT, "evidence": evidence,
            "hypothesis": about.hypothesis, "or": about.alternative, "check": about.experiment,
        });
        if let Some(part) = part {
            finding["largest"] = json!({ "name": part["name"], "self_ms": part["self_ms"] });
        }
        Some(finding)
    }).collect()
}
