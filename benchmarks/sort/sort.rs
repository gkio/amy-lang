fn quicksort(xs: &mut Vec<i64>, low: i64, high: i64) {
    if low >= high { return; }
    let pivot = xs[((low + high) / 2) as usize];
    let (mut i, mut j) = (low, high);
    while i <= j {
        while xs[i as usize] < pivot { i += 1; }
        while xs[j as usize] > pivot { j -= 1; }
        if i <= j { xs.swap(i as usize, j as usize); i += 1; j -= 1; }
    }
    quicksort(xs, low, j);
    quicksort(xs, i, high);
}
fn main() {
    let mut xs: Vec<i64> = Vec::new();
    let mut seed: i64 = 42;
    for _ in 0..5000000 { seed = (seed * 16807) % 2147483647; xs.push(seed); }
    let last = xs.len() as i64 - 1;
    quicksort(&mut xs, 0, last);
    let mut check: i64 = 0;
    for i in (0..xs.len()).step_by(1000) { check = (check * 31 + xs[i]) % 1000000007; }
    println!("{check}");
}
