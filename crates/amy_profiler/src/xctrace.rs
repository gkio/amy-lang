//! Has Xcode's `xctrace` look at a program. It may read the counters of the processor without the rights of an
//! administrator, which only Apple's own programs can.
use super::collect::Collect;
use super::outside::Seen;
use super::raw::{EVENTS, Stack, Values};
use super::system::{Notice, asked_to_end};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File, TryLockError};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long it may take to begin, which is about two seconds on an idle computer.
const TO_BEGIN: Duration = Duration::from_secs(60);
/// How long to write down what it saw, to which `SLOWER` times as long as it watched is added. Sometimes a service of the system
/// never answers it, and it would wait forever.
const TO_WRITE: Duration = Duration::from_secs(90);
const SLOWER: u32 = 20;
/// How long to wait until nobody else counts.
const FOR_OTHERS: Duration = Duration::from_secs(600);

/// The four parts of what the processor could have done, as `xctrace` calls them and `help.rs` as well.
const SHARES: [&str; 4] = ["useful", "discarded", "processing", "delivery"];

/// Why it cannot work here.
pub fn missing(_: Collect) -> Option<String> {
    let found = Command::new("xcrun").args(["--find", "xctrace"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let missing = !found.is_ok_and(|status| status.success());
    missing.then(|| "this needs `xctrace`, which comes with Xcode but not with its command line tools".into())
}

/// Its files are deleted with it.
pub struct Watcher {
    collect: Collect,
    tool: Child,
    trace: PathBuf,
    options: PathBuf,
    /// What the tool says, which is only of interest if it fails.
    said: PathBuf,
    began: Instant,
    /// Held until this one is done.
    _turn: File,
}

/// The counters are there once for the whole computer. Of two that read them at the same time, neither gets anything.
fn turn() -> Result<File, String> {
    let path = std::env::temp_dir().join("amy-counters.lock");
    let failed = |e: std::io::Error| format!("cannot lock {}: {e}", path.display());
    let file = File::create(&path).map_err(failed)?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::Error(e)) => return Err(failed(e)),
            Err(TryLockError::WouldBlock) if start.elapsed() > FOR_OTHERS || asked_to_end().is_some() => return Err("another `amy profile` still uses the counters of the processor".into()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.tool.kill();
        let _ = self.tool.wait();
        let _ = fs::remove_dir_all(&self.trace);
        let _ = fs::remove_file(&self.options);
        let _ = fs::remove_file(&self.said);
    }
}

/// The events that `xctrace` has places of, and where those are in `EVENTS`.
const PLACED: [(&str, usize); 4] = [("discarded_branch", 0), ("l1d_load_miss", 1), ("l1d_store_miss", 2), ("l1d_tlb_miss", 3)];

/// All that is wanted of a piece of time: the cycles, `SHARES` and `PLACED`.
const COUNTS: [&str; 9] = ["cycle", SHARES[0], SHARES[1], SHARES[2], SHARES[3], PLACED[0].0, PLACED[1].0, PLACED[2].0, PLACED[3].0];

/// The numbers of `COUNTS` for a piece of time. One that is not there is not a number.
type Slice = [f64; COUNTS.len()];

const COUNTED: &str = "MetricAggregationForProcess";

/// The instrument that sees what is wanted, its settings as `xctrace record --show-recording-options` prints them, and the
/// table that has the places, if there are any.
fn plan(collect: Collect) -> (&'static str, Value, Option<&'static str>) {
    let counting = |mode: &str| json!({
        "allEventsAndFormulas": [], "configurationType": { "guided": {} }, "countingLevel": "EL0", "pmiEventAliasOrMnemonic": "", "pmiThreshold": 1000000, "processBucketSize": 10, "sampleByTime": true,
        "selectedCountingMode": { "analysisMode": "bottleneck", "countingMode": mode }, "selectedCountingModeDisplayName": mode,
        "useDebuggingInformation": false, "useHighFrequencyForGuidedMode": false, "useHighFrequencyForManualMode": false,
    });
    match collect {
        Collect::Counters => ("CPU Counters", counting("bottlenecks"), None),
        Collect::Branches => ("CPU Counters", counting("discarded_sampling"), Some("SamplingModeSamples")),
        Collect::Kernel => ("Time Profiler", json!({ "contextSwitchSampling": false, "highFrequencySampling": false, "recordKernelStacks": true, "recordWaitingThreads": false }), Some("time-profile")),
        Collect::Misses => ("CPU Counters", counting("l1d_miss_sampling"), Some("SamplingModeSamples")),
        Collect::Time | Collect::Path | Collect::Memory | Collect::Waste | Collect::Counts => unreachable!("the program sees these itself"),
    }
}

impl Watcher {
    pub fn begin(collect: Collect, process: u32, files: &Path) -> Result<Watcher, String> {
        let turn = turn()?;
        let (instrument, settings, _) = plan(collect);
        let [trace, options, said] = ["trace", "json", "txt"].map(|end| files.with_extension(end));
        let failed = |e: std::io::Error| format!("cannot run xctrace: {e}");
        fs::write(&options, json!({ instrument: settings }).to_string()).map_err(failed)?;
        let name = format!("amy.profile.{process}");
        let notice = Notice::of(&name).ok_or("the system has no notifications")?;
        let log = File::create(&said).map_err(failed)?;
        let mut tool = Command::new("xcrun");
        tool.args(["xctrace", "record", "--quiet", "--no-prompt", "--instrument", instrument, "--notify-tracing-started", &name, "--attach", &process.to_string()]);
        tool.arg("--recording-options").arg(&options).arg("--output").arg(&trace);
        let tool = tool.stdin(Stdio::null()).stdout(log.try_clone().map_err(failed)?).stderr(log).spawn().map_err(failed)?;
        let mut watcher = Watcher { collect, tool, trace, options, said, began: Instant::now(), _turn: turn };
        let start = Instant::now();
        while !notice.came() {
            if watcher.tool.try_wait().map_err(failed)?.is_some() || start.elapsed() > TO_BEGIN || asked_to_end().is_some() {
                return Err(watcher.failure("did not begin"));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(watcher)
    }

    /// What it said last, or else only what it did not do.
    fn failure(&self, what: &str) -> String {
        let said = fs::read_to_string(&self.said).unwrap_or_default();
        let last = said.lines().rev().map(str::trim).find(|line| !line.is_empty());
        format!("xctrace {what}{}", last.map_or(String::new(), |line| format!(": {line}")))
    }

    pub fn end(mut self) -> Result<Seen, String> {
        let (start, limit) = (Instant::now(), TO_WRITE + self.began.elapsed() * SLOWER);
        while self.tool.try_wait().map_err(|e| format!("cannot wait for xctrace: {e}"))?.is_none() {
            if start.elapsed() > limit {
                return Err(self.failure("did not end"));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        // How it ended also says how the program did, so only what it wrote counts.
        if !self.trace.exists() {
            return Err(self.failure("wrote nothing"));
        }
        let (_, _, places) = plan(self.collect);
        // Each takes seconds, and both can go on at the same time.
        let places = places.map(|table| self.export(table)).transpose()?;
        if self.collect == Collect::Kernel {
            return Ok(Seen { stacks: places.map_or(Ok(Vec::new()), timed)?, ..Seen::default() });
        }
        let mut seen = counted(self.collect, self.export(COUNTED)?)?;
        if let Some(table) = places {
            seen.stacks = placed(table, &seen)?;
        }
        Ok(seen)
    }

    fn export(&self, table: &str) -> Result<Table, String> {
        let mut export = Command::new("xcrun");
        export.args(["xctrace", "export", "--xpath", &format!("/trace-toc/run/data/table[@schema=\"{table}\"]"), "--input"]).arg(&self.trace);
        let export = export.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
        let mut export = export.map_err(|e| format!("cannot run xctrace: {e}"))?;
        let text = BufReader::with_capacity(1 << 16, export.stdout.take().expect("it is a pipe"));
        Ok(Table { export, text })
    }
}

/// A table while it is written.
struct Table {
    export: Child,
    text: BufReader<ChildStdout>,
}

impl Drop for Table {
    fn drop(&mut self) {
        let _ = self.export.kill();
        let _ = self.export.wait();
    }
}

impl Read for Table {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.text.read(buffer)
    }
}

impl BufRead for Table {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        self.text.fill_buf()
    }

    fn consume(&mut self, count: usize) {
        self.text.consume(count);
    }
}

fn unreadable(e: std::io::Error) -> String {
    format!("cannot read what xctrace wrote: {e}")
}

/// Where events were seen. The processor stops at one in many, with the same number between any two, so each stands for
/// its part of all. It says which instruction that was, but not who called the function.
fn placed(table: impl BufRead, seen: &Seen) -> Result<Vec<Stack>, String> {
    let mut places: BTreeMap<u64, [u64; EVENTS.len()]> = BTreeMap::new();
    rows(table, |row| {
        let event = row.get("pmi-event").and_then(|event| PLACED.iter().find(|(name, _)| *name == event.text));
        if let (Some((_, event)), Some(at)) = (event, row.get("pc").and_then(|at| at.text.parse().ok())) {
            places.entry(at).or_default()[*event] += 1;
        }
    }).map_err(unreadable)?;
    let mut samples = [0; EVENTS.len()];
    places.values().for_each(|here| samples.iter_mut().zip(here).for_each(|(all, here)| *all += here));
    Ok(places.into_iter().map(|(at, here)| {
        let mut values = Values { samples: here.iter().sum(), ..Values::default() };
        for (event, name) in EVENTS.iter().enumerate().filter(|(event, _)| samples[*event] > 0) {
            values.events[event] = (seen.totals.get(name).copied().unwrap_or(0.0) * here[event] as f64 / samples[event] as f64).round() as u64;
        }
        Stack { at: Some(at), values, ..Stack::default() }
    }).collect())
}

/// Where the program was every millisecond, and the kernel for it.
fn timed(table: impl BufRead) -> Result<Vec<Stack>, String> {
    let mut stacks: BTreeMap<Vec<u64>, Stack> = BTreeMap::new();
    rows(table, |row| {
        let (Some(frames), Some(time)) = (row.get("stack").map(|stack| &stack.inside), row.number("weight")) else { return };
        let addresses: Vec<u64> = frames.iter().map(|frame| frame.address).collect();
        let stack = stacks.entry(addresses).or_insert_with_key(|addresses| {
            // Only addresses of the kernel begin with ones.
            let own = addresses.iter().position(|at| at >> 63 == 0).unwrap_or(addresses.len());
            let mut kernel: Vec<(String, String)> = frames[..own].iter().map(|frame| {
                let part = frame.inside.first().map_or("", |file| &file.text);
                // One without a name has its address as one, which is another after each start.
                let name = if frame.text.starts_with("0x") { "(unnamed)" } else { &frame.text };
                (name.into(), if part.starts_with("kernel.") { "" } else { part }.into())
            }).collect();
            kernel.dedup();
            // These have the call and not what is after it, which `returns` is about.
            let returns = addresses[own..].iter().skip(1).map(|at| at + 1).collect();
            Stack { at: addresses.get(own).copied(), returns, kernel, ..Stack::default() }
        });
        stack.values.samples += 1;
        stack.values.cpu += time as u64;
    }).map_err(unreadable)?;
    Ok(stacks.into_values().collect())
}

fn counted(collect: Collect, table: impl BufRead) -> Result<Seen, String> {
    let mut slices = Slices::default();
    rows(table, |row| slices.add(row)).map_err(unreadable)?;
    let slices = slices.finish();
    if slices.is_empty() {
        return Err("nothing was counted: another program has the counters, such as Instruments, or this is a virtual machine without any".into());
    }
    let sum = |count: usize| slices.iter().map(|slice| slice[count]).filter(|value| !value.is_nan()).sum::<f64>();
    let totals = match collect {
        Collect::Counters => shares(&slices),
        // Those that this kind of recording has. The others were not counted, which is not the same as none.
        _ => (5..).zip(PLACED).filter(|(count, _)| slices.iter().any(|slice| !slice[*count].is_nan())).map(|(count, (_, event))| (EVENTS[event], sum(count))).chain([("counted_cycles", sum(0))]).collect(),
    };
    Ok(Seen { totals, ..Seen::default() })
}

/// The values of each piece of time.
#[derive(Default)]
struct Slices {
    /// Those of 10 ms, and those of 1 ms, which not all processors may have.
    all: [HashMap<u64, Slice>; 2],
}

impl Slices {
    fn add(&mut self, row: &Row) {
        let count = row.get("metric-name").and_then(|name| COUNTS.iter().position(|count| *count == name.text));
        let (Some(start), Some(count)) = (row.number("timestamp"), count) else { return };
        // Counts are whole, and shares are not. The other one is 0.
        let value = ["metric-value-int", "metric-value-double"].iter().filter_map(|column| row.number(column)).sum();
        let precise = row.number("is-precise") == Some(1.0);
        self.all[usize::from(precise)].entry(start as u64).or_insert([f64::NAN; COUNTS.len()])[count] = value;
    }

    fn finish(self) -> Vec<Slice> {
        let [long, short] = self.all;
        if short.is_empty() { long } else { short }.into_values().collect()
    }
}

/// What the processor did with its cycles. The shares of a piece of time are only in proportion to each other: their sum
/// is as large as the number of measurements in it. A piece with more cycles counts more.
fn shares(slices: &[Slice]) -> BTreeMap<&'static str, f64> {
    let (mut parts, mut all) = ([0.0; 4], 0.0);
    for slice in slices {
        let [cycles, here @ .., _, _, _, _] = slice.map(|value| if value.is_nan() { 0.0 } else { value });
        let sum = here.iter().sum::<f64>();
        if sum > 0.0 {
            all += cycles;
            parts.iter_mut().zip(here).for_each(|(part, share)| *part += share / sum * cycles);
        }
    }
    let shares = SHARES.into_iter().zip(parts).filter(|_| all > 0.0).map(|(name, part)| (name, part / all));
    shares.chain([("counted_cycles", all)]).collect()
}

#[derive(Default, PartialEq, Clone, Copy)]
enum Kind {
    Column,
    Row,
    /// The time of a sample. Each row has one of its own that nobody asks for again, and there can be millions.
    Time,
    #[default]
    Other,
}

/// An element of XML, as far as anyone here wants to know it. Many of them stay, so it is small.
#[derive(Default)]
struct Element {
    kind: Kind,
    /// What is in it, or the name of a function or a file.
    text: String,
    /// That of a function.
    address: u64,
    inside: Vec<Rc<Element>>,
}

struct Row<'a> {
    columns: &'a [String],
    values: &'a [Rc<Element>],
}

impl Row<'_> {
    fn get(&self, column: &str) -> Option<&Element> {
        self.values.get(self.columns.iter().position(|name| name == column)?).map(|value| &**value)
    }

    fn number(&self, column: &str) -> Option<f64> {
        self.get(column)?.text.parse().ok()
    }
}

