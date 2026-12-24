//! What `amy profile` asks the system, without a library for it. Everything unsafe of it is here.
#[cfg(target_os = "linux")]
pub mod events;

#[cfg(target_os = "macos")]
use std::ffi::{CStr, CString, c_char};
use std::ffi::{c_int, c_long, c_void};
use std::process::Child;
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
use std::sync::mpsc::Receiver;

/// `struct rusage`, which begins the same on all systems.
#[repr(C)]
#[derive(Default)]
struct Usage {
    user: [i64; 2],
    system: [i64; 2],
    memory: c_long,
    before: [c_long; 3],
    /// Pages that were not there: the first time they were used, and those that had to be read from a disk.
    faults: [c_long; 2],
    other: [c_long; 6],
    /// How often it made room for others: because it waited, and because it had to.
    switches: [c_long; 2],
}

impl Usage {
    /// Linux counts in KiB.
    fn resident(&self) -> u64 {
        self.memory as u64 * if cfg!(target_os = "macos") { 1 } else { 1024 }
    }
}

/// The most memory that this process had at once, in bytes.
pub fn own_peak() -> u64 {
    let mut usage = Usage::default();
    // SAFETY: the structure is of the size that the system expects.
    unsafe { getrusage(0, &mut usage) };
    usage.resident()
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct Found {
    file: *const c_char,
    base: *const c_void,
    name: *const c_char,
    address: *const c_void,
}

unsafe extern "C" {
    fn wait4(process: c_int, status: *mut c_int, options: c_int, usage: *mut Usage) -> c_int;
    fn waitid(kind: c_int, process: u32, information: *mut c_void, options: c_int) -> c_int;
    fn kill(process: c_int, signal: c_int) -> c_int;
    fn signal(signal: c_int, action: usize) -> usize;
    fn getpgrp() -> c_int;
    fn tcgetpgrp(terminal: c_int) -> c_int;
    fn getrusage(who: c_int, usage: *mut Usage) -> c_int;
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn proc_pid_rusage(process: c_int, flavor: c_int, information: *mut u64) -> c_int;
    fn mach_timebase_info(base: *mut [u32; 2]) -> c_int;
    fn notify_register_check(name: *const c_char, token: *mut c_int) -> u32;
    fn notify_check(token: c_int, came: *mut c_int) -> u32;
    fn notify_cancel(token: c_int) -> u32;
    fn dladdr(address: *const c_void, found: *mut Found) -> c_int;
}

/// How a program ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ending {
    Exit(i32),
    Signal(i32),
}

/// What a process used from its start to its end, as the system counted it. Times are in nanoseconds. What a system
/// does not count is `None`.
#[derive(Clone, Debug)]
pub struct Used {
    pub ending: Ending,
    pub elapsed: Option<u64>,
    pub user: u64,
    pub system: u64,
    /// The most memory it had at once, in bytes, that was in the computer's own.
    pub resident: u64,
    /// Whether it had less than that, and nobody knows how much.
    pub small: bool,
    /// The most that the system charged it for: memory of its own that it wrote to, also what is compressed.
    pub footprint: Option<u64>,
    pub instructions: Option<u64>,
    pub cycles: Option<u64>,
    /// How often a thread made room for others: because it waited, and because it had to.
    pub switches: [u64; 2],
    /// Pages that were not there: the first time they were used, and those that had to be read from a disk.
    pub faults: [u64; 2],
    /// The part of the processor time on fast processors, if the computer has two kinds.
    pub fast_share: Option<f64>,
    /// In nanojoules.
    pub energy: Option<u64>,
    /// How long it could have gone on but had to wait for a processor.
    pub queued: Option<u64>,
}

const WAIT_FOR_EXIT: c_int = 4;
const WAIT_FOR_STOP: c_int = if cfg!(target_os = "macos") { 8 } else { 2 };
const LEAVE_IT: c_int = if cfg!(target_os = "macos") { 0x20 } else { 0x0100_0000 };
/// The signal that lets a stopped process go on.
pub const GO_ON: i32 = if cfg!(target_os = "macos") { 19 } else { 18 };

/// Waits until one of `events` happens to a process and leaves that for others to see. Says what it was: `CLD_STOPPED` is
/// 5.
fn wait_for(process: u32, events: c_int) -> i32 {
    let mut information = [0u32; 64];
    // SAFETY: `siginfo_t` has at most 128 bytes, and there are 256.
    while unsafe { waitid(1, process, information.as_mut_ptr().cast(), events | LEAVE_IT) } != 0 {
        if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            break;
        }
    }
    // After two other numbers on both systems.
    information[2] as i32
}

/// Waits until a process stops itself. `false` if it ended instead.
pub fn stopped(child: &Child) -> bool {
    wait_for(child.id(), WAIT_FOR_EXIT | WAIT_FOR_STOP) == 5
}

