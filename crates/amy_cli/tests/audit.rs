//! What docs/core-audit.md asks for and a case cannot show: what Amy rejects, files that import each other, and random inputs
//! that are compared with Rust. The first column is the row there.
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("audit").join(name);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn amy(folder: &Path, args: &[&str]) -> Output {
    let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
    amy.current_dir(folder).env("XDG_CACHE_HOME", env!("CARGO_TARGET_TMPDIR")).args(args).output().unwrap()
}

/// A program (`⏎` starts a new line), where the mistake is, and what the first message about that place says.
const REJECTED: &[(&str, &str, &str, &str)] = &[
    ("V2", "print(0XFF)", "1:7", "invalid number literal, or it does not fit in 64 bits"),
    ("V2", "print(0b12)", "1:7", "invalid number literal, or it does not fit in 64 bits"),
    ("V4", "print(18446744073709551616)", "1:7", "invalid number literal, or it does not fit in 64 bits"),
    ("V24", r#"print("1" as i64)"#, "1:7", "cannot convert string to i64"),
    ("V24", "print(1 as string)", "1:7", "expected string, found integer"),
    ("V35", "let a = 1 ⏎ const b = (a = 2)", "2:1", "`b` would hold no value"),
    ("V35", "let a = 1 ⏎ print(a++)", "2:1", "void has no method `format` (in `print` with T = void)"),
    ("V35", "let a = 1 ⏎ if (a = 2) print(a)", "2:5", "expected bool, found void"),
    ("V39", "const a = 1 ⏎ const a = 2", "2:1", "`a` is already defined"),
    ("V39", r#"const a = 1 ⏎ let a = "b" + 1"#, "2:1", "`a` is already defined"),
    ("V39", r#"let a = "b" + 1 ⏎ const a = 1"#, "1:1", "`a` is already defined"),
    ("V39", "const a = 1 ⏎ const [a, b] = [2, 3] as [i64, i64]", "2:8", "`a` is already defined"),
    ("V39", "const [a, a] = [2, 3] as [i64, i64]", "1:11", "`a` is already defined"),
    ("V39", "struct P { x: i64, y: i64 } ⏎ const { x, y: x }: P = { x: 1, y: 2 }", "2:15", "`x` is already defined"),
    ("V39", "for (const [k, k] of new Map<string, i64>()) print(k)", "1:16", "`k` is already defined"),
    ("V43", "let a = 1 ⏎ let b = 2 ⏎ [a, b] = [b, a]", "3:1", "this is a temporary value, so changing it has no effect"),
    ("V46", "print(2 ** 3)", "1:10", "expected an expression, found `*`"),
    ("V46", "print(5 >>> 1)", "1:11", "expected an expression, found `>`"),
    ("V46", "let a = true ⏎ a &&= false", "2:5", "expected an expression, found `=`"),
    ("V46", "print(typeof 1)", "1:14", "expected `)`, found a number"),
    ("V47", "const xs = [0, ...[1]]", "1:16", "expected an expression, found `...`"),
    ("V47", "struct P { x: i64 } ⏎ const p: P = { x: 1 } ⏎ const q: P = { ...p }", "3:16", "expected a name, found `...`"),
    ("C16", r#"for (const c of "abc") print(c)"#, "1:17", "cannot loop over string"),
    ("C26", "do { print(1) } while (false)", "2:1", "expected an expression, found end of input"),
    ("C19", "a: while (true) break ⏎ while (true) { continue a }", "2:25", "no loop around this in the same function has the label `a`"),
    ("C19", "a: while (true) { a: for (;;) {} }", "1:19", "a loop around this one has the label `a` already"),
    ("C19", "a: { print(1) }", "1:2", "expected `;` or a new line, found `:`"),
    ("C26", "var x = 1", "1:5", "expected `;` or a new line, found `x`"),
    ("C26", "for await (const x of [1]) print(x)", "1:5", "expected `(`, found `await`"),
    ("C26", "with (1) { print(1) }", "1:1", "`with` is not a function"),
    ("S14", "function f(n: i64) { switch (n) { case 1: print(1); case 1: print(2); default: print(3) } }", "1:58", "there is already a `case` for this, so this one never runs"),
    ("S14", r#"switch ("a") { case "a": print(1); case "b": case "a": print(2); default: print(3) }"#, "1:51", "there is already a `case` for this, so this one never runs"),
    ("S14", "const two = 2 ⏎ function f(n: i64) { switch (n) { case 2: print(1); case two: print(2); default: print(3) } }", "2:58", "there is already a `case` for this, so this one never runs"),
    ("S14", "function f(n: i64 | null) { switch (n) { case null: print(0); case 1: print(1); case 1: print(2); default: print(3) } }", "1:86", "there is already a `case` for this, so this one never runs"),
    ("S14", "struct P { x: i64, y: i64 } ⏎ function f(p: P) { switch (p) { case { x: 1 }: print(1); case { x: 1, y: 2 }: print(2); default: print(3) } }", "2:63", "this cannot be the case any more, so it never runs"),
    ("S14", "function f(n: i64) { switch (n) { case 1: print(1); case 1 if (n > 0): print(2); default: print(3) } }", "1:58", "this cannot be the case any more, so it never runs"),
    ("S22", r#"const s = switch (1) { case 1: "a"; default: "b" }"#, "1:11", "expected an expression, found `switch`"),
    ("F13", "function f() { function g() {} }", "1:16", "expected an expression, found `function`"),
    ("F13", "const f = function () { return 1 }", "1:11", "expected an expression, found `function`"),
    ("F16", "const f = (n: i64): i64 => n == 0 ? 0 : f(n - 1)", "1:41", "`f` is not a function"),
    ("F17", "function f() { const inner = () => 1 } ⏎ print(inner())", "2:7", "`inner` is not a function"),
    ("F17", "{ const inner = () => 1 } ⏎ print(inner())", "2:7", "`inner` is not a function"),
    ("F30", "extend i64 { twice(): i64 { return this * 2 } } ⏎ extend i64 { twice(): i64 { return this * 3 } }", "2:14", "this type already has a method `twice`, which would run instead of this one"),
    ("F30", "extend<T> T[] { sum(): i64 { return 1 } } ⏎ extend i64[] { sum(): i64 { return 2 } }", "2:16", "this type already has a method `sum`, which would run instead of this one"),
    ("F30", r#"extend string { trim(): string { return "mine" } }"#, "1:17", "this type already has a method `trim`, which would run instead of this one"),
    ("F30", "struct P { x: i64 ⏎   area(): i64 { return 1 } } ⏎ extend P { area(): i64 { return 2 } }", "3:12", "this type already has a method `area`, which would run instead of this one"),
    ("F30", "struct P { x: i64 ⏎   area(): i64 { return 1 } ⏎   area(): i64 { return 2 } }", "3:3", "there is already a method `area` here"),
    ("F31", "function f(a: i64) {} ⏎ function f(a: string) {}", "2:10", "`f` is already defined"),
    ("F32", "function f(...xs: i64[]) {}", "1:15", "expected `)`, found `xs`"),
    ("F32", "function f() { print(arguments.length) }", "1:22", "`arguments` is not defined"),
    ("F32", "function f() {} ⏎ f.call(1)", "2:1", "() => void has no method `call`"),
    ("F36", "function f(a: i64, a: i64) {}", "1:20", "there is already a parameter `a`"),
    ("F36", "const f = (a: i64, a: i64) => a", "1:20", "there is already a parameter `a`"),
    ("F36", "function f<T, T>(a: T) {}", "1:15", "there is already a type parameter `T`"),
    ("T3", r#"print("\u0041")"#, "1:8", "unknown escape sequence"),
    ("T3", r#"print("a\b")"#, "1:9", "unknown escape sequence"),
    ("T32", r#"print("abc".charAt(1))"#, "1:7", "string has no method `charAt`"),
    ("T32", r#"print("abc".toUpperCase())"#, "1:7", "string has no method `toUpperCase`"),
    ("T32", r#"print("abc".replace("a", "b"))"#, "1:7", "string has no method `replace`"),
    ("T32", r#"print("abc".lastIndexOf("a"))"#, "1:7", "string has no method `lastIndexOf`"),
    ("T32", r#"print("abc".padStart(5))"#, "1:7", "string has no method `padStart`"),
    ("T33", r#"for (const c of "abc".chars()) print(c)"#, "1:17", "string has no method `chars`"),
    ("A21", r#"struct P { x: string } ⏎ const ps: P[] = [] ⏎ print(ps.filter(p => p.x == "").length)"#, "3:7", "this value is part of a larger one and cannot be moved out of it (in `filter` with T = P)"),
    ("A28", "const xs: u8[] = [2, 1] ⏎ xs.sort((a, b) => a - b)", "2:1", "`compare` returns a u8 here, which is never below 0; return an i64, as in `a as i64 - b as i64` (in `sort` with T = u8, N = u8)"),
    ("A28", "const xs = [2, 1] ⏎ xs.sort((a, b) => a < b)", "2:1", "`compare` returns a bool here, which is never below 0; return an i64, as in `a as i64 - b as i64` (in `sort` with T = i64, N = bool)"),
    ("A40", "print([1].concat([2]))", "1:7", "i64[] has no method `concat`"),
    ("A40", "print([1].reverse())", "1:7", "i64[] has no method `reverse`"),
    ("A40", "print([[1]].flat())", "1:7", "i64[][] has no method `flat`"),
    ("A40", "let xs = [1] ⏎ xs.shift()", "2:1", "i64[] has no method `shift`"),
    ("A40", "for (const [i, x] of [1].entries()) print(i)", "1:22", "i64[] has no method `entries`"),
    ("M7", r#"const m = new Map<string, i64>() ⏎ print(m["a"])"#, "2:9", "expected i64, found string"),
    ("M7", "const m = new Map<string, i64>() ⏎ for (const k of m.keys()) print(k)", "2:17", "Map<string, i64> has no method `keys`; it has `clear`, `delete`, `forEach`, `format`, `get`, `getOrInsert`, `has`, `set`, `size`, `toString`"),
    ("M10", "struct P { x: i64, x: i64 }", "1:20", "this struct already has a field `x`"),
    ("M13", "struct P { p: P } ⏎ const m = new Map<P, i64>()", "1:8", "`P` contains itself, so it would have infinite size"),
    ("M13", "struct P { p: P } ⏎ struct Q { ps: P[2] } ⏎ function f(q: Q) { const r = q }", "1:8", "`P` contains itself, so it would have infinite size"),
    ("M14", "struct P { x: i64 } ⏎ print({ x: 1 } as P)", "2:1", "P has no method `format` (in `print` with T = P)"),
    ("M20", "enum A { X = 5 }", "1:12", "expected `}`, found `=`"),
    ("M20", "enum A { X, Y, X }", "1:16", "`A` already has a member `X`"),
    ("M26", r#"type A = "a" | "b""#, "1:10", "expected a name, found a string"),
    ("M33", "const p: i64 | null = null ⏎ print(p!)", "2:8", "expected `)`, found `!`"),
    ("M33", "struct P { x: i64 } ⏎ function f(p: P | null) { print(p?.x) }", "2:35", "expected an expression, found `.`"),
    ("M34", "class A { x: i64 }", "1:7", "expected `;` or a new line, found `A`"),
    ("M34", "interface P { x: i64 }", "1:15", "an interface only has methods, as in `area(): f64`"),
    ("M34", "struct P { readonly x: i64 }", "1:12", "expected `mut`, `own`, `static` or a method name, found `readonly`"),
    ("M34", "const s = new Set<i64>()", "1:15", "unknown type `Set`"),
    ("O5", "print()", "1:1", "`print` takes 1 argument, but 0 were given"),
    ("O5", "print(1, 2)", "1:1", "`print` takes 1 argument, but 2 were given"),
    ("O13", r#"console.log("a")"#, "1:1", "`console` is not defined"),
    ("E11", r#"try { throw new Error("a") } catch { print(1) } finally { print(2) }"#, "1:49", "`finally` is not a function"),
    ("R8", "export default 1", "1:8", "expected `function`, `struct`, `interface`, `enum`, `type` or `const` after `export`, found `default`"),
    ("R8", r#"import x from "math""#, "1:8", "expected `{`, found `x`"),
    ("R8", r#"import * as x from "math""#, "1:8", "expected `{`, found `*`"),
    ("R8", r#"const x = require("fs")"#, "1:11", "`require` is not a function"),
    ("R3", r#"import { nope } from "math""#, "1:10", r#""math" has no `nope`"#),
    ("R3", r#"import { nope } from "nope""#, "1:1", r#"there is no standard module "nope""#),
    ("R6", r#"import { floor, floor } from "math""#, "1:17", "`floor` is already defined"),
    ("R6", r#"import { floor } from "math" ⏎ function floor() {}"#, "1:10", "`floor` is already defined"),
];

#[test]
fn says_where_and_what_is_wrong() {
    let folder = folder("rejected");
    let mut wrong = String::new();
    for (row, program, at, message) in REJECTED {
        std::fs::write(folder.join("a.amy"), program.replace(" ⏎ ", "\n") + "\n").unwrap();
        let output = amy(&folder, &["ir", "a.amy"]);
        let said = String::from_utf8(output.stderr).unwrap();
        if output.status.code() != Some(1) || !said.contains(&format!("error {message}\n  a.amy:{at}\n")) {
            writeln!(wrong, "{row}: {program}\n{said}").unwrap();
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// Rows R3 to R7.
#[test]
fn files_import_each_other() {
    let folder = folder("modules");
    let files = [
        ("lib.amy", "import { deep } from \"./sub/deep\"\nexport const limit = 3\nconst hidden = 4\nexport function add(a: i64): i64 { return a + deep() + hidden }"),
        ("other.amy", "export const step = 100"),
        ("sub/deep.amy", "import { step } from \"../other\"\nexport function deep(): i64 { return step }"),
        ("ok.amy", "import { limit, add } from \"./lib\"\nimport { deep } from \"./sub/deep\"\nimport { step } from \"./other\"\nprint(`${add(limit)} ${deep()}`)"),
        ("marked.amy", "\u{feff}print(1)"),
        ("hidden.amy", "import { hidden } from \"./lib\""),
        ("missing.amy", "import { a } from \"./nowhere\""),
        ("clash.amy", "import { limit } from \"./lib\"\nlet limit = \"a\" + 1\nprint(limit)"),
        ("runs.amy", "print(\"side effect\")\nexport const a = 1"),
        ("statement.amy", "import { a } from \"./runs\""),
        ("a.amy", "import { b } from \"./b\"\nexport const a = 1"),
        ("b.amy", "import { a } from \"./a\"\nexport const b = 1"),
        ("one.amy", "extend i64 { twice(): i64 { return this * 2 } }\nexport function one(): i64 { return (5).twice() }"),
        ("two.amy", "extend i64 { twice(): i64 { return this * 200 } }\nexport function two(): i64 { return (5).twice() }"),
        ("extends.amy", "import { one } from \"./one\"\nimport { two } from \"./two\"\nprint(`${one()} ${two()}`)"),
    ];
    std::fs::create_dir(folder.join("sub")).unwrap();
    for (name, text) in files {
        std::fs::write(folder.join(name), text).unwrap();
    }
    for (file, printed) in [("ok.amy", "107 100\n"), ("marked.amy", "1\n")] {
        let output = amy(&folder, &["run", file]);
        assert_eq!((String::from_utf8_lossy(&output.stdout).as_ref(), output.status.code()), (printed, Some(0)), "{}", String::from_utf8_lossy(&output.stderr));
    }
    for (file, wanted) in [
        ("hidden.amy", "\"./lib\" does not export `hidden`\n  hidden.amy:1:10\n"),
        ("missing.amy", "nowhere.amy: No such file or directory (os error 2)\n  missing.amy:1:1\n"),
        ("clash.amy", "`limit` is already defined\n  clash.amy:2:1\n"),
        ("statement.amy", "only the file being run can have top-level statements, except for constants\n  runs.amy:1:1\n"),
        ("a.amy", "imports itself through its imports\n  b.amy:1:1\n"),
        ("extends.amy", "this type already has a method `twice`, which would run instead of this one\n  two.amy:1:14\n"),
    ] {
        let output = amy(&folder, &["ir", file]);
        let said = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.code() == Some(1) && said.contains(wanted), "{file}: {said}");
    }
}

/// Row M21.
#[test]
fn an_enum_has_up_to_256_members() {
    let folder = folder("enum");
    for (count, status) in [(256, 0), (257, 1)] {
        let members: Vec<_> = (0..count).map(|i| format!("M{i}")).collect();
        std::fs::write(folder.join("a.amy"), format!("enum E {{ {} }}\nprint(E.M{} as i64)", members.join(", "), count - 1)).unwrap();
        let output = amy(&folder, &["run", "a.amy"]);
        assert_eq!(output.status.code(), Some(status), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8_lossy(&output.stdout), if status == 0 { "255\n" } else { "" });
    }
}

const SEARCH: &str = r#"
import { readFile } from "fs"
import { args } from "process"
struct Case { text: string, part: string, other: string, from: i64, start: i64, end: i64, xs: i64[], first: i64, last: i64, x: i64, count: i64 }
let out = ""
for (const c of try JSON.parse<Case[]>(try readFile(args()[0]))) {
  const { text, part, other, xs } = c
  out += `${text.indexOf(part, c.from)} ${text.includes(part)} ${text.startsWith(part)} ${text.endsWith(part)} `
  out += `[${text.slice(c.start, c.end)}] [${text.trim()}] [${text.trimStart()}] [${text.trimEnd()}] [${part.repeat(c.count)}] `
  if (part != "") out += `${text.split(part)} [${text.replaceAll(part, other)}] `
  out += `${xs.indexOf(c.x, c.from)} ${xs.includes(c.x)} ${xs.filter(x => x > c.x)} ${xs.slice(c.first, c.last)}\u{1}`
}
print(out)
"#;

/// Row X7. The inputs are small, so one that fails needs no reduction.
#[test]
fn searches_like_rust() {
    const SEED: u64 = 41;
    let mut seed = SEED;
    let mut below = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % n
    };
    let (mut cases, mut expected) = (Vec::new(), Vec::new());
    for _ in 0..20_000 {
        let mut letters = |most: usize| (0..below(most + 1)).map(|_| ['a', 'b', 'é', '😀', ' ', '\n'][below(6)]).collect::<String>();
        let (text, part, other) = (letters(24), letters(3), letters(3));
        let xs: Vec<i64> = (0..below(9)).map(|_| below(5) as i64 - 2).collect();
        let (from, x, count) = (below(text.len() + 3), below(5) as i64 - 2, below(4));
        let mut range = |edges: Vec<usize>| {
            let (a, b) = (edges[below(edges.len())], edges[below(edges.len())]);
            (a.min(b), a.max(b))
        };
        let (start, end) = range(text.char_indices().map(|(i, _)| i).chain([text.len()]).collect());
        let (first, last) = range((0..=xs.len()).collect());

        let show = |at: Option<usize>| at.map_or("null".into(), |at| at.to_string());
        let list = |items: Vec<String>| format!("[{}]", items.join(", "));
        let numbers = |items: &[i64]| list(items.iter().map(i64::to_string).collect());
        let blank = |c: char| c == ' ' || ('\t'..='\r').contains(&c);
        let at = (from..=text.len()).find(|at| text.as_bytes()[*at..].starts_with(part.as_bytes()));
        let mut line = format!("{} {} {} {} ", show(at), text.contains(&part), text.starts_with(&part), text.ends_with(&part));
        write!(line, "[{}] [{}] [{}] [{}] [{}] ", &text[start..end], text.trim_matches(blank), text.trim_start_matches(blank), text.trim_end_matches(blank), part.repeat(count)).unwrap();
        if !part.is_empty() {
            write!(line, "{} [{}] ", list(text.split(&part).map(String::from).collect()), text.replace(&part, &other)).unwrap();
        }
        let above: Vec<i64> = xs.iter().copied().filter(|n| *n > x).collect();
        write!(line, "{} {} {} {}", show((from..xs.len()).find(|i| xs[*i] == x)), xs.contains(&x), numbers(&above), numbers(&xs[first..last])).unwrap();
        let [text, part, other] = [text, part, other].map(|text| text.replace('\n', "\\n"));
        cases.push(format!("{{\"text\":\"{text}\",\"part\":\"{part}\",\"other\":\"{other}\",\"from\":{from},\"start\":{start},\"end\":{end},\"xs\":{},\"first\":{first},\"last\":{last},\"x\":{x},\"count\":{count}}}", numbers(&xs)));
        expected.push(line);
    }
    let folder = folder("search");
    std::fs::write(folder.join("a.amy"), SEARCH).unwrap();
    std::fs::write(folder.join("input"), format!("[{}]", cases.join(","))).unwrap();
    for flags in [&["run"][..], &["run", "--sanitize"]] {
        let output = amy(&folder, &[flags, &["a.amy", "input"]].concat());
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let printed = String::from_utf8(output.stdout).unwrap();
        let printed: Vec<_> = printed.split_terminator('\u{1}').collect();
        for (i, (got, wanted)) in printed.iter().zip(&expected).enumerate() {
            assert_eq!(got, wanted, "seed {SEED}, case {i}: {}", cases[i]);
        }
        assert_eq!(printed.len() - 1, expected.len());
    }
}
