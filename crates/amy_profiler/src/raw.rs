//! Reads what `runtime.c` wrote. The numbers here are the same as there, and both change together.
use super::object::number;
use super::path::{Note, PATH, Way};
use std::collections::HashMap;
use std::ops::Range;

/// Everything before the counters, in whole pages.
const PAGE: usize = 16 << 10;
const HEADER: usize = 2048;
const THREAD: usize = 40;
const MAX_THREADS: usize = 256;
/// How many numbers a stack has, without those of `WASTE`. The file says how many it has there.
const STACK: usize = 24;
const WASTE_AT: usize = 22;
const MAX_STACKS: usize = (1 << 15) + 1;
const MAX_ADDRESSES: usize = 1 << 20;
/// Where the moments begin, and how many numbers each has.
const MOMENTS: usize = 64;
const MOMENT: usize = 8;
/// How many numbers a note has.
const NOTE: usize = 5;
const MAGIC: u64 = u64::from_le_bytes(*b"AMYPROF1");
/// Marks an address that could be where the function returns to.
const MAYBE: u64 = 1 << 63;

/// The functions of the system that calls are recorded of, by the numbers that stacks begin with.
const CALLS: [&str; 21] = ["", "malloc", "calloc", "realloc", "free", "memcpy", "memmove", "read", "write", "writev", "recv", "send", "accept", "poll", "sleep", if cfg!(target_os = "macos") { "kevent" } else { "epoll_wait" }, "pthread_join", "pthread_mutex_lock", "pthread_cond_wait", "pthread_mutex_unlock", "select"];

/// Which of those a program can observe itself calling, for the linker. Copies only if someone wants to know them.
pub const OBSERVED: &[&str] = &["malloc", "calloc", "realloc", "free", "read", "write", "writev", "recv", "send", "accept", "poll", "sleep", "usleep", "nanosleep", "pthread_create", "pthread_join", "pthread_mutex_lock", "pthread_mutex_unlock", "pthread_cond_wait", "exit", "_exit",
    #[cfg(target_os = "macos")]
    "kevent",
    #[cfg(target_os = "macos")]
    "pthread_cond_timedwait_relative_np",
    #[cfg(not(target_os = "macos"))]
    "pthread_cond_timedwait",
    #[cfg(not(target_os = "macos"))]
    "epoll_wait",
    #[cfg(not(target_os = "macos"))]
    "clock_nanosleep",
    #[cfg(not(target_os = "macos"))]
    "select",
    #[cfg(not(target_os = "macos"))]
    "execve",
    #[cfg(not(target_os = "macos"))]
    "execv",
    #[cfg(not(target_os = "macos"))]
    "execvp",
];
pub const COPIES: &[&str] = &["memcpy", "memmove"];
/// Who ends the waits of others, with `--collect path`.
pub const SIGNALS: &[&str] = &["pthread_cond_signal", "pthread_cond_broadcast"];

/// What the processor can say of an instruction that it slowed down, by the names in `help.rs`.
pub const EVENTS: [&str; 4] = ["wrong_guesses", "load_misses", "store_misses", "tlb_misses"];

/// What a stack has after everything else, with `--collect waste`. The same order as in `runtime.c`.
pub const WASTE: [&str; 16] = [
    "unused_bytes", "untouched_bytes", "never_used_bytes", "oversized_blocks", "ended_blocks", "whole_copies", "whole_copy_bytes", "needless_copies", "needless_copy_bytes",
    "movable_copies", "movable_copy_bytes", "needless_at_peak_bytes", "entries", "lost_entries", "growing_entries", "growing_bytes",
];

