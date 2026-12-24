//! Works out from the stacks of a recording who caused which cost, and what stands out.
use super::help::{DERIVED, EXACT, OPERATIONS, SAMPLED, SLOWED, Slowed, UNUSED, Unused};
use super::path::PATH;
use super::recording::{Cost, Frame, KERNEL, Recording, Row, shown};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Fewer samples than this say nothing about where the time went.
pub const ENOUGH: u64 = 30;

/// What is less than this part of the whole is not worth a finding.
const WORTHWHILE: f64 = 0.05;
/// The same for the parts of what the processor could have done. No program has none of them, and Apple's tool speaks up
/// at about as much.
const MUCH_UNUSED: f64 = 0.2;
/// How Amy programs end after a panic.
const PANIC: i32 = 101;
/// Milliseconds that a build has to take to be worth a word. Small programs take 100 to 300.
const SLOW_BUILD: f64 = 1000.0;

/// Who asked for a cost, through what, and what it was spent on. Each stack has exactly one of these.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Cause {
    pub operation: &'static str,
    /// The innermost function of the program itself, with its file.
    pub function: String,
    pub file: String,
    /// What it called, if that is not of the program.
    pub via: String,
}

impl Cause {
    /// The same in each run, as long as nobody renames anything.
    pub fn key(&self) -> String {
        format!("{}|{}|{}|{}", self.operation, self.file, self.function, self.via)
    }
}

/// The costs with one cause, and where they are. Each list has the largest first, by processor time and then the others.
pub struct Caused {
    pub cause: Cause,
    pub cost: Cost,
    /// Lines of the function that asked.
    pub lines: Vec<(String, Cost)>,
    /// Who called that function.
    pub callers: Vec<(String, Cost)>,
    /// The functions that did the work.
    pub work: Vec<(Frame, Cost)>,
    pub stacks: Vec<usize>,
}

/// The cost of a function or line, alone and with everything it calls.
pub struct Part {
    pub frame: Frame,
    pub own: Cost,
    pub total: Cost,
}

fn sorted<K: Ord>(costs: impl IntoIterator<Item = (K, Cost)>) -> Vec<(K, Cost)> {
    let mut sorted: Vec<_> = costs.into_iter().collect();
    sorted.sort_by(|a, b| (b.1.order(), &a.0).cmp(&(a.1.order(), &b.0)));
    sorted
}

/// What `callers` and `function` say where nothing of the program is on the stack.
const NOBODY: &str = "(none of the program's)";

impl Recording {
    fn stack(&self, row: &Row) -> Vec<&Frame> {
        row.frames.iter().map(|frame| &self.frames[*frame]).collect()
    }

    pub fn cause(&self, row: &Row) -> (Cause, Option<usize>) {
        let stack = self.stack(row);
        let asked = stack.iter().position(|frame| frame.layer() == "application");
        // Those of the library that keep threads or start the program ask for themselves.
        let inside = &stack[..asked.unwrap_or(stack.len())];
        let via = inside.last().map(|frame| frame.function.clone()).unwrap_or_default();
        let (function, file) = asked.map_or((NOBODY, ""), |i| (&stack[i].function, &stack[i].file));
        (Cause { operation: operation(inside), function: function.into(), file: file.into(), via }, asked)
    }

    pub fn causes(&self) -> Vec<Caused> {
        self.causes_of(0..self.stacks.len())
    }

    /// Only of some stacks.
    fn causes_of(&self, stacks: impl Iterator<Item = usize>) -> Vec<Caused> {
        #[derive(Default)]
        struct Found {
            cost: Cost,
            lines: BTreeMap<String, Cost>,
            callers: BTreeMap<String, Cost>,
            work: HashMap<usize, Cost>,
            stacks: Vec<usize>,
        }
        let mut causes: BTreeMap<Cause, Found> = BTreeMap::new();
        for number in stacks {
            let row = &self.stacks[number];
            let (cause, asked) = self.cause(row);
            let found = causes.entry(cause).or_default();
            found.cost.add(&row.cost);
            found.stacks.push(number);
            if let Some(first) = row.frames.first() {
                found.work.entry(*first).or_default().add(&row.cost);
            }
            if let Some(asked) = asked {
                let stack = self.stack(row);
                found.lines.entry(stack[asked].at()).or_default().add(&row.cost);
                // One that calls itself is called from where that began.
                let mut callers = stack[asked + 1..].iter().filter(|frame| frame.layer() == "application");
                if let Some(caller) = callers.clone().find(|frame| frame.function != stack[asked].function).or(callers.next()) {
                    found.callers.entry(format!("{} {}", caller.function, caller.at())).or_default().add(&row.cost);
                }
            }
        }
        let mut causes: Vec<Caused> = causes.into_iter().map(|(cause, found)| {
            // The same function can do the work at several lines.
            let mut work: HashMap<(&str, &str), (usize, Cost, Cost)> = HashMap::new();
            for (frame, cost) in sorted(found.work) {
                let Frame { function, file, .. } = &self.frames[frame];
                let (_, _, all) = work.entry((function, file)).or_insert((frame, cost, Cost::default()));
                all.add(&cost);
            }
            let work = sorted(work.into_values().map(|(frame, _, all)| (frame, all))).into_iter().map(|(frame, cost)| (self.frames[frame].clone(), cost)).collect();
            Caused { cause, cost: found.cost, lines: sorted(found.lines), callers: sorted(found.callers), work, stacks: found.stacks }
        }).collect();
        causes.sort_by(|a, b| (b.cost.order(), &a.cause).cmp(&(a.cost.order(), &b.cause)));
        causes
    }