/// Goes through the rows of a table. An element that was there before, wherever that was, is only a `ref` to its `id`.
fn rows(mut table: impl BufRead, mut each: impl FnMut(&Row)) -> std::io::Result<()> {
    let mut known: HashMap<u64, Rc<Element>> = HashMap::new();
    let mut columns = Vec::new();
    // Elements that did not end yet, with their `id`.
    let mut open: Vec<(Element, Option<u64>)> = Vec::new();
    let (mut text, mut tag) = (Vec::new(), Vec::new());
    loop {
        text.clear();
        tag.clear();
        table.read_until(b'<', &mut text)?;
        if table.read_until(b'>', &mut tag)? == 0 {
            return Ok(());
        }
        let tag = String::from_utf8_lossy(&tag);
        let tag = tag.trim_end_matches('>');
        let (tag, whole) = (tag.trim_end_matches('/'), tag.ends_with('/'));
        if let Some((element, _)) = open.last_mut().filter(|(element, _)| element.text.is_empty()) {
            element.text = plain(&String::from_utf8_lossy(&text[..text.len() - 1]));
        }
        let mut same = None;
        if tag.starts_with(['?', '!']) {
            continue;
        } else if !tag.starts_with('/') {
            let (kind, attributes) = tag.split_once(' ').unwrap_or((tag, ""));
            let kind = match kind {
                "mnemonic" => Kind::Column,
                "row" => Kind::Row,
                "sample-time" => Kind::Time,
                _ => Kind::Other,
            };
            let (mut element, mut id) = (Element { kind, ..Element::default() }, None);
            let mut pieces = attributes.split('"');
            while let (Some(name), Some(value)) = (pieces.next(), pieces.next()) {
                match name.trim().trim_end_matches('=') {
                    "id" => id = value.parse().ok(),
                    "ref" => same = value.parse().ok().and_then(|id: u64| known.get(&id).cloned()),
                    "name" => element.text = plain(value),
                    "addr" => element.address = u64::from_str_radix(value.trim_start_matches("0x"), 16).unwrap_or(0),
                    _ => {}
                }
            }
            open.push((element, id));
            if !whole {
                continue;
            }
        }
        let Some((element, id)) = open.pop() else { continue };
        match element.kind {
            Kind::Column => columns.push(element.text),
            Kind::Row => each(&Row { columns: &columns, values: &element.inside }),
            _ => {
                let element = same.unwrap_or_else(|| Rc::new(element));
                if let Some(id) = id.filter(|_| element.kind != Kind::Time) {
                    known.insert(id, element.clone());
                }
                // Only what is in a row matters. The table around it would keep them all.
                if open.iter().any(|(outer, _)| outer.kind == Kind::Row) {
                    open.last_mut().expect("there is a row").0.inside.push(element);
                }
            }
        }
    }
}

