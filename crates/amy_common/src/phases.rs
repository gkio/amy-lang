//! What the compiler itself spends its time on. `timed` stands around each step of the compiler, and does nothing but
//! look at one flag unless `amy profile` started a recording.
use amy_system::usage;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::Instant;

/// How many single items of each phase are kept, the slowest first. The others count in the sums.
const KEPT: usize = 200;

/// All runs of one step. Times are in nanoseconds.
#[derive(Clone, Default)]
pub struct Phase {
    pub count: u64,
    /// With and without the steps inside of it.
    pub total: u64,
    pub own: u64,
    /// The time of the processor in the thread that compiles, with the steps inside.
    pub cpu: u64,
    /// By how much the memory grew that the compiler holds, with the steps inside. Can be negative.
    pub held: i64,
    /// What it worked on, and how long that took without the steps inside.
    pub items: Vec<(String, u64)>,
}

#[derive(Default)]
struct Recording {
    phases: BTreeMap<&'static str, Phase>,
    /// The time that steps inside of each open one took.
    open: Vec<u64>,
}

thread_local! {
    static RECORDING: RefCell<Option<Recording>> = const { RefCell::new(None) };
}

/// Runs `work` and returns what it says, and what every step inside of it took on this thread.
pub fn recorded<T>(work: impl FnOnce() -> T) -> (T, BTreeMap<&'static str, Phase>) {
    RECORDING.set(Some(Recording::default()));
    let result = work();
    let mut phases = RECORDING.take().expect("set above").phases;
    for phase in phases.values_mut() {
        keep_slowest(&mut phase.items);
    }
    (result, phases)
}

fn keep_slowest(items: &mut Vec<(String, u64)>) {
    items.sort_by(|a, b| (b.1, &a.0).cmp(&(a.1, &b.0)));
    items.truncate(KEPT);
}

/// Whether anybody wants to know.
pub fn recording() -> bool {
    RECORDING.with_borrow(|recording| recording.is_some())
}

/// A step of the compiler. `item` names what it worked on. One whose name ends with `*` is large enough to also say how
/// much memory it needed, which takes a while to find out.
pub fn timed<T>(phase: &'static str, item: impl FnOnce(&T) -> String, work: impl FnOnce() -> T) -> T {
    if !recording() {
        return work();
    }
    RECORDING.with_borrow_mut(|recording| recording.as_mut().expect("checked above").open.push(0));
    let large = phase.ends_with('*');
    let held = if large { usage::held() } else { 0 };
    let (start, cpu) = (Instant::now(), usage::thread_cpu());
    let result = work();
    let (total, cpu) = (start.elapsed().as_nanos() as u64, usage::thread_cpu() - cpu);
    let held = if large { usage::held() - held } else { 0 };
    let item = item(&result);
    RECORDING.with_borrow_mut(|recording| {
        let Some(recording) = recording else { return };
        let inside = recording.open.pop().unwrap_or(0);
        if let Some(outer) = recording.open.last_mut() {
            *outer += total;
        }
        let phase = recording.phases.entry(phase.trim_end_matches('*')).or_default();
        let own = total.saturating_sub(inside);
        phase.count += 1;
        phase.total += total;
        phase.own += own;
        phase.cpu += cpu;
        phase.held += held;
        if !item.is_empty() {
            phase.items.push((item, own));
            if phase.items.len() >= KEPT * 8 {
                keep_slowest(&mut phase.items);
            }
        }
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_inside_counts_once() {
        let pause = || std::thread::sleep(std::time::Duration::from_millis(5));
        let work = || timed("outer", |_| String::new(), || (pause(), timed("inner", |_| "it".into(), pause), timed("inner", |_| "it".into(), pause)));
        let (_, phases) = recorded(work);
        let (outer, inner) = (&phases["outer"], &phases["inner"]);
        assert_eq!((outer.count, inner.count, inner.items.len()), (1, 2, 2));
        assert_eq!(outer.total, outer.own + inner.total);
        assert!(inner.total >= 10_000_000 && outer.own >= 5_000_000);
        timed("nobody asks", |_| panic!("this is not worked out"), || ());
    }
}