    /// The cost of each function, or of each line, as `same` tells them apart.
    fn parts<'a, K: std::hash::Hash + Eq + Ord + Clone>(&'a self, stacks: impl Iterator<Item = &'a Row>, same: impl Fn(&'a Frame) -> K) -> Vec<Part> {
        let mut parts: HashMap<K, (usize, Cost, Cost)> = HashMap::new();
        let mut seen = HashSet::new();
        for row in stacks {
            seen.clear();
            for (depth, number) in row.frames.iter().enumerate() {
                let key = same(&self.frames[*number]);
                let part = parts.entry(key.clone()).or_insert((*number, Cost::default(), Cost::default()));
                if depth == 0 {
                    part.1.add(&row.cost);
                }
                // One that calls itself has everything only once.
                if seen.insert(key) {
                    part.2.add(&row.cost);
                }
            }
        }
        let mut parts: Vec<(K, Part)> = parts.into_iter().map(|(key, (frame, own, total))| (key, Part { frame: self.frames[frame].clone(), own, total })).collect();
        parts.sort_by(|(a, x), (b, y)| (y.own.order(), y.total.order(), a).cmp(&(x.own.order(), x.total.order(), b)));
        parts.into_iter().map(|(_, part)| part).collect()
    }

    pub fn functions(&self) -> Vec<Part> {
        self.parts(self.stacks.iter(), |frame| (&frame.function, &frame.file))
    }

    pub fn lines(&self) -> Vec<Part> {
        let mut lines = self.parts(self.stacks.iter(), |frame| (&frame.file, frame.line, &frame.function));
        lines.retain(|part| part.frame.line > 0);
        lines
    }

    /// Who calls the functions called `name`, whom they call, and what their lines cost.
    pub fn around(&self, name: &str) -> [Vec<(String, Cost)>; 3] {
        let mut around: [BTreeMap<String, Cost>; 3] = Default::default();
        for row in &self.stacks {
            let stack = self.stack(row);
            let Some(inner) = stack.iter().position(|frame| frame.function == name) else { continue };
            let outer = stack.iter().rposition(|frame| frame.function == name).unwrap_or(inner);
            let mut add = |list: usize, name: String| around[list].entry(name).or_default().add(&row.cost);
            if let Some(caller) = stack.get(outer + 1) {
                add(0, format!("{} {}", caller.function, caller.at()));
            }
            if inner > 0 {
                add(1, format!("{} ({})", stack[inner - 1].function, stack[inner - 1].layer()));
            }
            add(2, stack[inner].at());
        }
        around.map(sorted)
    }

    pub fn total(&self) -> Cost {
        let mut total = Cost::default();
        self.stacks.iter().for_each(|row| total.add(&row.cost));
        total
    }

    /// Who calls whom, from the top down, without what costs less than a hundredth.
    pub fn tree(&self) -> Vec<Value> {
        #[derive(Default)]
        struct Node<'a> {
            total: Cost,
            own: Cost,
            children: BTreeMap<(&'a str, &'a str), usize>,
        }
        let metric = self.main_cost();
        let mut nodes = vec![Node::default()];
        for row in &self.stacks {
            let mut at = 0;
            nodes[0].total.add(&row.cost);
            for frame in self.stack(row).into_iter().rev() {
                let next = nodes.len();
                let child = *nodes[at].children.entry((&frame.function, &frame.file)).or_insert(next);
                if child == next {
                    nodes.push(Node::default());
                }
                at = child;
                nodes[at].total.add(&row.cost);
            }
            nodes[at].own.add(&row.cost);
        }
        let all = nodes[0].total.get(metric);
        let large = |cost: &Cost| cost.get(metric) > 0 && cost.get(metric) * 100 >= all;
        // The smallest first, since the last one goes on first.
        let below = |at: usize| {
            let mut below: Vec<_> = nodes[at].children.iter().filter(|(_, child)| large(&nodes[**child].total)).map(|(name, child)| (nodes[*child].total.get(metric), *name, *child)).collect();
            below.sort_unstable();
            below
        };
        let mut rows = Vec::new();
        let mut open: Vec<_> = below(0).into_iter().map(|found| (0, found)).collect();
        while let Some((depth, (_, (name, _), mut at))) = open.pop() {
            let mut names = vec![name];
            while !large(&nodes[at].own) && names.len() < 8 && let [(_, (name, _), child)] = below(at)[..] {
                names.push(name);
                at = child;
            }
            let Node { total, own, .. } = &nodes[at];
            let mut row = json!({ "id": format!("tn{}", rows.len() + 1), "depth": depth, "function": names.join(" > "), "total_share": rounded(total.get(metric) as f64 / all as f64) });
            if metric == "cpu_ms" {
                (row["total_ms"], row["self_ms"]) = (shown(metric, total.get(metric)), shown(metric, own.get(metric)));
            } else {
                row[metric] = shown(metric, total.get(metric));
            }
            if metric == "allocated_bytes" {
                row["allocations"] = shown("allocations", total.get("allocations"));
            }
            rows.push(row);
            open.extend(below(at).into_iter().map(|found| (depth + 1, found)));
        }
        rows
    }

    /// The part of the processor time that each layer, operation or function has, but only the largest five.
    pub fn shares(&self, by: impl Fn(&Row) -> String) -> Value {
        let mut shares: BTreeMap<String, u64> = BTreeMap::new();
        self.stacks.iter().for_each(|row| *shares.entry(by(row)).or_default() += row.cost.get("cpu_ms"));
        let total: u64 = shares.values().sum();
        let mut shares: Vec<_> = shares.into_iter().filter(|(_, cpu)| *cpu > 0).collect();
        shares.sort_by_key(|(_, cpu)| std::cmp::Reverse(*cpu));
        shares.into_iter().take(5).map(|(name, cpu)| (name, json!(rounded(cpu as f64 / total as f64)))).collect::<Map<_, _>>().into()
    }

    pub fn layer(&self, row: &Row) -> &'static str {
        row.frames.first().map_or("unknown", |first| self.frames[*first].layer())
    }

    /// Who asked for what a stack did, and what that was.
    pub fn asked(&self, row: &Row) -> (String, &'static str) {
        let (cause, _) = self.cause(row);
        (cause.function, cause.operation)
    }

    /// What stands out, the most important first, as far as this kind of run can tell.
    pub fn findings(&self) -> Vec<Value> {
        let mut findings = match self.info["collect"].as_str() {
            _ if self.info["kind"] == "build" => super::compile::findings(&self.info),
            Some("memory") => self.memory(),
            Some("waste") => self.waste_findings(),
            Some("path") => self.path(),
            Some("counts") => self.counts(),
            Some("counters") => self.counters(),
            Some("branches" | "misses") => self.events(),
            Some("kernel") => self.kernel(),
            _ => self.time(),
        };
        // What a program cost that did not do its work says little.
        let target = &self.info["target"];
        let ended = match self.info["status"].as_str() {
            Some("exited") if target["exit"] == PANIC => Some("the program ended with status 101, as after a panic; the message is in its error output"),
            Some("exited") => Some("the program ended with a status other than 0; its error output may say why"),
            Some("killed") => Some("a signal ended the program"),
            Some("timeout") => Some("the program was stopped because its time was over"),
            _ => None,
        };
        if let Some(fact) = ended {
            findings.insert(0, json!({ "kind": "ended", "metric": if target["exit"].is_null() { "signal" } else { "exit" }, "value": if target["exit"].is_null() { &target["signal"] } else { &target["exit"] }, "method": EXACT, "fact": fact, "check": "is this how it should end? If not, that comes before its speed" }));
        }
        if self.info["unsteady"].is_object() {
            findings.insert(usize::from(ended.is_some()), self.info["unsteady"].clone());
        }
        for (i, finding) in findings.iter_mut().enumerate() {
            finding["id"] = json!(format!("F{}", i + 1));
        }
        findings
    }

    fn metric(&self, name: &str) -> f64 {
        self.info["metrics"][name].as_f64().unwrap_or(0.0)
    }

    fn time(&self) -> Vec<Value> {
        let causes = self.causes();
        let total = self.total();
        let (samples, cpu, elapsed) = (total.get("samples"), total.get("cpu_ms"), self.metric("elapsed_ms"));
        let threads = self.info["threads"].as_array().map_or(&[][..], Vec::as_slice);
        // Numbers that are of several threads say nothing about one.
        let others: Vec<f64> = if threads.iter().any(|thread| !thread["shared_by"].is_null()) { Vec::new() } else { threads.iter().skip(1).filter_map(|thread| thread["cpu_ms"].as_f64()).collect() };
        // Without a table of threads, as for many runs together, there are still the sums.
        let worked = self.info["metrics"]["first_thread_cpu_ms"].as_f64().map_or(0.0, |first| (self.metric("cpu_ms") - first).max(0.0));
        let (mut findings, mut for_others) = (Vec::new(), Vec::new());
        if samples >= ENOUGH {
            for (i, caused) in causes.iter().enumerate() {
                let share = caused.cost.get("cpu_ms") as f64 / (cpu as f64).max(self.metric("cpu_ms") * 1e6);
                if share >= WORTHWHILE {
                    let mut finding = self.finding("cpu", i, caused, "cpu_ms", share, SAMPLED);
                    let seen = caused.cost.get("samples");
                    finding["samples"] = json!(seen);
                    // Samples are not of the same length, so the share of time stands for that of samples.
                    finding["share_95"] = json!(interval(share, samples));
                    let wall = caused.cost.get("wall_ms") as f64 / 1e6;
                    if self.metric("threads") > 1.0 {
                        finding["wall_ms"] = json!(rounded(wall));
                    }
                    finding["saves_at_most"] = json!(rounded((wall / elapsed).min(1.0)));
                    findings.push(finding);
                }
            }
        }
        for (i, caused) in causes.iter().enumerate() {
            // The system works for some calls, such as `read`, which the samples have.
            // While the profiler looks at a thread, the time of its call goes on, so a call can seem longer than all waits.
            let waited = (caused.cost.get("first_thread_wait_ms").saturating_sub(caused.cost.get("cpu_ms")) as f64 / 1e6).min(self.metric("off_cpu_ms"));
            // A program that ends at once spends much of its time printing.
            if waited >= 1.0 && waited / elapsed >= WORTHWHILE {
                let mut finding = self.finding("waiting", i, caused, "first_thread_wait_ms", waited / elapsed, DERIVED);
                (finding["metric"], finding["value"], finding["of"]) = (json!("off_cpu_ms"), json!(rounded(waited)), json!("elapsed_ms"));
                if worked > 0.0 {
                    finding["other_threads_cpu_ms"] = json!(rounded(worked));
                }
                // On a busy computer, others can have work and still not run.
                if worked > 0.0 && worked + self.metric("queued_ms") > waited / 2.0 {
                    finding["hypothesis"] = json!("it waits for the work of other threads, which is the real cost");
                    finding["or"] = json!("they could have done it sooner; `--focus threads` shows who worked when");
                    for_others.push(finding);
                } else {
                    findings.push(finding);
                }
            }
        }
        // Whoever waits for a lock can only wait. The one that holds it can hold it for less time.
        for (i, caused) in causes.iter().enumerate() {
            let waited = caused.cost.get("others_waited_ms") as f64 / 1e6;
            if waited >= 1.0 && waited / elapsed >= WORTHWHILE {
                let mut finding = self.finding("holding", i, caused, "others_waited_ms", (waited / self.metric("lock_wait_ms")).min(1.0), EXACT);
                (finding["of"], finding["hypothesis"]) = (json!("lock_wait_ms"), json!("it does too much while it has the lock"));
                (finding["or"], finding["check"]) = (json!("it is short, but called very often"), json!("compare lock_waits and lock_wait_ms in `--focus waits`; the sum is over all threads that waited"));
                findings.push(finding);
            }
        }
        findings.sort_by(|a, b| b["value"].as_f64().unwrap_or(0.0).total_cmp(&a["value"].as_f64().unwrap_or(0.0)));
        // To wait for others is what a thread is meant to do that starts them. What they did comes first, and before that
        // whether they shared it: nothing else makes them wait for one of them.
        if let Some(uneven) = uneven(&others).filter(|_| !for_others.is_empty()) {
            findings.insert(0, uneven);
        }
        let unknown = samples < ENOUGH && findings.is_empty();
        findings.append(&mut for_others);
        // Whoever waits for a result waits for the compiler too, if it was not there already.
        let build = &self.info["build"];
        let compiling = build["elapsed_ms"].as_f64().filter(|time| build["cached"] == false && *time >= SLOW_BUILD && *time > elapsed);
        if let Some(time) = compiling {
            findings.insert(0, json!({
                "kind": "build", "metric": "elapsed_ms", "value": time, "method": EXACT,
                "fact": format!("compiling took {time} ms, the program {elapsed} ms"),
                "hypothesis": "one large function, or many copies of generic ones, keep LLVM busy", "or": "the computer was busy",
                "check": "`amy profile build`. `amy run` keeps what it built, so only the first run after a change pays",
            }));
        }
        if unknown {
            findings.push(unresolved(samples, elapsed));
        }
        findings
    }

    /// What decided when the program ended, and what worked next to that.
    fn path(&self) -> Vec<Value> {
        let (causes, elapsed, cpu) = (self.causes(), self.metric("elapsed_ms"), self.total().get("cpu_ms"));
        let share = |caused: &Caused| caused.cost.get("path_ms") as f64 / 1e6 / elapsed;
        let mut findings: Vec<Value> = causes.iter().enumerate().filter(|(_, caused)| share(caused) >= WORTHWHILE).map(|(i, caused)| {
            let mut finding = self.finding("on-the-way", i, caused, "path_ms", share(caused), SAMPLED);
            finding["of"] = json!("elapsed_ms");
            for name in PATH.into_iter().filter(|name| caused.cost.get(name) > 0) {
                finding[name] = shown(name, caused.cost.get(name));
            }
            finding
        }).collect();
        for (i, caused) in causes.iter().enumerate() {
            let [worked, there] = ["cpu_ms", "path_work_ms"].map(|name| caused.cost.get(name));
            if worked > ENOUGH * 1_000_000 && worked * 10 > cpu && there * 10 < worked {
                let mut finding = self.finding("beside", i, caused, "cpu_ms", worked as f64 / cpu as f64, SAMPLED);
                finding["fact"] = json!("hardly anything waited for this, so the program does not end sooner if it takes less");
                for name in ["hypothesis", "or", "check"] {
                    finding.as_object_mut().expect("made as one").remove(name);
                }
                findings.push(finding);
            }
        }
        findings
    }

    fn memory(&self) -> Vec<Value> {
        let causes = self.causes();
        let total = self.total();
        let mut findings: Vec<Value> = Vec::new();
        for (kind, metric) in [("allocations", "allocations"), ("retention", "peak_live_bytes"), ("copies", "copied_bytes"), ("moves", "moved_bytes"), ("leak", "live_at_exit_bytes")] {
            // Rows have what was held a moment before the peak.
            let all = total.get(metric).max(self.info["metrics"][metric].as_f64().unwrap_or(0.0) as u64);
            let mut largest: Vec<(usize, &Caused)> = causes.iter().enumerate().filter(|(_, caused)| caused.cost.get(metric) > 0).collect();
            largest.sort_by_key(|(_, caused)| std::cmp::Reverse(caused.cost.get(metric)));
            for (i, caused) in largest.into_iter().take(2) {
                let share = caused.cost.get(metric) as f64 / all as f64;
                let enough = if metric == "allocations" { 1000 * 256 } else { 64 << 10 };
                // Memory that is lost is worth a word even if there is little of it.
                if share >= 2.0 * WORTHWHILE && (all >= enough || kind == "leak") {
                    let mut finding = self.finding(kind, i, caused, metric, share, EXACT);
                    if ["retention", "leak"].contains(&kind) {
                        finding["hypothesis"] = json!("it is kept longer than it is used");
                        finding["or"] = json!("all of it is needed at the same time");
                        finding["check"] = json!("find where its owner ends; a second run with half the input says whether it grows with it");
                    }
                    findings.push(finding);
                }
            }
        }
        if findings.is_empty() {
            findings.push(json!({ "kind": "nothing", "metric": "allocated_bytes", "value": shown("allocated_bytes", total.get("allocated_bytes")), "method": EXACT, "fact": "less than 1000 blocks, 64 KiB at once and 64 KiB copied; memory is not what this program is about" }));
        }
        // The first of each kind, then the second; the kind first that is likely to take longest. An allocation takes about
        // as long as copying 500 bytes. What is held costs no time, and comes after the first of the others.
        let weight = |kind: &str, metric: &str| match kind {
            "allocations" => total.get(metric) * 500,
            "copies" | "moves" => total.get(metric),
            _ => 0,
        };
        let mut seen = HashMap::new();
        findings.sort_by_cached_key(|finding| {
            let (kind, metric) = (finding["kind"].as_str().unwrap_or_default(), finding["metric"].as_str().unwrap_or_default());
            let count: &mut usize = seen.entry(kind.to_string()).or_default();
            *count += 1;
            (*count, std::cmp::Reverse(weight(kind, metric)))
        });
        findings
    }

    fn counts(&self) -> Vec<Value> {
        let rows = self.info["counts"].as_array().cloned().unwrap_or_default();
        let total: f64 = rows.iter().filter_map(|row| row["runs"].as_f64()).sum();
        let mut findings = Vec::new();
        for row in rows.iter().take(3) {
            let runs = row["runs"].as_f64().unwrap_or(0.0);
            findings.push(json!({
                "kind": "runs", "metric": "runs", "value": row["runs"], "of": "runs of everything", "share": rounded(runs / total.max(1.0)), "method": EXACT,
                "what": row["what"], "requested_by": { "function": row["function"], "at": row["at"] }, "evidence": [row["id"]],
                "check": "compare with the number you expect; one that is too high, or grows faster than the input, is worth a look",
            }));
        }
        findings
    }

    /// What kept the processor from doing more, the largest part first.
    fn counters(&self) -> Vec<Value> {
        // Without this, nothing was measured, and a blind spot says why.
        if self.info["metrics"]["useful"].is_null() {
            return Vec::new();
        }
        let mut large: Vec<_> = UNUSED.iter().filter(|unused| self.metric(unused.name) >= MUCH_UNUSED).collect();
        large.sort_by(|a, b| self.metric(b.name).total_cmp(&self.metric(a.name)));
        if large.is_empty() {
            return vec![json!({
                "kind": "nothing", "metric": "useful", "value": self.info["metrics"]["useful"], "method": SAMPLED,
                "fact": "the processor is busy with the program and hardly waits, so only fewer instructions make it faster",
                "check": "`--collect time` says which lines have most of them",
            })];
        }
        let finding = |unused: &Unused| json!({
            "kind": unused.name, "metric": unused.name, "value": self.info["metrics"][unused.name], "method": SAMPLED,
            "hypothesis": unused.hypothesis, "or": unused.alternative, "check": unused.experiment, "try": unused.remedy,
        });
        large.into_iter().map(finding).collect()
    }

    /// What the kernel did below the calls that took long.
    fn kernel(&self) -> Vec<Value> {
        let (total, all) = (self.total(), self.causes());
        let (samples, cpu) = (total.get("samples"), total.get("cpu_ms"));
        if samples < ENOUGH {
            return vec![unresolved(samples, self.metric("elapsed_ms"))];
        }
        let mut calls: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (number, row) in self.stacks.iter().enumerate() {
            let mut stack = self.stack(row).into_iter().skip_while(|frame| frame.layer() == "kernel").peekable();
            if self.layer(row) == "kernel" {
                calls.entry(stack.next_if(|frame| frame.layer() == "system").map_or("", |call| &call.function)).or_default().push(number);
            }
        }
        let mut findings = Vec::new();
        for (call, stacks) in calls {
            for caused in self.causes_of(stacks.into_iter()) {
                let share = caused.cost.get("cpu_ms") as f64 / cpu as f64;
                if share < WORTHWHILE {
                    continue;
                }
                let number = all.iter().position(|other| other.cause == caused.cause).unwrap_or(0);
                let mut finding = self.finding("kernel", number, &caused, "cpu_ms", share, SAMPLED);
                (finding["samples"], finding["share_95"]) = (json!(caused.cost.get("samples")), json!(interval(share, samples)));
                finding["inside"] = self.parts_of_kernel(&caused);
                let words = if call.is_empty() {
                    ["memory is used for the first time, page by page", "interrupts for other work of the computer", "page_faults says how many pages that were", "use memory again instead of new memory"]
                } else {
                    finding["call"] = json!(call);
                    ["each call costs this whatever the program does, so only fewer calls help", "one call has much to do, as with large files", "`--collect counts` gives the number of calls; divide the value by it", "call it less often: do more with each, or keep the result"]
                };
                ["hypothesis", "or", "check", "try"].iter().zip(words).for_each(|(name, text)| finding[*name] = json!(text));
                findings.push(finding);
            }
        }
        if findings.is_empty() {
            return vec![json!({
                "kind": "nothing", "metric": "system_cpu_ms", "value": self.info["metrics"]["system_cpu_ms"], "method": EXACT,
                "fact": "no call of the system takes much of the time", "check": "`--collect time` says where it goes instead",
            })];
        }
        findings.sort_by(|a, b| b["share"].as_f64().unwrap_or(0.0).total_cmp(&a["share"].as_f64().unwrap_or(0.0)));
        findings
    }

    /// Which parts of the kernel took the most. An extension that it asks, such as the one that checks whether something is
    /// allowed, has all that is done for it. Otherwise it is the functions where the ways part.
    fn parts_of_kernel(&self, caused: &Caused) -> Value {
        // The outermost first.
        let stacks: Vec<(Vec<&Frame>, u64)> = caused.stacks.iter().map(|number| {
            let row = &self.stacks[*number];
            let mut kernel: Vec<&Frame> = self.stack(row).into_iter().take_while(|frame| frame.layer() == "kernel").collect();
            kernel.reverse();
            (kernel, row.cost.get("cpu_ms"))
        }).collect();
        let all: u64 = stacks.iter().map(|(_, cpu)| cpu).sum();
        let at = |depth: usize| {
            let mut parts: BTreeMap<(&str, &str), u64> = BTreeMap::new();
            for (kernel, cpu) in &stacks {
                if let Some(part) = kernel.iter().find(|frame| frame.file != KERNEL).or(kernel.get(depth)).or(kernel.last()) {
                    *parts.entry((&part.file, &part.function)).or_default() += cpu;
                }
            }
            parts
        };
        let deepest = stacks.iter().map(|(kernel, _)| kernel.len()).max().unwrap_or(1) - 1;
        let parts = |depth: usize| at(depth).into_values().max().unwrap_or(0) * 10 < all * 9;
        let parts = at((0..deepest).find(|depth| parts(*depth)).unwrap_or(deepest));
        let mut parts: Vec<_> = parts.into_iter().collect();
        parts.sort_by_key(|(_, cpu)| std::cmp::Reverse(*cpu));
        let share = |cpu: u64| rounded(cpu as f64 / caused.cost.get("cpu_ms").max(1) as f64);
        parts.into_iter().take(3).map(|((file, function), cpu)| json!({ "part": file, "function": function, "share": share(cpu) })).collect()
    }

    /// Where the processor guessed wrong or did not find what it needed close by.
    fn events(&self) -> Vec<Value> {
        let (causes, cycles, samples) = (self.causes(), self.metric("counted_cycles"), self.total().get("samples"));
        let mut findings = Vec::new();
        // The first of these is what the run is about, and the one to name if there are few of all.
        let counted: Vec<_> = SLOWED.iter().filter(|slowed| !self.info["metrics"][slowed.metric].is_null()).collect();
        let rate = |slowed: &Slowed| format!("one in {:.0} cycles", cycles / self.metric(slowed.metric).max(1.0));
        for slowed in counted.iter().filter(|slowed| self.metric(slowed.metric) * slowed.cycles >= WORTHWHILE * cycles) {
            if samples < ENOUGH {
                findings.push(json!({
                    "kind": "unresolved", "metric": slowed.metric, "value": self.info["metrics"][slowed.metric], "method": EXACT,
                    "fact": format!("{}, but only {samples} samples, and {ENOUGH} are needed to say where", rate(slowed)), "check": "give it more work",
                }));
                continue;
            }
            let mut places: Vec<_> = causes.iter().enumerate().map(|(i, caused)| (i, caused, caused.cost.get(slowed.metric) as f64 / self.metric(slowed.metric))).collect();
            places.sort_by(|a, b| b.2.total_cmp(&a.2));
            for (i, caused, share) in places.into_iter().take(2).filter(|(.., share)| *share >= 2.0 * WORTHWHILE) {
                let mut finding = self.finding(slowed.kind, i, caused, slowed.metric, share, SAMPLED);
                (finding["fact"], finding["hypothesis"], finding["or"]) = (json!(rate(slowed)), json!(slowed.hypothesis), json!(slowed.alternative));
                (finding["check"], finding["try"]) = (json!(slowed.experiment), json!(slowed.remedy));
                findings.push(finding);
            }
        }
        if let Some(first) = counted.first().filter(|_| findings.is_empty()) {
            return vec![json!({
                "kind": "nothing", "metric": first.metric, "value": self.info["metrics"][first.metric], "method": EXACT,
                "fact": format!("{}, which is too rare to cost much", rate(first)), "check": "`--collect counters` says what else keeps the processor",
            })];
        }
        let count = |finding: &Value| finding["value"].as_f64().unwrap_or(0.0);
        findings.sort_by(|a, b| count(b).total_cmp(&count(a)));
        findings
    }

    fn finding(&self, kind: &str, number: usize, caused: &Caused, metric: &str, share: f64, method: &str) -> Value {
        let Cause { operation, function, via, .. } = &caused.cause;
        let what = OPERATIONS.iter().find(|o| o.name == *operation).expect("each operation is in the table");
        // Instructions that LLVM made of several lines have none, which helps nobody.
        let has_line = |at: &str| at.ends_with(|end: char| end.is_ascii_digit());
        let by = |list: &[(String, Cost)]| list.iter().max_by_key(|(at, cost)| (has_line(at), cost.get(metric))).map(|(name, _)| name.clone());
        let places = caused.lines.iter().filter(|(at, cost)| has_line(at) && cost.get(metric) > 0).count();
        let at = by(&caused.lines);
        let mut asked = json!({ "function": function, "at": at });
        // The cost is that of all of them.
        if places > 1 {
            let there = caused.lines.iter().find(|(line, _)| Some(line) == at.as_ref()).map_or(0, |(_, cost)| cost.get(metric));
            asked["places"] = json!(places);
            asked["at_share"] = json!(rounded(there as f64 / caused.cost.get(metric).max(1) as f64));
        }
        let mut evidence = vec![format!("op{}", number + 1)];
        let mut stacks = caused.stacks.clone();
        stacks.sort_by_key(|stack| std::cmp::Reverse(self.stacks[*stack].cost.get(metric)));
        evidence.extend(stacks.iter().take(2).map(|stack| format!("st{}", stack + 1)));
        let mut finding = json!({
            "kind": kind, "operation": operation, "metric": metric, "value": shown(metric, caused.cost.get(metric)), "of": metric, "share": rounded(share), "method": method,
            "requested_by": asked, "evidence": evidence,
            "hypothesis": what.hypothesis, "or": what.alternative,
            "check": if method == SAMPLED || kind == "waiting" { what.experiment } else { "`--collect time` says whether this costs any time worth saving" },
        });
        if !via.is_empty() {
            finding["via"] = json!(via);
        }
        // How many calls, and of what size, tells apart the explanations.
        for name in ["reads", "read_bytes", "writes", "written_bytes", "waits", "lock_waits", "temporary_allocations", "freed_elsewhere"] {
            if caused.cost.get(name) > 0 {
                finding[name] = shown(name, caused.cost.get(name));
            }
        }
        let calls_itself = |stack: &usize| self.stack(&self.stacks[*stack]).iter().filter(|frame| frame.function == *function).count() > 1;
        if caused.stacks.iter().any(calls_itself) {
            finding["recursive"] = json!(true);
        }
        if let Some((frame, _)) = caused.work.iter().max_by_key(|(_, cost)| cost.get(metric)).filter(|_| *operation != "compute") {
            finding["done_in"] = json!({ "function": frame.function, "layer": frame.layer() });
        }
        if let Some(caller) = by(&caused.callers) {
            finding["called_from"] = json!(caller);
        }
        finding
    }
}