/// Text without the names that XML has for its own signs.
fn plain(text: &str) -> String {
    [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&amp;", "&")].iter().fold(text.into(), |text: String, (name, sign)| if text.contains('&') { text.replace(name, sign) } else { text })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first piece of `words.amy r`, one that has more cycles, and one of 10 ms that has both.
    const TABLE: &str = r#"<?xml version="1.0"?>
<trace-query-result>
<node xpath='//trace-toc[1]/run[1]/data[1]/table[19]'><schema name="MetricAggregationForProcess"><col><mnemonic>timestamp</mnemonic><name>Timestamp</name></col><col><mnemonic>process</mnemonic><name>Process</name></col><col><mnemonic>metric-value-int</mnemonic><name>Metric Value Int</name></col><col><mnemonic>metric-value-double</mnemonic><name>D</name></col><col><mnemonic>metric-name</mnemonic><name>N</name></col><col><mnemonic>is-precise</mnemonic><name>P</name></col></schema><row><start-time id="1" fmt="0">280</start-time><process id="3" fmt="a &lt;b&gt; (1)"><pid id="4" fmt="1">1</pid></process><uint64 id="6" fmt="0">0</uint64><fixed-decimal id="7" fmt="0,5">0.5</fixed-decimal><string id="8" fmt="useful">useful</string><boolean id="9" fmt="Yes">1</boolean></row>
<row><start-time ref="1"/><process ref="3"/><uint64 ref="6"/><fixed-decimal id="10" fmt="1,5">1.5</fixed-decimal><string id="11" fmt="discarded">discarded</string><boolean ref="9"/></row>
<row><start-time ref="1"/><process ref="3"/><uint64 id="12" fmt="100">100</uint64><fixed-decimal id="13" fmt="0">0.0</fixed-decimal><string id="14" fmt="cycle">cycle</string><boolean ref="9"/></row>
<row><start-time id="15" fmt="1">281</start-time><process ref="3"/><uint64 ref="6"/><fixed-decimal ref="7"/><string ref="8"/><boolean ref="9"/></row>
<row><start-time ref="15"/><process ref="3"/><uint64 id="16" fmt="300">300</uint64><fixed-decimal ref="13"/><string ref="14"/><boolean ref="9"/></row>
<row><start-time ref="1"/><process ref="3"/><uint64 ref="6"/><fixed-decimal ref="10"/><string id="17" fmt="delivery">delivery</string><boolean id="18" fmt="No">0</boolean></row>
</node></trace-query-result>"#;

    #[test]
    fn shares_count_by_cycles() {
        let seen = counted(Collect::Counters, TABLE.as_bytes()).unwrap();
        // A quarter of 100 cycles and all of 300, and the rest.
        let expected = [("counted_cycles", 400.0), ("delivery", 0.0), ("discarded", 0.1875), ("processing", 0.0), ("useful", 0.8125)];
        assert_eq!(seen.totals.into_iter().collect::<Vec<_>>(), expected);
    }

    #[test]
    fn samples_stand_for_all_events() {
        let row = |event: &str, at: u64| format!("<row><sample-time id=\"{at}\">1</sample-time><string>{event}</string><uint64>{at}</uint64></row>\n");
        let table = format!("<node><schema><col><mnemonic>timestamp</mnemonic></col><col><mnemonic>pmi-event</mnemonic></col><col><mnemonic>pc</mnemonic></col></schema>{}</node>", [row("discarded_branch", 4096), row("discarded_cond_branch", 4096), row("discarded_branch", 8192), row("discarded_branch", 4096)].concat());
        let seen = Seen { totals: BTreeMap::from([("wrong_guesses", 30000.0)]), ..Seen::default() };
        let stacks = placed(table.as_bytes(), &seen).unwrap();
        // Conditions are branches as well and must not count twice.
        assert_eq!(stacks.iter().map(|stack| (stack.at.unwrap(), stack.values.samples, stack.values.events)).collect::<Vec<_>>(), [(4096, 2, [20000, 0, 0, 0]), (8192, 1, [10000, 0, 0, 0])]);
    }

    #[test]
    fn the_kernel_is_apart_from_the_program() {
        let table = r#"<node><schema><col><mnemonic>weight</mnemonic></col><col><mnemonic>stack</mnemonic></col></schema>
<row><weight id="1">1000000</weight><tagged-backtrace id="2"><frame id="3" name="eval" addr="0xfffffe0000000010"><binary id="4" name="com.apple.security.sandbox"/></frame><frame id="5" name="0xfffffe0000000020" addr="0xfffffe0000000020"><binary id="6" name="kernel.release.t6000"/></frame><frame id="7" name="0xfffffe0000000030" addr="0xfffffe0000000030"><binary ref="6"/></frame><frame id="8" name="__open" addr="0x19b000101"/><frame id="9" name="a&lt;b&gt;" addr="0x100000203"/></tagged-backtrace></row>
<row><weight ref="1"/><tagged-backtrace ref="2"/></row></node>"#;
        let stacks = timed(table.as_bytes()).unwrap();
        let [stack] = &stacks[..] else { panic!("{stacks:?}") };
        assert_eq!((stack.at, &stack.returns[..], stack.values.samples, stack.values.cpu), (Some(0x19b000101), &[0x100000204][..], 2, 2_000_000));
        assert_eq!(stack.kernel, [("eval", "com.apple.security.sandbox"), ("(unnamed)", "")].map(|(name, part)| (name.to_string(), part.to_string())));
    }

    #[test]
    fn nothing_counted_is_not_none() {
        let empty = &TABLE[..TABLE.find("<row>").unwrap()];
        assert!(counted(Collect::Counters, empty.as_bytes()).unwrap_err().contains("nothing was counted"));
    }
}
