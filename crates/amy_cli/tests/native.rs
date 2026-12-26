//! Random calculations with all types of numbers. The machine code that Amy makes itself for `amy test` has to get what
//! clang's gets. `cases.rs` and `ownership_fuzz.rs` do the same with whole programs.
use std::fmt::Write;
use std::path::Path;
use std::process::Command;

const PROGRAMS: u64 = 6;
const FUNCTIONS: usize = 60;
const TYPES: [&str; 10] = ["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64"];
/// Where mistakes hide: the ends of ranges, signs, amounts of shifts, and what does not fit.
const NUMBERS: [&str; 16] = ["0", "1", "2", "-1", "-2", "7", "63", "64", "127", "128", "255", "-128", "65535", "2147483647", "-2147483648", "9223372036854775807"];

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

/// A value of this type, made of variables that are there.
fn value(ty: &str, variables: &[(String, &str)], depth: usize, rng: &mut Rng) -> String {
    let same: Vec<_> = variables.iter().filter(|(_, of)| *of == ty).collect();
    if depth == 0 || rng.below(5) == 0 {
        return match rng.below(4) {
            0 => format!("(({}) as {ty})", rng.pick(&NUMBERS)),
            1 => format!("({} as {ty})", rng.pick(variables).0),
            _ if same.is_empty() => format!("({} as {ty})", rng.pick(variables).0),
            _ => rng.pick(&same).0.clone(),
        };
    }
    let float = ty.starts_with('f');
    let (a, b) = (value(ty, variables, depth - 1, rng), value(ty, variables, depth - 1, rng));
    match rng.below(if float { 7 } else { 12 }) {
        0 | 1 => format!("({a} {} {b})", rng.pick(&["+", "-"])),
        2 => format!("({a} * {b})"),
        3 if float => format!("({a} / {b})"),
        // Dividing by zero would end the program.
        3 => { let op = *rng.pick(&["/", "%"]); format!("({a} {op} ({b} | 1))") }
        4 => {
            let of = *rng.pick(&TYPES);
            let (x, y) = (value(of, variables, depth - 1, rng), value(of, variables, depth - 1, rng));
            // Without the 0, `a < (b > (c))` would look like type arguments.
            format!("({x} {} 0 + {y} ? {a} : {b})", rng.pick(&["<", "<=", ">", ">=", "==", "!="]))
        }
        5 => { let of = *rng.pick(&TYPES); format!("({} as {ty})", value(of, variables, depth - 1, rng)) }
        6 if ty.starts_with('u') => a,
        6 => format!("(-{a})"),
        7 => format!("(~{a})"),
        8 | 9 => format!("({a} {} {b})", rng.pick(&["&", "|", "^"])),
        _ => format!("({a} {} {b})", rng.pick(&["<<", ">>"])),
    }
}

fn function(id: usize, rng: &mut Rng) -> String {
    let mut variables: Vec<(String, &str)> = (0..3 + rng.below(9)).map(|i| (format!("p{i}"), *rng.pick(&TYPES))).collect();
    let parameters: Vec<String> = variables.iter().map(|(name, ty)| format!("{name}: {ty}")).collect();
    let mut code = format!("function f{id}({}): string {{\n  __noInline()\n", parameters.join(", "));
    for i in 0..4 + rng.below(20) {
        let ty = *rng.pick(&TYPES);
        writeln!(code, "  let v{i}: {ty} = {}", value(ty, &variables, 3, rng)).unwrap();
        variables.push((format!("v{i}"), ty));
        // Something that changes in a loop.
        if rng.below(4) == 0 {
            writeln!(code, "  for (let i = 0; i < {}; i++) v{i} = {}", rng.below(5), value(ty, &variables, 2, rng)).unwrap();
        }
    }
    let shown: Vec<String> = variables.iter().map(|(name, _)| format!("${{{name}}}")).collect();
    writeln!(code, "  return `{}`\n}}", shown.join(" ")).unwrap();
    for _ in 0..4 {
        let arguments: Vec<String> = parameters.iter().map(|p| format!("({}) as {}", rng.pick(&NUMBERS), p.split(' ').nth(1).unwrap())).collect();
        writeln!(code, "print(`f{id} ${{f{id}({})}}`)", arguments.join(", ")).unwrap();
    }
    code
}

fn printed(args: &[&str], file: &Path, clang: &str) -> String {
    let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
    let output = amy.env("XDG_CACHE_HOME", env!("CARGO_TARGET_TMPDIR")).env("AMY_CLANG", clang).args(args).arg(file).output().unwrap();
    assert!(output.stderr.is_empty(), "{}: {}", file.display(), String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn calculates_what_clang_calculates() {
    std::thread::scope(|scope| {
        // `AMY_SEED=6 cargo test` tries others.
        let first: u64 = std::env::var("AMY_SEED").map_or(0, |seed| seed.parse().unwrap());
        for seed in first..first + PROGRAMS {
            scope.spawn(move || {
                let rng = &mut Rng(seed);
                let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("native-{seed}.amy"));
                std::fs::write(&file, (0..FUNCTIONS).map(|id| function(id, rng)).collect::<String>()).unwrap();
                let (wanted, own) = (printed(&["run"], &file, "clang"), printed(&["test"], &file, "/nonexistent"));
                assert_eq!(wanted.lines().count(), 4 * FUNCTIONS);
                let differs = wanted.lines().zip(own.lines()).find(|(a, b)| a != b);
                assert!(own.starts_with(&wanted), "{}: {differs:#?}", file.display());
            });
        }
    });
}

/// A function with 19 MB on the stack is for `clang`, which has a way for it on ARM. Nothing calls it here.
#[test]
fn leaves_what_it_cannot_do() {
    let mut code = String::from("import { args } from \"process\"\nfunction rare(n: i64): i64 { unsafe {\n  let sum = n\n");
    for id in 0..300 {
        writeln!(code, "  let v{id}: i64[8000] = __uninit()\n  v{id}[n] = n\n  sum += v{id}[n]").unwrap();
    }
    code.push_str("  return sum\n} }\nprint(\"hello\")\nif (args().length > 99) print(rare(3))\n");
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("native-large.amy");
    std::fs::write(&file, code).unwrap();
    assert!(printed(&["test"], &file, "clang").starts_with("hello\n"));
}