impl Cost {
    /// What rows are sorted by.
    fn order(&self) -> [u64; 11] {
        ["path_ms", "cpu_ms", "allocated_bytes", "wait_ms", "io_ms", "copied_bytes", "frees", "wrong_guesses", "load_misses", "tlb_misses", "store_misses"].map(|name| self.get(name))
    }
}

fn unresolved(samples: u64, elapsed: f64) -> Value {
    json!({
        "kind": "unresolved", "metric": "samples", "value": samples, "method": EXACT,
        "fact": format!("the whole program took {elapsed} ms; {samples} samples, and {ENOUGH} are needed to say where time goes"),
        "check": "if this is how it is used, there is little to gain; if not, give it more work or use --collect counts",
    })
}

/// What the functions that a line of the program called were busy with. The outermost that says so counts.
fn operation(inside: &[&Frame]) -> &'static str {
    // What the kernel does is for whoever called it.
    let inside = &inside[inside.iter().take_while(|frame| frame.layer() == "kernel").count()..];
    if inside.is_empty() {
        return "compute";
    }
    for frame in inside.iter().rev() {
        match &*frame.function {
            "copyText" | "copyTextOrNull" if frame.layer() == "library" => return "implicit-copy",
            name if name.starts_with("drop ") && frame.layer() == "generated" => return "implicit-drop",
            _ => {}
        }
    }
    match inside[0] {
        frame if frame.layer() != "system" => "library",
        frame => match &*frame.function {
            "realloc" | "malloc_zone_realloc" => "growth",
            "malloc" | "calloc" => "allocation",
            "free" => "release",
            "memcpy" | "memmove" | "platform_memmove" => "copy",
            "read" | "write" | "writev" | "recv" | "send" | "open" | "openat" | "close" | "pread" | "fstat" | "stat" => "input-output",
            "accept" | "poll" | "select" | "sleep" | "kevent" | "epoll_wait" | "pthread_join" | "pthread_cond_wait" => "wait",
            "pthread_mutex_lock" | "pthread_mutex_unlock" => "lock",
            _ => "system",
        },
    }
}

