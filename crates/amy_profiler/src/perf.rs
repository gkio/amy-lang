//! Has Linux look at a program, with `perf_event_open`. Containers often forbid it, and most virtual machines have no
//! counters of a processor. This says so then.
use super::collect::Collect;
use super::outside::Seen;
use super::raw::{EVENTS, Stack, Values};
use super::system::events::{Count, Event, Sampled, Wanted};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

/// After how many events the processor says where it is, about as with Apple's tool. No round number, so that a loop is not
/// always seen at the same place.
const EVERY: u64 = 10_007;
/// Nanoseconds from one sample of the kernel to the next.
const PAUSE: u64 = 1_000_000;

const HARDWARE: u32 = 0;
const SOFTWARE: u32 = 1;
const CACHE: u32 = 3;
const CYCLES: Wanted = Wanted { kind: HARDWARE, event: 0, every: 0, kernel: false };
const CLOCK: Wanted = Wanted { kind: SOFTWARE, event: 0, every: PAUSE, kernel: true };

/// `EVENTS`, as the kernel has them for all processors. For caches: which one, reads or writes, and that it was not there.
const PLACED: [(u32, u64); EVENTS.len()] = [(HARDWARE, 5), (CACHE, 0x1_00_00), (CACHE, 0x1_01_00), (CACHE, 0x1_00_03)];

/// The four parts of what the processor could have done, by the names that the kernel has for them if the processor counts
/// them itself, which those of Intel do since 2019. They are only there together with the first.
const PARTS: [(&str, &str); 5] = [("slots", ""), ("topdown-retiring", "useful"), ("topdown-bad-spec", "discarded"), ("topdown-be-bound", "processing"), ("topdown-fe-bound", "delivery")];
/// Functions of the kernel that all calls go through, and nothing else.
const WAYS_IN: [&str; 3] = ["el0_svc", "do_syscall_64", "entry_SYSCALL_64"];
const PROCESSOR: &str = "/sys/bus/event_source/devices/cpu";

/// What to count, with the names in `help.rs`. An event that this processor does not have is not in it.
fn plan(collect: Collect) -> Result<Vec<(&'static str, Wanted)>, String> {
    if collect != Collect::Kernel {
        Event::open(CYCLES, 0, -1, None).map_err(|e| reason(&e))?;
    }
    let place = |i: usize| (EVENTS[i], Wanted { kind: PLACED[i].0, event: PLACED[i].1, every: EVERY, kernel: false });
    let all = match collect {
        Collect::Counters => return PARTS.iter().map(|(file, name)| part(Path::new(PROCESSOR), file).map(|wanted| (*name, wanted))).collect::<Option<_>>().ok_or_else(|| "this processor does not say what it did with its cycles; `branches` and `misses` may work".into()),
        Collect::Branches => vec![place(0)],
        Collect::Misses => vec![place(1), place(2), place(3)],
        _ => vec![("", CLOCK)],
    };
    let mut why = None;
    let there: Vec<_> = all.into_iter().filter(|(_, wanted)| Event::open(*wanted, 0, -1, None).inspect_err(|e| why = Some(reason(e))).is_ok()).collect();
    if there.is_empty() { Err(why.unwrap_or_default()) } else { Ok(there) }
}

/// Reads what the kernel says of an event: `event=0x00,umask=0x80`.
fn part(processor: &Path, name: &str) -> Option<Wanted> {
    let number = |text: &str| u64::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok();
    let mut event = 0;
    for piece in fs::read_to_string(processor.join("events").join(name)).ok()?.trim().split(',') {
        event |= match piece.split_once('=')? {
            ("event", value) => number(value)?,
            ("umask", value) => number(value)? << 8,
            _ => return None,
        };
    }
    let kind = fs::read_to_string(processor.join("type")).ok()?.trim().parse().ok()?;
    Some(Wanted { kind, event, every: 0, kernel: false })
}

fn reason(error: &std::io::Error) -> String {
    const NOT_ALLOWED: [i32; 2] = [1, 13];
    const NOT_THERE: [i32; 3] = [2, 19, 95];
    match error.raw_os_error() {
        Some(code) if NOT_ALLOWED.contains(&code) => {
            let level = fs::read_to_string("/proc/sys/kernel/perf_event_paranoid").unwrap_or_default();
            format!("the system does not allow `perf_event_open`: kernel.perf_event_paranoid is {}. A container needs the capability PERFMON, and a seccomp profile that allows this call", level.trim())
        }
        Some(code) if NOT_THERE.contains(&code) => "this processor has no such counters; virtual machines often have none".into(),
        _ => format!("`perf_event_open` does not work: {error}"),
    }
}

/// Why it cannot work here.
pub fn missing(collect: Collect) -> Option<String> {
    let names = || if collect == Collect::Kernel { kernel_names(&[]).map(drop) } else { Ok(()) };
    plan(collect).and_then(|_| names()).err()
}

