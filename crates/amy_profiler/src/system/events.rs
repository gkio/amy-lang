//! Linux's perf events: the kernel counts something of a process for this one, and says where every so many of them were.
use std::ffi::{c_int, c_long, c_void};
use std::fs::File;
use std::io::{Error, Read, Result};
use std::os::fd::{AsRawFd, FromRawFd};
use std::sync::atomic::{AtomicU64, Ordering::*};

unsafe extern "C" {
    fn syscall(number: c_long, ...) -> c_long;
    fn mmap(at: *mut c_void, size: usize, rights: c_int, flags: c_int, file: c_int, offset: i64) -> *mut c_void;
    fn munmap(at: *mut c_void, size: usize) -> c_int;
    fn getpagesize() -> c_int;
}

const PERF_EVENT_OPEN: c_long = if cfg!(target_arch = "x86_64") { 298 } else { 241 };

/// What a sample has: where it was, the calls, and what tells the caller of a function without a frame: the register for
/// it on Arm, the top of the stack elsewhere.
const HAS: u64 = 1 | 1 << 5 | if ARM { 1 << 12 } else { 1 << 13 };
const ARM: bool = cfg!(target_arch = "aarch64");

/// What the numbers in `sampled` begin with if it is about the kernel, or about the program.
const IN_KERNEL: u64 = -128i64 as u64;
const IN_PROGRAM: u64 = -512i64 as u64;
const MARKS: u64 = -4095i64 as u64;

/// Pages of a ring for samples, apart from the first, which says how far it is filled.
const PAGES: usize = 16;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wanted {
    pub kind: u32,
    pub event: u64,
    /// After how many of them to say where that was. 0 only counts.
    pub every: u64,
    /// Whether what the kernel does for the program counts as well.
    pub kernel: bool,
}

/// `struct perf_event_attr`, its fifth version, which has all that is used here.
#[repr(C)]
#[derive(Default)]
struct Attributes {
    kind: u32,
    size: u32,
    event: u64,
    every: u64,
    has: u64,
    reading: u64,
    flags: u64,
    unused: [u64; 4],
    registers: u64,
    stack: u32,
    clock: i32,
    unused_too: [u64; 2],
}

pub struct Event {
    file: File,
    ring: Option<Ring>,
}

struct Ring {
    at: *mut c_void,
    page: usize,
}

// SAFETY: the memory belongs to the ring and not to a thread.
unsafe impl Send for Ring {}

impl Drop for Ring {
    fn drop(&mut self) {
        // SAFETY: this is what `mmap` gave, and nobody has it after this.
        unsafe { munmap(self.at, (1 + PAGES) * self.page) };
    }
}

/// Where a sample was, the innermost address first.
#[derive(Default, Debug, PartialEq, Eq, Hash)]
pub struct Sampled {
    pub kernel: Vec<u64>,
    pub program: Vec<u64>,
    /// Where the innermost function might return to.
    pub link: Option<u64>,
}

/// What an event has seen on its processor.
#[derive(Clone, Copy, Default, Debug)]
pub struct Count {
    count: u64,
    /// Nanoseconds that the program worked, on whichever processor.
    wanted: u64,
    /// Those of them in which this was counted.
    had: u64,
}

impl Count {
    pub fn and(self, other: Count) -> Count {
        Count { count: self.count + other.count, wanted: self.wanted.max(other.wanted), had: self.had + other.had }
    }

    /// How many there were on all processors. If a processor cannot count everything at once, each event has only a part of the
    /// time, and this is what it would have been in all of it. `None` if it had no time.
    pub fn whole(self) -> Option<f64> {
        (self.had > 0).then(|| self.count as f64 * (self.wanted as f64 / self.had as f64).max(1.0))
    }
}

/// What every processor can count, unless it is a virtual one.
pub const INSTRUCTIONS: Wanted = Wanted { kind: 0, event: 1, every: 0, kernel: false };
pub const CYCLES: Wanted = Wanted { kind: 0, event: 0, every: 0, kernel: false };

impl Event {
    /// Counts for the next process that this thread starts, with all its threads, from its first instruction on. The number is
    /// complete once that has ended.
    pub fn of_next(wanted: Wanted) -> Result<Event> {
        // Off for this process (0), taken over by those that it starts (1), and on as soon as they become another program (12).
        let flags = 1 | 1 << 1 | 1 << 6 | 1 << 12 | if wanted.kernel { 0 } else { 1 << 5 };
        let attributes = Attributes { kind: wanted.kind, size: size_of::<Attributes>() as u32, event: wanted.event, reading: 3, flags, ..Attributes::default() };
        Event::of(&attributes, 0, -1, -1).map(|file| Event { file, ring: None })
    }

    fn of(attributes: &Attributes, process: u32, cpu: i32, group: i32) -> Result<File> {
        const CLOSE_ON_EXEC: c_long = 8;
        // SAFETY: the structure has the size that it says.
        let file = unsafe { syscall(PERF_EVENT_OPEN, attributes as *const Attributes, process as c_long, cpu as c_long, group as c_long, CLOSE_ON_EXEC) };
        if file < 0 {
            return Err(Error::last_os_error());
        }
        // SAFETY: the file was just opened, and nobody else has it.
        Ok(unsafe { File::from_raw_fd(file as c_int) })
    }

