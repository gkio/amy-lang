//! Memory with machine code, memory that processes share, and other things that the compiler cannot check.
use std::ffi::{CStr, CString, c_char, c_int, c_short, c_void};
use std::fs::File;
use std::io::{Error, ErrorKind};
use std::os::fd::{AsRawFd, BorrowedFd};
#[cfg(target_os = "macos")]
use std::os::fd::AsFd;
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

unsafe extern "C" {
    fn mmap(address: *mut c_void, size: usize, access: c_int, flags: c_int, file: c_int, offset: i64) -> *mut c_void;
    fn munmap(address: *mut c_void, size: usize) -> c_int;
    fn mprotect(address: *mut c_void, size: usize, access: c_int) -> c_int;
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    fn sys_icache_invalidate(address: *mut c_void, size: usize);
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    fn __clear_cache(start: *mut c_void, end: *mut c_void);
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    fn signal(signal: c_int, action: usize) -> usize;
    fn dup2(file: c_int, other: c_int) -> c_int;
    fn fork() -> c_int;
    fn _exit(status: c_int) -> !;
    fn waitpid(process: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn kill(process: c_int, signal: c_int) -> c_int;
    fn poll(files: *mut Waiting, count: PollCount, milliseconds: c_int) -> c_int;
    /// # Safety
    /// There have to be `size` bytes at `text`.
    pub fn write(file: c_int, text: *const c_void, size: usize) -> isize;
}
const READ_WRITE: c_int = 1 | 2;
const READ_EXECUTE: c_int = 1 | 4;
const DEFAULT: usize = 0;
const KILLED: c_int = 9;
const SHARED: c_int = 1;
const PRIVATE: c_int = 2;
/// At exactly this address, in place of what is there.
const FIXED: c_int = 0x10;

#[cfg(target_os = "macos")]
mod system {
    use std::ffi::{c_int, c_uint, c_void};
    pub const ANONYMOUS: c_int = 0x1000;
    /// Memory that is not used takes no place. It is always like that here.
    pub const UNRESERVED: c_int = 0;
    /// All libraries of this process.
    pub const EVERYWHERE: *mut c_void = -2isize as *mut c_void;
    pub const SIGBUS: c_int = 10;
    pub const PAGES: c_int = 200;
    pub const PAGE_SIZE: c_int = 29;
    pub type PollCount = c_uint;
}
#[cfg(target_os = "linux")]
mod system {
    use std::ffi::{c_int, c_ulong, c_void};
    pub const ANONYMOUS: c_int = 0x20;
    pub const UNRESERVED: c_int = 0x4000;
    pub const EVERYWHERE: *mut c_void = std::ptr::null_mut();
    pub const SIGBUS: c_int = 7;
    pub const PAGES: c_int = 85;
    pub const PAGE_SIZE: c_int = 30;
    pub type PollCount = c_ulong;
}
use system::{ANONYMOUS, EVERYWHERE, PAGES, PAGE_SIZE, PollCount, SIGBUS, UNRESERVED};

/// Rust ignores SIGPIPE, and has its own actions for SIGSEGV and SIGBUS. Programs start with the defaults.
const CHANGED: [c_int; 3] = [13, 11, SIGBUS];

/// Memory is protected in pages of this size, or in smaller ones that divide it.
pub const PAGE: usize = 64 << 10;

fn map(size: usize, flags: c_int) -> Option<*mut c_void> {
    // SAFETY: asks for new memory, wherever there is some.
    let start = unsafe { mmap(std::ptr::null_mut(), size, READ_WRITE, flags | ANONYMOUS, -1, 0) };
    (start as isize != -1).then_some(start)
}

/// Whole pages of zeros that nothing else uses.
pub struct Memory {
    start: *mut u8,
    size: usize,
}

// SAFETY: nothing else has the address, so it is like a `Vec<u8>`.
unsafe impl Send for Memory {}

/// For programs that come from another process. Those that were just compiled go into a `Room`.
impl Memory {
    pub fn new(size: usize) -> Option<Memory> {
        map(size, PRIVATE).map(|start| Memory { start: start.cast(), size })
    }

    pub fn address(&self) -> u64 {
        self.start as u64
    }

    pub fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: `new` got this many bytes, which are zero at first, and only `self` leads to them.
        unsafe { std::slice::from_raw_parts_mut(self.start, self.size) }
    }
}

