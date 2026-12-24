//! What a program asked for and did not need, by the line that asked: room in arrays and texts that nothing used, and copies
//! where a borrow or the original itself would have done. The runtime notes it, see `AMY_WASTE` there.
use super::help::EXACT;
use super::recording::{Cost, Recording, shown, whole};
use super::tables::{Cause, rounded};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::Instant;

/// What is below this part of the whole program is only in the table.
const WORTHWHILE: f64 = 0.01;
const ENOUGH_BYTES: u64 = 16 << 10;
const ENOUGH_COPIES: u64 = 1000;

/// How long this computer takes for a new block that is given back soon, and to copy 1000 bytes, in nanoseconds.
pub fn prices() -> Value {
    const ROUNDS: usize = 2000;
    let time = |size: usize| {
        let from = vec![1u8; size];
        let start = Instant::now();
        (0..ROUNDS).for_each(|_| drop(black_box(black_box(&from).clone())));
        start.elapsed().as_nanos() as f64 / ROUNDS as f64
    };
    // Whatever else the computer does only makes it slower.
    let best = |size| (0..5).map(|_| time(size)).fold(f64::MAX, f64::min);
    let (small, large) = (best(48), best(16 << 10));
    json!({ "block_ns": rounded(small), "kilobyte_ns": rounded((large - small).max(0.0) / 16.384) })
}

struct Line {
    cause: Cause,
    at: String,
    cost: Cost,
}

impl Recording {
    /// One row for each line and kind of waste, what saves the most first.
    pub fn waste(&self) -> Vec<Value> {
        if self.info["collect"] != "waste" {
            return Vec::new();
        }
        let mut lines: BTreeMap<(Cause, String), Cost> = BTreeMap::new();
        for row in &self.stacks {
            let (cause, asked) = self.cause(row);
            let at = asked.or(row.frames.len().checked_sub(1)).map_or(String::new(), |i| self.frames[row.frames[i]].at());
            lines.entry((cause, at)).or_default().add(&row.cost);
        }
        let mut rows: Vec<(f64, Value)> = lines.into_iter().flat_map(|((cause, at), cost)| {
            let line = Line { cause, at, cost };
            [self.needless(&line), self.movable(&line), self.unused(&line)].into_iter().flatten().collect::<Vec<_>>()
        }).collect();
        rows.sort_by(|(a, one), (b, other)| b.total_cmp(a).then_with(|| one["at"].as_str().cmp(&other["at"].as_str())));
        rows.into_iter().enumerate().map(|(i, (share, mut row))| {
            row["id"] = json!(format!("wa{}", i + 1));
            row["worth"] = json!(rounded(share));
            row
        }).collect()
    }

    pub fn waste_findings(&self) -> Vec<Value> {
        let rows = self.waste().into_iter().filter(|row| {
            let saves = |name: &str| row["saves"][name].as_u64().unwrap_or(0);
            row["worth"].as_f64() >= Some(WORTHWHILE) && (saves("peak_bytes") >= ENOUGH_BYTES || saves("allocations") >= ENOUGH_COPIES)
        });
        let mut findings: Vec<Value> = rows.map(|mut row| {
            row["evidence"] = json!([row["id"]]);
            row["requested_by"] = json!({ "function": row["function"], "at": row["at"] });
            for name in ["function", "at", "worth"] {
                row.as_object_mut().expect("made as one").remove(name);
            }
            row
        }).collect();
        if findings.is_empty() {
            findings.push(json!({ "kind": "nothing", "metric": "peak_live_bytes", "value": self.info["metrics"]["peak_live_bytes"], "method": EXACT, "fact": "no line has room or copies that are worth a change" }));
        }
        let (untouched, peak) = (self.total().get("untouched_bytes"), self.held());
        if untouched * 10 > peak && untouched > 1 << 20 {
            let fact = format!("no waste: nobody has touched these pages of the {peak} bytes, so they have no memory, and the footprint is lower");
            findings.push(json!({ "kind": "untouched", "metric": "untouched_bytes", "value": whole(untouched), "of": "peak_live_bytes", "share": rounded(untouched as f64 / peak as f64), "method": EXACT, "fact": fact }));
        }
        findings
    }