/// How often each place was seen, for each of the events that were wanted.
type Places = HashMap<Sampled, [u64; EVENTS.len()]>;

pub struct Watcher {
    collect: Collect,
    /// Those that only count, for each processor.
    counting: Vec<(&'static str, Event)>,
    stop: Sender<()>,
    /// Empties the others before they are full, and gives them back in the end.
    reader: JoinHandle<(Places, Vec<(&'static str, Event)>)>,
}

impl Watcher {
    pub fn begin(collect: Collect, process: u32, _: &Path) -> Result<Watcher, String> {
        let mut all = plan(collect)?;
        if collect != Collect::Kernel {
            all.push(("counted_cycles", CYCLES));
        }
        let (mut counting, mut sampling) = (Vec::new(), Vec::new());
        for cpu in processors() {
            let first = counting.len();
            for (name, wanted) in &all {
                let group = counting.get(first).filter(|_| collect == Collect::Counters && *wanted != CYCLES).map(|(_, event)| event);
                let event = Event::open(*wanted, process, cpu, group).map_err(|e| reason(&e))?;
                if wanted.every > 0 { &mut sampling } else { &mut counting }.push((*name, event));
            }
        }
        let (stop, stopped) = channel();
        let reader = std::thread::spawn(move || {
            let mut places = Places::new();
            loop {
                let more = stopped.recv_timeout(Duration::from_millis(5)) == Err(RecvTimeoutError::Timeout);
                for (name, event) in &mut sampling {
                    let which = EVENTS.iter().position(|event| event == name).unwrap_or(0);
                    event.samples(|place| places.entry(place).or_default()[which] += 1);
                }
                if !more {
                    return (places, sampling);
                }
            }
        });
        Ok(Watcher { collect, counting, stop, reader })
    }

    pub fn end(self) -> Result<Seen, String> {
        let _ = self.stop.send(());
        let (places, sampling) = self.reader.join().map_err(|_| "the thread that reads samples has failed")?;
        if self.collect == Collect::Kernel {
            return Ok(Seen { stacks: timed(places)?, ..Seen::default() });
        }
        let mut counts: BTreeMap<&'static str, Count> = BTreeMap::new();
        for (name, mut event) in self.counting.into_iter().chain(sampling) {
            let count = event.count().map_err(|e| format!("cannot read what was counted: {e}"))?;
            counts.entry(name).and_modify(|all| *all = all.and(count)).or_insert(count);
        }
        let whole = |(name, count): (_, Count)| Some((name, count.whole()?));
        let mut totals: BTreeMap<_, _> = counts.into_iter().map(whole).collect::<Option<_>>().ok_or("nothing was counted: other programs use all counters of the processor")?;
        if totals["counted_cycles"] == 0.0 {
            return Err("the processor counted nothing".into());
        }
        if self.collect == Collect::Counters {
            shares(&mut totals)?;
        }
        let stacks = placed(places, &totals);
        Ok(Seen { totals, stacks })
    }
}

/// Those that are on: `0-3,6`.
fn processors() -> Vec<i32> {
    let text = fs::read_to_string("/sys/devices/system/cpu/online").unwrap_or_default();
    let ranges = text.trim().split(',').filter_map(|range| {
        let (first, last) = range.split_once('-').unwrap_or((range, range));
        Some(first.parse::<i32>().ok()?..=last.parse::<i32>().ok()?)
    });
    ranges.flatten().collect()
}

/// Makes shares of the numbers of the four parts.
fn shares(totals: &mut BTreeMap<&'static str, f64>) -> Result<(), String> {
    let slots = totals.remove("").unwrap_or(0.0);
    let all: f64 = PARTS[1..].iter().map(|(_, name)| totals[name]).sum();
    // They are parts of the first. If they are not, they mean something else on this processor.
    if slots == 0.0 || !(0.9..1.1).contains(&(all / slots)) {
        return Err("what the processor says that it did with its cycles does not add up".into());
    }
    PARTS[1..].iter().for_each(|(_, name)| *totals.get_mut(name).expect("it was just there") /= all);
    Ok(())
}

/// A stack of the program without its costs.
fn stack(place: &Sampled) -> Stack {
    Stack { at: place.program.first().copied(), link: place.link, returns: place.program.iter().skip(1).copied().collect(), ..Stack::default() }
}

fn placed(places: Places, totals: &BTreeMap<&'static str, f64>) -> Vec<Stack> {
    let samples: [u64; EVENTS.len()] = std::array::from_fn(|event| places.values().map(|here| here[event]).sum());
    places.into_iter().map(|(place, here)| {
        let events = std::array::from_fn(|event| if here[event] == 0 { 0 } else { (totals[EVENTS[event]] * here[event] as f64 / samples[event] as f64).round() as u64 });
        Stack { values: Values { samples: here.iter().sum(), events, ..Values::default() }, ..stack(&place) }
    }).collect()
}

fn timed(places: Places) -> Result<Vec<Stack>, String> {
    // All but the innermost are where a function returns to, which is after the call.
    let calls = |place: &Sampled| place.kernel.iter().enumerate().map(|(depth, at)| at - u64::from(depth > 0)).collect::<Vec<_>>();
    let names = kernel_names(&places.keys().flat_map(calls).collect::<Vec<_>>())?;
    let mut known: HashMap<String, &'static str> = HashMap::new();
    Ok(places.into_iter().map(|(place, here)| {
        let samples = here.iter().sum();
        let mut kernel: Vec<(String, String)> = calls(&place).iter().map(|at| names[at].clone()).collect();
        // What is around the function for a call is the same for all calls.
        let entry = kernel.iter().rposition(|(name, _)| name.contains("_sys_") && name.starts_with("__"));
        let call = entry.map(|entry| {
            kernel.truncate(entry + 1);
            let name = kernel[entry].0.split_once("_sys_").expect("it was just looked for").1;
            // There are only some hundreds, and they are for as long as this program runs.
            *known.entry(name.into()).or_insert_with(|| name.to_string().leak())
        });
        // Before and after that function, nothing says which call it is.
        let call = call.or_else(|| kernel.iter().any(|(name, _)| WAYS_IN.contains(&&**name)).then_some("(any call)"));
        kernel.dedup();
        Stack { kernel, during: call, values: Values { samples, cpu: samples * PAUSE, ..Values::default() }, ..stack(&place) }
    }).collect())
}

/// The functions of the kernel at some addresses, and the modules that they are of. Also fails if nothing was asked but the
/// kernel would not say.
fn kernel_names(wanted: &[u64]) -> Result<HashMap<u64, (String, String)>, String> {
    let text = fs::read_to_string("/proc/kallsyms").map_err(|e| format!("cannot read /proc/kallsyms: {e}"))?;
    let mut all: Vec<(u64, &str)> = text.lines().filter_map(|line| {
        let (address, rest) = line.split_once(' ')?;
        let (kind, name) = rest.split_once(' ')?;
        // Only functions.
        ["t", "T", "w", "W"].contains(&kind).then_some((u64::from_str_radix(address, 16).ok()?, name))
    }).collect();
    if all.iter().all(|(address, _)| *address == 0) {
        return Err("the kernel hides where its functions are; this needs kernel.kptr_restrict = 0 or the capability SYSLOG".into());
    }
    all.sort_unstable();
    Ok(wanted.iter().map(|at| {
        let name = all.partition_point(|(address, _)| address <= at).checked_sub(1).map_or("(unnamed)", |i| all[i].1);
        let (name, module) = name.split_once('\t').unwrap_or((name, ""));
        (*at, (name.into(), module.trim_matches(['[', ']']).into()))
    }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No computer here has a processor of Intel with counters, so this has the numbers of its manual.
    #[test]
    fn reads_what_the_kernel_says_of_events() {
        let folder = std::env::temp_dir().join(format!("amy-events-{}", std::process::id()));
        fs::create_dir_all(folder.join("events")).unwrap();
        fs::write(folder.join("type"), "4\n").unwrap();
        fs::write(folder.join("events/topdown-bad-spec"), "event=0x00,umask=0x81\n").unwrap();
        assert_eq!(part(&folder, "topdown-bad-spec"), Some(Wanted { kind: 4, event: 0x8100, every: 0, kernel: false }));
        assert_eq!(part(&folder, "slots"), None);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn parts_have_to_add_up() {
        let numbers = |slots: f64| BTreeMap::from([("", slots), ("useful", 50.0), ("discarded", 30.0), ("processing", 15.0), ("delivery", 5.0)]);
        let mut right = numbers(100.0);
        shares(&mut right).unwrap();
        assert_eq!((right["useful"], right["discarded"], right.len()), (0.5, 0.3, 4));
        assert!(shares(&mut numbers(1000.0)).is_err() && shares(&mut numbers(0.0)).is_err());
    }

    #[test]
    fn samples_stand_for_all_events() {
        let place = |at| Sampled { program: vec![at, 8], link: Some(9), ..Sampled::default() };
        let places = Places::from([(place(1), [3, 0, 0, 0]), (place(2), [1, 0, 0, 0])]);
        let mut stacks = placed(places, &BTreeMap::from([("wrong_guesses", 4000.0)]));
        stacks.sort_by_key(|stack| stack.at);
        assert_eq!(stacks.iter().map(|stack| (stack.at, stack.returns[0], stack.link, stack.values.events[0])).collect::<Vec<_>>(), [(Some(1), 8, Some(9), 3000), (Some(2), 8, Some(9), 1000)]);
    }
}
