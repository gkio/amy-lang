// Multiplies arrays of arrays, with the loops as they are usually written.
fn matrix(n: usize, seed: i32) -> Vec<Vec<i32>> {
    let mut x = seed;
    (0..n).map(|_| (0..n).map(|_| { x = x.wrapping_mul(1103515245).wrapping_add(12345); x >> 16 & 1023 }).collect()).collect()
}
fn multiply(a: &Vec<Vec<i32>>, b: &Vec<Vec<i32>>, c: &mut Vec<Vec<i32>>, n: usize) {
    for i in 0..n { for k in 0..n { for j in 0..n { c[i][j] = c[i][j].wrapping_add(a[i][k].wrapping_mul(b[k][j])); } } }
}
fn main() {
    let n = 512;
    let (a, b) = (matrix(n, 1), matrix(n, 2));
    let mut c = vec![vec![0; n]; n];
    for _ in 0..4 { multiply(&a, &b, &mut c, n); }
    println!("{}", c.iter().flatten().map(|x| *x as i64).sum::<i64>());
}
