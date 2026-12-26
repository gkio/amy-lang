//! `amy profile`: programs whose costs are known, and what it says of them.
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// A store of its own for each test, since they run at the same time.
struct Profiler(PathBuf);

impl Profiler {
    fn new(test: &str) -> Profiler {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("profile-{test}"));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Profiler(folder)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
        amy.current_dir(env!("CARGO_MANIFEST_DIR")).env("XDG_CACHE_HOME", &self.0).arg("profile").args(args).stdin(Stdio::null());
        amy
    }

    /// The answer and the exit status. All answers are one line with one object, and errors are answers too.
    fn ask(&self, args: &[&str]) -> (Value, i32) {
        read(self.command(args).output().unwrap())
    }

    /// Profiles a program of `tests/profile`, which has to go well. The answer gets all findings: on a busy computer, notes about
    /// that take their room.
    fn run(&self, args: &[&str]) -> Value {
        let (mut said, status) = self.ask(&[&["run"], args].concat());
        assert_eq!((said["status"].as_str(), status), (Some("ok"), 0), "{said}");
        assert!(said.to_string().len() <= 4096, "the overview has {} bytes", said.to_string().len());
        if said.get("more_findings").is_some() {
            said["findings"] = self.rows(&said, "findings").into();
        }
        said
    }

    /// All rows of a table, which can take several answers.
    fn rows(&self, run: &Value, table: &str) -> Vec<Value> {
        self.rows_by(run, table, "500")
    }

    fn rows_by(&self, run: &Value, table: &str, limit: &str) -> Vec<Value> {
        let mut rows = Vec::new();
        let mut args = ["show", run["run"].as_str().unwrap(), "--focus", table, "--limit", limit].map(String::from).to_vec();
        loop {
            let (said, _) = self.ask(&args.iter().map(String::as_str).collect::<Vec<_>>());
            assert!(said.to_string().len() <= 16 << 10, "{} bytes", said.to_string().len());
            rows.extend(said["rows"].as_array().unwrap_or_else(|| panic!("{said}")).clone());
            let Some(next) = said["next"][0]["argv"].as_array() else {
                assert_eq!(said["total_rows"].as_u64(), Some(rows.len() as u64));
                return rows;
            };
            args = next[2..].iter().map(|arg| arg.as_str().unwrap().to_string()).collect();
        }
    }
}

fn read(output: Output) -> (Value, i32) {
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(text.matches('\n').count(), 1, "{text}");
    let said: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(said["schema"], "amy.profile/1");
    (said, output.status.code().unwrap())
}

fn sum(rows: &[Value], metric: &str) -> u64 {
    rows.iter().filter_map(|row| row[metric].as_u64()).sum()
}

#[test]
fn finds_the_caller_that_is_expensive() {
    let amy = Profiler::new("callers");
    let run = amy.run(&["tests/profile/callers.amy"]);
    // Not always the first finding: on a slow computer, compiling takes longer than the program.
    let first = finding(&run, "cpu");
    assert_eq!((first["requested_by"]["function"].as_str(), first["operation"].as_str()), (Some("spin"), Some("compute")), "{run}");
    assert!(first["called_from"].as_str().unwrap().starts_with("heavy "), "{first}");
    let (spin, _) = amy.ask(&["show", "latest", "--focus", "spin"]);
    let of = |name: &str| spin["called_from"].as_array().unwrap().iter().find(|row| row["at"].as_str().unwrap().starts_with(name)).map_or(0.0, |row| row["cpu_ms"].as_f64().unwrap());
    let part = of("heavy") / (of("heavy") + of("light"));
    assert!((0.8..=0.97).contains(&part), "heavy has {part} of the time instead of 0.9: {spin}");
    // Which code that is, only the object file knows.
    for what in ["ir", "asm"] {
        let (code, status) = amy.ask(&["show", "latest", "--focus", &format!("{what}:spin")]);
        assert!(status == 0 && code["lines"].as_array().is_some_and(|lines| !lines.is_empty()), "{code}");
    }
}

/// On a busy computer, nobody comes in time to ask a thread where it is. So each has a timer that counts its own work.
#[test]
#[cfg(target_os = "linux")]
fn each_thread_has_a_timer() {
    // Only kernels with CHECKPOINT_RESTORE have it. That of Docker on a Mac has not.
    if !Path::new("/proc/self/timers").exists() {
        return eprintln!("skipped: this kernel does not list the timers of a process");
    }
    let amy = Profiler::new("timers");
    let program = amy.0.join("timers.amy");
    let code = r#"import { readFile } from "fs"
import { Group } from "tasks"
function here(): string { return try readFile("/proc/self/timers") catch "" }
const alone = here()
const group = new Group()
const two = group.thread(() => here()).join()
print(`${alone.split("ClockID").length - 1} ${two.split("ClockID").length - 1}`)
"#;
    fs::write(&program, code).unwrap();
    let run = amy.run(&[program.to_str().unwrap()]);
    assert_eq!(fs::read_to_string(run["target"]["stdout"]["path"].as_str().unwrap()).unwrap(), "1 2\n", "{run}");
}

#[test]
fn counts_exactly() {
    let amy = Profiler::new("counts");
    let run = amy.run(&["--collect", "counts", "tests/profile/callers.amy"]);
    let rows = amy.rows(&run, "counts");
    let runs = |what: &str, function: &str| sum(&rows.iter().filter(|row| row["what"] == what && row["function"] == function).cloned().collect::<Vec<_>>(), "runs");
    assert_eq!((runs("iterations", "spin"), runs("calls", "spin"), runs("calls", "heavy"), runs("calls", "light")), (30_000_000, 2, 1, 1));
}

/// Leaving a group without tasks looks at none, and one look is enough for a group with others inside. When each of these 300
/// groups looked at every task, that was almost 39,000 calls, and now it is less than 5,000.
#[test]
fn leaving_groups_does_not_look_at_every_task() {
    let amy = Profiler::new("leaving");
    let run = amy.run(&["--collect", "counts", "tests/profile/leaving.amy"]);
    let looks = sum(&amy.rows(&run, "counts").into_iter().filter(|row| row["what"] == "calls" && row["function"] == "isCancelled").collect::<Vec<_>>(), "runs");
    assert!((400..10_000).contains(&looks), "{looks}");
}

#[test]
fn tells_turnover_from_what_is_held() {
    let amy = Profiler::new("memory");
    let run = amy.run(&["--collect", "memory", "tests/profile/memory.amy"]);
    let finding = |kind: &str| run["findings"].as_array().unwrap().iter().find(|finding| finding["kind"] == kind).unwrap_or_else(|| panic!("no {kind}: {run}"));
    assert_eq!(finding("allocations")["requested_by"]["function"], "turnover");
    assert_eq!(finding("retention")["requested_by"]["function"], "keep");
    // All hundred, but for at most one: the picture is from a moment when at most 1 % less was held.
    assert!([Some(7_920_000), Some(8_000_000)].contains(&finding("retention")["value"].as_u64()), "{run}");
    let metrics = &run["metrics"];
    assert_eq!((&metrics["frees"], metrics["live_at_exit_bytes"].as_u64()), (&metrics["allocations"], Some(0)));
    let peak = metrics["peak_live_bytes"].as_u64().unwrap();
    assert!((8_000_000..8_200_000).contains(&peak), "{peak}");
    // Every block has a place, and what the places have is what there was.
    let rows = amy.rows(&run, "operations");
    for metric in ["allocations", "allocated_bytes", "frees", "copied_bytes"] {
        assert_eq!(sum(&rows, metric), metrics[metric].as_u64().unwrap_or(0), "{metric}");
    }
}

#[test]
fn goes_back_along_what_the_end_waited_for() {
    let amy = Profiler::new("path");
    let run = amy.run(&["--collect", "path", "tests/profile/way.amy"]);
    let ms = |name: &str| run["metrics"][name].as_f64().unwrap();
    assert!((ms("path_work_ms") + ms("path_outside_ms") + ms("path_ready_ms") - ms("elapsed_ms")).abs() < 0.01, "{run}");
    // The clock for 40 ms in a light task, then work in there and in the first thread.
    let finding = |kind: &str, function: &str| run["findings"].as_array().unwrap().iter().find(|f| f["kind"] == kind && f["requested_by"]["function"] == function).cloned().unwrap_or_default();
    let (work, sleep) = (finding("on-the-way", "work"), finding("on-the-way", "first"));
    assert!(work["path_work_ms"].as_f64() > Some(100.0) && sleep["path_outside_ms"].as_f64() > Some(39.0) && sleep["via"] == "sleep", "{run}");
    // Another thread works for as long, but nobody waits for that.
    assert!(finding("beside", "aside")["value"].as_f64() > Some(20.0) && finding("on-the-way", "aside").is_null(), "{run}");
}

