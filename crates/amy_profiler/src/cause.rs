//! Why one program takes longer than another: more work, the same work in another way, the system, a busy computer, or only
//! that its code is somewhere else in memory.
use super::code::Changes;
use super::compare::median;
use super::recording::Holder;
use super::system::Used;
use super::tables::rounded;
use serde_json::{Value, json};

/// Less of the time than this cannot be the reason for a change that matters.
const COLD: f64 = 0.01;

/// How many functions are named.
const NAMED: usize = 3;

/// What there is to know about two programs that both ran and print the same.
pub struct Evidence<'a> {
    pub changes: &'a Changes,
    /// One row for each metric.
    pub results: &'a [Value],
    pub parts: &'a Value,
    /// What the times alone say.
    pub verdict: &'a str,
    pub busy: bool,
}

/// The parts of `elapsed_ms`, which add up to it, each for both programs. They are those of the usual run.
pub fn parts(trials: &[Vec<Used>; 2], starts: &[Vec<Used>; 2]) -> Value {
    let usual = |runs: &[Used], of: fn(&Used) -> u64| {
        let mut all: Vec<f64> = runs.iter().map(|used| of(used) as f64 / 1e6).collect();
        all.sort_by(f64::total_cmp);
        if all.is_empty() { 0.0 } else { median(&all) }
    };
    let one = |which: usize| {
        let of = |of: fn(&Used) -> u64| [usual(&trials[which], of), usual(&starts[which], of)];
        let ([elapsed, start], [user, start_user], [system, start_system]) = (of(|used| used.elapsed.unwrap_or(0)), of(|used| used.user), of(|used| used.system));
        let start = start.min(elapsed);
        let (own, kernel, rest) = ((user - start_user).max(0.0), (system - start_system).max(0.0), elapsed - start);
        // With several threads, there is more processor time than time. Each gets its part of that.
        let fits = if own + kernel > rest { rest / (own + kernel) } else { 1.0 };
        [start, own * fits, kernel * fits, rest - (own + kernel) * fits]
    };
    let (a, b) = (one(0), one(1));
    let number = |n: f64| json!((n * 1e3).round() / 1e3);
    let mut parts = serde_json::Map::new();
    for (i, name) in ["start_ms", "own_code_ms", "kernel_ms", "waiting_ms"].into_iter().enumerate() {
        // Without an empty program to compare with, nobody knows how long the start takes.
        let known = i > 0 || starts.iter().all(|runs| !runs.is_empty());
        parts.insert(name.into(), if known { json!([number(a[i]), number(b[i])]) } else { Value::Null });
    }
    parts.into()
}

/// The cause if both programs have the same functions, for which none has to run, or if nobody wants them to.
pub fn of_code(changes: &Changes, is_one: bool) -> Value {
    if is_one {
        json!({ "what": "same-code", "fact": "both are the same code" })
    } else if changes.none() {
        json!({ "what": "layout", "fact": "both have the same functions, only in another order; if one takes longer, it is because of where its code is in memory" })
    } else {
        json!({ "what": "not-measured", "fact": "the code differs, see `code`; whether that matters shows when it runs" })
    }
}

impl Evidence<'_> {
    fn row(&self, metric: &str) -> Option<&Value> {
        self.results.iter().find(|row| row["metric"] == metric)
    }

    fn says(&self, metric: &str, verdict: &str) -> bool {
        self.row(metric).is_some_and(|row| row["verdict"] == verdict)
    }

    fn change(&self, metric: &str) -> f64 {
        self.row(metric).and_then(|row| row["change"].as_f64()).unwrap_or(0.0)
    }

    fn work_changed(&self) -> bool {
        self.says("instructions", "regressed") || self.says("instructions", "improved")
    }

    /// Whether it helps to know the functions that take the time: something changed, or the times cannot tell.
    pub fn asks_where(&self) -> bool {
        self.verdict != "unchanged" || self.work_changed()
    }

    /// The part of the time that took the most of the change, and by how many milliseconds.
    fn largest(&self) -> Option<(&'static str, f64)> {
        // What others do on a busy computer is no part of the change.
        let parts = ["start_ms", "own_code_ms", "kernel_ms", "waiting_ms"].into_iter().filter(|name| !(self.busy && *name == "waiting_ms")).filter_map(|name| {
            let of = |which: usize| self.parts[name][which].as_f64();
            Some((name, of(1)? - of(0)?))
        });
        parts.max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
    }
}

