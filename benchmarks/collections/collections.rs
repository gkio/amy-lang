use std::collections::HashMap;
use std::hash::Hash;
use std::hint::black_box;
use std::time::Instant;

#[derive(Clone)]
struct Player { id: i64, score: i64, name: String }

fn key(i: i64) -> i64 { i * 2654435761 % 4294967296 }

fn measure<S>(name: &str, items: i64, mut prepare: impl FnMut() -> S, mut work: impl FnMut(&mut S) -> i64) {
    let (mut best, mut check) = (u128::MAX, 0);
    for _ in 0..7 {
        let mut state = prepare();
        let start = Instant::now();
        check = black_box(work(black_box(&mut state)));
        best = best.min(start.elapsed().as_nanos());
    }
    println!("{name} {check} {}", best as f64 / items as f64);
}

fn maps<K: Hash + Eq + Clone>(name: &str, keys: &[K], others: &[K], n: i64) {
    // Else a loop that only reads would be done once, before the clock starts.
    let (keys, others) = (|| black_box(keys), || black_box(others));
    let times = if n < 1000 { 100000 / n } else if n < 100000 { 20 } else { 1 };
    let all = n * times;
    let at = |i: i64| ((i * 7919 + 13) % n) as usize;
    let filled = || {
        let mut fresh = HashMap::new();
        for i in 0..n { fresh.insert(keys()[i as usize].clone(), i); }
        fresh
    };
    measure(&format!("{name} add {n}"), all, || (), |_| (0..times).map(|_| filled().len() as i64).sum());
    let mut map: HashMap<K, i64> = filled();
    measure(&format!("{name} find {n}"), all, || (), |_| {
        let mut sum = 0;
        for _ in 0..times { for i in 0..n { sum += map.get(&keys()[at(i)]).copied().unwrap_or(0); } }
        sum
    });
    measure(&format!("{name} miss {n}"), all, || (), |_| {
        let mut sum = 0;
        for _ in 0..times { for i in 0..n { if map.contains_key(&others()[at(i)]) { sum += 1; } } }
        sum
    });
    measure(&format!("{name} update {n}"), all, || (), |_| {
        for _ in 0..times { for i in 0..n { *map.entry(keys()[at(i)].clone()).or_insert(0) += 1; } }
        map.len() as i64
    });
    measure(&format!("{name} walk {n}"), all, || (), |_| {
        let mut sum = 0;
        for _ in 0..times { for (_, value) in black_box(&map) { sum += value; } }
        sum % 1000
    });
    measure(&format!("{name} delete {n}"), all, || (0..times).map(|_| filled()).collect::<Vec<_>>(), |full| {
        let mut sum = 0;
        for t in 0..times as usize { for i in 0..n { if full[t].remove(&keys()[at(i)]).is_some() { sum += 1; } } }
        sum
    });
}

fn fresh_keys(keys: &[String], n: i64) {
    let times = if n < 1000 { 100000 / n } else if n < 100000 { 20 } else { 1 };
    let map: HashMap<String, i64> = keys.iter().cloned().zip(0..).collect();
    let mut starts = vec![0];
    for k in keys { starts.push(starts[starts.len() - 1] + k.len()); }
    let all = keys.concat();
    measure(&format!("text find new {n}"), n * times, || (), |_| {
        let mut sum = 0;
        for _ in 0..times { for i in 0..n { let at = ((i * 7919 + 13) % n) as usize; sum += map.get(&black_box(&all)[starts[at]..starts[at + 1]]).copied().unwrap_or(0); } }
        sum
    });
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let n: i64 = args[2].parse().unwrap();
    let keys: Vec<i64> = (0..n).map(key).collect();
    let others: Vec<i64> = (n..2 * n).map(key).collect();
    match args[1].as_str() {
        "numbers" => return maps("number", &keys, &others, n),
        "texts" => {
            let texts = |keys: &[i64]| keys.iter().map(|k| format!("key{k}")).collect::<Vec<_>>();
            let keys = texts(&keys);
            maps("text", &keys, &texts(&others), n);
            return fresh_keys(&keys, n);
        }
        _ => {}
    }
    let half = (n / 2) as usize;
    measure(&format!("map {n}"), n, || (), |_| { let xs: Vec<i64> = black_box(&keys).iter().map(|x| x * 3 + 1).collect(); xs[xs.len() - 1] + xs.len() as i64 });
    measure(&format!("filter {n}"), n, || (), |_| black_box(&keys).iter().copied().filter(|x| x % 3 == 0).collect::<Vec<_>>().len() as i64);
    measure(&format!("reduce {n}"), n, || (), |_| black_box(&keys).iter().fold(0, |sum, x| sum + x) % 1000);
    measure(&format!("chain {n}"), n, || (), |_| black_box(&keys).iter().map(|x| x * 3 + 1).filter(|x| x % 2 == 0).fold(0, |sum, x| sum + x) % 1000);
    measure(&format!("texts {n}"), n, || (), |_| black_box(&keys).iter().map(|x| format!("n{x}")).filter(|x| x.len() > 10).collect::<Vec<_>>().len() as i64);
    measure(&format!("sort numbers {n}"), n, || keys.clone(), |xs| { xs.sort_by(|a, b| a.cmp(b)); xs[half] });
    let players: Vec<Player> = keys.iter().map(|x| Player { id: *x, score: x % 1000, name: format!("player{x}") }).collect();
    measure(&format!("sort structs {n}"), n, || players.clone(), |ps| { ps.sort_by(|a, b| a.score.cmp(&b.score)); ps[half].id });
    measure(&format!("sort by name {n}"), n, || players.clone(), |ps| { ps.sort_by(|a, b| a.name.cmp(&b.name)); ps[half].id });
}
