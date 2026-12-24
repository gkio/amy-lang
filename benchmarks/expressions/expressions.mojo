from std.memory import OwnedPointer
from std.utils import Variant


struct Add(Movable):
    var left: Expr
    var right: Expr

    def __init__(out self, var left: Expr, var right: Expr):
        self.left = left^
        self.right = right^


struct Mul(Movable):
    var left: Expr
    var right: Expr

    def __init__(out self, var left: Expr, var right: Expr):
        self.left = left^
        self.right = right^


struct Expr(Movable):
    var value: Variant[Int, OwnedPointer[Add], OwnedPointer[Mul]]

    def __init__(out self, value: Int):
        self.value = value

    def __init__(out self, var value: Add):
        self.value = OwnedPointer(value^)

    def __init__(out self, var value: Mul):
        self.value = OwnedPointer(value^)


def build(depth: Int, n: Int) -> Expr:
    if depth == 0:
        return Expr(n % 7)
    var left = build(depth - 1, n * 2 + 1)
    var right = build(depth - 1, n * 3 + 2)
    if n % 2 == 0:
        return Expr(Add(left^, right^))
    return Expr(Mul(left^, right^))


def evaluate(e: Expr) -> Int:
    if e.value.isa[Int]():
        return e.value[Int]
    if e.value.isa[OwnedPointer[Add]]():
        ref add = e.value[OwnedPointer[Add]][]
        return (evaluate(add.left) + evaluate(add.right)) % 1000003
    ref mul = e.value[OwnedPointer[Mul]][]
    return evaluate(mul.left) * evaluate(mul.right) % 1000003


def main():
    var sum = 0
    for i in range(20):
        sum += evaluate(build(18, i))
    print(sum)
