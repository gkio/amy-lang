//! The same as `parallel.amy`, with Rayon.
use rayon::prelude::*;
use std::time::Instant;

fn spin(n: i64, rounds: i64) -> i64 {
    let mut x = n as u64 + 1;
    for _ in 0..rounds {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
    }
    x as i64
}

fn weight(work: &str, i: i64, items: i64) -> i64 {
    match work {
        "even" => 1000,
        "rising" => i * 2000 / items,
        _ if i < items - items / 100 => 100,
        _ => 100000,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (work, items, rounds, serial) = (&*args[1], args[2].parse::<i64>().unwrap(), args[3].parse::<i64>().unwrap(), args[4] == "serial");
    let threads = std::env::var("AMY_WORKERS").map_or(0, |n| n.parse().unwrap());
    rayon::ThreadPoolBuilder::new().num_threads(threads).build_global().unwrap();
    // Inside of the pool. From outside, every iterator would first wake a thread of it, which takes 12 microseconds.
    rayon::scope(|_| measure(work, items, rounds, serial));
}

fn measure(work: &str, items: i64, rounds: i64, serial: bool) {
    let xs: Vec<i64> = (0..items).collect();
    let mut sum = 0;
    let start = Instant::now();
    for round in 0..rounds {
        let cheap = |x: &i64| x * 3 + round;
        let heavy = |(i, x): (usize, &i64)| spin(*x, weight(work, i as i64, items));
        let ys: Vec<i64> = match (work == "cheap", serial) {
            (true, true) => xs.iter().map(cheap).collect(),
            (true, false) => xs.par_iter().map(cheap).collect(),
            (false, true) => xs.iter().enumerate().map(heavy).collect(),
            (false, false) => xs.par_iter().enumerate().map(heavy).collect(),
        };
        sum += if work == "cheap" { ys[items as usize / 2] } else { ys[items as usize / 2] % 1000 };
    }
    println!("{} {sum}", start.elapsed().as_nanos() as i64 / rounds);
}
