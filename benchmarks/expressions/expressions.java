class expressions {
    sealed interface Expr {}
    record Num(long value) implements Expr {}
    record Add(Expr left, Expr right) implements Expr {}
    record Mul(Expr left, Expr right) implements Expr {}

    static Expr build(long depth, long n) {
        if (depth == 0) return new Num(n % 7);
        Expr left = build(depth - 1, n * 2 + 1);
        Expr right = build(depth - 1, n * 3 + 2);
        return n % 2 == 0 ? new Add(left, right) : new Mul(left, right);
    }

    static long evaluate(Expr e) {
        return switch (e) {
            case Num num -> num.value;
            case Add add -> (evaluate(add.left) + evaluate(add.right)) % 1000003;
            case Mul mul -> evaluate(mul.left) * evaluate(mul.right) % 1000003;
        };
    }

    public static void main(String[] args) {
        long sum = 0;
        for (long i = 0; i < 20; i++) sum += evaluate(build(18, i));
        System.out.println(sum);
    }
}
