fn main() {
    let a: Vec<usize> = std::env::args().skip(1).map(|x| x.parse().unwrap()).collect();
    let mut xs: Vec<i64> = (0..a[0] as i64).map(|i| (i * 7919) & 0xFFFF).collect();
    let mut total = 0i64;
    for round in 0..a[1] { xs[0] = round as i64; total += xs.iter().map(|x| x * 3).filter(|x| x % 2 == 0).sum::<i64>(); }
    println!("{total}");
}
