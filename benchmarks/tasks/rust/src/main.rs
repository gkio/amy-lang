//! The same as `tasks.amy`, with Rayon, and with threads of the standard library for `thread`.
use rayon::prelude::*;

fn fib(n: i64) -> i64 {
    if n < 2 {
        return n;
    }
    let (a, b) = rayon::join(|| fib(n - 1), || fib(n - 2));
    a + b
}

fn child(seed: u32, i: i64) -> u32 {
    let mut x = seed ^ (i as u32 + 1).wrapping_mul(2654435769);
    x ^= x >> 16;
    x = x.wrapping_mul(2246822507);
    x ^= x >> 13;
    x = x.wrapping_mul(3266489909);
    x ^ (x >> 16)
}

/// Counts the nodes below one, by `tasks` or by a parallel iterator.
fn nodes(seed: u32, depth: i64, rounds: i64, tasks: bool) -> i64 {
    let mut x = seed;
    for i in 0..rounds {
        x = child(x, i);
    }
    if depth > 0 && x % 1000 >= 248 {
        return 1;
    }
    let children = if depth == 0 { 400 } else { 4 };
    if !tasks {
        return 1 + (0..children).into_par_iter().map(|i| nodes(child(seed, i as i64), depth + 1, rounds, false)).sum::<i64>();
    }
    let mut parts = vec![0; children];
    rayon::scope(|s| {
        for (i, part) in parts.iter_mut().enumerate() {
            s.spawn(move |_| *part = nodes(child(seed, i as i64), depth + 1, rounds, true));
        }
    });
    1 + parts.iter().sum::<i64>()
}

fn skynet(from: i64, size: i64, tasks: bool) -> i64 {
    if size == 1 {
        return from;
    }
    if !tasks {
        return (0..10).into_par_iter().map(|i| skynet(from + i * (size / 10), size / 10, false)).sum();
    }
    let mut parts = [0; 10];
    rayon::scope(|s| {
        for (i, part) in parts.iter_mut().enumerate() {
            s.spawn(move |_| *part = skynet(from + i as i64 * (size / 10), size / 10, true));
        }
    });
    parts.iter().sum()
}

fn main() {
    let start = std::time::Instant::now();
    let args: Vec<String> = std::env::args().collect();
    let n: i64 = args[2].parse().unwrap();
    let sum = match args[1].as_str() {
        // From outside of the pool, every `join` would go through a queue, which takes a hundred times as long.
        "run" => rayon::scope(|_| (0..n).map(|i| rayon::join(|| 0, || std::hint::black_box(i)).1).sum()),
        "thread" => (0..n).map(|i| std::thread::scope(|s| s.spawn(move || i).join().unwrap())).sum(),
        "fib" => fib(n),
        "skynet" | "skynet-map" => skynet(0, n, args[1] == "skynet"),
        _ => nodes(n as u32, 0, 100, args[1] == "nodes"),
    };
    println!("{sum} {}", start.elapsed().as_nanos());
}