#[test]
fn names_what_nobody_needed() {
    let amy = Profiler::new("waste");
    let run = amy.run(&["--collect", "waste", "tests/profile/needless.amy"]);
    let of_kind = |kind: &str| run["findings"].as_array().unwrap().iter().filter(|finding| finding["kind"] == kind).cloned().collect::<Vec<_>>();
    let copies = of_kind("needless-copies");
    let lines: HashSet<&str> = copies.iter().map(|copy| copy["requested_by"]["at"].as_str().unwrap().split(':').nth(1).unwrap()).collect();
    assert_eq!(lines, HashSet::from(["11", "12"]), "{run}");
    for copy in &copies {
        let fact = (copy["value"].as_u64(), copy["share"].as_f64(), copy["enough"].as_str(), copy["saves"]["allocations"].as_u64());
        assert_eq!(fact, (Some(100_000), Some(1.0), Some("borrow"), Some(100_000)), "{copy}");
        assert!(copy["why"]["reason"].as_str().unwrap().contains("belongs to something"), "{copy}");
    }
    // Room for four texts of 24 bytes in arrays with one: 20,000 of the orders, and as many of their last copy.
    assert_eq!((run["metrics"]["unused_bytes"].as_u64(), of_kind("unused-room").len()), (Some(40_000 * 72), 2), "{run}");

    // Copies that were changed, whose original was changed, and that went to another thread.
    let run = amy.run(&["--collect", "waste", "tests/profile/kept.amy"]);
    assert!(run["metrics"]["whole_copies"].as_u64() > Some(5000), "{run}");
    assert!(["needless_copies", "movable_copies"].iter().all(|name| run["metrics"].get(name).is_none()), "{run}");

    // What each round of a server leaves behind, but not what it needs for a round. The texts double their room twice.
    let run = amy.run(&["--collect", "waste", "tests/profile/grows.amy", "--", "1000"]);
    let growing: Vec<_> = run["findings"].as_array().unwrap().iter().filter(|finding| finding["kind"] == "only-grows").collect();
    assert!(growing.len() == 1 && growing[0]["fact"].as_str().unwrap().starts_with("`sessions` got 1000 entries and lost none"), "{run}");
    assert!((80..160).contains(&growing[0]["bytes_each"].as_u64().unwrap()) && run["metrics"].get("movable_copies").is_none(), "{run}");

    // One item in room for a million, of which nearly all has addresses but no memory.
    let reserved = amy.0.join("reserved.amy");
    fs::write(&reserved, "let xs: i64[] = [];\nxs.reserve(1 << 20);\nxs.push(1);\nprint(xs.length);\n").unwrap();
    let run = amy.run(&["--collect", "waste", reserved.to_str().unwrap()]);
    // A program that makes one large result, with much that it needs only for that, and one that it uses again and again.
    let result = amy.0.join("result.amy");
    let source = "let all: string[] = [];\nlet again: i64[] = [];\nfor (let i = 0; i < 20000; i++) { const parts = `${i},a name that is rather long`.split(\",\"); again.clear(); for (let k = 0; k < i % 9; k++) again.push(k); all.push(`${parts[1]} ${i} ${again.length}`) }\nprint(all.length);\n";
    fs::write(&result, source).unwrap();
    let made = amy.run(&["--collect", "waste", result.to_str().unwrap()]);
    assert!(made["findings"].as_array().unwrap().iter().all(|finding| finding["kind"] != "only-grows"), "{made}");
    let [untouched, unused] = ["untouched_bytes", "unused_bytes"].map(|name| run["metrics"][name].as_u64().unwrap_or(0));
    assert!(untouched > 8_000_000 && unused < 200_000, "{run}");
    assert_eq!(run["findings"].as_array().unwrap().last().unwrap()["kind"], "untouched", "{run}");
}

#[test]
fn leaves_out_one_cost() {
    let amy = Profiler::new("without");
    let of = |costs: &str, name: &str, source: &str| {
        let path = amy.0.join(name);
        fs::write(&path, source).unwrap();
        let (said, _) = amy.ask(&["without", costs, path.to_str().unwrap(), "--runs", "5"]);
        said["costs"].as_array().unwrap_or_else(|| panic!("{said}")).iter().map(|row| (row["cost"].as_str().unwrap().to_string(), row.clone())).collect::<HashMap<_, _>>()
    };
    // Nearly all it does is to copy.
    let copies = of("copies", "copies.amy", "function again(text: string): string { return text }\nconst all = \"some words \".repeat(100000);\nlet sum = 0;\nfor (let i = 0; i < 300; i++) { const copy = again(all); if (copy.endsWith(\" \")) sum += copy.length }\nprint(sum);\n");
    assert!(copies["copies"]["verdict"] == "found" && copies["copies"]["share"].as_f64() > Some(0.2), "{copies:?}");

    // The original changes after it was copied, so the copy has to be one. What a `drop` of the program does has to stay.
    let source = "struct Loud { name: string; mut drop() { print(`end of ${this.name}`) } }\nfunction all(): void { const loud: Loud = { name: \"a\" }; let text = \"a text of more than 23 bytes\".repeat(2); const copy = text; text.clear(); text.push(\"something else that is longer\"); print(`${loud.name} ${copy} ${text}`) }\nall();\n";
    let needed = of("copies,frees", "needed.amy", source);
    assert_eq!(needed["copies"]["verdict"], "refused", "{needed:?}");
    assert_ne!(needed["frees"]["verdict"], "refused", "{needed:?}");

    // A map asks for memory in its own way, and grows.
    let map = of("allocations,growth", "map.amy", "const all = new Map<i64, i64>();\nfor (let i = 0; i < 100000; i++) all.set(i, i);\nprint(all.size);\n");
    assert!(map.values().all(|row| row["verdict"] != "refused"), "{map:?}");

    // Large arrays that grow next to each other do not write into the next one.
    let arrays = of("allocations", "arrays.amy", "const a: i64[] = Array.withRoom(300000);\nconst b: i64[] = Array.withRoom(300000);\nfor (let i = 0; i < 1000000; i++) { a.push(i); b.push(-i) }\nlet sum = 0;\nfor (let i = 0; i < a.length; i++) sum = sum * 3 + a[i] - b[i];\nprint(sum);\n");
    assert_ne!(arrays["allocations"]["verdict"], "refused", "{arrays:?}");

    // 8 GB in all, of which it holds 8 MB at a time.
    let large = of("frees", "large.amy", "let sum = 0;\nfor (let i = 0; i < 1000; i++) { let xs: i64[] = []; xs.reserve(1 << 20); xs.push(i); sum += xs.length }\nprint(sum);\n");
    assert!(large["frees"]["verdict"] == "refused" && large["frees"]["fact"].as_str().unwrap().contains("4 GB"), "{large:?}");

    // An index that is outside ends the program, and nobody wants to see what it does instead.
    let ends = of("checks", "ends.amy", "const xs = [1, 2];\nlet i = 0;\nwhile (true) { print(xs[i]); i += 1 }\n");
    assert_eq!(ends["checks"]["verdict"], "refused", "{ends:?}");
    let kept: Vec<_> = fs::read_dir(amy.0.join("amy/profile/runs")).unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.is_file()).collect();
    assert!(kept.is_empty(), "{kept:?}");
}

#[test]
fn estimates_are_close_to_what_is_counted() {
    let amy = Profiler::new("estimates");
    let run = amy.run(&["tests/profile/memory.amy"]);
    let rows = amy.rows(&run, "operations");
    for metric in ["allocations", "allocated_bytes"] {
        let (all, counted) = (sum(&rows, metric) as f64, run["metrics"][metric].as_f64().unwrap());
        assert!((all / counted - 1.0).abs() < 0.35, "{metric}: {all} instead of {counted}");
    }
    // About 18,000 are recorded, so chance is no excuse.
    let run = amy.run(&["tests/profile/near_the_rate.amy"]);
    let (all, counted) = (sum(&amy.rows(&run, "operations"), "allocations") as f64, run["metrics"]["allocations"].as_f64().unwrap());
    assert!((all / counted - 1.0).abs() < 0.03, "{all} instead of {counted}");
}

#[test]
fn shows_copies_that_nobody_wrote() {
    let amy = Profiler::new("copies");
    let run = amy.run(&["--collect", "memory", "tests/profile/copies.amy"]);
    let rows = amy.rows(&run, "operations");
    let copies: Vec<Value> = rows.into_iter().filter(|row| row["operation"] == "implicit-copy").collect();
    assert_eq!((sum(&copies, "allocations"), sum(&copies, "allocated_bytes"), sum(&copies, "copied_bytes")), (5000, 5_000_000, 5_000_000), "{copies:?}");
    assert!(copies.iter().all(|row| row["function"] == "people" && row["at"].as_str().unwrap().starts_with("tests/profile/copies.amy:5:")), "{copies:?}");
}

/// LLVM writes out copies whose size it knows, and nothing is left to watch unless it is told not to.
#[test]
fn counts_copies_of_a_known_size() {
    let amy = Profiler::new("known-size");
    let program = amy.0.join("known.amy");
    fs::write(&program, "struct Item { name: string }\nfunction make(name: string, count: i64): Item[] {\n  const items: Item[] = []\n  for (let i = 0; i < count; i++) items.push({ name: name })\n  return items\n}\nprint(`${make(\"a name that has a length LLVM knows\", 3000).length}`)\n").unwrap();
    let run = amy.run(&["--collect", "memory", program.to_str().unwrap()]);
    let copies: u64 = amy.rows(&run, "operations").iter().filter(|row| row["operation"] == "implicit-copy").filter_map(|row| row["copies"].as_u64()).sum();
    assert_eq!(copies, 3000, "{run}");
}

