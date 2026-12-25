//! Runs the same functions while compiling and in the finished program, and compares what they print.
//!
//! Each constant is made by a function that the compiler has to run, as another function uses it. The program then calls that
//! function with the same numbers, which it reads from its arguments, so that LLVM cannot work them out as well.
//! `AMY_FUZZ_SEED` sets the first seed.

use std::fmt::Write;
use std::path::Path;
use std::process::Command;

const FUNCTIONS: usize = 60;
const PROGRAMS: u64 = 4;
const TYPES: [&str; 10] = ["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64"];

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        ((self.0 >> 33) % n as u64) as usize
    }

    fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len())]
    }
}

/// An expression of type `ty` made of the variables `a: i64`, `b: f64`, `x: ty` and `i: i64`.
fn expression(rng: &mut Rng, ty: &str, depth: usize) -> String {
    let is_float = ty.starts_with('f');
    if depth == 0 {
        return match rng.below(5) {
            0 => format!("(a as {ty})"),
            1 => format!("(b as {ty})"),
            2 => format!("(i as {ty})"),
            3 => if is_float { format!("({}.5 as {ty})", rng.below(100)) } else { format!("({} as {ty})", rng.below(128)) },
            _ => format!("(x as {ty})"),
        };
    }
    let mut part = |ty: &str| expression(rng, ty, depth - 1);
    let (l, r) = (part(ty), part(ty));
    match rng.below(9) {
        0 => {
            let other = rng.pick(&TYPES);
            format!("({} as {ty})", expression(rng, other, depth - 1))
        }
        1 => format!("({l} {} {r} ? {l} : {r})", rng.pick(&["<", "<=", ">", ">=", "==", "!="])),
        2 => format!("(({l} < {r} {} {r} != (x as {ty})) as {ty})", rng.pick(&["&&", "||"])),
        3 if is_float => format!("({l} / {r})"),
        // Zero ends the program, and so does the only quotient that does not fit.
        3 => format!("({l} {} (({r} & 63) + 1))", rng.pick(&["/", "%"])),
        4 if !is_float => format!("({l} {} {r})", rng.pick(&["&", "|", "^", "<<", ">>"])),
        5 if ty.starts_with('i') => format!("(-{l})"),
        6 if !is_float => format!("(~{l})"),
        _ => format!("({l} {} {r})", rng.pick(&["+", "-", "*"])),
    }
}

fn run(args: &[&str]) -> String {
    let output = Command::new(args[0]).args(&args[1..]).env("XDG_CACHE_HOME", env!("CARGO_TARGET_TMPDIR")).output().unwrap();
    assert!(output.status.success(), "{args:?}:\n{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

fn check(seed: u64) {
    let mut rng = Rng(seed);
    let mut source = String::from("import { args } from \"process\"\nstruct Pair<T> { last: T, all: T[] }\n");
    let (mut constants, mut early, mut late) = (String::new(), String::new(), String::new());
    for id in 0..FUNCTIONS {
        let ty = rng.pick(&TYPES);
        let (next, odd) = (expression(&mut rng, ty, 3), expression(&mut rng, ty, 2));
        writeln!(source, "function f{id}(a: i64, b: f64): Pair<{ty}> {{\n  let i = 0\n  let x = a as {ty}\n  const all: {ty}[] = []\n  for (; i < 6; i++) {{ x = {next}; if (i % 2 == 1) {{ x = {odd}; continue }}; all.push(x) }}\n  return {{ last: x, all }}\n}}").unwrap();
        let (a, b) = (rng.below(1 << 30) as i64 * [1, -1, 1 << 33][rng.below(3)], rng.below(100_000) as f64 / 16.0 * [1.0, -1.0][rng.below(2)]);
        writeln!(constants, "const c{id} = f{id}({a}, {b:?})").unwrap();
        writeln!(early, "  print(`{id} ${{c{id}.last}} ${{c{id}.all}}`)").unwrap();
        writeln!(late, "  const v{id} = f{id}({a} + zero, {b:?} + (zero as f64))\n  print(`{id} ${{v{id}.last}} ${{v{id}.all}}`)").unwrap();
    }
    writeln!(source, "{constants}function early() {{\n{early}}}\nfunction late(zero: i64) {{\n{late}}}\nif (args().length > 0) {{ print(\"late\"); late(args().length - 1) }} else {{ print(\"early\"); early() }}").unwrap();
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("constants-{seed}.amy"));
    std::fs::write(&file, source).unwrap();
    let (file, built) = (file.to_str().unwrap(), file.with_extension(""));
    run(&[env!("CARGO_BIN_EXE_amy"), "build", file, "-o", built.to_str().unwrap()]);
    let (early, late) = (run(&[built.to_str().unwrap()]), run(&[built.to_str().unwrap(), "late"]));
    // Both say which one they are, since two that are the same by mistake would agree on everything.
    let (Some(early), Some(late)) = (early.strip_prefix("early\n"), late.strip_prefix("late\n")) else { panic!("{file}: {early}{late}") };
    let differs = early.lines().zip(late.lines()).find(|(a, b)| a != b);
    assert_eq!(differs, None, "{file}: while compiling, and in the program");
    assert_eq!((early.lines().count(), late.lines().count()), (FUNCTIONS, FUNCTIONS), "{file}");
}

#[test]
fn compiler_and_program_compute_the_same() {
    let first = std::env::var("AMY_FUZZ_SEED").map_or(1, |s| s.parse().unwrap());
    std::thread::scope(|s| {
        for seed in first..first + PROGRAMS {
            s.spawn(move || check(seed));
        }
    });
}

/// The example of the issue: nothing of the function is left in the program but the four numbers.
#[test]
fn a_table_is_in_the_program() {
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("squares.amy");
    let source = "function squares(): i64[] {
  const all: i64[] = []
  for (let i = 0; i < 4; i++) all.push(i * i)
  return all
}
const table = squares()
function square(i: i64): i64 { return table[i] }
print(square(3))
";
    std::fs::write(&file, source).unwrap();
    let file = file.to_str().unwrap();
    assert_eq!(run(&[env!("CARGO_BIN_EXE_amy"), "run", file]), "9\n");
    let ir = run(&[env!("CARGO_BIN_EXE_amy"), "ir", file]);
    assert!(ir.contains("constant [4 x i64] [i64 0, i64 1, i64 4, i64 9]"), "no table");
    assert!(!ir.lines().any(|line| line.starts_with("define") && line.contains("squares")), "the function is still there");
}

/// Each of these is the sum of the two before, so written out, the last one has 17,711 parts. What it is depends on the type
/// that it is used as.
#[test]
fn constants_made_of_constants_stay_small() {
    let mut source = String::from("const c0 = 1\nconst c1 = 1\n");
    for i in 2..22 {
        writeln!(source, "const c{i} = c{} + c{}", i - 1, i - 2).unwrap();
    }
    source += "function whole(): i64 { return c21 / 2 }\nfunction small(): i8 { return c21 / 2 }\nprint(whole())\nprint(small())\n";
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("sums.amy");
    std::fs::write(&file, source).unwrap();
    let file = file.to_str().unwrap();
    // As `i8`, 17,711 is 47.
    assert_eq!(run(&[env!("CARGO_BIN_EXE_amy"), "run", file]), "8855\n23\n");
    let additions = run(&[env!("CARGO_BIN_EXE_amy"), "ir", file]).lines().filter(|line| line.contains(" = add i8 ")).count();
    assert!(additions < 10, "{additions} additions");
}
