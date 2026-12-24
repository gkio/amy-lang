//! Writes the stacks of a run in formats that other programs read: that of pprof, which `go tool pprof`, Perfetto and
//! Speedscope open, and one line for each stack, which all programs that draw flame graphs do. Or all of it, for `diff`
//! on another computer or after the run is forgotten here.
use super::recording::{COSTS, Recording};
use super::{Failure, Kind};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

/// Returns the name of the format, which the end of the file's name says.
pub fn export(recording: &Recording, path: &str) -> Result<&'static str, Failure> {
    let (name, bytes) = match Path::new(path).extension().and_then(|end| end.to_str()) {
        Some("pb") => ("pprof", pprof(recording)),
        Some("txt" | "folded" | "collapsed") => ("collapsed", collapsed(recording).into_bytes()),
        Some("json") => ("baseline", baseline(recording).into_bytes()),
        _ => return Err(Failure { kind: Kind::Usage, message: format!("the end of {path:?} does not say what to write"), hint: "FILE.json is for `diff`, FILE.pb for pprof, Perfetto and Speedscope, FILE.txt for flame graphs".into() }),
    };
    if recording.stacks.is_empty() && name != "baseline" {
        return Err(Failure { kind: Kind::Usage, message: "this run has no stacks".into(), hint: "those of `run` have some, unless the program was too short; use --repeat".into() });
    }
    // What is there can be somebody's only copy.
    let written = std::fs::File::create_new(path).and_then(|mut file| file.write_all(&bytes));
    written.map(|()| name).map_err(|e| Failure::usage(format!("cannot write {path}: {e}")))
}

/// The whole recording, but for where files are on this computer, which is nobody else's business.
fn baseline(recording: &Recording) -> String {
    let mut all = recording.to_json();
    all.as_object_mut().expect("a recording is one").remove("object");
    if let Some(stdout) = all["target"]["stdout"].as_object_mut() {
        stdout.remove("path");
    }
    format!("{all}\n")
}

/// `main;work;malloc 120`, with microseconds of processor time, or what else the run is about.
fn collapsed(recording: &Recording) -> String {
    let metric = recording.main_cost();
    let mut text = String::new();
    for row in &recording.stacks {
        let value = row.cost.get(metric) / if metric == "cpu_ms" { 1000 } else { 1 };
        if value > 0 {
            let names: Vec<String> = row.frames.iter().rev().map(|frame| recording.frames[*frame].function.replace([';', '\n'], ",")).collect();
            text.push_str(&format!("{} {value}\n", names.join(";")));
        }
    }
    text
}

/// A message of protocol buffers, as far as pprof needs them: numbers, and what has a length.
#[derive(Default)]
struct Message(Vec<u8>);

impl Message {
    fn varint(&mut self, mut number: u64) {
        while number > 127 {
            self.0.push(number as u8 | 128);
            number >>= 7;
        }
        self.0.push(number as u8);
    }

    fn number(mut self, field: u64, number: u64) -> Message {
        self.varint(field << 3);
        self.varint(number);
        self
    }

    fn bytes(mut self, field: u64, bytes: &[u8]) -> Message {
        self.varint(field << 3 | 2);
        self.varint(bytes.len() as u64);
        self.0.extend(bytes);
        self
    }

    fn numbers(self, field: u64, numbers: impl Iterator<Item = u64>) -> Message {
        let mut all = Message::default();
        numbers.for_each(|number| all.varint(number));
        self.bytes(field, &all.0)
    }
}

/// <https://github.com/google/pprof/blob/main/proto/profile.proto>
fn pprof(recording: &Recording) -> Vec<u8> {
    let total = recording.total();
    let costs: Vec<&str> = COSTS.into_iter().filter(|cost| total.get(cost) > 0).collect();
    let mut texts = vec![String::new()];
    let mut numbers: HashMap<String, u64> = HashMap::from([(String::new(), 0)]);
    let mut text = |text: &str| *numbers.entry(text.into()).or_insert_with(|| {
        texts.push(text.into());
        texts.len() as u64 - 1
    });
    let mut profile = Message::default();
    for cost in &costs {
        // Times are kept in nanoseconds, and some counts in parts of 256.
        let (name, unit) = match cost.strip_suffix("_ms") {
            Some(name) => (name, "nanoseconds"),
            None => (*cost, if cost.ends_with("_bytes") { "bytes" } else { "count" }),
        };
        profile = profile.bytes(1, &Message::default().number(1, text(name)).number(2, text(unit)).0);
    }
    for row in &recording.stacks {
        let values = costs.iter().map(|cost| super::diff::number(&super::recording::shown(cost, row.cost.get(cost))).map_or(0, |n| if cost.ends_with("_ms") { row.cost.get(cost) } else { n as u64 }));
        profile = profile.bytes(2, &Message::default().numbers(1, row.frames.iter().map(|frame| *frame as u64 + 1)).numbers(2, values).0);
    }
    let mut functions: HashMap<(&str, &str), u64> = HashMap::new();
    for (i, frame) in recording.frames.iter().enumerate() {
        let next = functions.len() as u64 + 1;
        let function = *functions.entry((&frame.function, &frame.file)).or_insert(next);
        if function == next {
            profile = profile.bytes(5, &Message::default().number(1, next).number(2, text(&frame.function)).number(4, text(&frame.file)).0);
        }
        let line = Message::default().number(1, function).number(2, frame.line.into()).number(3, frame.column.into());
        profile = profile.bytes(4, &Message::default().number(1, i as u64 + 1).bytes(4, &line.0).0);
    }
    let first = text(recording.main_cost().trim_end_matches("_ms"));
    let elapsed = recording.info["metrics"]["elapsed_ms"].as_f64().unwrap_or(0.0);
    for text in &texts {
        profile = profile.bytes(6, text.as_bytes());
    }
    profile.number(10, (elapsed * 1e6) as u64).number(14, first).0
}
