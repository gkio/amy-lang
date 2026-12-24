//! Memory that test programs write to instead of a pipe, which takes no call of the system. What is in there also
//! survives the program.
use amy_system::memory;
use std::io::{ErrorKind, Result, Write};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

/// How much may be in there that nobody has read. After that, the program has to wait.
const SIZE: usize = 1 << 20;

/// How long to wait before looking again whether there is room.
const PAUSE: Duration = Duration::from_micros(200);

/// Used in circles. The numbers count all bytes since the start, so they never get smaller.
pub struct Log {
    bytes: &'static [AtomicU8],
    written: &'static AtomicU64,
    read: &'static AtomicU64,
    /// The process that reads it.
    reader: u32,
}

/// There is one, which every process that is forked shares with this one.
static LOG: OnceLock<Log> = OnceLock::new();
/// For the threads of a program.
static WRITING: Mutex<()> = Mutex::new(());

impl Log {
    /// The log, empty. Only for when no program is running.
    pub fn start() -> Result<&'static Log> {
        if LOG.get().is_none() {
            let (bytes, counts) = memory::shared(SIZE).zip(memory::shared_numbers(2)).ok_or(ErrorKind::OutOfMemory)?;
            let _ = LOG.set(Log { bytes, written: &counts[0], read: &counts[1], reader: std::process::id() });
        }
        let log = LOG.get().expect("it was just made");
        log.read.store(log.written.load(Ordering::Acquire), Ordering::Release);
        Ok(log)
    }

    /// Moves what is there into `into`, as much as fits. Returns how much that was.
    pub fn take(&self, into: &mut [u8]) -> usize {
        let read = self.read.load(Ordering::Relaxed);
        let there = self.written.load(Ordering::Acquire).wrapping_sub(read).min(SIZE as u64) as usize;
        let count = there.min(into.len());
        let start = read as usize % SIZE;
        let (end, more) = self.bytes.split_at(start);
        for (to, from) in into[..count].iter_mut().zip(more.iter().chain(end)) {
            *to = from.load(Ordering::Relaxed);
        }
        self.read.store(read.wrapping_add(count as u64), Ordering::Release);
        count
    }

    fn write(&self, mut text: &[u8]) {
        let _alone = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut written = self.written.load(Ordering::Relaxed);
        while !text.is_empty() {
            let used = written.wrapping_sub(self.read.load(Ordering::Acquire)) as usize;
            let room = SIZE.saturating_sub(used);
            if room == 0 {
                if !memory::is_running(self.reader) {
                    std::process::exit(1);
                }
                std::thread::sleep(PAUSE);
                continue;
            }
            let (now, later) = text.split_at(text.len().min(room));
            let (end, more) = self.bytes.split_at(written as usize % SIZE);
            for (from, to) in now.iter().zip(more.iter().chain(end)) {
                to.store(*from, Ordering::Relaxed);
            }
            written = written.wrapping_add(now.len() as u64);
            self.written.store(written, Ordering::Release);
            text = later;
        }
    }
}

/// What test programs call instead of the `write` of the system. Output goes to the log, and all else to its file.
pub extern "C" fn write(file: i32, text: *const u8, size: i64) -> i64 {
    // SAFETY: that is what programs promise when they call `write`.
    match (LOG.get(), file) {
        (Some(log), 1 | 2) => log.write(unsafe { memory::borrowed(text, size as usize) }),
        _ => return unsafe { memory::write(file, text.cast(), size as usize) as i64 },
    }
    size
}

/// The same for `writev`: the text is in several pieces, for each its address and its size.
pub extern "C" fn write_all(file: i32, pieces: *const [i64; 2], count: i32) -> i64 {
    // SAFETY: as in `write`.
    let pieces = unsafe { std::slice::from_raw_parts(pieces, count as usize) };
    pieces.iter().map(|[text, size]| write(file, *text as *const u8, *size)).sum()
}

/// Writes a message of a test program, to where that writes.
pub fn write_message(logs: bool, message: &str) {
    match LOG.get() {
        Some(log) if logs => log.write(message.as_bytes()),
        // Without a pipe to write to, the program that comes next cannot tell anything either.
        _ => drop(std::io::stdout().write_all(message.as_bytes()).and_then(|()| std::io::stdout().flush())),
    }
}
