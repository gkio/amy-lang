//! What is kept of a run: which code was on the way to what cost how much. Everything else is worked out from this, now
//! or when someone asks.
use super::dwarf::Places;
use super::object::Image;
use super::path::PATH;
use super::raw::{EVENTS, Raw, Stack, Values, WASTE};
use super::system;
use amy_codegen::debug::{GENERATED, STANDARD};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// The numbers that a stack can have, by their names in `help.rs`. The names tell the unit: `_ms` are kept in
/// nanoseconds. `PARTS` are kept in parts of 256.
pub const COSTS: [&str; 49] = [
    "cpu_ms", "samples", "allocations", "allocated_bytes", "reallocations", "moved_bytes", "peak_live_bytes", "live_at_exit_bytes", "frees", "copies", "copied_bytes",
    "reads", "read_bytes", "writes", "written_bytes", "io_ms", "waits", "wait_ms", "lock_waits", "lock_wait_ms", "first_thread_wait_ms", "wall_ms", "temporary_allocations", "freed_elsewhere", "others_waited_ms",
    "wrong_guesses", "load_misses", "store_misses", "tlb_misses",
    "unused_bytes", "untouched_bytes", "never_used_bytes", "oversized_blocks", "ended_blocks", "whole_copies", "whole_copy_bytes", "needless_copies", "needless_copy_bytes",
    "movable_copies", "movable_copy_bytes", "needless_at_peak_bytes", "entries", "lost_entries", "growing_entries", "growing_bytes",
    "path_ms", "path_work_ms", "path_outside_ms", "path_ready_ms",
];
const PARTS: [&str; 5] = ["allocations", "reallocations", "frees", "temporary_allocations", "freed_elsewhere"];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cost([u64; COSTS.len()]);

impl Default for Cost {
    fn default() -> Cost {
        Cost([0; COSTS.len()])
    }
}

impl Cost {
    pub fn of(name: &str) -> Option<usize> {
        COSTS.iter().position(|cost| *cost == name)
    }

    pub fn get(&self, name: &str) -> u64 {
        self.0[Cost::of(name).expect("a name in COSTS")]
    }

    fn set(&mut self, name: &str, value: u64) {
        self.0[Cost::of(name).expect("a name in COSTS")] = value;
    }

    pub fn add(&mut self, other: &Cost) {
        self.0.iter_mut().zip(other.0).for_each(|(a, b)| *a = a.saturating_add(b));
    }

    /// All that are not 0, as they are shown.
    pub fn shown(&self) -> Map<String, Value> {
        COSTS.iter().zip(self.0).filter(|(_, value)| *value > 0).map(|(name, value)| (name.to_string(), shown(name, value))).collect()
    }
}

/// A number of `COSTS` as it is shown.
pub fn shown(name: &str, value: u64) -> Value {
    if name.ends_with("_ms") {
        ms(value)
    } else if PARTS.contains(&name) && value > 0 {
        // One that was seen is never none.
        whole(((value + 128) / 256).max(1))
    } else {
        whole(value)
    }
}

pub fn ms(nanoseconds: u64) -> Value {
    json!((nanoseconds as f64 / 1e3).round() / 1e3)
}

/// JSON has no limit for numbers, but most of its readers keep them as floating point.
pub fn whole(number: u64) -> Value {
    if number > 1 << 53 { json!(number.to_string()) } else { json!(number) }
}

/// A place in the source, or a function of the system.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Frame {
    pub function: String,
    pub file: String,
    pub line: u32,
    pub column: u32,
}

impl Frame {
    pub fn layer(&self) -> &'static str {
        match &*self.file {
            "" => "unknown",
            SYSTEM => "system",
            GENERATED => "generated",
            file if file.starts_with(STANDARD) => "library",
            file if file.starts_with(KERNEL) => "kernel",
            _ => "application",
        }
    }

    fn is_foreign(&self) -> bool {
        matches!(self.layer(), "system" | "unknown")
    }

    /// Where it is, as far as that is known.
    pub fn at(&self) -> String {
        match (self.line, self.column) {
            (0, _) => self.file.clone(),
            (line, 0) => format!("{}:{line}", self.file),
            (line, column) => format!("{}:{line}:{column}", self.file),
        }
    }
}

/// Stands for the file of the system's functions.
const SYSTEM: &str = "system";
/// The same for those of the kernel. The name of a part of it can follow.
pub const KERNEL: &str = "system:kernel";

#[derive(Clone, Debug)]
pub struct Row {
    /// Numbers of `frames`, the innermost first.
    pub frames: Vec<usize>,
    pub cost: Cost,
}