/// Tells when a process has ended, which leaves it there for `collect`.
pub fn ended(child: &Child) -> Receiver<()> {
    let process = child.id();
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        wait_for(process, WAIT_FOR_EXIT);
        // Nobody listens if this program is about to end.
        let _ = tell.send(());
    });
    told
}

/// Why there is no `peak_resident_bytes`.
pub const SMALL: &str = "Linux does not tell the peak of a program that needs less memory than the profiler; see peak_live_bytes of `run`";

/// Waits for a process and says what it used. Nothing may have waited for it before.
pub fn collect(child: &Child) -> Result<Used, String> {
    let process = child.id() as c_int;
    let Counted { elapsed, footprint, instructions, cycles, queued, fast_share, energy } = counted(process);
    let (mut status, mut usage) = (0, Usage::default());
    loop {
        // SAFETY: both are of the size that the system expects.
        if unsafe { wait4(process, &mut status, 0, &mut usage) } == process {
            break;
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(format!("cannot wait for the program: {error}"));
        }
    }
    let ending = if status & 0x7f == 0 { Ending::Exit(status >> 8 & 0xff) } else { Ending::Signal(status & 0x7f) };
    // Linux fills only half of the second number, which is the lower one here.
    let nanoseconds = |[seconds, microseconds]: [i64; 2]| seconds as u64 * 1_000_000_000 + (microseconds as u32) as u64 * 1000;
    let resident = usage.resident();
    // On Linux, a process starts with the peak of the one that started it.
    let small = cfg!(target_os = "linux") && resident <= own_peak();
    Ok(Used { ending, elapsed, user: nanoseconds(usage.user), system: nanoseconds(usage.system), resident, small, footprint, instructions, cycles, switches: usage.switches.map(|n| n as u64), faults: usage.faults.map(|n| n as u64), fast_share, energy, queued })
}

/// What only some systems count. Times are in nanoseconds.
#[derive(Default)]
struct Counted {
    elapsed: Option<u64>,
    footprint: Option<u64>,
    instructions: Option<u64>,
    cycles: Option<u64>,
    queued: Option<u64>,
    fast_share: Option<f64>,
    energy: Option<u64>,
}

#[cfg(target_os = "macos")]
fn counted(process: c_int) -> Counted {
    // `struct rusage_info_v6`, as numbers of 8 bytes. The fourth version ends in the middle of it.
    let mut information = [0u64; 64];
    // SAFETY: the structure of flavor 6 has 464 bytes, and there are 512.
    if [6, 4].iter().all(|flavor| unsafe { proc_pid_rusage(process, *flavor, information.as_mut_ptr()) } != 0) {
        return Counted::default();
    }
    let [start, end, footprint, instructions, cycles, runnable] = [10, 11, 30, 31, 32, 36].map(|at| information[at]);
    let some = |number| Some(number).filter(|number| *number > 0);
    // Those that run are runnable too.
    let queued = runnable.saturating_sub(information[2] + information[3]);
    let (cpu, fast) = (information[2] + information[3], information[38] + information[39]);
    Counted {
        elapsed: end.checked_sub(start).map(in_nanoseconds),
        footprint: some(footprint),
        instructions: some(instructions),
        cycles: some(cycles),
        queued: Some(in_nanoseconds(queued)),
        fast_share: some(fast).map(|fast| fast as f64 / cpu.max(1) as f64),
        energy: some(information[42]),
    }
}

/// Whether this computer counts instructions and cycles. Virtual ones often do not, also Macs.
pub fn counts() -> bool {
    #[cfg(target_os = "linux")]
    return Counters::next().events.is_some();
    #[cfg(not(target_os = "linux"))]
    counted(std::process::id() as c_int).instructions.is_some()
}

/// Everything else that is known here comes from `Counters`.
#[cfg(not(target_os = "macos"))]
fn counted(process: c_int) -> Counted {
    // Of the first thread: how long it ran, how long it waited for a processor, and how often.
    let first = std::fs::read_to_string(format!("/proc/{process}/schedstat")).ok();
    let queued = first.and_then(|text| text.split_whitespace().nth(1)?.parse().ok());
    Counted { queued, ..Counted::default() }
}

/// Counts what a process does that is not started yet. On macOS, the system does that for every process.
pub struct Counters {
    #[cfg(target_os = "linux")]
    events: Option<[events::Event; 2]>,
}

impl Counters {
    /// For the next process that this thread starts. Many computers have none to give, above all virtual ones.
    pub fn next() -> Counters {
        #[cfg(target_os = "linux")]
        return Counters { events: events::Event::of_next(events::INSTRUCTIONS).and_then(|one| Ok([one, events::Event::of_next(events::CYCLES)?])).ok() };
        #[cfg(not(target_os = "linux"))]
        Counters {}
    }