    fn held(&self) -> u64 {
        self.info["metrics"]["peak_live_bytes"].as_u64().unwrap_or(0).max(1)
    }

    /// A row, and which part of the program's memory or time it is about.
    fn row(&self, kind: &str, metric: &str, of: &str, line: &Line, saves: [u64; 3], fact: String) -> (f64, Value) {
        let [peak, count, bytes] = saves;
        let price = |name: &str| self.info["prices"][name].as_f64().unwrap_or(0.0);
        let about_ms = (count as f64 * price("block_ns") + bytes as f64 / 1000.0 * price("kilobyte_ns")) / 1e6;
        let cpu = self.info["metrics"]["cpu_ms"].as_f64().unwrap_or(0.0).max(0.001);
        let share = peak as f64 / self.held() as f64 + (about_ms / cpu).min(1.0);
        let (value, all) = (line.cost.get(metric), line.cost.get(of));
        let mut row = json!({
            "kind": kind, "metric": metric, "value": shown(metric, value), "of": of, "share": rounded(value as f64 / all.max(1) as f64), "method": EXACT,
            "function": line.cause.function, "at": line.at, "fact": fact, "saves": { "peak_bytes": whole(peak) },
        });
        if !line.cause.via.is_empty() {
            row["via"] = json!(line.cause.via);
        }
        if count > 0 {
            row["saves"] = json!({ "allocations": whole(count), "bytes": whole(bytes), "peak_bytes": whole(peak), "about_ms": rounded(about_ms) });
            if let Some(why) = self.info["copied"].get(&line.at) {
                row["why"] = why.clone();
            }
        }
        (share, row)
    }

    fn needless(&self, line: &Line) -> Option<(f64, Value)> {
        let [count, bytes, peak, all] = ["needless_copies", "needless_copy_bytes", "needless_at_peak_bytes", "whole_copies"].map(|name| line.cost.get(name));
        let why = &self.info["copied"][&line.at];
        let refused = why["can_borrow"] == false;
        let but = if refused { "; but as the program is, it cannot borrow, see `why`" } else { "" };
        let fact = format!("in this run, {count} of {all} ended before their original, and neither had changed{but}");
        (count > 0).then(|| {
            let (share, mut row) = self.row("needless-copies", "needless_copies", "whole_copies", line, [peak, count, bytes], fact);
            row["enough"] = json!(if refused { "nothing" } else { "borrow" });
            (share, row)
        })
    }

    fn movable(&self, line: &Line) -> Option<(f64, Value)> {
        let [count, bytes, all] = ["movable_copies", "movable_copy_bytes", "whole_copies"].map(|name| line.cost.get(name));
        let fact = format!("in this run, {count} of {all} outlived their original, which had not changed; if nothing reads it in between, give it away");
        (count > 0).then(|| {
            let (share, mut row) = self.row("movable-copies", "movable_copies", "whole_copies", line, [0, count, bytes], fact);
            row["enough"] = json!("move");
            (share, row)
        })
    }

    fn unused(&self, line: &Line) -> Option<(f64, Value)> {
        let [unused, never, oversized, ended] = ["unused_bytes", "never_used_bytes", "oversized_blocks", "ended_blocks"].map(|name| line.cost.get(name));
        let fact = format!("in this run, {oversized} of {ended} arrays and texts ended without ever using half of their room");
        (unused + oversized > 0).then(|| {
            let (share, mut row) = self.row("unused-room", "unused_bytes", "peak_live_bytes", line, [unused, 0, 0], fact);
            row["share"] = json!(rounded(unused as f64 / self.held() as f64));
            row["never_used_bytes"] = whole(never);
            row["try"] = json!("make it with all its items at once, or `reserve` what it needs; one that is empty takes no memory");
            (share, row)
        })
    }
}
