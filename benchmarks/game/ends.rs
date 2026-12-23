//! See ends.amy. `Drop` is the usual way. It only covers the thread that panics, not the others.
use std::cell::Cell;
use std::time::{Duration, Instant};

struct Guard<'a>(&'a Cell<i64>);
impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}
struct Say(&'static str);
impl Drop for Say {
    fn drop(&mut self) {
        eprintln!("{}", self.0);
    }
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
    if std::env::args().nth(1).unwrap() != "scopes" {
        let _say = Say("cleaned up");
        eprintln!("now");
        panic!("on purpose");
    }
    let n = 100000;
    let total = Cell::new(0);
    // Otherwise all of these loops become one addition.
    let total = std::hint::black_box(&total);
    let count = |work: &dyn Fn()| {
        total.set(0);
        for _ in 0..n {
            work();
        }
        total.get()
    };
    measure("ends.none", n, || count(&|| std::hint::black_box(total).set(total.get() + 1)));
    measure("ends.one", n, || count(&|| drop(Guard(std::hint::black_box(total)))));
    measure("ends.four", n, || count(&|| drop([0; 4].map(|_| Guard(std::hint::black_box(total))))));
}