pub fn rounded(share: f64) -> f64 {
    (share * 1000.0).round() / 1000.0
}

/// The finding that one of several threads did most of the work: more than half way from an even split to all of it.
fn uneven(cpu: &[f64]) -> Option<Value> {
    let (count, all) = (cpu.len() as f64, cpu.iter().sum::<f64>());
    let (busiest, most) = cpu.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    let (share, even) = (most / all, 1.0 / count);
    (share > (1.0 + even) / 2.0 && count > 1.0).then(|| {
        json!({
            "kind": "uneven", "metric": "busiest_thread_share", "value": rounded(share), "of": "other_threads_cpu_ms", "method": DERIVED,
            "fact": format!("one of {count} threads did {:.0} % of their work; {:.0} % would be even", share * 100.0, even * 100.0),
            "evidence": [format!("th{}", busiest + 2)],
            "hypothesis": "one task has most of the work, or most tasks went to one thread",
            "or": "there is too little work for so many threads",
            "check": "`--focus threads` shows what each did. Split a large task; that many small ones went to one thread is up to the library",
        })
    })
}

/// The interval by Wilson, which also holds for few samples and shares near 0 and 1.
fn interval(share: f64, samples: u64) -> [f64; 2] {
    let (n, z) = (samples.max(1) as f64, 1.96f64);
    let middle = share + z * z / (2.0 * n);
    let around = z * (share * (1.0 - share) / n + z * z / (4.0 * n * n)).sqrt();
    [middle - around, middle + around].map(|end| rounded(end / (1.0 + z * z / n)))
}