impl Memory {
    /// Makes the first `code` bytes executable instead of writable. They have to be whole pages.
    pub fn into_code(self, code: usize) -> Result<Code, Error> {
        assert!(code <= self.size && code.is_multiple_of(PAGE));
        // SAFETY: the pages are inside the memory, and `bytes` cannot be called any more.
        unsafe {
            if mprotect(self.start.cast(), code, READ_EXECUTE) != 0 {
                return Err(Error::last_os_error());
            }
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            sys_icache_invalidate(self.start.cast(), code);
            #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
            __clear_cache(self.start.cast(), self.start.add(code).cast());
        }
        Ok(Code(self))
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: `new` got it, and nothing that borrows it is left.
        unsafe { munmap(self.start.cast(), self.size) };
    }
}

/// Whether the system runs what a program wrote into memory. Some are set up not to.
pub fn can_have_code() -> bool {
    Memory::new(PAGE).is_some_and(|memory| memory.into_code(PAGE).is_ok())
}

/// Machine code that can run.
pub struct Code(Memory);

impl Code {
    /// Runs a `main` and returns its status.
    ///
    /// # Safety
    /// There has to be a C `main` that many bytes from the start.
    pub unsafe fn run(&self, main: usize, args: &[CString]) -> c_int {
        let mut pointers: Vec<*const c_char> = args.iter().map(|a| a.as_ptr()).collect();
        pointers.push(std::ptr::null());
        // SAFETY: the caller vouches for what is there.
        unsafe {
            let main: extern "C" fn(c_int, *const *const c_char) -> c_int = std::mem::transmute(self.0.start.add(main));
            main(args.len() as c_int, pointers.as_ptr())
        }
    }
}

/// Room for programs that processes run which were forked before the programs were there. It never goes away.
pub struct Room {
    start: *mut u8,
    used: AtomicUsize,
}

// SAFETY: every part of it is given out once.
unsafe impl Sync for Room {}

/// Where a program is in the room: whole pages with code and constants, and after them pages that are zeros at first.
#[derive(Clone, Copy)]
pub struct Place {
    pub start: u64,
    pub code: usize,
    pub size: usize,
}

impl Room {
    /// Far more than the code of any program. It only takes what is used.
    const SIZE: usize = 1 << 30;

    pub fn new() -> Option<Room> {
        let start = map(Self::SIZE, SHARED | UNRESERVED)?;
        #[cfg(target_os = "linux")]
        advise(start, Self::SIZE, NOT_IN_DUMPS);
        Some(Room { start: start.cast(), used: AtomicUsize::new(0) })
    }

    /// Gives out some of it, all zeros. The size has to be in whole pages.
    pub fn take(&self, size: usize) -> Option<&'static mut [u8]> {
        assert!(size.is_multiple_of(PAGE));
        let at = self.used.fetch_add(size, Ordering::Relaxed);
        // SAFETY: it is inside of the room, which stays, and nobody else gets this part.
        (at.checked_add(size)? <= Self::SIZE).then(|| unsafe { std::slice::from_raw_parts_mut(self.start.add(at), size) })
    }
}

impl Place {
    /// Makes the program ready to run in this process, with variables that no other process sees.
    ///
    /// # Safety
    /// The program has to be there in full. In this process, nothing else may use that part of the room.
    pub unsafe fn ready(self) -> Result<Code, Error> {
        let memory = Memory { start: self.start as *mut u8, size: self.size };
        if self.size > self.code {
            // SAFETY: this replaces only pages of the program, and none of them was used yet.
            let zeros = unsafe { mmap(memory.start.add(self.code).cast(), self.size - self.code, READ_WRITE, PRIVATE | ANONYMOUS | FIXED, -1, 0) };
            if zeros as isize == -1 {
                return Err(Error::last_os_error());
            }
        }
        memory.into_code(self.code)
    }
}

