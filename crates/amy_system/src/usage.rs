//! What the compiler itself uses of the computer.
use std::ffi::c_int;
#[cfg(target_os = "macos")]
use std::ffi::c_void;

unsafe extern "C" {
    fn clock_gettime(clock: c_int, time: *mut [i64; 2]) -> c_int;
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn malloc_zone_statistics(zone: *mut c_void, statistics: *mut [u64; 4]);
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
unsafe extern "C" {
    fn mallinfo2() -> Memory;
}

/// `struct mallinfo2`: ten numbers.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[repr(C)]
struct Memory([usize; 10]);

/// The processor time of this thread, in nanoseconds.
pub fn thread_cpu() -> u64 {
    const THREAD: c_int = if cfg!(target_os = "macos") { 16 } else { 3 };
    let mut time = [0; 2];
    // SAFETY: `struct timespec` is two numbers of 8 bytes on systems with 64 bits.
    unsafe { clock_gettime(THREAD, &mut time) };
    time[0] as u64 * 1_000_000_000 + time[1] as u64
}

/// How many bytes this process holds of what it got from `malloc`, or 0 where nothing tells.
#[cfg(target_os = "macos")]
pub fn held() -> i64 {
    // The number of blocks, their size, the most there ever was, and what the system gave for it.
    let mut statistics = [0; 4];
    // SAFETY: no zone means all, and the structure starts with a number of 4 bytes and three of 8.
    unsafe { malloc_zone_statistics(std::ptr::null_mut(), &mut statistics) };
    statistics[1] as i64
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn held() -> i64 {
    // SAFETY: only returns numbers. These two are the bytes in use in the heap and in blocks of their own.
    let Memory(all) = unsafe { mallinfo2() };
    (all[7] + all[4]) as i64
}

#[cfg(not(any(target_os = "macos", all(target_os = "linux", target_env = "gnu"))))]
pub fn held() -> i64 {
    0
}