/// Times are in nanoseconds.
#[derive(Default, Debug)]
pub struct Raw {
    pub begin: u64,
    /// `None` if the program was stopped from outside or crashed.
    pub end: Option<u64>,
    /// Where `main` was in memory.
    pub main: u64,
    /// The time of the thread that looks at the others, the part of it in the system, and how often it made room for
    /// others: because it waited, and because it had to. On macOS, the last two are not known.
    pub own_cpu: u64,
    pub own_system: u64,
    pub own_switches: [u64; 2],
    pub lost_stacks: u64,
    pub lost_threads: u64,
    pub lost_blocks: u64,
    pub cut_stacks: u64,
    /// What was not freed yet, and the most there was at once.
    pub live: u64,
    pub peak: u64,
    /// The addresses of the functions in `runtime.c`.
    pub own_code: Range<u64>,
    /// Blocks that the program did not get or give back where it can be seen, so a library did.
    pub unknown_frees: u64,
    /// Whether nobody looked where the program was.
    pub blind: bool,
    /// Processor time in which nobody knows where the threads were. The times of `stacks` have it already, each its part.
    pub unseen: u64,
    /// Those that were ever there. The last ones can share the numbers of `threads`, see `Thread::shared_by`.
    pub thread_count: u64,
    pub threads: Vec<Thread>,
    pub stacks: Vec<Stack>,
    pub counts: Vec<u64>,
    /// With `--collect path`, in the order in which they were made, and whether there were more before.
    pub notes: Vec<Note>,
    pub notes_lost: bool,
    /// What `path::back` made of them.
    pub way: Option<Way>,
    pub moments: Vec<Moment>,
}

/// How far the program was at some time: what there was from its beginning until then, and what it held then.
#[derive(Default, Debug, Clone, Copy)]
pub struct Moment {
    pub when: u64,
    pub cpu: u64,
    /// How long at least one thread ran.
    pub busy: u64,
    pub live: u64,
    pub allocated: u64,
}

#[derive(Default, Debug, Clone)]
pub struct Thread {
    /// How many threads these numbers are of, one after the other.
    pub shared_by: u64,
    pub started: u64,
    pub ended: u64,
    pub cpu: u64,
    pub samples: u64,
    pub allocations: u64,
    pub allocated: u64,
    pub frees: u64,
    pub reallocations: u64,
    pub copies: u64,
    pub copied: u64,
    pub reads: u64,
    pub read_bytes: u64,
    pub writes: u64,
    pub written: u64,
    pub io_time: u64,
    pub waits: u64,
    pub waited: u64,
    pub locks: u64,
    pub locks_waited: u64,
    pub lock_time: u64,
    /// How long it was ready but had no processor, if the system says so.
    pub queued: Option<u64>,
}

/// Counts of allocations are in parts of 256.
#[derive(Default, Debug, Clone)]
pub struct Stack {
    /// What it ends with, if that is a call to the system.
    pub call: Option<&'static str>,
    /// Where the processor was, if this was seen from outside.
    pub at: Option<u64>,
    /// Where the function at `at` returns to, if it has no frame of its own.
    pub link: Option<u64>,
    /// The call to the system that it was in, if this was seen from outside.
    pub during: Option<&'static str>,
    /// Where the others go on, the innermost first.
    pub returns: Vec<u64>,
    /// Whether there are more that did not fit.
    pub cut: bool,
    /// What the kernel was doing for all of that, the innermost first: functions, and the parts of it that they are of.
    pub kernel: Vec<(String, String)>,
    pub values: Values,
}

#[derive(Default, Debug, Clone)]
pub struct Values {
    pub samples: u64,
    pub cpu: u64,
    pub allocations: u64,
    pub allocated: u64,
    pub held_bytes: u64,
    pub held_at_peak: u64,
    pub moves: u64,
    pub moved: u64,
    pub freed: u64,
    pub calls: u64,
    pub call_bytes: u64,
    pub call_time: u64,
    /// How many allocations were recorded for all of this.
    pub recorded: u64,
    /// The part of `call_time` that the first thread waited.
    pub first_time: u64,
    /// Like `cpu`, but time in which several threads ran is shared among them.
    pub wall: u64,
    /// Allocations that were given back at once, and by another thread, in parts of 256.
    pub temporary: u64,
    pub freed_elsewhere: u64,
    /// See `WASTE`.
    pub waste: [u64; WASTE.len()],
    /// See `PATH`.
    pub path: [u64; PATH.len()],
    /// How long others waited for a lock until it was given back here.
    pub others_waited: u64,
    /// How many of each of `EVENTS`. Only someone outside of the program can see these, see `outside.rs`.
    pub events: [u64; EVENTS.len()],
}