/// Has signals do what they do in a program that did not change anything.
pub fn default_signals() {
    for number in CHANGED {
        // SAFETY: these are signals, and nothing in Rust depends on what they do.
        unsafe { signal(number, DEFAULT) };
    }
}

/// Addresses for a lot of memory that only this process uses. Where possible, it comes in large pages: Linux hands memory out in
/// pages of 4 KB, and for the compiler that takes as long as all that it does with them.
pub fn addresses(size: usize) -> Option<usize> {
    let start = map(size, PRIVATE | UNRESERVED)?;
    #[cfg(target_os = "linux")]
    {
        const HUGE_PAGES: c_int = 14;
        advise(start, size, HUGE_PAGES);
        advise(start, size, NOT_IN_DUMPS);
    }
    Some(start as usize)
}

/// Without this, a program that crashes takes minutes to end where Linux passes what it had in memory to another program, as on
/// Ubuntu: all addresses go there, and zeros for those that were never used.
#[cfg(target_os = "linux")]
const NOT_IN_DUMPS: c_int = 16;

/// Tells Linux something about memory that is not used yet. It does not matter whether it listens.
#[cfg(target_os = "linux")]
fn advise(start: *mut c_void, size: usize, advice: c_int) {
    unsafe extern "C" {
        fn madvise(address: *mut c_void, size: usize, advice: c_int) -> c_int;
    }
    // SAFETY: the advice used here does not change what is in the memory.
    unsafe { madvise(start, size, advice) };
}

/// How many threads can work at full speed at the same time. Apple's processors have some slow cores, which would be the
/// last to be done.
pub fn processors() -> usize {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn sysctlbyname(name: *const c_char, value: *mut c_int, size: *mut usize, new: *const c_void, new_size: usize) -> c_int;
        }
        let (mut fast, mut size) = (0, size_of::<c_int>());
        // SAFETY: the name ends with a zero, and there is room for as many bytes as `size` says.
        let failed = unsafe { sysctlbyname(c"hw.perflevel0.logicalcpu".as_ptr(), &mut fast, &mut size, std::ptr::null(), 0) };
        if failed == 0 && fast > 0 {
            return fast as usize;
        }
    }
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// The address of a C function of the system.
pub fn function(name: &CStr) -> Option<u64> {
    // SAFETY: the text ends with a zero.
    let address = unsafe { dlsym(EVERYWHERE, name.as_ptr()) };
    (!address.is_null()).then_some(address as u64)
}

/// Makes the C functions for mathematics known to `function`. On macOS every process has them.
pub fn open_mathematics() -> bool {
    #[cfg(target_os = "linux")]
    {
        unsafe extern "C" {
            fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
        }
        const NOW: c_int = 2;
        const FOR_ALL: c_int = 0x100;
        // SAFETY: the text ends with a zero, and this library came with the system.
        if unsafe { dlopen(c"libm.so.6".as_ptr(), NOW | FOR_ALL) }.is_null() {
            return false;
        }
    }
    true
}

