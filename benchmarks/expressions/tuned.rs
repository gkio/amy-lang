// All parts of an expression in one array, which refer to each other by index and are freed at once.
#[derive(Clone, Copy)]
enum Expr {
    Num(i64),
    Add(u32, u32),
    Mul(u32, u32),
}

fn build(all: &mut Vec<Expr>, depth: i64, n: i64) -> u32 {
    let e = if depth == 0 {
        Expr::Num(n % 7)
    } else {
        let left = build(all, depth - 1, n * 2 + 1);
        let right = build(all, depth - 1, n * 3 + 2);
        if n % 2 == 0 { Expr::Add(left, right) } else { Expr::Mul(left, right) }
    };
    all.push(e);
    all.len() as u32 - 1
}

fn evaluate(all: &[Expr], e: u32) -> i64 {
    match all[e as usize] {
        Expr::Num(value) => value,
        Expr::Add(left, right) => (evaluate(all, left) + evaluate(all, right)) % 1000003,
        Expr::Mul(left, right) => evaluate(all, left) * evaluate(all, right) % 1000003,
    }
}

fn main() {
    let (mut all, mut sum) = (Vec::new(), 0);
    for i in 0..20 {
        all.clear();
        let e = build(&mut all, 18, i);
        sum += evaluate(&all, e);
    }
    println!("{sum}");
}