    /// Adds what the process did, which has to be over. Only what it did itself, without the kernel.
    pub fn add_to(self, _used: &mut Used) {
        #[cfg(target_os = "linux")]
        if let Some(events) = self.events {
            let [instructions, cycles] = events.map(|mut event| event.count().ok().and_then(events::Count::whole).map(|count| count as u64).filter(|count| *count > 0));
            (_used.instructions, _used.cycles) = (instructions, cycles);
        }
    }
}

/// The clock of Apple's processors counts in units of its own.
#[cfg(target_os = "macos")]
fn in_nanoseconds(ticks: u64) -> u64 {
    let mut base = [0; 2];
    // SAFETY: the structure is two numbers of 4 bytes.
    unsafe { mach_timebase_info(&mut base) };
    (ticks as u128 * base[0] as u128 / base[1].max(1) as u128) as u64
}

/// The name of the system's function at an address. All processes of a Mac have those at the same place until the next
/// start, so it does not matter whose address it is.
#[cfg(target_os = "macos")]
pub fn name_of(address: u64) -> Option<String> {
    let mut found = Found { file: std::ptr::null(), base: std::ptr::null(), name: std::ptr::null(), address: std::ptr::null() };
    // SAFETY: only looks the address up and reads nothing there. The texts belong to libraries that stay.
    unsafe {
        if dladdr(address as *const c_void, &mut found) == 0 || found.name.is_null() || found.file.is_null() {
            return None;
        }
        let file = CStr::from_ptr(found.file).to_str().ok()?;
        // The rest is somebody's own, and stands where it does by chance.
        let shared = file.starts_with("/usr/lib/") || file.starts_with("/System/");
        shared.then(|| CStr::from_ptr(found.name).to_string_lossy().into_owned())
    }
}

/// Something that another program can tell all others about.
#[cfg(target_os = "macos")]
pub struct Notice(c_int);

#[cfg(target_os = "macos")]
impl Notice {
    pub fn of(name: &str) -> Option<Notice> {
        let (name, mut token) = (CString::new(name).ok()?, 0);
        // SAFETY: the name ends with a 0, and the token is a number that the function writes.
        let known = unsafe { notify_register_check(name.as_ptr(), &mut token) } == 0;
        let notice = known.then_some(Notice(token))?;
        // The first question is always answered with yes.
        notice.came();
        Some(notice)
    }

    /// Whether it was told since the last time that someone asked.
    pub fn came(&self) -> bool {
        let mut came = 0;
        // SAFETY: the token is one that `notify_register_check` gave.
        unsafe { notify_check(self.0, &mut came) == 0 && came != 0 }
    }
}

#[cfg(target_os = "macos")]
impl Drop for Notice {
    fn drop(&mut self) {
        // SAFETY: as in `came`, and nobody uses it after this.
        unsafe { notify_cancel(self.0) };
    }
}

/// Every process has them elsewhere.
#[cfg(not(target_os = "macos"))]
pub fn name_of(_: u64) -> Option<String> {
    None
}

/// The signal that asked this program to end, or 0.
static ASKED: AtomicI32 = AtomicI32::new(0);

extern "C" fn asked(signal: c_int) {
    ASKED.store(signal, SeqCst);
}

/// From now on, signals that end programs only end the one that is watched. Those that nobody listens to, as after
/// `nohup`, stay that way for both.
pub fn outlive_signals() {
    const IGNORED: usize = 1;
    for number in [1, 2, 15] {
        // SAFETY: storing a number is all the function does. A program that is started gets the usual ones again.
        unsafe {
            if signal(number, asked as extern "C" fn(c_int) as usize) == IGNORED {
                signal(number, IGNORED);
            }
        }
    }
}

/// Whether control-C reaches the program that is watched by itself, since the terminal tells all in the foreground.
pub fn in_foreground() -> bool {
    // SAFETY: both only return numbers.
    unsafe { (0..3).any(|file| tcgetpgrp(file) == getpgrp()) }
}

pub fn asked_to_end() -> Option<i32> {
    Some(ASKED.load(SeqCst)).filter(|signal| *signal != 0)
}

pub fn send(child: &Child, signal: i32) {
    // SAFETY: nothing has waited for the process, so the number is still its own.
    unsafe { kill(child.id() as c_int, signal) };
}

pub fn signal_name(number: i32) -> String {
    let bus = if cfg!(target_os = "macos") { 10 } else { 7 };
    let known = [(1, "SIGHUP"), (2, "SIGINT"), (3, "SIGQUIT"), (4, "SIGILL"), (5, "SIGTRAP"), (6, "SIGABRT"), (bus, "SIGBUS"), (8, "SIGFPE"), (9, "SIGKILL"), (11, "SIGSEGV"), (13, "SIGPIPE"), (14, "SIGALRM"), (15, "SIGTERM")];
    known.iter().find(|(known, _)| *known == number).map_or_else(|| format!("signal {number}"), |(_, name)| name.to_string())
}