/// Libraries of the system. Only a linker knows where to look for others.
pub struct Libraries(#[cfg(target_os = "macos")] Vec<Library>);

impl Libraries {
    /// Opens those with these names, or returns `None` if one is not of the system.
    pub fn open(names: &[String]) -> Option<Libraries> {
        // Here, clang would look for them in other folders first.
        let elsewhere = !names.is_empty() && std::env::var_os("LIBRARY_PATH").is_some();
        if elsewhere { None } else { Self::of_the_system(names) }
    }

    #[cfg(target_os = "macos")]
    fn of_the_system(names: &[String]) -> Option<Libraries> {
        let system = |path: String| open(&CString::new(path).ok()?);
        let named = |name: &String| system(format!("/usr/lib/lib{name}.dylib")).or_else(|| system(format!("/System/Library/Frameworks/{name}.framework/{name}")));
        // Every process has the first one already.
        [open(c"/usr/lib/libSystem.B.dylib")].into_iter().chain(names.iter().map(named)).collect::<Option<_>>().map(Libraries)
    }

    #[cfg(not(target_os = "macos"))]
    fn of_the_system(names: &[String]) -> Option<Libraries> {
        names.iter().all(|name| name == "m" && open_mathematics()).then_some(Libraries())
    }

    /// The address of a C function in one of them.
    pub fn function(&self, name: &CStr) -> Option<u64> {
        #[cfg(target_os = "macos")]
        return self.0.iter().find_map(|library| function_of(library, name));
        #[cfg(not(target_os = "macos"))]
        function(name)
    }
}

/// A library that is open for as long as the process lasts.
#[cfg(target_os = "macos")]
pub struct Library(*mut c_void);

#[cfg(target_os = "macos")]
pub fn open(path: &CStr) -> Option<Library> {
    unsafe extern "C" {
        fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    }
    const NOW: c_int = 2;
    // SAFETY: the text ends with a zero. Only libraries that came with the system are opened.
    let library = unsafe { dlopen(path.as_ptr(), NOW) };
    (!library.is_null()).then_some(Library(library))
}

/// The address of a C function in a library.
#[cfg(target_os = "macos")]
pub fn function_of(library: &Library, name: &CStr) -> Option<u64> {
    // SAFETY: the text ends with a zero, and nothing closes a library.
    let address = unsafe { dlsym(library.0, name.as_ptr()) };
    (!address.is_null()).then_some(address as u64)
}

/// Memory of zeros that this process shares with those it forks. It is there until the last of them ends.
pub fn shared(size: usize) -> Option<&'static [AtomicU8]> {
    // SAFETY: the memory is new, has this size and never goes away, and atomics can be changed by anyone at any time.
    map(size, SHARED).map(|start| unsafe { std::slice::from_raw_parts(start.cast(), size) })
}

/// Numbers that this process shares with those it forks, 0 at first.
pub fn shared_numbers(count: usize) -> Option<&'static [AtomicU64]> {
    // SAFETY: as in `shared`. Memory starts at a whole page, so the numbers are aligned.
    map(count * size_of::<AtomicU64>(), SHARED).map(|start| unsafe { std::slice::from_raw_parts(start.cast(), count) })
}

/// Whether there is a process with this number.
pub fn is_running(process: u32) -> bool {
    const NOTHING: c_int = 0;
    // SAFETY: this only asks.
    unsafe { kill(process as c_int, NOTHING) == 0 || Error::last_os_error().kind() == ErrorKind::PermissionDenied }
}

/// From now on, the system ends this process as soon as it uses a file, the network, another process or anything else outside of
/// itself, instead of doing that. It can still use its memory, and what is open. Returns whether that works: not inside of
/// another sandbox.
#[cfg(target_os = "macos")]
pub fn shut_in() -> bool {
    // The last one is for `sandbox_init` itself.
    const RULES: &CStr = c"(version 1)(deny default (with send-signal SIGKILL))(allow signal (target self))(allow mach-priv-host-port)";
    // Apple advises against it, so it may be gone one day.
    let Some(address) = function(c"sandbox_init") else { return false };
    // If it does not work, it also prints that, which nobody wants to know.
    let (Ok(nothing), Ok(errors)) = (File::options().write(true).open("/dev/null"), std::io::stderr().as_fd().try_clone_to_owned()) else { return false };
    let mut problem: *mut c_char = std::ptr::null_mut();
    // SAFETY: that is its type in `sandbox.h`, and the text ends with a zero. The files are open.
    unsafe {
        let start: unsafe extern "C" fn(*const c_char, u64, *mut *mut c_char) -> c_int = std::mem::transmute(address);
        dup2(nothing.as_raw_fd(), 2);
        let works = start(RULES.as_ptr(), 0, &mut problem) == 0;
        dup2(errors.as_raw_fd(), 2);
        works
    }
}