/// The cause and what follows from it for the verdict: what only moved is not slower. `hot` says where the new program spends its
/// time, if anybody asked.
pub fn find(evidence: &Evidence, hot: Option<&[Holder]>) -> (Value, String) {
    let verdict = evidence.verdict.to_string();
    let changed = |holder: &&Holder| evidence.changes.changed.iter().any(|change| change.name == super::code::without_numbers(&holder.symbol));
    let involved: Vec<&Holder> = hot.unwrap_or_default().iter().filter(changed).collect();
    let share: f64 = involved.iter().map(|holder| holder.share).sum();
    let functions: Vec<Value> = involved.iter().filter(|holder| holder.share >= COLD).take(NAMED).map(|holder| {
        let inside: Vec<&String> = holder.inside.iter().filter(|name| **name != holder.symbol).take(NAMED).collect();
        json!({ "function": super::code::without_numbers(&holder.symbol), "share": rounded(holder.share), "built_in": inside })
    }).collect();
    let is_clear = ["regressed", "improved"].contains(&&*verdict);
    let percent = |part: f64| format!("{:+.2} %", part * 100.0);
    let said = |what: &str, fact: String| json!({ "what": what, "fact": fact, "functions": functions });

    // Without a processor that counts, the code still says whether what runs could have changed.
    let same_work = evidence.says("instructions", "unchanged");
    let is_cold = hot.is_some_and(|hot| !hot.is_empty()) && share < COLD;
    // More memory that is used for the first time costs time in functions that did not change.
    if is_cold && evidence.asks_where() && !evidence.work_changed() && evidence.change("page_faults").abs() < COLD {
        let fact = "the functions that take the time did not change, and do as much as before. If the times differ, it is because of where the code is in memory, or the computer";
        return (said("layout", fact.into()), "unchanged".into());
    }
    let largest = evidence.largest().filter(|_| is_clear);
    match largest {
        Some(("waiting_ms", by)) => {
            return (said("waiting", format!("most of the change is time in which it waited for something else than a processor: {by:+.3} ms")), verdict);
        }
        Some(("kernel_ms", by)) => {
            let faults = evidence.change("page_faults");
            let more = if faults.abs() >= COLD { format!(", with {} page faults", percent(faults)) } else { String::new() };
            return (said("kernel", format!("most of the change is time in the kernel: {by:+.3} ms{more}")), verdict);
        }
        _ => {}
    }
    if evidence.work_changed() {
        let change = evidence.change("instructions");
        let (what, more) = if change > 0.0 { ("more-work", "more") } else { ("less-work", "less") };
        // On a Mac the count has those of the kernel in it.
        let from = if is_cold { ", but not in functions that changed, so it is what they ask the system for" } else { "" };
        return (said(what, format!("it does {more}: {} instructions{from}", percent(change))), verdict);
    }
    if is_clear {
        let fact = if same_work { "it runs as many instructions as before, but others, which cost more or less: slower ones, wrong guesses of branches, or misses of the caches" } else { "functions that take the time have other instructions" };
        return (said("other-instructions", fact.into()), verdict);
    }
    if verdict == "inconclusive" {
        let what = if evidence.busy { "busy-computer" } else { "undecided" };
        return (said(what, if evidence.busy { "others used the processor, so the times say too little".into() } else { "the times differ too much from round to round".into() }), verdict);
    }
    (said("none", "the code differs, but neither the time nor the number of instructions changed enough to matter".into()), verdict)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::Code;

    fn holder(symbol: &str, share: f64) -> Holder {
        Holder { symbol: symbol.into(), share, inside: vec!["loop".into(), symbol.into()] }
    }

    /// The cause that is found for two programs in which `work` differs and takes the part `share` of the time.
    fn cause(share: f64, verdict: &str, instructions: (&str, f64), parts: Value, busy: bool) -> (String, String) {
        let comment = if cfg!(target_os = "macos") { ";" } else if cfg!(target_arch = "aarch64") { "//" } else { "#" };
        let code = |body: &str| Code::read(&format!("\t.text {comment} -- Begin function work\nwork:\n{body}\t{comment} -- End function\n"));
        let changes = code("\tret\n").compare(&code("\tnop\n\tret\n"));
        let results = [json!({ "metric": "instructions", "verdict": instructions.0, "change": instructions.1 })];
        let evidence = Evidence { changes: &changes, results: &results, parts: &parts, verdict, busy };
        let hot = [holder("main", 1.0 - share), holder("work:7", share)];
        let (cause, verdict) = find(&evidence, evidence.asks_where().then_some(&hot[..]));
        (cause["what"].as_str().unwrap().into(), verdict)
    }

    #[test]
    fn each_change_has_one_cause() {
        let own = json!({ "own_code_ms": [10, 12], "kernel_ms": [1, 1], "waiting_ms": [0, 0.5] });
        let of = |what: &str, verdict: &str| (what.to_string(), verdict.to_string());
        assert_eq!(cause(0.9, "regressed", ("regressed", 0.02), own.clone(), false), of("more-work", "regressed"));
        assert_eq!(cause(0.9, "unchanged", ("improved", -0.005), own.clone(), false), of("less-work", "unchanged"));
        assert_eq!(cause(0.9, "regressed", ("unchanged", 0.0), own.clone(), false), of("other-instructions", "regressed"));
        // What changed hardly ever runs, so this is not slower.
        let kernel = json!({ "own_code_ms": [10, 10], "kernel_ms": [1, 4] });
        for (verdict, parts) in [("regressed", &own), ("regressed", &kernel), ("inconclusive", &own)] {
            assert_eq!(cause(0.001, verdict, ("unchanged", 0.0), parts.clone(), false), of("layout", "unchanged"));
        }
        assert_eq!(cause(0.9, "regressed", ("unchanged", 0.0), kernel, false), of("kernel", "regressed"));
        let waits = json!({ "own_code_ms": [10, 12], "waiting_ms": [1, 9] });
        assert_eq!(cause(0.9, "regressed", ("unchanged", 0.0), waits.clone(), false), of("waiting", "regressed"));
        // Others took the processor away, but it also does more.
        assert_eq!(cause(0.9, "regressed", ("regressed", 0.2), waits.clone(), true), of("more-work", "regressed"));
        assert_eq!(cause(0.9, "inconclusive", ("unchanged", 0.0), waits, true), of("busy-computer", "inconclusive"));
        assert_eq!(cause(0.9, "inconclusive", ("unchanged", 0.0), own.clone(), false), of("undecided", "inconclusive"));
        assert_eq!(cause(0.9, "unchanged", ("unchanged", 0.0), own, false), of("none", "unchanged"));
    }
}
