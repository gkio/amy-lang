enum Expr {
    Num(i64),
    Add(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
}

fn build(depth: i64, n: i64) -> Expr {
    if depth == 0 {
        return Expr::Num(n % 7);
    }
    let left = Box::new(build(depth - 1, n * 2 + 1));
    let right = Box::new(build(depth - 1, n * 3 + 2));
    if n % 2 == 0 { Expr::Add(left, right) } else { Expr::Mul(left, right) }
}

fn evaluate(e: &Expr) -> i64 {
    match e {
        Expr::Num(value) => *value,
        Expr::Add(left, right) => (evaluate(left) + evaluate(right)) % 1000003,
        Expr::Mul(left, right) => evaluate(left) * evaluate(right) % 1000003,
    }
}

fn main() {
    let sum: i64 = (0..20).map(|i| evaluate(&build(18, i))).sum();
    println!("{sum}");
}
