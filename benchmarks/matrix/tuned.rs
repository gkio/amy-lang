// Looks up the rows before the inner loop, so that LLVM can handle several numbers at a time.
fn matrix(n: usize, seed: i32) -> Vec<Vec<i32>> {
    let mut x = seed;
    (0..n).map(|_| (0..n).map(|_| { x = x.wrapping_mul(1103515245).wrapping_add(12345); x >> 16 & 1023 }).collect()).collect()
}
fn multiply(a: &[Vec<i32>], b: &[Vec<i32>], c: &mut [Vec<i32>]) {
    for (row, sums) in a.iter().zip(c) {
        for (factor, other) in row.iter().zip(b) {
            for (sum, x) in sums.iter_mut().zip(other) { *sum = sum.wrapping_add(factor.wrapping_mul(*x)); }
        }
    }
}
fn main() {
    let n = 512;
    let (a, b) = (matrix(n, 1), matrix(n, 2));
    let mut c = vec![vec![0; n]; n];
    for _ in 0..4 { multiply(&a, &b, &mut c); }
    println!("{}", c.iter().flatten().map(|x| *x as i64).sum::<i64>());
}