pub struct Recording {
    /// Everything that is not about stacks, as it is in the file.
    pub info: Value,
    pub frames: Vec<Frame>,
    pub stacks: Vec<Row>,
}

impl Recording {
    /// The cost that this kind of run is about, which rows are compared by.
    pub fn main_cost(&self) -> &'static str {
        match self.info["collect"].as_str() {
            Some("memory" | "waste") => "allocated_bytes",
            Some("path") => "path_ms",
            Some("branches") => "wrong_guesses",
            Some("misses") => "load_misses",
            _ => "cpu_ms",
        }
    }

    pub fn to_json(&self) -> Value {
        let mut all = self.info.clone();
        all["frames"] = self.frames.iter().map(|f| json!([f.function, f.file, f.line, f.column])).collect();
        all["stacks"] = self.stacks.iter().map(|row| json!([row.frames, row.cost.0.iter().enumerate().filter(|(_, n)| **n > 0).map(|(i, n)| json!([COSTS[i], n])).collect::<Vec<_>>()])).collect();
        all
    }

    /// `None` if this was not written by `to_json`.
    pub fn from_json(mut all: Value) -> Option<Recording> {
        let text = |value: &Value, i: usize| Some(value.get(i)?.as_str()?.to_string());
        let small = |value: &Value, i: usize| u32::try_from(value.get(i)?.as_u64()?).ok();
        let frame = |f: &Value| Some(Frame { function: text(f, 0)?, file: text(f, 1)?, line: small(f, 2)?, column: small(f, 3)? });
        let frames: Vec<Frame> = all.get("frames")?.as_array()?.iter().map(frame).collect::<Option<_>>()?;
        let row = |row: &Value| {
            let frame = |f: &Value| Some(f.as_u64()? as usize).filter(|f| *f < frames.len());
            let mut cost = Cost::default();
            for pair in row.get(1)?.as_array()? {
                cost.0[Cost::of(pair.get(0)?.as_str()?)?] = pair.get(1)?.as_u64()?;
            }
            Some(Row { frames: row.get(0)?.as_array()?.iter().map(frame).collect::<Option<_>>()?, cost })
        };
        let stacks = all.get("stacks")?.as_array()?.iter().map(row).collect::<Option<_>>()?;
        let info = all.as_object_mut()?;
        info.remove("frames");
        info.remove("stacks");
        info.get("metrics")?.as_object()?;
        Some(Recording { info: all, frames, stacks })
    }
}

/// Finds out what the addresses in `raw` are. Also says how much time was the profiler's own, in nanoseconds.
/// `linked` is the executable, if `image` is only the object file that it was made from.
pub fn resolve(raw: &Raw, image: &Image, linked: Option<&Image>, places: &Places) -> (Vec<Frame>, Vec<Row>, u64) {
    let moved = linked.map(|linked| linked.moved(image));
    let mut resolver = Resolver { raw, image, places, slide: raw.main.wrapping_sub(linked.unwrap_or(image).main), moved, known: HashMap::new() };
    let mut sum = Sum::default();
    let mut own = 0;
    for stack in &raw.stacks {
        let Some(chain) = resolver.chain(stack) else {
            own += stack.values.cpu;
            // Whoever waited for the program waited for this as well, so it counts for where the program called it.
            let mut caller = stack.clone();
            (caller.at, caller.link, caller.values) = (None, None, Values { path: stack.values.path, ..Values::default() });
            caller.returns.retain(|back| !resolver.is_own(back - 1));
            if let Some(chain) = resolver.chain(&caller).filter(|_| stack.values.path != [0; PATH.len()]) {
                sum.add(chain.into_iter(), &cost(&caller));
            }
            continue;
        };
        let mut cost = cost(stack);
        // An array that moves to a larger block is no copy: the first one is given back at once.
        if chain.get(1).is_some_and(|by| by.function == "grow" && by.file.starts_with(STANDARD)) {
            WASTE.iter().filter(|name| name.contains("cop") || name.contains("needless")).for_each(|name| cost.set(name, 0));
        }
        sum.add(chain.into_iter(), &cost);
    }
    let (frames, stacks) = sum.finish();
    (frames, stacks, own)
}

/// A function of the machine code, and what a program did while it was in there.
pub struct Holder {
    pub symbol: String,
    /// The part of the processor time, with what it asked the system for.
    pub share: f64,
    /// The functions of the source that this time was in, since others are built into it. The one with the most first.
    pub inside: Vec<String>,
}

