fn dot_plain(a: &[f64], b: &[f64]) -> f64 { let mut s = 0.0; for i in 0..a.len() { s += a[i] * b[i] } s }
fn dot_lanes(a: &[f64], b: &[f64]) -> f64 {
    let mut s = [0.0; 8];
    for (x, y) in a.chunks_exact(8).zip(b.chunks_exact(8)) { for k in 0..8 { s[k] += x[k] * y[k] } }
    s[0] + s[1] + s[2] + s[3] + s[4] + s[5] + s[6] + s[7]
}
fn sum_plain(a: &[f32]) -> f32 { let mut s = 0.0; for x in a { s += x } s }
fn sum_lanes(a: &[f32]) -> f32 {
    let mut s = [0.0f32; 16];
    for x in a.chunks_exact(16) { for k in 0..16 { s[k] += x[k] } }
    let mut all = s[0];
    for k in 1..16 { all += s[k] }
    all
}
fn find_plain(a: &[u8], x: u8) -> i64 { for i in 0..a.len() { if a[i] == x { return i as i64 } } -1 }
fn find_lanes(a: &[u8], x: u8) -> i64 {
    for (i, part) in a.chunks_exact(64).enumerate() {
        let mut hit = 0u8;
        for k in 0..64 { hit |= (part[k] == x) as u8 }
        if hit != 0 { for k in 0..64 { if part[k] == x { return (i * 64 + k) as i64 } } }
    }
    -1
}
fn mandel_plain(cr: f64, ci: f64) -> i64 {
    let (mut zr, mut zi, mut n) = (0.0, 0.0, 0);
    while n < 100 && zr * zr + zi * zi <= 4.0 {
        let r = zr * zr - zi * zi + cr;
        let ri = zr * zi;
        zi = ri + ri + ci;
        zr = r;
        n += 1;
    }
    n
}
fn mandel_lanes(x: f64, dx: f64, ci: f64) -> i64 {
    let (mut cr, mut zr, mut zi, mut count, mut inside) = ([0.0; 4], [0.0; 4], [0.0; 4], [0i64; 4], [1i64; 4]);
    for k in 0..4 { cr[k] = x + dx * k as f64 }
    for _ in 0..100 {
        let mut any = 0;
        for k in 0..4 {
            let rr: f64 = zr[k] * zr[k];
            let ii: f64 = zi[k] * zi[k];
            inside[k] = if rr + ii <= 4.0 { inside[k] } else { 0 };
            let ri = zr[k] * zi[k];
            zi[k] = ri + ri + ci;
            zr[k] = rr - ii + cr[k];
            count[k] += inside[k];
            any |= inside[k];
        }
        if any == 0 { break }
    }
    count[0] + count[1] + count[2] + count[3]
}
fn main() {
    let how = std::env::args().nth(1).unwrap();
    let (mut a, mut b, mut f, mut bytes) = (vec![], vec![], vec![], vec![]);
    let mut seed: i64 = 1;
    for _ in 0..1024 { seed = (seed * 1103515245 + 12345) % 2147483648; a.push(seed as f64 / 2147483648.0); b.push((seed % 1000) as f64 / 7.0) }
    for _ in 0..4096 { seed = (seed * 1103515245 + 12345) % 2147483648; f.push((seed % 1000) as f32 / 3.0) }
    for i in 0..65536 { bytes.push((i % 200) as u8) }
    bytes[65500] = 255;
    if how.starts_with("dot") {
        let mut total = 0.0;
        for round in 0..300000 { a[round % 1024] += 0.5; total += if how == "dot.plain" { dot_plain(&a, &b) } else { dot_lanes(&a, &b) } }
        println!("{total}");
    }
    if how.starts_with("sum") {
        let mut total = 0.0;
        for round in 0..100000 { f[round % 4096] += 0.5; total += if how == "sum.plain" { sum_plain(&f) } else { sum_lanes(&f) } as f64 }
        println!("{total}");
    }
    if how.starts_with("find") {
        let mut total = 0;
        for round in 0..10000 { bytes[round] = (round % 100) as u8; total += if how == "find.plain" { find_plain(&bytes, 255) } else { find_lanes(&bytes, 255) } }
        println!("{total}");
    }
    if how.starts_with("mandel") {
        let (mut total, dx) = (0, 3.0 / 1200.0);
        for row in 0..800 {
            let y = row as f64 * (2.0 / 800.0) - 1.0;
            for column in (0..1200).step_by(4) {
                let x = column as f64 * dx - 2.0;
                if how == "mandel.plain" { for k in 0..4 { total += mandel_plain(x + dx * k as f64, y) } } else { total += mandel_lanes(x, dx, y) }
            }
        }
        println!("{total}");
    }
}