impl Raw {
    /// `None` if the program never got to `main`, or if the file is damaged.
    pub fn read(bytes: &[u8]) -> Option<Raw> {
        let at = |place: usize| number(bytes, place * 8, 8);
        if at(0)? != MAGIC {
            return None;
        }
        // The last row is for all threads that have none of their own.
        let after = HEADER + (MAX_THREADS + 1) * THREAD;
        let stack_size = at(30)? as usize;
        let [threads, stacks, addresses] = [HEADER, after, after + MAX_STACKS * stack_size];
        let end = ((addresses + MAX_ADDRESSES) * 8).next_multiple_of(PAGE);
        let mut raw = Raw {
            begin: at(2)?,
            end: at(3).filter(|end| *end != 0),
            main: at(4)?,
            own_cpu: at(5)?,
            own_system: at(23)?,
            own_switches: [at(24)?, at(25)?],
            lost_stacks: at(9)?,
            lost_threads: at(10)?,
            unknown_frees: at(18)?,
            thread_count: at(13)?,
            lost_blocks: at(11)?,
            cut_stacks: at(12)?,
            live: at(15)?,
            peak: at(16)?,
            blind: at(20)? != 0,
            unseen: at(27)?,
            own_code: at(21)?..at(22)?,
            ..Raw::default()
        };
        // Copies that no stack has yet, see `copied`.
        let mut copies: HashMap<usize, [u64; 2]> = HashMap::new();
        for i in (0..(at(13)? as usize).min(MAX_THREADS)).chain((raw.lost_threads > 0).then_some(MAX_THREADS)) {
            let n = |field: usize| at(threads + i * THREAD + field);
            let [calls, bytes] = copies.entry(n(31)? as usize).or_default();
            (*calls, *bytes) = (*calls + n(32)?, *bytes + n(33)?);
            raw.threads.push(Thread {
                started: n(1)?, ended: n(2)?, cpu: n(3)?, samples: n(4)?, allocations: n(5)?, allocated: n(6)?, frees: n(7)?, reallocations: n(8)?,
                copies: n(9)?, copied: n(10)?, reads: n(11)?, read_bytes: n(12)?, writes: n(13)?, written: n(14)?, io_time: n(15)?, waits: n(16)?,
                waited: n(17)?, locks: n(18)?, locks_waited: n(19)?, lock_time: n(20)?, queued: n(27)?.checked_sub(1), shared_by: n(34)?,
            });
        }
        let mut places = vec![None; MAX_STACKS];
        for (i, stored) in places.iter_mut().enumerate() {
            let n = |field: usize| at(stacks + i * stack_size + field);
            let place = n(1)?;
            let [copies, copied] = copies.remove(&i).unwrap_or_default();
            let mut values = Values {
                samples: n(2)?, cpu: n(3)?, allocations: n(4)?, allocated: n(5)?, held_bytes: n(7)?, held_at_peak: n(8)?, moves: n(9)?,
                moved: n(10)?, freed: n(11)?, calls: n(13)? + copies, call_bytes: n(14)? + copied, call_time: n(15)?, recorded: n(16)?, first_time: n(17)?,
                wall: n(18)?, temporary: n(19)?, freed_elsewhere: n(20)?, others_waited: n(21)?, waste: Default::default(), path: Default::default(), events: Default::default(),
            };
            for (i, value) in values.waste.iter_mut().enumerate().filter(|_| stack_size > STACK) {
                *value = n(WASTE_AT + i)?;
            }
            if place == 0 && values.samples + values.recorded + values.calls + values.freed == 0 {
                continue;
            }
            let (first, depth) = ((place >> 16) as usize, (place & 0x7fff) as usize);
            if first + depth > MAX_ADDRESSES {
                return None;
            }
            let mut found: Vec<u64> = (first..first + depth).map(|i| at(addresses + i)).collect::<Option<_>>()?;
            let mut stack = Stack { cut: place >> 15 & 1 == 1, values, ..Stack::default() };
            if depth > 0 {
                let what = found.remove(0);
                match CALLS.get(what as usize).filter(|_| what != 0) {
                    Some(call) => stack.call = Some(call),
                    None => stack.at = Some(what),
                }
                if found.first().is_some_and(|link| link & MAYBE != 0) {
                    stack.link = Some(found.remove(0) & !MAYBE);
                }
                // No code is at such a low address.
                if stack.at.is_some() && found.first().is_some_and(|call| (*call as usize) < CALLS.len()) {
                    stack.during = Some(CALLS[found.remove(0) as usize]);
                }
            }
            stack.returns = found;
            *stored = Some(raw.stacks.len());
            raw.stacks.push(stack);
        }
        spread(raw.unseen, raw.stacks.iter_mut().map(|stack| &mut stack.values.cpu).collect());
        spread(at(28)?, raw.stacks.iter_mut().map(|stack| &mut stack.values.wall).collect());
        for i in 0..(at(26)? as usize).min((HEADER - MOMENTS) / MOMENT) {
            let n = |field: usize| at(MOMENTS + i * MOMENT + field);
            raw.moments.push(Moment { when: n(0)?, cpu: n(1)?, busy: n(2)?, live: n(3)?, allocated: n(4)? });
        }
        raw.counts = bytes.get(end..end + at(19)? as usize)?.as_chunks::<8>().0.iter().map(|count| u64::from_le_bytes(*count)).collect();
        // Those have the place of the counts. If there were more than fit, the oldest is in the middle.
        let (used, room) = (at(29)? as usize, raw.counts.len() / NOTE);
        if used > 0 && room > 0 {
            // For what has no stack in the file.
            let nowhere = raw.stacks.len();
            raw.stacks.push(Stack::default());
            let note = |i: usize| {
                let [time, before, who, key, what] = raw.counts[i % room * NOTE..][..NOTE] else { unreachable!("as many as asked for") };
                Note { time, before, who, key, what: what & 0xff, stack: places.get((what >> 8) as usize).copied().flatten().unwrap_or(nowhere) }
            };
            // Whoever makes one takes its number first, so the last ones can be empty.
            let notes = (used.saturating_sub(room)..used).map(note).filter(|note| note.what != 0).collect();
            (raw.notes, raw.notes_lost, raw.counts) = (notes, used > room, Vec::new());
        }
        Some(raw)
    }
}

