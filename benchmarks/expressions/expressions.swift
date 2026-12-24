indirect enum Expr {
    case num(Int)
    case add(Expr, Expr)
    case mul(Expr, Expr)
}

func build(_ depth: Int, _ n: Int) -> Expr {
    if depth == 0 { return .num(n % 7) }
    let left = build(depth - 1, n * 2 + 1)
    let right = build(depth - 1, n * 3 + 2)
    return n % 2 == 0 ? .add(left, right) : .mul(left, right)
}

func evaluate(_ e: Expr) -> Int {
    switch e {
    case .num(let value): return value
    case .add(let left, let right): return (evaluate(left) + evaluate(right)) % 1000003
    case .mul(let left, let right): return evaluate(left) * evaluate(right) % 1000003
    }
}

var sum = 0
for i in 0..<20 { sum += evaluate(build(18, i)) }
print(sum)
