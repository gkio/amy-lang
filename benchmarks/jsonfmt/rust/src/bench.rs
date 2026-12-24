//! What the programs in Rust have in common: `<program> <library> <samples> <rounds> <file> <out>`. See bench.amy.
use std::hint::black_box;

unsafe extern "C" {
    fn clock_gettime(clock: i32, time: *mut [i64; 2]) -> i32;
}

/// The nanoseconds that all threads of this process have worked.
fn worked() -> i64 {
    let mut time = [0; 2];
    // SAFETY: a `timespec` is two numbers of 64 bits here, and these are CLOCK_PROCESS_CPUTIME_ID.
    unsafe { clock_gettime(if cfg!(target_os = "macos") { 12 } else { 2 }, &mut time) };
    time[0] * 1_000_000_000 + time[1]
}

/// Every format gets bytes and checks itself that they are UTF-8, as amyjsonfmt does.
pub fn run(formats: &[(&str, fn(&[u8]) -> String)]) {
    let words: Vec<String> = std::env::args().collect();
    let (_, format) = formats.iter().find(|(name, _)| *name == words[1]).expect("a library");
    let text = std::fs::read(&words[4]).unwrap();
    let mut result = String::new();
    for _ in 0..words[2].parse::<u32>().unwrap() {
        let start = worked();
        for _ in 0..words[3].parse::<u32>().unwrap() {
            result = black_box(format(black_box(&text)));
        }
        println!("{}", worked() - start);
    }
    std::fs::write(&words[5], result).unwrap();
}
