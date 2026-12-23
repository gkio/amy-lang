fn sieve(limit: i64) -> i64 {
    let mut composite: Vec<bool> = Vec::with_capacity(limit as usize);
    for _ in 0..limit { composite.push(false); }
    let mut count = 0;
    for i in 2..limit {
        if composite[i as usize] { continue; }
        count += 1;
        let mut j = i * i;
        while j < limit { composite[j as usize] = true; j += i; }
    }
    count
}
fn main() {
    let mut total = 0;
    for round in 0..20 { total += sieve(5000000 + round); }
    println!("{total}");
}
