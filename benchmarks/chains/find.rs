fn main() {
    let mut xs: Vec<i64> = (0..1_000_000i64).map(|i| (i * 7919) & 0xFFFFF).collect();
    let mut total = 0i64;
    for round in 0..200 {
        xs[0] = -1 - round;
        xs[500000] = -1000 - round;
        xs[999999] = -2000 - round;
        let chain = || xs.iter().map(|x| x * 3).filter(|x| x % 2 == 0 || *x < 0);
        total += chain().find(|x| *x < 0).unwrap_or(0);
        total += chain().find(|x| *x < -2900 && *x > -6000).unwrap_or(0);
        total += chain().find(|x| *x < -6000).unwrap_or(0);
        if chain().any(|x| x < -9000) { total += 1; }
    }
    println!("{total}");
}