/// Adds `more` to all times, to each as much as it has of their sum.
fn spread(more: u64, times: Vec<&mut u64>) {
    let sum: u64 = times.iter().map(|time| **time).sum();
    for time in times {
        *time += (u128::from(*time) * u128::from(more)).checked_div(u128::from(sum)).unwrap_or(0) as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What nobody saw changes no share, wherever the program is seen next.
    #[test]
    fn unseen_time_belongs_to_all() {
        let mut file = vec![0; (HEADER + (MAX_THREADS + 1) * THREAD + MAX_STACKS * STACK + MAX_ADDRESSES) * 8 + PAGE];
        let mut put = |place: usize, value: u64| file[place * 8..][..8].copy_from_slice(&value.to_le_bytes());
        for (place, value) in [(0, MAGIC), (27, 500), (28, 100), (30, STACK as u64)] {
            put(place, value);
        }
        let stacks = HEADER + (MAX_THREADS + 1) * THREAD;
        for (i, time) in [(0, 900), (1, 100)] {
            for (field, value) in [(1, 1), (2, 1), (3, time), (18, time)] {
                put(stacks + i * STACK + field, value);
            }
        }
        let raw = Raw::read(&file).unwrap();
        let times: Vec<_> = raw.stacks.iter().map(|stack| (stack.values.cpu, stack.values.wall)).collect();
        assert_eq!((raw.unseen, times), (500, vec![(1350, 990), (150, 110)]));
    }
}