/// The functions of the machine code by the time in them, the largest first.
pub fn holders(raw: &Raw, image: &Image, linked: Option<&Image>, places: &Places) -> Vec<Holder> {
    let moved = linked.map(|linked| linked.moved(image));
    let mut resolver = Resolver { raw, image, places, slide: raw.main.wrapping_sub(linked.unwrap_or(image).main), moved, known: HashMap::new() };
    let mut found: HashMap<&str, HashMap<String, u64>> = HashMap::new();
    for stack in raw.stacks.iter().filter(|stack| stack.values.cpu > 0) {
        if resolver.is_profiler(stack) {
            continue;
        }
        let addresses = stack.at.into_iter().chain(stack.returns.iter().map(|back| back - 1));
        let Some((symbol, address)) = addresses.filter(|address| !resolver.is_own(*address)).find_map(|address| Some((image.function(resolver.inside(address))?, address))) else { continue };
        let source = resolver.at(address).first().map_or(String::new(), |frame| frame.function.clone());
        *found.entry(symbol).or_default().entry(source).or_default() += stack.values.cpu;
    }
    let all: u64 = found.values().flat_map(HashMap::values).sum();
    let mut holders: Vec<Holder> = found.into_iter().map(|(symbol, inside)| {
        let mut inside: Vec<(String, u64)> = inside.into_iter().collect();
        inside.sort_by(|a, b| (b.1, &a.0).cmp(&(a.1, &b.0)));
        Holder { symbol: symbol.into(), share: inside.iter().map(|(_, cpu)| cpu).sum::<u64>() as f64 / all.max(1) as f64, inside: inside.into_iter().map(|(name, _)| name).collect() }
    }).collect();
    holders.sort_by(|a, b| b.share.total_cmp(&a.share));
    holders
}

/// Adds up the costs of stacks that are the same.
#[derive(Default)]
pub struct Sum {
    numbers: HashMap<Frame, usize>,
    frames: Vec<Frame>,
    rows: HashMap<Vec<usize>, Cost>,
}

impl Sum {
    pub fn add(&mut self, stack: impl Iterator<Item = Frame>, cost: &Cost) {
        let numbers = stack.map(|frame| *self.numbers.entry(frame).or_insert_with_key(|frame| {
            self.frames.push(frame.clone());
            self.frames.len() - 1
        }));
        let numbers = numbers.collect();
        self.rows.entry(numbers).or_default().add(cost);
    }

    /// The largest cost first.
    pub fn finish(self) -> (Vec<Frame>, Vec<Row>) {
        let mut stacks: Vec<Row> = self.rows.into_iter().map(|(frames, cost)| Row { frames, cost }).collect();
        // The order of a map is another one each time.
        stacks.sort_by(|a, b| (b.cost.0, &a.frames).cmp(&(a.cost.0, &b.frames)));
        (self.frames, stacks)
    }
}

struct Resolver<'a> {
    raw: &'a Raw,
    image: &'a Image<'a>,
    places: &'a Places,
    /// How far the code is from where the object file has it.
    slide: u64,
    /// See `Image::moved`.
    moved: Option<Vec<(u64, u64, u64)>>,
    known: HashMap<u64, Vec<Frame>>,
}