/// Reading eight bytes at once is a `memcpy` too, but no copy. What a struct has no field for is not made, and the text is
/// read where it is, except for its last 128 bytes.
#[test]
fn reading_json_copies_only_its_end() {
    let amy = Profiler::new("json");
    let program = amy.0.join("json.amy");
    fs::write(&program, r#"struct Point { horizontal: i64, vertical: i64 }
const text = `{"horizontal":1,"nobody asked for this long key":["nor for a \\"text\\" that ${"goes on ".repeat(1000)}"],"vertical":2}`
let sum = 0
for (let i = 0; i < 1000; i++) sum += (try JSON.parse<Point>(text)).vertical
print(sum)
"#).unwrap();
    let run = amy.run(&["--collect", "memory", program.to_str().unwrap()]);
    assert!(run["metrics"]["copied_bytes"].as_u64() < Some(150_000), "{run}");
    assert!(run["metrics"]["allocations"].as_u64() < Some(100), "{run}");
}

/// The pieces of a body can be much smaller than the head before them. Reading that again for each took a million rounds here.
#[test]
fn a_server_reads_a_head_once_for_all_pieces_of_a_body() {
    let amy = Profiler::new("pieces");
    let run = amy.run(&["--collect", "counts", "tests/profile/pieces.amy"]);
    let rows = amy.rows(&run, "counts");
    let rounds: Vec<Value> = rows.into_iter().filter(|row| row["what"] == "iterations" && row["at"].as_str().unwrap().starts_with("amy:std/http.amy:")).collect();
    assert!((20_000..100_000).contains(&sum(&rounds, "runs")), "{rounds:?}");
}

/// Clang knows much about `malloc`, and once left out what tells samples in it from the profiler's own.
/// Texts of up to 1 KiB would not come from it.
#[test]
fn time_in_the_allocator_counts() {
    let amy = Profiler::new("allocator");
    let program = amy.0.join("many.amy");
    fs::write(&program, fs::read_to_string("tests/profile/copies.amy").unwrap().replace("print(`${people(\"x\".repeat(1000), 5000).length}`);", "for (let i = 0; i < 200; i++) print(`${people(\"x\".repeat(2000), 2000).length}`);")).unwrap();
    let run = amy.run(&[program.to_str().unwrap()]);
    let rows = amy.rows(&run, "operations");
    let cpu = |operation: &str| rows.iter().filter(|row| row["operation"] == operation).filter_map(|row| row["cpu_ms"].as_f64()).sum::<f64>();
    // Each text is made once and freed once.
    assert!(cpu("implicit-copy") > 0.3 * cpu("implicit-drop"), "{run}");
    assert!(run["metrics"]["profiler_cpu_ms"].as_f64() < run["metrics"]["cpu_ms"].as_f64(), "{run}");
}

#[test]
fn waiting_is_not_work() {
    let amy = Profiler::new("waits");
    let run = amy.run(&["tests/profile/waits.amy"]);
    assert_eq!(finding(&run, "waiting")["requested_by"]["function"], "pause", "{run}");
    let metrics = &run["metrics"];
    assert!(metrics["wait_ms"].as_f64().unwrap() >= 299.0 && metrics["cpu_ms"].as_f64().unwrap() < 100.0, "{metrics}");
}

#[test]
fn says_when_there_is_too_little_to_know() {
    let amy = Profiler::new("short");
    let run = amy.run(&["tests/profile/words.amy", "--", "x"]);
    finding(&run, "unresolved");
    assert!(run["next"].as_array().unwrap().iter().any(|next| next["argv"].as_array().unwrap().contains(&"counts".into())), "{run}");
}

#[test]
fn follows_all_threads() {
    let amy = Profiler::new("threads");
    for collect in ["time", "memory"] {
        let run = amy.run(&["--collect", collect, "tests/profile/threads.amy"]);
        let threads = amy.rows(&run, "threads");
        assert_eq!(threads.len() as u64, run["metrics"]["threads"].as_u64().unwrap());
        assert_eq!(sum(&threads, "allocations"), run["metrics"]["allocations"].as_u64().unwrap());
        assert_eq!((run["metrics"]["live_at_exit_bytes"].as_u64(), run["metrics"]["frees"].as_u64()), (Some(0), run["metrics"]["allocations"].as_u64()), "{run}");
        if collect == "time" {
            assert_eq!(finding(&run, "cpu")["requested_by"]["function"], "spin", "{run}");
        }
    }
}

#[test]
fn runs_the_program_as_it_is() {
    let amy = Profiler::new("as-it-is");
    // Arguments keep their limits, and names need not be ASCII.
    let folder = amy.0.join("ordner é 文件");
    fs::create_dir(&folder).unwrap();
    let file = folder.join("wörter \"x\".amy");
    fs::copy("tests/profile/words.amy", &file).unwrap();
    let run = amy.run(&[file.to_str().unwrap(), "--", "a", "b c", "", "--collect", "é"]);
    let printed = fs::read(run["target"]["stdout"]["path"].as_str().unwrap()).unwrap();
    assert_eq!(String::from_utf8(printed).unwrap(), "[a]\n[b c]\n[]\n[--collect]\n[é]\n");
    // Nothing of it is in the report, but whoever compares sees that there were some.
    let report = fs::read_to_string(amy.0.join("amy/profile/runs").join(run["run"].as_str().unwrap()).join("report.json")).unwrap();
    assert!(!report.contains("b c"));

    // With `--report`, it can stand where the program would.
    let report = amy.0.join("report.json");
    let output = amy.command(&["run", "--report", report.to_str().unwrap(), "tests/profile/endings.amy", "--", "quit"]).output().unwrap();
    assert_eq!((output.stdout.as_slice(), output.status.code()), (&b"before 2000\n"[..], Some(3)));
    let said: Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    assert_eq!((said["status"].as_str(), said["target"]["exit"].as_i64()), (Some("exited"), Some(3)));
    // That it did not even start stands there too.
    let report = amy.0.join("failed.json");
    let (said, status) = amy.ask(&["run", "--report", report.to_str().unwrap(), "there/is/none.amy"]);
    assert_eq!((status, &said), (20, &serde_json::from_slice(&fs::read(report).unwrap()).unwrap()));

    // However long the path is, `run` checks the size of the answer.
    let deep = (0..4).fold(amy.0.clone(), |folder, _| folder.join("d".repeat(180)));
    fs::create_dir_all(&deep).unwrap();
    let file = deep.join("words.amy");
    fs::copy("tests/profile/words.amy", &file).unwrap();
    let run = amy.run(&[file.to_str().unwrap()]);
    let next: Vec<&str> = run["next"][0]["argv"].as_array().unwrap().iter().skip(2).map(|arg| arg.as_str().unwrap()).collect();
    assert_eq!(amy.ask(&next).1, 0, "{run}");
}

#[test]
fn a_write_stays_whole() {
    let amy = Profiler::new("write");
    let report = amy.0.join("report.json");
    let mut child = amy.command(&["run", "--report", report.to_str().unwrap(), "tests/profile/one_write.amy"]).stdout(Stdio::piped()).spawn().unwrap();
    let (mut piece, mut got, mut output) = ([0; 512], 0, child.stdout.take().unwrap());
    while let Ok(size @ 1..) = std::io::Read::read(&mut output, &mut piece) {
        got += size;
    }
    assert_eq!((child.wait().unwrap().code(), got), (Some(0), 16_000_000), "{}", fs::read_to_string(report).unwrap());
}

#[test]
fn another_process_is_not_this_one() {
    let amy = Profiler::new("forks");
    for collect in ["time", "memory", "counts"] {
        let run = amy.run(&["--collect", collect, "tests/profile/forks.amy"]);
        assert_eq!(fs::read_to_string(run["target"]["stdout"]["path"].as_str().unwrap()).unwrap(), "0\n", "{run}");
        assert!((10..100).contains(&run["metrics"]["allocations"].as_u64().unwrap()), "{run}");
        if collect == "counts" {
            assert!(amy.rows(&run, "counts").iter().all(|row| row["runs"].as_u64() < Some(1000)), "{run}");
        }
    }
}

#[test]
fn tells_apart_how_it_ended() {
    let amy = Profiler::new("endings");
    let end = |how: &str| amy.ask(&["run", "--timeout", "2", "tests/profile/endings.amy", "--", how]);
    for (how, status, exit) in [("no", "ok", 0), ("quit", "exited", 10), ("panic", "exited", 10), ("abort", "killed", 11), ("forever", "timeout", 12)] {
        let (said, code) = end(how);
        assert_eq!((said["status"].as_str(), code), (Some(status), exit), "{how}: {said}");
        // Whatever happens, there is what happened until then.
        assert!(said["metrics"]["allocations"].as_u64() >= Some(1), "{how}: {said}");
        // That it did not do its work comes before what it cost.
        assert_eq!(said["findings"][0]["kind"] == "ended", status != "ok", "{how}: {said}");
        if how == "panic" {
            assert_eq!(said["findings"][0]["value"], 101);
        }
        if how == "forever" {
            assert_eq!(finding(&said, "cpu")["requested_by"]["at"].as_str().map(|at| at.starts_with("tests/profile/endings.amy:9:")), Some(true), "{said}");
        }
    }
    let run = |how: &str| end(how).0["run"].as_str().unwrap().to_string();
    let (said, status) = amy.ask(&["diff", &run("no"), &run("quit")]);
    assert_eq!((said["verdict"].as_str(), status), (Some("not-comparable"), 31), "{said}");
    for (args, status, exit) in [
        (&["run", "tests/cases/fail_callback_arity.amy"][..], "build-failure", 20),
        (&["run", "there/is/none.amy"], "build-failure", 20),
        (&["run"], "usage", 2),
        (&["run", "--colect", "time", "x.amy"], "usage", 2),
        (&["run", "--collect", "everything", "x.amy"], "usage", 2),
        (&["run", "--timeout", "-1", "x.amy"], "usage", 2),
        (&["show", "../runs"], "usage", 2),
        (&["show", "latest", "--focus", "nothing like this"], "usage", 2),
        (&["show", "latest", "--focus", "functions", "--sort", "beauty"], "usage", 2),
        (&["what"], "usage", 2),
    ] {
        let (said, code) = amy.ask(args);
        assert_eq!((said["status"].as_str(), code), (Some(status), exit), "{args:?}: {said}");
        assert!(said["message"].as_str().is_some_and(|message| !message.is_empty()));
    }
}

#[test]
fn damaged_reports_are_not_believed() {
    let amy = Profiler::new("damaged");
    let run = amy.run(&["tests/profile/words.amy"]);
    let path = amy.0.join("amy/profile/runs").join(run["run"].as_str().unwrap()).join("report.json");
    let whole = fs::read(&path).unwrap();
    let text = String::from_utf8(whole.clone()).unwrap();
    for damaged in [&whole[..whole.len() / 2], b"", b"{}", b"[1,2", text.replace("amy.profile/1", "amy.profile/9").as_bytes(), text.replace("\"frames\":[", "\"frames\":[7,").as_bytes()] {
        fs::write(&path, damaged).unwrap();
        let (said, code) = amy.ask(&["show", run["run"].as_str().unwrap()]);
        assert_eq!((said["status"].as_str(), code), (Some("tool-failure"), 1), "{said}");
    }
    fs::write(&path, whole).unwrap();
    assert_eq!(amy.ask(&["show", "latest"]).0["run"], run["run"]);
}

#[test]
fn shows_what_compiling_costs() {
    let amy = Profiler::new("build");
    let marker = amy.0.join("it-ran");
    let program = amy.0.join("program.amy");
    let calls = "const xs = [1, 2];\nprint(xs.map(x => x + 1).filter(x => { print(x); return true }).length);\nprint(xs.map(x => { print(x); return x }).some(x => x > 1));\n";
    fs::write(&program, format!("import {{ writeFile }} from \"fs\";\ntry writeFile(\"{}\", \"x\");\n{calls}", marker.display())).unwrap();
    let (built, status) = amy.ask(&["build", program.to_str().unwrap()]);
    assert_eq!((built["status"].as_str(), status), (Some("ok"), 0), "{built}");
    let between = amy.rows(&built, "between");
    assert_eq!(between.iter().map(|row| row["array"].as_str().unwrap()).collect::<Vec<_>>(), ["made", "gone"], "{between:?}");
    assert!(between[0]["at"].as_str().unwrap().ends_with("program.amy:5:7") && between[0]["why"].as_str().unwrap().contains("stops early"), "{between:?}");
    assert!(!marker.exists(), "building ran the program");
    assert_eq!(fs::read_dir(&amy.0).unwrap().count(), 2, "only the program and the store");
    let phases = amy.rows(&built, "phases");
    // What is inside of a step takes at most as long as the step.
    for phase in &phases {
        let inside: f64 = phases.iter().filter(|other| other["inside"] == phase["phase"]).map(|other| other["total_ms"].as_f64().unwrap()).sum();
        assert!(inside <= phase["total_ms"].as_f64().unwrap() + 0.01, "{phase}");
    }
    let steps: f64 = phases.iter().filter(|phase| phase["inside"].is_null()).map(|phase| phase["total_ms"].as_f64().unwrap()).sum();
    let metrics = &built["metrics"];
    assert!((steps + metrics["other_ms"].as_f64().unwrap() - metrics["elapsed_ms"].as_f64().unwrap()).abs() < 0.1);
    assert_eq!(built["run_cache"], "miss");
    let ran = Command::new(env!("CARGO_BIN_EXE_amy")).env("XDG_CACHE_HOME", &amy.0).arg("run").arg(&program).output().unwrap();
    assert!(ran.status.success() && marker.exists());
    assert_eq!(amy.ask(&["build", program.to_str().unwrap()]).0["run_cache"], "hit");
}

#[test]
fn finds_what_changed() {
    let amy = Profiler::new("diff");
    let program = amy.0.join("program.amy");
    let text = fs::read_to_string("tests/profile/copies.amy").unwrap();
    let run = |count: usize| {
        fs::write(&program, text.replace("5000", &count.to_string())).unwrap();
        amy.run(&["--collect", "memory", program.to_str().unwrap()])["run"].as_str().unwrap().to_string()
    };
    let (few, many, again) = (run(4000), run(8000), run(8000));
    // They print the count, so the program has to say that it did something else.
    let (said, status) = amy.ask(&["diff", &few, &many]);
    assert_eq!((said["verdict"].as_str(), status), (Some("not-comparable"), 31), "{said}");
    let row = said["rows"].as_array().unwrap().iter().find(|row| row["key"].as_str().unwrap().starts_with("implicit-copy|")).unwrap();
    assert_eq!((row["base"].as_u64(), row["candidate"].as_u64(), row["ratio"].as_f64()), (Some(4_000_000), Some(8_000_000), Some(2.0)));
    let (said, status) = amy.ask(&["diff", &many, &again]);
    assert_eq!((said["verdict"].as_str(), status), (Some("unchanged"), 0), "{said}");

    let text = text.replace(".length", ".length > 0");
    let run = |text: &str| {
        fs::write(&program, text).unwrap();
        amy.run(&["--collect", "memory", program.to_str().unwrap()])["run"].as_str().unwrap().to_string()
    };
    let (less, more) = (run(&text), run(&text.replace("5000", "6000")));
    let (said, status) = amy.ask(&["diff", &less, &more]);
    assert_eq!((said["verdict"].as_str(), status), (Some("regressed"), 30), "{said}");
    let (said, status) = amy.ask(&["diff", &more, &less]);
    assert_eq!((said["verdict"].as_str(), status), (Some("improved"), 0), "{said}");
    let other = amy.run(&["tests/profile/words.amy"]);
    assert_eq!(amy.ask(&["diff", &less, other["run"].as_str().unwrap()]).1, 31);
}

/// A baseline is a file, so it can be compared on another computer. With exact counts, one more is worse.
#[test]
fn compares_with_a_saved_baseline() {
    let amy = Profiler::new("baseline");
    let [program, base] = ["program.amy", "base.json"].map(|name| amy.0.join(name).to_str().unwrap().to_string());
    let text = "import { args } from \"process\"\nlet sum = 0\nfor (let i = 0; i < 1000; i++) sum += [i, 1].length\nprint(sum)\nif (args().length > 9) print(args().length)\n";
    let record = |text: &str, more: &[&str]| {
        fs::write(&program, text).unwrap();
        amy.ask(&[&["run", "--collect", "memory", &program], more].concat());
    };
    record(text, &[]);
    assert_eq!(amy.ask(&["export", "latest", &base]).0["format"], "baseline");
    let saved = fs::read_to_string(&base).unwrap();
    assert!(!saved.contains("/runs/") && !saved.contains("/objects/"), "{saved}");
    // Nothing is needed but the file.
    fs::remove_dir_all(amy.0.join("amy/profile/runs")).unwrap();
    let against = |text: &str, more: &[&str]| {
        record(text, more);
        amy.ask(&["diff", &base, "latest"])
    };
    let one_more = text.replace("print(sum)", "let list = [sum]\nfor (let i = 0; i < 9; i++) list.push(i)\nprint(list[0])");
    for (text, verdict, exit) in [(text, "unchanged", 0), (&one_more, "regressed", 30), (text, "unchanged", 0)] {
        let (said, status) = against(text, &[]);
        assert_eq!((said["verdict"].as_str(), said["judged"].as_str(), status), (Some(verdict), Some("exactly"), exit), "{said}");
        if exit == 30 {
            let change = |name: &str| said["metrics"].as_array().unwrap().iter().find(|row| row["metric"] == name).unwrap_or_else(|| panic!("no {name}: {said}"));
            assert_eq!(change("allocations")["delta"], 1, "{said}");
            // Nothing grew before, so there is a difference, but no ratio.
            let grown = change("reallocations");
            assert!(grown["base"] == 0 && grown["delta"].as_u64() > Some(0) && grown["ratio"].is_null() && grown["from_zero"] == true, "{said}");
        }
    }
    let (said, status) = against(text, &["--", "x"]);
    assert_eq!((said["message"].as_str(), status), (Some("they had other arguments"), 31), "{said}");
    fs::write(&base, &saved[..saved.len() / 2]).unwrap();
    assert_eq!(amy.ask(&["diff", &base, "latest"]).1, 1);
}

#[test]
fn compares_without_observing() {
    let amy = Profiler::new("compare");
    let slower = amy.0.join("slower.amy");
    fs::write(&slower, fs::read_to_string("tests/profile/callers.amy").unwrap().replace("print(", "if (spin(90000001) == -1) print(\"never\");\nprint(")).unwrap();
    let (said, status) = amy.ask(&["compare", "--runs", "5", "tests/profile/callers.amy", slower.to_str().unwrap()]);
    // On a busy computer, the same program can take twice as long. So this one does four times the work, and prints the same.
    assert_eq!((said["verdict"].as_str(), said["same_result"].as_bool(), status), (Some("regressed"), Some(true), 30), "{said}");
    let (said, _) = amy.ask(&["compare", "--runs", "3", "tests/profile/callers.amy", "tests/profile/copies.amy"]);
    assert_eq!(said["verdict"], "not-comparable");
    // Three runs of each could never prove anything.
    assert_eq!(amy.rows(&said, "trials").len(), 10);
    let (said, _) = amy.ask(&["compare", "--runs", "3", "tests/profile/callers.amy", "tests/profile/callers.amy"]);
    assert!(said["blind_spots"].as_array().unwrap().iter().any(|spot| spot["what"] == "same-program") && said["first_run_ms"].as_array().unwrap().len() == 2, "{said}");
}

/// The size of the environment decides where the stack begins, which can decide how fast a program is.
#[test]
fn compares_at_many_places_of_the_stack() {
    use std::os::unix::fs::PermissionsExt;
    let amy = Profiler::new("room");
    let [a, b] = ["a", "b"].map(|name| {
        let path = amy.0.join(name);
        fs::write(&path, format!("#!/bin/sh\nenv | wc -c >> \"$0.sizes\" # {name}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path.to_str().unwrap().to_string()
    });
    amy.ask(&["compare", "--runs", "9", &a, &b]);
    let [a, b] = [a, b].map(|path| fs::read_to_string(path + ".sizes").unwrap().lines().map(|size| size.trim().parse().unwrap()).collect::<Vec<u64>>());
    assert_eq!(a, b, "both programs get the same");
    // The first run only shows what they print.
    assert_eq!(a[1..].iter().collect::<HashSet<_>>().len(), 9, "{a:?}");
}

#[test]
fn explains_every_name_it_uses() {
    let amy = Profiler::new("names");
    let (help, _) = amy.ask(&["help", "all", "--json"]);
    let (short, _) = amy.ask(&["help"]);
    // It has the path of `amy`, which is longer in some folders than in others.
    let size = short.to_string().replace(env!("CARGO_BIN_EXE_amy"), "amy").len();
    assert!(size <= 4096, "{size}");
    for topic in short["topics"].as_object().unwrap().keys() {
        assert_eq!(amy.ask(&["help", topic]).0[topic], help[topic]);
    }
    assert_eq!(amy.ask(&["help", "peak_live_bytes"]).0["metrics"]["peak_live_bytes"], help["metrics"]["peak_live_bytes"]);
    assert_eq!(amy.ask(&["help", "nonsense"]).1, 2);
    // What is written for people has the same names.
    let written = include_str!("../../../docs/profiler.md").split('`').skip(1).step_by(2).filter(|name| name.contains('_') && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
    let all = help.to_string();
    written.for_each(|name| assert!(all.contains(&format!("\"{name}\"")) || ["requested_by", "done_in"].contains(&name), "{name} is only in the documentation"));
    let mut from_outside = HashSet::new();
    let programs = [&["run", "tests/profile/memory.amy"][..], &["run", "--collect", "memory", "tests/profile/copies.amy"], &["run", "--collect", "waste", "tests/profile/needless.amy"], &["run", "--collect", "path", "tests/profile/way.amy"], &["run", "--collect", "counts", "tests/profile/callers.amy"], &["run", "tests/profile/threads.amy"], &["run", "tests/profile/holding.amy"], &["run", "--repeat", "3", "tests/profile/uneven.amy"], &["build", "tests/profile/words.amy"]];
    for args in programs {
        let (run, _) = amy.ask(args);
        all_is_explained(&amy, &help, &run);
        // What it proposes works as it is.
        for next in run["next"].as_array().unwrap() {
            let argv: Vec<&str> = next["argv"].as_array().unwrap().iter().map(|arg| arg.as_str().unwrap()).collect();
            assert_eq!(argv[..2], [env!("CARGO_BIN_EXE_amy"), "profile"]);
            // Not every computer lets its processor count. It takes long, so once is enough.
            if let Some(what) = argv.iter().find(|arg| ["counters", "branches", "misses", "kernel"].contains(arg)) {
                assert!(!from_outside.insert(what.to_string()) || [0, 1, 13].contains(&amy.ask(&argv[2..]).1), "{next}");
                continue;
            }
            // What was slower the second time is an answer, too.
            assert!([0, 30].contains(&amy.ask(&argv[2..]).1), "{next}");
        }
    }
}

/// Nothing is in the overview or a table of a run that `help` does not know, and each row that proves something is there.
fn all_is_explained(amy: &Profiler, help: &Value, run: &Value) {
    let known = help["metrics"].as_object().unwrap();
    assert!(run.to_string().len() <= help["limits"]["overview_bytes"].as_u64().unwrap() as usize);
    for name in run["metrics"].as_object().unwrap().keys() {
        assert!(known.contains_key(name), "{name} has no meaning");
    }
    for table in help["tables"].as_object().unwrap().keys() {
        for row in amy.rows(run, table) {
            let names = row.as_object().unwrap().iter().filter(|(_, value)| value.is_number()).map(|(name, _)| name);
            names.for_each(|name| assert!(known.contains_key(name) || name.ends_with("_share"), "{name} in {table} has no meaning"));
        }
    }
    for finding in run["findings"].as_array().unwrap() {
        assert!(help["findings"].get(finding["kind"].as_str().unwrap()).is_some(), "{finding}");
        assert!(finding["operation"].is_null() || help["operations"].get(finding["operation"].as_str().unwrap()).is_some());
        for id in finding["evidence"].as_array().into_iter().flatten() {
            let (said, status) = amy.ask(&["show", run["run"].as_str().unwrap(), "--focus", id.as_str().unwrap()]);
            assert_eq!((&said["row"]["id"], status), (id, 0), "{said}");
        }
    }
}

#[test]
fn long_tables_come_in_parts() {
    let amy = Profiler::new("parts");
    let run = amy.run(&["--collect", "memory", "tests/profile/threads.amy"]);
    let whole = amy.rows(&run, "stacks");
    assert!(whole.len() > 10, "{}", whole.len());
    assert_eq!(amy.rows_by(&run, "stacks", "5"), whole);
}

/// Whoever is stopped takes the program along.
#[test]
fn leaves_nothing_running() {
    let amy = Profiler::new("stopped");
    let program = amy.0.join("lonely.amy");
    fs::copy("tests/profile/endings.amy", &program).unwrap();
    let output = amy.0.join("printed");
    let mut profiler = amy.command(&["run", "--stdout", output.to_str().unwrap(), program.to_str().unwrap(), "--", "forever"]).stdout(Stdio::null()).spawn().unwrap();
    let runs = amy.0.join("amy/profile/runs");
    // The program writes here once it is being watched.
    while !fs::read_dir(&runs).into_iter().flatten().flatten().any(|run| fs::read(run.path().join("raw")).is_ok_and(|raw| raw.starts_with(b"AMYPROF1"))) {
        assert!(profiler.try_wait().unwrap().is_none(), "it ended before there was anything to see");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    profiler.kill().unwrap();
    profiler.wait().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let all = Command::new("ps").args(["-Ao", "command"]).output().unwrap().stdout;
    let all = String::from_utf8_lossy(&all);
    let store = amy.0.display().to_string();
    assert!(!all.lines().any(|line| line.contains(&store)), "{all}");
}

/// Input and output of any size go straight through.
#[test]
fn passes_on_what_is_not_text() {
    let amy = Profiler::new("bytes");
    let input: Vec<u8> = (0..3_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
    let mut child = amy.command(&["run", "tests/profile/pass.amy"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn({
        let input = input.clone();
        move || stdin.write_all(&input).unwrap()
    });
    let (run, status) = read(child.wait_with_output().unwrap());
    writer.join().unwrap();
    assert_eq!(status, 0, "{run}");
    assert!(fs::read(run["target"]["stdout"]["path"].as_str().unwrap()).unwrap() == input);
    assert_eq!((run["metrics"]["read_bytes"].as_u64(), run["metrics"]["written_bytes"].as_u64()), (Some(3_000_000), Some(3_000_000)));
}

/// The first finding of that kind.
fn finding<'a>(run: &'a Value, kind: &str) -> &'a Value {
    run["findings"].as_array().unwrap().iter().find(|finding| finding["kind"] == kind).unwrap_or_else(|| panic!("no {kind}: {run}"))
}

#[test]
fn repeated_runs_keep_the_worst() {
    let amy = Profiler::new("repeat");
    let state = amy.0.join("state");
    // Commands with a long path take the room of the answer, but what was found goes first.
    let deep = amy.0.join("d".repeat(120));
    fs::create_dir_all(&deep).unwrap();
    let program = deep.join("unsteady.amy");
    fs::copy("tests/profile/unsteady.amy", &program).unwrap();
    let (run, _) = amy.ask(&["run", "--repeat", "6", program.to_str().unwrap(), "--", state.to_str().unwrap()]);
    assert_eq!(fs::read_to_string(&state).unwrap().len(), 6, "it has to run six times, not more");
    let (repeated, first) = (&run["repeated"], &run["findings"][0]);
    assert_eq!((repeated["runs"].as_u64(), first["kind"].as_str(), first["evidence"][0].as_str()), (Some(6), Some("unsteady"), Some("tr3")), "{run}");
    assert!(first["ratio"].as_f64() > Some(3.0) && first["differs"]["cpu_ms"]["here"] == run["metrics"]["cpu_ms"], "{first}");
    assert!(finding(&run, "cpu")["called_from"].as_str().unwrap().starts_with("rare "), "{run}");
    let trials = amy.rows(&run, "trials");
    assert_eq!(trials.len(), 6);
    // The one like most and all together are runs of their own.
    let show = |which: &str| amy.ask(&["show", repeated[which].as_str().unwrap()]).0;
    assert!(show("typical")["metrics"]["cpu_ms"].as_f64() < run["metrics"]["cpu_ms"].as_f64());
    let samples: u64 = trials.iter().filter_map(|trial| trial["samples"].as_u64()).sum();
    assert_eq!(show("all")["metrics"]["samples"].as_u64(), Some(samples));
    let (said, _) = amy.ask(&["diff", repeated["typical"].as_str().unwrap(), run["run"].as_str().unwrap()]);
    let row = &said["rows"][0];
    // Without a ratio if the short run got no sample, on a busy computer.
    assert!(row["key"].as_str().unwrap().contains("|spin|") && row["candidate"].as_f64() > row["base"].as_f64().map(|base| base * 3.0), "{said}");
    // Nothing else is left behind.
    assert_eq!(fs::read_dir(amy.0.join("amy/profile/runs")).unwrap().count(), 3);
    assert_eq!(fs::read_dir(amy.0.join("amy/profile/runs").join(run["run"].as_str().unwrap())).unwrap().count(), 2);

    // One that fails now and then is what to look at, even if it is fast.
    let program = amy.0.join("fails.amy");
    fs::write(&program, "import { readFile, writeFile } from \"fs\";\nimport { args, quit } from \"process\";\nconst before = try readFile(args()[0]) catch \"\";\ntry writeFile(args()[0], before + \"x\");\nif (before.length == 1) quit(3);\n").unwrap();
    let (said, status) = amy.ask(&["run", "--repeat", "4", program.to_str().unwrap(), "--", amy.0.join("other").to_str().unwrap()]);
    assert_eq!((status, said["target"]["exit"].as_i64(), &said["repeated"]["ended"]), (10, Some(3), &serde_json::json!({ "exit 0": 3, "exit 3": 1 })), "{said}");
    assert_eq!(amy.ask(&["run", "--repeat", "2", "--stdout", "/dev/null", "tests/profile/words.amy"]).1, 2);
}

#[test]
fn says_when_one_thread_does_it_all() {
    let amy = Profiler::new("uneven");
    let run = amy.run(&["tests/profile/uneven.amy"]);
    let kinds: Vec<&str> = run["findings"].as_array().unwrap().iter().map(|finding| finding["kind"].as_str().unwrap()).collect();
    // That the first thread waits for the others is no news. Where the system does not say that they were ready and had no
    // processor, it can look as if nobody worked.
    if run["metrics"]["queued_ms"].is_number() {
        assert!(kinds.iter().position(|kind| *kind == "uneven") < kinds.iter().position(|kind| *kind == "waiting") && kinds.last() == Some(&"waiting"), "{run}");
    }
    assert!(finding(&run, "uneven")["value"].as_f64() > Some(0.8), "{run}");
    // Less than 1.5 ran at once, so nearly all that `spin` took is what the program waits for.
    let cpu = finding(&run, "cpu");
    assert!(run["metrics"]["parallelism"].as_f64() < Some(1.5) && cpu["wall_ms"].as_f64() > cpu["value"].as_f64().map(|cpu| cpu * 0.7), "{run}");
    let repeated = amy.run(&["--repeat", "2", "tests/profile/uneven.amy"]);
    let (all, _) = amy.ask(&["show", repeated["repeated"]["all"].as_str().unwrap()]);
    assert!(all["metrics"]["parallelism"].as_f64() < Some(1.5) && finding(&all, "waiting")["other_threads_cpu_ms"].is_number(), "{all}");
    // The same work, shared by all, costs the program only a part of its time.
    let run = amy.run(&["tests/profile/threads.amy"]);
    let cpu = finding(&run, "cpu");
    if run["metrics"]["parallelism"].as_f64() > Some(3.0) {
        assert!(cpu["wall_ms"].as_f64().unwrap() < cpu["value"].as_f64().unwrap() / 2.5, "{run}");
    }
    let timeline = amy.rows(&run, "timeline");
    let sum = |metric: &str| timeline.iter().filter_map(|row| row[metric].as_f64()).sum::<f64>();
    let (busy, cpu) = (sum("busy_ms"), sum("cpu_ms"));
    let metric = |name: &str| run["metrics"][name].as_f64().unwrap();
    assert!((2..=128).contains(&timeline.len()) && busy <= metric("elapsed_ms") * 1.05 && cpu > metric("cpu_ms") * 0.7 && cpu < metric("cpu_ms") * 1.15, "{busy} {cpu} {run}");
}

#[test]
fn finds_who_holds_a_lock() {
    let amy = Profiler::new("holding");
    // A busy computer can stop one of the others while it has the lock, and then all did wait for that one. But not each time.
    let found = |run: &Value| {
        let (holding, waited) = (finding(run, "holding"), run["metrics"]["lock_wait_ms"].as_f64().unwrap());
        assert!(holding["share"].as_f64() <= Some(1.0), "{run}");
        holding["requested_by"]["function"] == "careless" && holding["value"].as_f64().unwrap() > waited * 0.5
    };
    let runs: Vec<Value> = (0..3).map(|_| amy.run(&["tests/profile/holding.amy"])).take_while(|run| !found(run)).collect();
    assert!(runs.len() < 3, "{runs:?}");
}

/// A handler of a signal can have a stack that the profiler gets no word of.
#[test]
fn follows_other_stacks() {
    let amy = Profiler::new("stacks");
    let system = if cfg!(target_os = "macos") { "macos" } else { "linux" };
    let run = amy.run(&["--collect", "memory", "tests/profile/stacks.amy", "--", system]);
    let here = &finding(&run, "allocations");
    assert_eq!((here["requested_by"]["function"].as_str(), here["value"].as_u64()), (Some("handle"), Some(3000)), "{run}");
    let run = amy.run(&["tests/profile/stacks.amy", "--", system]);
    assert!(finding(&run, "cpu")["called_from"].as_str().unwrap().starts_with("elsewhere "), "{run}");
}

#[test]
fn tells_how_long_memory_lives() {
    let amy = Profiler::new("lifetimes");
    let run = amy.run(&["--collect", "memory", "tests/profile/lifetimes.amy"]);
    let rows = amy.rows(&run, "operations");
    let of = |function: &str, metric: &str| sum(&rows.iter().filter(|row| row["function"] == function).cloned().collect::<Vec<_>>(), metric);
    assert_eq!((of("short", "allocations"), of("short", "temporary_allocations"), of("short", "freed_elsewhere")), (5000, 5000, 0));
    assert!(of("long", "allocations") >= 4000 && of("long", "temporary_allocations") < 10, "{rows:?}");
    assert!(of("made", "freed_elsewhere") >= 3000, "{rows:?}");
}

/// One generic function with many types is what makes large programs slow to compile.
#[test]
fn finds_what_is_there_many_times() {
    let amy = Profiler::new("generic");
    let program = amy.0.join("generic.amy");
    let mut text = String::from("function twice<T>(x: T): T[] {\n  const all: T[] = [];\n  for (let i = 0; i < 3; i++) all.push(x);\n  return all;\n}\nlet sum = 0;\n");
    for i in 0..60 {
        // Of different sizes, since a linker can keep one of all functions with the same code.
        let fields = |value: &str| (0..=i).map(|field| format!("f{field}: {value}")).collect::<Vec<_>>().join(", ");
        text += &format!("struct S{i} {{ {} }}\nsum += twice<S{i}>({{ {} }}).length;\n", fields("i64"), fields("sum"));
    }
    fs::write(&program, text + "print(`${sum}`);\n").unwrap();
    let (built, status) = amy.ask(&["build", program.to_str().unwrap()]);
    assert_eq!(status, 0, "{built}");
    let sizes = amy.rows(&built, "sizes");
    let grow = sizes.iter().find(|row| row["same_name"].as_u64() >= Some(60)).unwrap_or_else(|| panic!("{sizes:?}"));
    assert!(grow["ir_lines"].as_u64() > Some(600) && grow["share"].as_f64() > Some(0.2), "{grow}");
}

/// Whatever it cannot do, it says so in the same form.
#[test]
fn says_what_it_may_not_do() {
    use std::os::unix::fs::PermissionsExt;
    let amy = Profiler::new("rights");
    let may = |path: &std::path::Path, mode| fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    let store = amy.0.join("closed");
    fs::create_dir(&store).unwrap();
    may(&store, 0o500);
    // Nothing is closed to an administrator, which one is in most containers.
    let closed = fs::write(store.join("try"), "").is_err();
    let ask = |environment: [&str; 2], args: &[&str]| read(amy.command(args).env(environment[0], environment[1]).output().unwrap());
    if closed {
        let (said, status) = ask(["XDG_CACHE_HOME", store.to_str().unwrap()], &["run", "tests/profile/words.amy"]);
        assert_eq!((said["status"].as_str(), status), (Some("tool-failure"), 1), "{said}");
        let secret = amy.0.join("secret.amy");
        fs::write(&secret, "print(`1`);\n").unwrap();
        may(&secret, 0);
        let (said, status) = amy.ask(&["run", secret.to_str().unwrap()]);
        assert_eq!((said["status"].as_str(), status), (Some("build-failure"), 20), "{said}");
    }
    may(&store, 0o700);
    let (said, status) = ask(["AMY_CLANG", "/nonexistent/clang"], &["run", "tests/profile/words.amy"]);
    assert_eq!((said["status"].as_str(), status), (Some("tool-failure"), 1), "{said}");
    assert!(said["message"].as_str().unwrap().contains("/nonexistent/clang"));
    assert_eq!(amy.ask(&["run", "--report", "/nonexistent/x.json", "tests/profile/words.amy"]).1, 1);
}

/// A program that prints without end does not fill the disk, and nobody claims to have all of it.
#[test]
fn keeps_only_so_much_output() {
    let amy = Profiler::new("noisy");
    let program = amy.0.join("noisy.amy");
    fs::write(&program, "const line = \"y\".repeat(1048575);\nfor (let i = 0; i < 900; i++) print(line);\n").unwrap();
    let run = amy.run(&[program.to_str().unwrap()]);
    let (stdout, written) = (&run["target"]["stdout"], run["metrics"]["written_bytes"].as_u64().unwrap());
    let kept = fs::metadata(stdout["path"].as_str().unwrap()).unwrap().len();
    assert_eq!((written, stdout["bytes"].as_u64()), (900 << 20, Some(kept)), "{run}");
    // Some is written while the file is being emptied, and nobody knows how much.
    let gone = stdout["dropped_bytes"].as_u64().unwrap_or(0);
    assert!(kept < written && gone > 0 && kept + gone <= written, "{kept} {gone}");
}

/// A thread that ends takes its stack with it, whether somebody looks at it or not. And new ones take the place of old ones.
#[test]
fn threads_can_end() {
    let amy = Profiler::new("ending");
    for collect in ["time", "time", "time", "memory"] {
        let run = amy.run(&["--collect", collect, "tests/profile/ending_threads.amy"]);
        let started: u64 = fs::read_to_string(run["target"]["stdout"]["path"].as_str().unwrap()).unwrap().trim().parse().unwrap();
        assert_eq!((run["metrics"]["threads"].as_u64(), started >= 1000), (Some(started + 1), true), "{run}");
        let threads = amy.rows(&run, "threads");
        assert_eq!((threads.len(), threads.iter().map(|row| row["shared_by"].as_u64().unwrap_or(1)).sum::<u64>()), (256, started + 1));
    }
    // Those that find no place are still counted, and it says so.
    let (run, _) = amy.ask(&["run", "--collect", "memory", "tests/profile/crowd.amy"]);
    let threads = amy.rows(&run, "threads");
    assert_eq!((threads.len(), &run["metrics"]["threads"], &run["status"], threads[256]["shared_by"].as_u64()), (257, &Value::from(301), &Value::from("partial"), Some(45)), "{run}");
    assert_eq!(sum(&threads, "allocations"), run["metrics"]["allocations"].as_u64().unwrap());
    assert!(run["blind_spots"].to_string().contains("45 threads"), "{run}");
}

/// Being looked at must not wake a program up.
#[test]
fn sleeps_are_whole() {
    let amy = Profiler::new("sleeps");
    for _ in 0..3 {
        let run = amy.run(&["tests/profile/sleeps.amy"]);
        assert_eq!(fs::read_to_string(run["target"]["stdout"]["path"].as_str().unwrap()).unwrap(), "0\n", "some ended early");
        // One in a millisecond would be 1. A busy computer gives fewer.
        let metrics = &run["metrics"];
        assert!(metrics["samples"].as_f64().unwrap() > 0.2 * metrics["cpu_ms"].as_f64().unwrap(), "{metrics}");
        assert!(metrics["page_faults"].as_u64() >= Some(1), "{metrics}");
        // macOS does not count every wait.
        assert!(cfg!(target_os = "macos") || metrics["voluntary_switches"].as_u64() >= Some(400), "{metrics}");
    }
}

#[test]
fn shows_who_calls_whom_and_what_llvm_says() {
    let amy = Profiler::new("tree");
    let run = amy.run(&["tests/profile/callers.amy"]);
    let tree = amy.rows(&run, "tree");
    let share = |name: &str| tree.iter().filter(|row| row["function"].as_str().unwrap().contains(name)).filter_map(|row| row["total_share"].as_f64()).fold(0.0, f64::max);
    assert!((0.8..=0.97).contains(&share("heavy")) && share("light") < 0.2, "{tree:?}");
    let remarks = amy.rows(&run, "remarks");
    // The loop of `spin` needs the result of the last round in each.
    assert!(remarks[0]["at"].as_str().unwrap().starts_with("tests/profile/callers.amy:") && remarks[0]["self_ms"].as_f64() > Some(1.0), "{}", remarks[0]);
    assert!(remarks.iter().any(|row| row["pass"] == "loop-vectorize" && !row["says"].as_str().unwrap().is_empty()));

    let (built, _) = amy.ask(&["build", "tests/profile/callers.amy"]);
    let sizes = amy.rows(&built, "sizes");
    assert!(sizes.iter().all(|row| row["code_bytes"].as_u64().unwrap() > 0) && sum(&sizes, "code_bytes") <= built["metrics"]["code_bytes"].as_u64().unwrap(), "{sizes:?}");
    assert!(built["metrics"]["code_bytes"].as_u64() < built["metrics"]["executable_bytes"].as_u64());
}

/// The fields of a message of protocol buffers: numbers, or bytes.
fn fields(mut bytes: &[u8]) -> Vec<(u64, u64, Vec<u8>)> {
    fn varint(bytes: &mut &[u8]) -> u64 {
        let mut number = 0;
        for shift in (0..).step_by(7) {
            let byte = bytes[0];
            *bytes = &bytes[1..];
            number |= u64::from(byte & 127) << shift;
            if byte < 128 {
                return number;
            }
        }
        unreachable!()
    }
    let mut all = Vec::new();
    while !bytes.is_empty() {
        let (key, value) = (varint(&mut bytes), varint(&mut bytes));
        let content = if key & 7 == 2 { bytes[..value as usize].to_vec() } else { Vec::new() };
        bytes = &bytes[content.len()..];
        all.push((key >> 3, value, content));
    }
    all
}

#[test]
fn other_programs_can_read_it() {
    let amy = Profiler::new("export");
    let run = amy.run(&["tests/profile/callers.amy"]);
    let total: f64 = amy.rows(&run, "operations").iter().filter_map(|row| row["cpu_ms"].as_f64()).sum();
    let [pprof, lines] = ["stacks.pb", "stacks.txt"].map(|name| amy.0.join(name));
    for path in [&pprof, &lines] {
        assert_eq!(amy.ask(&["export", "latest", path.to_str().unwrap()]).1, 0);
        // What is there stays.
        assert_eq!(amy.ask(&["export", "latest", path.to_str().unwrap()]).1, 2);
    }
    let text = fs::read_to_string(lines).unwrap();
    let sum: f64 = text.lines().map(|line| line.rsplit_once(' ').unwrap().1.parse::<f64>().unwrap() / 1e3).sum();
    assert!((sum - total).abs() < 1.0 && text.lines().any(|line| line.contains(";heavy;spin ")), "{sum} {total} {text}");

    let profile = fields(&fs::read(pprof).unwrap());
    let texts: Vec<String> = profile.iter().filter(|field| field.0 == 6).map(|field| String::from_utf8(field.2.clone()).unwrap()).collect();
    let types: Vec<&str> = profile.iter().filter(|field| field.0 == 1).map(|field| &*texts[fields(&field.2)[0].1 as usize]).collect();
    let cpu = types.iter().position(|name| *name == "cpu").unwrap();
    // The numbers of a list stand one after the other, as if each were a key with a value.
    let sum: u64 = profile.iter().filter(|field| field.0 == 2).map(|field| {
        let mut values = Vec::new();
        let (mut number, mut shift) = (0, 0);
        for byte in &fields(&field.2)[1].2 {
            number |= u64::from(byte & 127) << shift;
            shift += 7;
            if *byte < 128 {
                values.push(number);
                (number, shift) = (0, 0);
            }
        }
        assert_eq!(values.len(), types.len());
        values[cpu]
    }).sum();
    assert!((sum as f64 / 1e6 - total).abs() < 1.0 && texts[0].is_empty() && texts.iter().any(|text| text == "spin"));
}

/// With little input, `mix` takes most of the time. With much, it is `isKnown`.
#[test]
fn finds_what_grows_faster_than_the_input() {
    let amy = Profiler::new("growing");
    let words = |count: usize| {
        let path = amy.0.join(format!("{count}.txt"));
        fs::write(&path, (0..count).map(|i| format!("{i:07}")).collect::<Vec<_>>().join(" ")).unwrap();
        path.to_str().unwrap().to_string()
    };
    let (small, large) = (words(500), words(1000));
    let (said, status) = amy.ask(&["grow", "tests/profile/growing.amy", "--", &small, "--", &large]);
    assert_eq!((said["verdict"].as_str(), said["input"]["from"].as_str(), status), (Some("superlinear"), Some("read_bytes"), 0), "{said}");
    let findings = said["findings"].as_array().unwrap();
    let first = &findings[0];
    assert_eq!((first["requested_by"]["function"].as_str(), first["small"].as_u64(), first["value"].as_u64()), (Some("isKnown"), Some(500 * 499 / 2), Some(1000 * 999 / 2)), "{said}");
    assert!((1.95..2.05).contains(&first["power"].as_f64().unwrap()) && first["share"].as_f64() < Some(0.25) && first["share_at_10x"].as_f64() > Some(0.6), "{first}");
    // What compares texts runs as often or more, but only because `isKnown` calls it.
    assert_eq!(findings.len(), 1, "{said}");
    assert!(!said["findings"].to_string().contains("mix"), "{said}");
    let id = first["evidence"][0].as_str().unwrap();
    assert_eq!(amy.ask(&["show", said["large"].as_str().unwrap(), "--focus", id]).0["row"]["runs"], first["value"]);
    assert!(said.to_string().len() <= 4096, "{}", said.to_string().len());

    let (from_input, _) = amy.ask(&["grow", "tests/profile/growing.amy", "--stdin", &small, "--stdin", &large, "--", "/dev/stdin"]);
    assert_eq!((&from_input["findings"][0]["value"], &from_input["input"]), (&first["value"], &said["input"]), "{from_input}");

    // Someone who knows the size better is believed. Then the same numbers mean something else.
    let (said, _) = amy.ask(&["grow", "tests/profile/growing.amy", "--times", "4", "--", &small, "--", &large]);
    assert_eq!((said["verdict"].as_str(), said["input"]["ratio"].as_f64()), (Some("in-proportion"), Some(4.0)), "{said}");
    // What cannot be known is not guessed.
    let (said, status) = amy.ask(&["grow", "tests/profile/callers.amy", "--", "a", "--", "b"]);
    assert!(status == 2 && said["hint"].as_str().unwrap().contains("--times"), "{said}");
    for wrong in [&["grow", "tests/profile/growing.amy"][..], &["grow", "tests/profile/growing.amy", "--", "a", "--", "a"], &["grow", "tests/profile/growing.amy", "--", "a", "--", "b", "--", "c"]] {
        assert_eq!(amy.ask(wrong).1, 2, "{wrong:?}");
    }
}

/// The four answers that a change can get, and that it stops at once if there is nothing to measure.
/// One program from two compilers, which here are the same one, and a change of one function.
#[test]
fn says_why_it_takes_longer() {
    let amy = Profiler::new("cause");
    let old = "tests/profile/callers.amy";
    let this = env!("CARGO_BIN_EXE_amy");
    let (help, _) = amy.ask(&["help", "all"]);
    let (said, status) = amy.ask(&["compare", old, "--before", this]);
    assert_eq!((said["cause"]["what"].as_str(), said["verdict"].as_str(), said["runs_each"].as_u64(), status), (Some("same-code"), Some("unchanged"), Some(0), 0), "{said}");

    // One more step in a loop. How long that takes is lost on a busy computer, but not how many instructions it is.
    let text = fs::read_to_string(old).unwrap();
    let more = amy.0.join("more.amy");
    fs::write(&more, text.replace("print(", "if (spin(20000001) == -1) print(\"never\");\nprint(")).unwrap();
    let more = more.to_str().unwrap();
    let (code, _) = amy.ask(&["compare", old, more, "--runs", "0"]);
    assert_eq!((code["cause"]["what"].as_str(), &code["first_run_ms"], code["code"]["same"].as_u64() > Some(5)), (Some("not-measured"), &Value::Null, true), "{code}");
    assert!(!code["code"]["changed"].as_array().unwrap().is_empty(), "{code}");
    let (said, _) = amy.ask(&["compare", old, more, "--runs", "7"]);
    assert_eq!(said["code"], code["code"]);
    let parts: Vec<Vec<f64>> = said["parts"].as_object().unwrap().values().map(|pair| pair.as_array().unwrap().iter().map(|part| part.as_f64().unwrap()).collect()).collect();
    let elapsed = said["metrics"].as_array().unwrap().iter().find(|row| row["metric"] == "elapsed_ms").unwrap();
    for (which, name) in ["a", "b"].into_iter().enumerate() {
        assert!((parts.iter().map(|pair| pair[which]).sum::<f64>() - elapsed[name].as_f64().unwrap()).abs() < 0.01, "{said}");
    }
    if help["this_system"]["instructions_and_cycles"] == true {
        assert_eq!(said["cause"]["what"], "more-work", "{said}");
        let function = &said["cause"]["functions"][0];
        assert!(function["function"] == "spin" || function["built_in"].as_array().unwrap().iter().any(|name| name == "spin"), "{said}");
    }
    for name in said["parts"].as_object().unwrap().keys().chain(said["counts"].as_object().unwrap().keys()).map(String::as_str).chain(said["metrics"].as_array().unwrap().iter().map(|row| row["metric"].as_str().unwrap())) {
        assert!(help["metrics"].get(name).is_some(), "{name} has no meaning");
    }
}

#[test]
fn checks_a_change() {
    let amy = Profiler::new("check");
    let text = fs::read_to_string("tests/profile/callers.amy").unwrap();
    let old = "tests/profile/callers.amy";
    let changed = |name: &str, text: String| {
        let path = amy.0.join(name);
        fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_string()
    };
    let slower = changed("slower.amy", text.replace("print(", "if (spin(30000001) == -1) print(\"never\");\nprint("));
    let (said, status) = amy.ask(&["check", "--runs", "5", old, &slower]);
    assert_eq!((said["work"].as_str(), said["same_result"].as_bool()), (Some("more"), Some(true)), "{said}");
    // How long it takes is for `compares_without_observing` to test. A busy computer can hide it.
    assert_eq!(status == 30, said["verdict"] == "regressed", "{said}");
    // The copy has another name and is in another folder, but its functions are still the same ones.
    let row = &said["rows"][0];
    assert_eq!((row["key"].as_str(), row["base"].as_u64(), row["candidate"].as_u64()), (Some("iterations|tests/profile/callers.amy|spin"), Some(30_000_000), Some(60_000_001)), "{said}");
    assert!(said["changed"][0]["metric"] == "runs" && said["meaning"].is_string(), "{said}");
    assert!(said["findings"].as_array().unwrap().iter().all(|finding| finding["kind"] != "build") && said.to_string().len() <= 4096, "{said}");
    for next in said["next"].as_array().unwrap().iter().filter(|next| next["runs_program"] == false) {
        let argv: Vec<&str> = next["argv"].as_array().unwrap()[2..].iter().map(|arg| arg.as_str().unwrap()).collect();
        assert!([0, 30].contains(&amy.ask(&argv).1), "{next}");
    }

    // As fast, but something large stays around. How much is resident does not depend on how busy the computer is.
    let larger = changed("larger.amy", format!("const kept: i64[] = [];\nfor (let i = 0; i < 3000000; i++) kept.push(i);\n{}", text.replace("print(", "if (kept.length == 0) print(\"never\");\nprint(")));
    let (said, _) = amy.ask(&["check", "--runs", "5", old, &larger]);
    assert!(said["meaning"].as_str().unwrap().ends_with("It needs more memory, see `metrics`"), "{said}");

    // Linux cannot tell the peak of two small ones, so nothing may be said about it.
    let copy = changed("copy.amy", text.replace("print(", "print(1);\nprint("));
    let (said, _) = amy.ask(&["compare", "--runs", "3", &copy, &changed("again.amy", text.replace("print(", "if (spin(3) == -1) print(2);\nprint(1);\nprint("))]);
    let told = |list: &str, key: &str, value: &str| said[list].as_array().unwrap().iter().any(|row| row[key] == value);
    assert_eq!(told("metrics", "metric", "peak_resident_bytes"), cfg!(target_os = "macos"), "{said}");
    assert_eq!(told("blind_spots", "what", "small-program"), cfg!(target_os = "linux"), "{said}");

    let other = changed("other.amy", text.replace("print(", "print(\"first\");\nprint(\"second\");\nprint("));
    let (said, status) = amy.ask(&["check", &changed("one.amy", text.replace("print(", "print(\"first\");\nprint(")), &other]);
    assert_eq!((said["verdict"].as_str(), said["runs_each"].as_u64(), status), (Some("not-comparable"), Some(0), 31), "{said}");
    assert!(said["message"].as_str().unwrap().contains("line 2 "), "{said}");

    let (said, status) = amy.ask(&["check", old, &changed("comment.amy", format!("{text}// The same.\n"))]);
    assert_eq!((said["verdict"].as_str(), said["runs_each"].as_u64(), status), (Some("unchanged"), Some(0), 0), "{said}");
    assert!(said["meaning"].as_str().unwrap().contains("the same code"), "{said}");
    assert_eq!(amy.ask(&["check", "/bin/ls", old]).1, 2);
}

/// Runs a program and has the processor counted, which not every computer can do. Then the answer has to say so and have
/// no numbers, and there is nothing to test.
fn counted(amy: &Profiler, args: &[&str]) -> Option<Value> {
    let (said, status) = amy.ask(&[&["run", "--collect"], args].concat());
    if (said["status"].as_str(), status) == (Some("ok"), 0) {
        all_is_explained(amy, &amy.ask(&["help", "all"]).0, &said);
        return Some(said);
    }
    let spot = |spot: &&Value| ["no-counters", "no-samples"].contains(&spot["what"].as_str().unwrap());
    let why = if status == 13 { said["blind_spots"].as_array().unwrap().iter().find(spot).and_then(|spot| spot["fact"].as_str()) } else { said["message"].as_str() };
    assert!([1, 13].contains(&status) && why.is_some_and(|why| !why.is_empty()), "{said}");
    for name in ["useful", "discarded", "processing", "delivery", "wrong_guesses", "load_misses", "store_misses", "tlb_misses"] {
        assert!(said["metrics"][name].is_null(), "{said}");
    }
    eprintln!("skipped: {}", why.unwrap());
    None
}

/// Both runs do about the same, but with `r`, nothing says where the next word ends.
#[test]
fn says_why_the_processor_needs_its_cycles() {
    let amy = Profiler::new("counters");
    let Some(regular) = counted(&amy, &["counters", "tests/profile/guesses.amy"]) else { return };
    let Some(random) = counted(&amy, &["counters", "tests/profile/guesses.amy", "--", "r"]) else { return };
    let discarded = |run: &Value| run["metrics"]["discarded"].as_f64().unwrap();
    assert!(discarded(&regular) < 0.05 && discarded(&random) > 0.25, "{regular} {random}");
    let first = finding(&random, "discarded");
    assert!(first["id"] == "F1" && first["try"].as_str().unwrap().contains("without branches"), "{random}");
    assert!(regular["findings"].as_array().unwrap().iter().all(|finding| finding["kind"] != "discarded"), "{regular}");
    for run in [&regular, &random] {
        let all: f64 = ["useful", "discarded", "processing", "delivery"].iter().map(|name| run["metrics"][name].as_f64().unwrap()).sum();
        assert!((all - 1.0).abs() < 0.01, "{run}");
    }
    // A program that is watched from outside still has its own output and status.
    assert_eq!(fs::read_to_string(random["target"]["stdout"]["path"].as_str().unwrap()).unwrap().lines().count(), 1);
    let left: Vec<_> = fs::read_dir(amy.0.join("amy/profile/runs/guesses-1")).unwrap().map(|file| file.unwrap().file_name()).collect();
    assert_eq!(left.len(), 2, "more than the report and the output is left: {left:?}");
}

#[test]
fn names_the_line_of_wrong_guesses() {
    let amy = Profiler::new("branches");
    let Some(run) = counted(&amy, &["branches", "tests/profile/guesses.amy", "--", "r"]) else { return };
    let first = finding(&run, "wrong-guesses");
    assert!(first["requested_by"]["at"].as_str().unwrap().starts_with("tests/profile/guesses.amy:17:"), "{run}");
    // 200,000 words, 300 times, and the end of nearly each is a surprise.
    assert!((40e6..70e6).contains(&run["metrics"]["wrong_guesses"].as_f64().unwrap()) && first["share"].as_f64() > Some(0.9), "{run}");
}

/// What to change differs, so these must not be one number.
#[test]
fn tells_apart_what_was_not_close_by() {
    let amy = Profiler::new("misses");
    let Some(run) = counted(&amy, &["misses", "tests/profile/far.amy"]) else { return };
    for (kind, line) in [("cache-misses", 6), ("tlb-misses", 6), ("store-misses", 4)] {
        assert!(finding(&run, kind)["requested_by"]["at"].as_str().unwrap().starts_with(&format!("tests/profile/far.amy:{line}:")), "{run}");
    }
    // Each of the ten million steps goes to another page.
    assert!(["load_misses", "tlb_misses"].iter().all(|name| (9e6..11e6).contains(&run["metrics"][name].as_f64().unwrap())), "{run}");
}

#[test]
fn looks_inside_of_calls() {
    let amy = Profiler::new("kernel");
    let Some(run) = counted(&amy, &["kernel", "tests/profile/opens.amy", "--", "tests/profile/opens.amy"]) else { return };
    // Linux has another name for it.
    let opens = |finding: &&Value| finding["kind"] == "kernel" && (finding["call"] == "open" || finding["call"] == "openat");
    let open = run["findings"].as_array().unwrap().iter().find(opens).unwrap_or_else(|| panic!("{run}"));
    assert_eq!((open["requested_by"]["function"].as_str(), open["operation"].as_str()), (Some("load"), Some("input-output")), "{run}");
    let inside = open["inside"].as_array().unwrap();
    let all: f64 = inside.iter().map(|part| part["share"].as_f64().unwrap()).sum();
    assert!(inside.iter().all(|part| part["part"].as_str().unwrap().starts_with("system:kernel")) && (0.5..1.01).contains(&all), "{run}");
    // The time of the kernel is still that of the line that asked for it.
    let (load, _) = amy.ask(&["show", "latest", "--focus", "load"]);
    assert!(load["rows"][0]["total_share"].as_f64() > Some(0.8) && load["rows"][0]["self_share"].as_f64() < Some(0.1), "{load}");
}

#[test]
fn compares_functions_that_take_a_cycle() {
    let amy = Profiler::new("bench");
    let output = Command::new(env!("CARGO_BIN_EXE_amy")).current_dir(env!("CARGO_MANIFEST_DIR")).env("XDG_CACHE_HOME", &amy.0).args(["bench", "tests/profile/additions.amy"]).output().unwrap();
    let said = String::from_utf8(output.stderr).unwrap();
    let [_, twice, equal, nothing] = said.split("bench ").collect::<Vec<_>>()[..] else { panic!("{said}") };
    assert!(twice.contains("two needs") && twice.contains("% more"), "{said}");
    // On a busy computer it can be unclear, but never wrong.
    assert!(!equal.contains("% more") && !equal.contains("% less"), "{said}");
    assert!(nothing.contains("nothing takes no longer than a function that does nothing") && !nothing.contains("two takes no longer"), "{said}");
    assert_eq!((output.status.code(), &output.stdout[..]), (Some(0), &b"done\n"[..]));
}