#[cfg(test)]
mod tests {
    use super::*;

    type Costs<'a> = &'a [(&'a str, u64)];

    fn recording(stacks: &[(&[&str], Costs)]) -> Recording {
        // `file:function`, the innermost first.
        let (mut frames, mut rows) = (Vec::new(), Vec::new());
        for (names, costs) in stacks {
            let numbers: Vec<usize> = names.iter().map(|name| {
                let (file, function) = name.rsplit_once('/').unwrap();
                frames.push(Frame { function: function.into(), file: file.into(), line: 1, column: 1 });
                frames.len() - 1
            }).collect();
            rows.push(json!([numbers, costs]));
        }
        let frames: Vec<Value> = frames.iter().map(|f| json!([f.function, f.file, f.line, f.column])).collect();
        Recording::from_json(json!({ "collect": "time", "metrics": { "elapsed_ms": 100.0 }, "frames": frames, "stacks": rows })).unwrap()
    }

    #[test]
    fn each_cost_has_one_cause() {
        let r = recording(&[
            (&["system/free", "amy:generated/drop string", "a.amy/work", "a.amy/main"], &[("cpu_ms", 40), ("samples", 40)]),
            (&["system/malloc", "amy:std/core.amy/copyText", "a.amy/work"], &[("cpu_ms", 30), ("samples", 30)]),
            (&["system/realloc", "amy:std/core.amy/grow", "a.amy/work"], &[("cpu_ms", 20), ("samples", 20)]),
            (&["a.amy/work", "a.amy/work", "a.amy/main"], &[("cpu_ms", 10), ("samples", 10)]),
        ]);
        let causes = r.causes();
        assert_eq!(causes.iter().map(|c| c.cause.operation).collect::<Vec<_>>(), ["implicit-drop", "implicit-copy", "growth", "compute"]);
        assert_eq!(causes.iter().map(|c| c.cost.get("cpu_ms")).sum::<u64>(), r.total().get("cpu_ms"));
        // `work` calls itself, and still has everything only once.
        let work = r.functions().into_iter().find(|part| part.frame.function == "work").unwrap();
        assert_eq!((work.own.get("cpu_ms"), work.total.get("cpu_ms")), (10, 100));
    }

    #[test]
    fn few_samples_give_no_ranking() {
        let findings = recording(&[(&["a.amy/work"], &[("cpu_ms", 5), ("samples", 5)])]).findings();
        assert_eq!((findings.len(), findings[0]["kind"].as_str()), (1, Some("unresolved")));
    }

    #[test]
    fn a_slow_build_is_said_first() {
        let mut r = recording(&[(&["a.amy/work"], &[("cpu_ms", 90), ("samples", 90)])]);
        let kinds = |r: &Recording| r.findings().iter().map(|finding| finding["kind"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        r.info["build"] = json!({ "elapsed_ms": 4000.0, "cached": false });
        assert_eq!(kinds(&r), ["build", "cpu"]);
        r.stacks.clear();
        assert_eq!(kinds(&r), ["build", "unresolved"]);
        r.info["build"]["cached"] = json!(true);
        assert_eq!(kinds(&r), ["unresolved"]);
    }

    #[test]
    fn a_slow_build_takes_no_room_from_the_program() {
        let mut r = recording(&[(&["a.amy/work"], &[("cpu_ms", 90), ("samples", 90)])]);
        r.info["build"] = json!({ "elapsed_ms": 4000.0, "cached": false });
        let mut seen = std::collections::BTreeSet::new();
        for length in (0..4000).step_by(20) {
            r.info["blind_spots"] = json!([{ "what": "x".repeat(length) }]);
            let said = super::super::report::overview(&r, "amy");
            seen.insert(said["findings"].as_array().unwrap().iter().map(|finding| finding["kind"].as_str().unwrap().to_string()).collect::<Vec<_>>());
        }
        assert_eq!(Vec::from_iter(seen), [vec!["build", "cpu"], vec!["cpu"]]);
    }

    #[test]
    fn one_thread_that_does_it_all_stands_out() {
        assert!(uneven(&[90.0, 1.0, 2.0, 1.0]).is_some_and(|finding| finding["evidence"][0] == "th2"));
        for even in [&[][..], &[90.0], &[60.0, 40.0], &[0.0, 0.0], &[10.0, 12.0, 9.0, 11.0]] {
            assert!(uneven(even).is_none(), "{even:?}");
        }
    }

    #[test]
    fn intervals_are_those_of_wilson() {
        assert_eq!(interval(0.5, 100), [0.404, 0.596]);
        assert_eq!(interval(0.0, 30)[0], 0.0);
        assert!(interval(0.0, 30)[1] > 0.1);
    }
}
