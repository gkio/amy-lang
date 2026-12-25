use amy_driver::loader::{identity, Loader};
use std::path::Path;

/// Which calls became one loop, and what keeps the others from it.
#[test]
fn calls_are_joined_only_if_nobody_can_notice() {
    let joined = "";
    let cases = [
        ("xs.map(x => x * 2).reduce((a, b) => a + b, 0)", joined),
        ("xs.filter(x => x > 1).length", joined),
        ("xs.map(x => `${x}`).join()", joined),
        ("xs.map(x => m.get(x) ?? 0).filter(x => x > 1).length", joined),
        ("xs.map(x => { let s = 0; for (const y of xs) s += x * y; return s }).some(x => x > 1)", joined),
        ("xs.map(x => { let s = 0; for (let i = 0; i < x; i++) s += i; return s }).some(x => x > 1)", joined),
        // One that is noticed is fine, unless it would run less often.
        ("xs.map(x => { print(x); return x }).filter(x => x > 1).length", joined),
        ("xs.map(x => 10 / x).length", joined),
        ("xs.map(x => 10 / x).filter(x => xs[x] > 1).length", "what `map` runs can end the program, as with an index or a division, and what `filter.length` runs can end"),
        ("xs.map(x => { print(x); return x }).some(x => x > 1)", "stops early, and what `map` runs prints"),
        ("xs.map(x => { while (n < x) {} return x }).some(x => x > 1)", "what `map` runs may run forever"),
        ("xs.map(fib).some(x => x > 1)", "what `map` runs may run forever"),
        ("xs.map(x => { n += x; return x }).filter(x => { k += 1; return true }).length", "what `map` runs changes a variable, and what `filter.length` runs changes a variable"),
        ("xs.map(x => x + n).filter(x => { n += 1; return true }).length", "one of the functions changes what another one uses"),
        ("xs.map(x => now()).filter(x => { print(x); return true }).length", "what `map` runs prints, waits, or uses something outside of the program, and"),
        ("xs.map(x => x).filter(kept[0]).length", "runs code that cannot be looked into"),
        ("xs.map(x => x).reduce((a, b) => a + b, fib(3))", "an argument of the last call would be worked out too early"),
        ("xs.map(x => x).slice(0, 1).length", "`Array.slice` does not just go through the items once"),
    ];
    for (code, wanted) in cases {
        let program = format!(
            "import {{ now }} from \"clock\"\nfunction fib(n: i64): i64 {{ return n < 2 ? n : fib(n - 1) + fib(n - 2) }}\nconst xs = [1, 2, 3]\nconst m = new Map<i64, i64>()\nconst kept: ((x: i64, i: i64) => bool)[] = [(x, i) => x > 3]\nlet n = 0\nlet k = 0\nprint({code})\n"
        );
        let path = Path::new("calls.amy");
        let mut loader = Loader::with([(identity(path).unwrap(), &*program.leak())].into());
        let program = loader.read(path).unwrap().check().unwrap_or_else(|errors| panic!("{code}: {errors:?}"));
        let found: Vec<_> = program.joined.iter().map(|(_, why)| why.as_deref().unwrap_or("")).collect();
        assert!(!found.is_empty() && if wanted.is_empty() { found.iter().all(|why| why.is_empty()) } else { found.iter().any(|why| why.contains(wanted)) }, "{code}\n  found: {found:?}\n  wanted: {wanted:?}");
    }
}