/// How much memory this computer has, in bytes.
pub fn size() -> u64 {
    unsafe extern "C" {
        fn sysconf(name: c_int) -> std::ffi::c_long;
    }
    // SAFETY: these only ask.
    let (pages, page) = unsafe { (sysconf(PAGES), sysconf(PAGE_SIZE)) };
    pages.max(0) as u64 * page.max(0) as u64
}

/// Ends this process at once, whatever its other threads are doing.
pub fn exit_now(status: i32) -> ! {
    // SAFETY: nothing comes after it.
    unsafe { _exit(status) }
}

/// What a C function was given to read.
///
/// # Safety
/// There have to be that many bytes, which nobody changes meanwhile.
pub unsafe fn borrowed<'a>(start: *const u8, size: usize) -> &'a [u8] {
    if size == 0 {
        return &[];
    }
    // SAFETY: the caller vouches for it.
    unsafe { std::slice::from_raw_parts(start, size) }
}

/// A process that goes on where this one is.
pub struct Child {
    process: c_int,
}

/// Starts a copy of this process that calls `run` and ends with what that returns. Its standard input is empty, and what it
/// prints goes to `output`.
///
/// # Safety
/// No other thread may be running. In the copy it would be missing, together with everything it had locked.
pub unsafe fn fork_and(output: BorrowedFd, run: impl FnOnce() -> i32) -> Result<Child, Error> {
    let nothing = File::open("/dev/null")?;
    // SAFETY: the caller made sure that this is the only thread. The files are open, and replaced only in the copy.
    unsafe {
        match fork() {
            -1 => Err(Error::last_os_error()),
            0 => {
                let connected = [(nothing.as_raw_fd(), 0), (output.as_raw_fd(), 1), (output.as_raw_fd(), 2)].into_iter().all(|(file, other)| dup2(file, other) != -1);
                default_signals();
                _exit(if connected { run() } else { 1 })
            }
            process => Ok(Child { process }),
        }
    }
}

impl Child {
    pub fn wait(&mut self) -> Result<ExitStatus, Error> {
        let mut status = 0;
        // SAFETY: it is a child of this process that nobody else waits for.
        while unsafe { waitpid(self.process, &mut status, 0) } == -1 {
            if Error::last_os_error().kind() != ErrorKind::Interrupted {
                return Err(Error::last_os_error());
            }
        }
        Ok(ExitStatus::from_raw(status))
    }

    /// Only for before `wait`. After that, the number may belong to another process.
    pub fn kill(&mut self) {
        // SAFETY: the number still belongs to the child, since nobody waited for its end yet.
        unsafe { kill(self.process, KILLED) };
    }
}

#[repr(C)]
struct Waiting {
    file: c_int,
    wanted: c_short,
    found: c_short,
}

/// Waits until there is something to read or nothing more to come, but no longer than `time`. Returns whether that happened.
pub fn wait_for(file: BorrowedFd, time: Duration) -> Result<bool, Error> {
    const TO_READ: c_short = 1;
    let mut waiting = Waiting { file: file.as_raw_fd(), wanted: TO_READ, found: 0 };
    // SAFETY: there is one of them.
    match unsafe { poll(&mut waiting, 1, time.as_millis() as c_int) } {
        -1 if Error::last_os_error().kind() != ErrorKind::Interrupted => Err(Error::last_os_error()),
        found => Ok(found > 0),
    }
}

/// `amy test` relies on this: a helper that does more than calculate ends, and nobody else notices anything.
#[cfg(target_os = "macos")]
#[test]
fn a_process_that_is_shut_in_cannot_open_files() {
    let ends = |run: fn()| {
        let shut_in = || {
            if !shut_in() {
                return 2;
            }
            run();
            0
        };
        // SAFETY: the copy only needs memory, which macOS makes sure of when it copies a process with threads.
        let copy = unsafe { fork_and(std::io::stdout().as_fd(), shut_in) };
        copy.and_then(|mut copy| copy.wait()).unwrap()
    };
    assert_eq!(ends(|| drop(std::hint::black_box(vec![1; 1 << 20]))).code(), Some(0));
    assert_eq!(ends(|| drop(File::open("/dev/null"))).signal(), Some(KILLED));
}
