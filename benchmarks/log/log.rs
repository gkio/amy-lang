use std::collections::BTreeMap;
use std::io::Write;
use std::sync::OnceLock;

#[derive(Debug)]
#[allow(dead_code)]
struct Point { x: i64, y: f64 }
#[derive(Debug)]
#[allow(dead_code)]
struct User { name: String, tags: Vec<String>, home: Point, scores: BTreeMap<String, i64> }
#[derive(Debug)]
#[allow(dead_code)]
struct Team { name: String, users: Vec<User> }

fn enabled() -> bool {
    static DEBUG: OnceLock<bool> = OnceLock::new();
    *DEBUG.get_or_init(|| std::env::var_os("LOG_DEBUG").is_some())
}

#[inline(never)]
fn check(n: i64) -> Result<i64, String> { if n >= 0 { Err("not a number".to_string()) } else { Ok(n) } }
fn down(xs: &[i64], n: usize) -> i64 {
    if n <= 1 {
        return xs[xs.len() + n];
    }
    down(xs, n - 1) * 3 + 1
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (what, count) = (args[1].as_str(), args[2].parse::<usize>().unwrap());
    let scores = vec![8i64, 13, 21];
    let mut total = 0i64;
    match what {
        "nothing" => for i in 0..count { total += scores[i % 3]; },
        "disabled" => for i in 0..count {
            if enabled() { eprintln!("{:?}", scores); }
            total += scores[i % 3];
        },
        "matched" => {
            let styled = std::env::var_os("STYLED").is_some();
            let start = if styled { "\x1b[36minfo\x1b[0m  " } else { "info  " };
            for i in 0..count { std::io::stderr().write_all(format!("{start}Loaded {i} scores\n").as_bytes()).unwrap(); }
        }
        "idiomatic" => for i in 0..count { eprintln!("Loaded {i} scores"); },
        "small" | "small-idiomatic" => for _ in 0..count { total += format!("{:?}", scores).len() as i64; },
        "nested" => {
            let users = (0..3).map(|i| User {
                name: format!("user {i}"),
                tags: vec!["admin".into(), "writer".into()],
                home: Point { x: i, y: 0.5 },
                scores: BTreeMap::from([("first".into(), i), ("second".into(), 21)]),
            });
            let team = Team { name: "red".into(), users: users.collect() };
            for _ in 0..count { total += format!("{team:#?}").len() as i64; }
            if count == 1 { println!("{team:#?}"); }
        }
        "caught" => for i in 0..count {
            total += match check(i as i64) { Ok(n) => n, Err(e) => e.len() as i64 };
        },
        "uncaught" => total = down(&scores, count),
        _ => panic!("{what}"),
    }
    println!("{total}");
}