    /// Counts for a process and the threads that it will have, while one of them is on the processor `cpu`; -1 is any, which
    /// has no samples. 0 is this process. Some events are only there as members of a group with another.
    pub fn open(wanted: Wanted, process: u32, cpu: i32, group: Option<&Event>) -> Result<Event> {
        // Threads inherit it (1), other processes do not (35), and what is above the kernel does not count (6).
        let flags = 1 << 1 | 1 << 35 | 1 << 6 | if wanted.kernel { 0 } else { 1 << 5 };
        let mut attributes = Attributes { kind: wanted.kind, size: size_of::<Attributes>() as u32, event: wanted.event, every: wanted.every, reading: 3, flags, ..Attributes::default() };
        if wanted.every > 0 {
            (attributes.has, attributes.registers, attributes.stack) = (HAS, if ARM { 1 << 30 } else { 0 }, if ARM { 0 } else { 8 });
        }
        let group = group.map_or(-1, |event| event.file.as_raw_fd());
        let file = Event::of(&attributes, process, cpu, group)?;
        let ring = (wanted.every > 0 && cpu >= 0).then(|| Ring::of(&file)).transpose()?;
        Ok(Event { file, ring })
    }

    pub fn count(&mut self) -> Result<Count> {
        let mut bytes = [0; 24];
        self.file.read_exact(&mut bytes)?;
        let [count, wanted, had] = [0, 8, 16].map(|at| u64::from_ne_bytes(bytes[at..at + 8].try_into().expect("it is 8 bytes")));
        Ok(Count { count, wanted, had })
    }

    /// Hands on what is new.
    pub fn samples(&mut self, mut each: impl FnMut(Sampled)) {
        let Some(ring) = &self.ring else { return };
        let size = PAGES * ring.page;
        // SAFETY: both numbers are at these places of the first page, which stays for as long as the ring. The kernel writes
        // the first, and what is before it is complete. It writes nothing over what is after the second.
        let [head, tail] = [1024, 1032].map(|at| unsafe { &*ring.at.byte_add(at).cast::<AtomicU64>() });
        let (end, mut at) = (head.load(Acquire), tail.load(Relaxed));
        let mut record = Vec::new();
        while at < end {
            // SAFETY: all of this is in the ring, and aligned, since records have a multiple of 8 bytes.
            let word = |i: u64| unsafe { ring.at.byte_add(ring.page + ((at + i * 8) as usize) % size).cast::<u64>().read_volatile() };
            // The kind of the record is in the lower half, and its size in the upper quarter.
            let (kind, length) = (word(0) as u32, word(0) >> 48);
            if length < 8 {
                break;
            }
            const SAMPLE: u32 = 9;
            if kind == SAMPLE {
                record.clear();
                record.extend((1..length / 8).map(word));
                each(sampled(&record));
            }
            at += length;
        }
        tail.store(at.min(end), Release);
    }
}

impl Ring {
    fn of(file: &File) -> Result<Ring> {
        // SAFETY: only returns a number.
        let page = unsafe { getpagesize() } as usize;
        // SAFETY: new memory at a place that the system chooses, to be read and written, and shared with the kernel.
        let at = unsafe { mmap(std::ptr::null_mut(), (1 + PAGES) * page, 3, 1, file.as_raw_fd(), 0) };
        if at as isize == -1 { Err(Error::last_os_error()) } else { Ok(Ring { at, page }) }
    }
}

/// Reads a sample that has what `HAS` says.
fn sampled(record: &[u64]) -> Sampled {
    let mut said = Sampled::default();
    let calls = record.get(1).map_or(0, |count| *count as usize).min(record.len().saturating_sub(2));
    let mut in_kernel = false;
    for address in record.iter().skip(2).take(calls) {
        match *address {
            IN_KERNEL => in_kernel = true,
            IN_PROGRAM => in_kernel = false,
            mark if mark >= MARKS => {}
            address if in_kernel => said.kernel.push(address),
            address => said.program.push(address),
        }
    }
    // Before the number stands whether there is one: what kind of registers these are, or how many bytes of the stack.
    said.link = record.get(2 + calls).filter(|there| **there != 0).and_then(|_| record.get(3 + calls)).copied().filter(|link| *link != 0);
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_of_processors_make_one() {
        let on = |count, had| Count { count, wanted: 100, had };
        // A program that was on two of three processors.
        assert_eq!(on(6, 60).and(on(0, 0)).and(on(4, 40)).whole(), Some(10.0));
        // Half of the time, something else was counted.
        assert_eq!(on(3, 30).and(on(2, 20)).whole(), Some(10.0));
        assert_eq!(on(0, 0).and(on(0, 0)).whole(), None);
    }

    #[test]
    fn counts_a_process_that_is_not_there_yet() {
        // Page faults, which a virtual computer has too. A container can forbid to ask.
        let Ok(mut faults) = Event::of_next(Wanted { kind: 1, event: 2, every: 0, kernel: true }) else { return };
        assert_eq!(faults.count().unwrap().count, 0);
        assert!(std::process::Command::new("true").status().unwrap().success());
        assert!(faults.count().unwrap().count > 10);
    }

    #[test]
    fn reads_samples() {
        let record = [7, 6, IN_KERNEL, 100, 200, IN_PROGRAM, 7, 8, 1, 9];
        assert_eq!(sampled(&record), Sampled { kernel: vec![100, 200], program: vec![7, 8], link: Some(9) });
        assert_eq!(sampled(&[7, 2, IN_PROGRAM, 7, 0]), Sampled { program: vec![7], ..Sampled::default() });
        // One that ends too early has what is there.
        assert_eq!(sampled(&[7, 9, IN_PROGRAM, 7]), Sampled { program: vec![7], ..Sampled::default() });
    }
}
