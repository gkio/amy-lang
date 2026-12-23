//! See calls.amy.
use std::time::{Duration, Instant};

#[link(name = "gamebench")]
unsafe extern "C" {
    fn add(a: i64, b: i64) -> i64;
    fn sum(count: i32, ...) -> i64;
    fn sum_fixed(a: i64, b: f64, c: i64, d: f64) -> i64;
    fn visit(count: i64, f: extern "C" fn(i64, *mut i64), data: *mut i64);
}

extern "C" fn visitor(i: i64, data: *mut i64) {
    // SAFETY: `visit` hands over the address that it got below.
    unsafe { *data += i }
}

fn measure(name: &str, items: i64, mut work: impl FnMut() -> i64) {
    let mut check = 0;
    let warm = Instant::now() + Duration::from_millis(100);
    while Instant::now() < warm {
        check = work();
    }
    let mut line = String::new();
    for _ in 0..31 {
        let start = Instant::now();
        check = work();
        line += &format!(" {}", start.elapsed().as_nanos() as f64 / items as f64);
    }
    println!("{name} {check}{line}");
}

fn main() {
    let n = 100000;
    // SAFETY: the declarations above are those of helper.c.
    unsafe {
        measure("calls.fixed", n, || (0..n).fold(0, |total, i| add(total, i)));
        measure("calls.variadic", n, || (0..n).map(|i| sum(2, i, 2.0f64, 3i64, 4.0f64)).sum());
        measure("calls.shim", n, || (0..n).map(|i| sum_fixed(i, 2.0, 3, 4.0)).sum());
        measure("calls.callback", n, || {
            let mut total = 0;
            visit(n, visitor, &mut total);
            total
        });
    }
}