impl Resolver<'_> {
    fn is_own(&self, address: u64) -> bool {
        self.raw.own_code.contains(&address)
    }

    /// Where the object file has what is at `address` now.
    fn inside(&self, address: u64) -> u64 {
        let address = address.wrapping_sub(self.slide);
        let Some(moved) = &self.moved else { return address };
        let function = moved.partition_point(|(start, ..)| *start <= address).checked_sub(1).map(|i| moved[i]);
        function.filter(|(start, size, _)| address - start < *size).map_or(u64::MAX, |(start, _, there)| there + (address - start))
    }

    fn at(&mut self, address: u64) -> Vec<Frame> {
        if let Some(frames) = self.known.get(&address) {
            return frames.clone();
        }
        let inside = self.inside(address);
        let mut frames: Vec<Frame> = self.places.at(inside).into_iter().map(|p| Frame { function: p.function, file: p.file, line: p.line, column: p.column }).collect();
        if frames.is_empty() && !self.is_own(address) {
            let name = self.image.symbol(inside).map(String::from).or_else(|| system::name_of(address));
            let (function, file) = name.map_or(("(unknown)".into(), ""), |name| (name, SYSTEM));
            frames.push(Frame { function, file: file.into(), line: 0, column: 0 });
        }
        self.known.insert(address, frames.clone());
        frames
    }

    /// The register that holds the caller is only of use while a function has no frame, or not yet. After that it has
    /// what the last call left there, which is a place in the function itself.
    fn is_caller(&mut self, link: u64, stack: &Stack) -> bool {
        let at = stack.at.unwrap_or(0);
        if stack.returns.first() == Some(&link) || self.is_own(at) && self.is_own(link) {
            return false;
        }
        match (self.places.range(self.inside(at)), self.places.range(self.inside(link))) {
            (Some(function), Some(other)) => function != other,
            (Some(_), None) => self.is_own(link),
            (None, Some(_)) => true,
            (None, None) => self.is_own(link) || system::name_of(link).is_some_and(|name| system::name_of(at) != Some(name)),
        }
    }

    /// Whether this is the profiler at work, which calls the system as well.
    fn is_profiler(&self, stack: &Stack) -> bool {
        let back = stack.returns.iter().map(|back| back - 1);
        let nearest = stack.at.into_iter().chain(stack.link).chain(back).find(|a| self.is_own(*a) || self.places.range(self.inside(*a)).is_some());
        stack.at.is_some() && stack.during.is_none() && nearest.is_some_and(|nearest| self.is_own(nearest))
    }

    /// The functions of a stack, the innermost first. `None` if it is one of the profiler.
    fn chain(&mut self, stack: &Stack) -> Option<Vec<Frame>> {
        if self.is_profiler(stack) {
            return None;
        }
        let named = stack.during.or(stack.call);
        let mut chain: Vec<Frame> = named.map(|call| Frame { function: call.into(), file: SYSTEM.into(), line: 0, column: 0 }).into_iter().collect();
        if let Some(at) = stack.at {
            if named.is_none() {
                chain.extend(self.at(at));
            }
            if let Some(link) = stack.link.filter(|link| self.is_caller(*link, stack)) {
                chain.extend(self.at(link - 1));
            }
        }
        // An address to return to is after the call, which can be the end of the function.
        for back in &stack.returns {
            chain.extend(self.at(back - 1));
        }
        // Functions of the system that call each other are one step: what the program asked for, which is the outermost
        // if nobody noted it.
        let mut steps: Vec<Frame> = Vec::with_capacity(chain.len());
        for frame in chain {
            let inside = steps.len();
            match steps.last_mut().filter(|last| last.is_foreign() && frame.is_foreign()) {
                Some(_) if inside == 1 && named.is_some() => {}
                Some(last) => *last = frame,
                None => steps.push(frame),
            }
        }
        // Whoever started the program, or the thread.
        while steps.len() > 1 && steps.last().is_some_and(|last| last.is_foreign() || last.function == "main" && last.file == GENERATED) {
            steps.pop();
        }
        for step in steps.iter_mut().filter(|step| step.file == SYSTEM) {
            step.function = step.function.trim_start_matches('_').into();
        }
        if stack.cut {
            steps.push(Frame { function: "(more)".into(), file: String::new(), line: 0, column: 0 });
        }
        let kernel = stack.kernel.iter().map(|(name, part)| Frame { function: name.clone(), file: [KERNEL, part].join(if part.is_empty() { "" } else { "/" }), line: 0, column: 0 });
        steps.splice(0..0, kernel);
        Some(steps)
    }
}

fn cost(stack: &Stack) -> Cost {
    let v = &stack.values;
    let mut cost = Cost::default();
    let mut set = |values: &[(&str, u64)]| values.iter().for_each(|(name, value)| cost.set(name, *value));
    set(&[("cpu_ms", v.cpu), ("samples", v.samples), ("allocations", v.allocations.saturating_sub(v.moves)), ("allocated_bytes", v.allocated), ("reallocations", v.moves)]);
    set(&[("moved_bytes", v.moved), ("peak_live_bytes", v.held_at_peak), ("live_at_exit_bytes", v.held_bytes), ("frees", v.freed), ("first_thread_wait_ms", v.first_time)]);
    set(&[("wall_ms", v.wall), ("temporary_allocations", v.temporary), ("freed_elsewhere", v.freed_elsewhere), ("others_waited_ms", v.others_waited)]);
    WASTE.iter().zip(v.waste).for_each(|(name, count)| set(&[(name, count)]));
    PATH.iter().zip(v.path).for_each(|(name, time)| set(&[(name, time)]));
    set(&[("path_ms", v.path.iter().sum())]);
    EVENTS.iter().zip(v.events).for_each(|(name, count)| set(&[(name, count)]));
    match stack.call {
        Some("memcpy" | "memmove") => set(&[("copies", v.calls), ("copied_bytes", v.call_bytes)]),
        Some("read" | "recv") => set(&[("reads", v.calls), ("read_bytes", v.call_bytes), ("io_ms", v.call_time)]),
        Some("write" | "writev" | "send") => set(&[("writes", v.calls), ("written_bytes", v.call_bytes), ("io_ms", v.call_time)]),
        Some("pthread_mutex_lock") => set(&[("lock_waits", v.calls), ("lock_wait_ms", v.call_time)]),
        _ => set(&[("waits", v.calls), ("wait_ms", v.call_time)]),
    }
    cost
}
