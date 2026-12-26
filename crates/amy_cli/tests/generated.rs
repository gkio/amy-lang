//! What Amy makes of a program: that its code gets out whole, and what it costs. Costs are counted or compared with
//! those of a similar program, so nothing here depends on how fast the computer is.
use std::fmt::Write;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn source(name: &str, code: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("generated_{name}.amy"));
    std::fs::write(&path, code).unwrap();
    path
}

fn amy() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_amy"));
    command.env("XDG_CACHE_HOME", env!("CARGO_TARGET_TMPDIR"));
    command
}

fn build(name: &str, code: &str) -> PathBuf {
    let path = source(name, code);
    let program = path.with_extension("");
    let output = amy().arg("build").arg(&path).arg("-o").arg(&program).output().unwrap();
    assert!(output.status.success(), "{name}: {}", String::from_utf8_lossy(&output.stderr));
    program
}

/// The most memory that a command has at any time.
#[expect(clippy::zombie_processes, reason = "`wait4` waits for it")]
fn peak(command: &mut Command) -> i64 {
    unsafe extern "C" {
        fn wait4(process: i32, status: *mut i32, options: i32, usage: *mut [i64; 18]) -> i32;
    }
    let child = command.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let (id, mut status, mut usage) = (child.id() as i32, 0, [0; 18]);
    // Safe: a `struct rusage` has this size, and nobody else waits for the child.
    assert_eq!(unsafe { wait4(id, &mut status, 0, &mut usage) }, id);
    // Two times come first, of 16 bytes each.
    usage[4]
}

/// Functions of a program may have the names of what the compiler adds, and as many as it adds.
#[test]
fn names_are_not_taken() {
    let mut texts = String::from("function text(): i64 { return 1 }\nprint(text())\n");
    for i in 0..600 {
        writeln!(texts, "print(\"text {i}\")").unwrap();
    }
    let mut drops = String::from("struct Node { name: string, next: Node | null }\nfunction drop<T>(value: T): string { return \"kept\" }\nconst list: Node[] = [{ name: \"a\", next: { name: \"b\", next: null } }]\nprint(list.length)\n");
    for i in 0..300 {
        writeln!(drops, "struct S{i} {{ n: i64 }}\nprint(drop<S{i}>({{ n: {i} }}))").unwrap();
    }
    for (name, code, lines) in [("texts", texts, 601), ("drops", drops, 301)] {
        let output = Command::new(build(name, &code)).output().unwrap();
        assert!(output.status.success(), "{name}");
        assert_eq!(output.stdout.iter().filter(|b| **b == b'\n').count(), lines, "{name}");
    }
}

/// Nobody sees `else if` as nested. What is nested has a limit, since the compiler calls itself for it.
#[test]
fn many_conditions_in_a_row() {
    let chain = |n: usize| {
        let links: String = (1..=n).map(|i| format!("  else if (x == {i}) return {i}\n")).collect();
        format!("function f(x: i64): i64 {{\n  if (x == 0) return 0\n{links}  return -1\n}}\nprint([f(1), f({n}), f(-5)])\n")
    };
    assert_eq!(Command::new(build("chain", &chain(1000))).output().unwrap().stdout, b"[1, 1000, -1]\n");
    let answer = |name: &str, code: &str| {
        let output = amy().arg("ir").arg(source(name, code)).stdout(Stdio::null()).output().unwrap();
        (output.status.code(), String::from_utf8(output.stderr).unwrap())
    };
    assert_eq!(answer("long_chain", &chain(10_000)), (Some(0), String::new()));
    let (status, said) = answer("longer_chain", &chain(10_001));
    assert!(status == Some(1) && said.contains("more than 10000 `else if` in a row"), "{status:?} {said}");
    let (status, said) = answer("nested", &format!("if (true) {}print(1){}\n", "{ if (true) ".repeat(300), " }".repeat(300)));
    assert!(status == Some(1) && said.contains("code is nested too deeply"), "{status:?} {said}");
}

/// `amy ir main.amy | head` is not a mistake.
#[test]
fn a_reader_may_stop_early() {
    let path = source("pipe", "print([1, 2, 3])\n");
    let mut child = amy().arg("ir").arg(path).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut start = [0; 16];
    child.stdout.take().unwrap().read_exact(&mut start).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", output.status);
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
}

/// A mistake that asks for ever more functions is found before there are many.
#[test]
fn endless_types_are_found_early() {
    let cases = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/cases");
    let small = peak(amy().arg("ir").arg(source("small", "print(1)\n")));
    let endless = peak(amy().arg("ir").arg(cases.join("fail_generic_fan.amy")));
    assert!(endless < 3 * small, "{endless} instead of {small}");
}

/// Memory of small values that were freed serves others of any size.
#[test]
fn memory_is_used_again() {
    let code = |rounds: u32| {
        let round = |fields: usize, count: u32| {
            let (name, fields) = (format!("N{fields}"), (0..fields).map(|i| format!("f{i}")).collect::<Vec<_>>());
            let of = |value: &str| fields.iter().map(|f| format!("{f}: {value}")).collect::<Vec<_>>().join(", ");
            let ty = format!("struct {name} {{ {}, next: {name} | null }}\n", of("i64"));
            (ty, format!("  let list{0}: {name} | null = null\n  for (let i = 0; i < {count}; i++) list{0} = {{ {1}, next: list{0} }}\n  if (list{0} != null) total += list{0}.f0\n  list{0} = null\n", fields.len(), of("i")))
        };
        let (types, body): (String, String) = [(1, 200_000), (4, 100_000), (8, 50_000)].map(|(fields, count)| round(fields, count)).into_iter().unzip();
        format!("{types}let total = 0\nfor (let round = 0; round < {rounds}; round++) {{\n{body}}}\nprint(total)\n")
    };
    let [once, often] = [1, 8].map(|rounds| build(&format!("rounds_{rounds}"), &code(rounds)));
    // Where the system puts the memory differs between starts, and with luck some of it is used again anyway.
    let peaks = |program: &PathBuf| (0..4).map(|_| peak(&mut Command::new(program))).collect::<Vec<_>>();
    let (once, often) = (*peaks(&once).iter().min().unwrap(), *peaks(&often).iter().max().unwrap());
    assert!(often * 4 < once * 5, "{often} instead of {once}");
}

/// So does the memory of large blocks. macOS alone would keep that of each size.
#[test]
fn large_blocks_are_used_again() {
    let [one, all] = [40, 3].map(|first| {
        let code = format!("let total = 0
for (let size = {first}; size <= 40; size++) {{
  const xs: u8[] = Array.withRoom(size * 1000000)
  for (let i = 0; i < size * 1000000; i++) xs.push(i as u8)
  total += xs[size]
}}
print(total)
");
        peak(&mut Command::new(build(&format!("blocks_from_{first}"), &code)))
    });
    assert!(all < 2 * one, "{all} instead of {one}");
}

/// A function that calls itself last takes no more stack for it, also if the result is a struct, or the rest of what is made.
#[test]
fn last_calls_that_make_a_struct_are_loops() {
    let code = "struct Item { value: i64, next: Item | null }
struct Sum { of: i64, count: i64 }
function count(from: i64, to: i64): Item | null { return from == to ? null : { value: from, next: count(from + 1, to) } }
function add(n: i64, sum: i64, count: i64): Sum { return n == 0 ? { of: sum, count } : add(n - 1, sum + n, count + 1) }
let sum = 0
for (let at = count(0, 1000000); at != null; at = at.next) sum = sum * 3 + at.value & 0xffff
const all = add(10000000, 0, 0)
print(`${sum} ${all.of} ${all.count}`)
";
    let output = Command::new(build("last_calls", code)).output().unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "51232 50000005000000 10000000\n", "{}", String::from_utf8_lossy(&output.stderr));
}

/// What goes through a text byte by byte expects a long one, since only that takes time.
#[test]
fn long_texts_are_expected_where_bytes_are_read() {
    let ir = |name: &str, body: &str| {
        let code = format!("struct Scanner {{\n  text: string\n  count(): i64 {{\n    {body}\n  }}\n}}\nconst scanner: Scanner = {{ text: \"a b\".repeat(20) }}\nprint(scanner.count())\n");
        let output = amy().arg("ir").arg(source(name, &code)).output().unwrap();
        let ir = String::from_utf8(output.stdout).unwrap();
        let functions = ir.split("\n}\n").map(|f| f[f.find("define ").unwrap_or(0)..].to_string());
        functions.into_iter().find(|f| f.lines().next().is_some_and(|l| l.contains("\"Scanner.count"))).expect("the method is there")
    };
    let scans = ir("scans", "let n = 0\n    for (let i = 0; i < this.text.length; i++) if (this.text[i] == 32) n += 1\n    return n");
    assert!(scans.contains("!prof !7"), "{scans}");
    let asks = ir("asks", "return this.text.length");
    assert!(asks.contains("!prof !5") && !asks.contains("!prof !7"), "{asks}");
}

/// LLVM would not read `xs[i]` before it knows that it is needed, and then goes on item by item with a jump for each. Fractions have
/// to be added up in order anyway, and a loop that ends early does not read on.
#[test]
fn items_behind_a_condition_are_read_without_a_jump() {
    let ir = |name: &str, item: &str, body: &str| {
        let code = format!("function chosen(xs: {item}[], on: bool[]): {item} {{\n  let s: {item} = 0\n  for (let i = 0; i < xs.length; i++) {body}\n  return s\n}}\nprint(chosen([1, 2, 3], [true, false, true]))\n");
        let output = amy().arg("ir").arg(source(name, &code)).output().unwrap();
        let ir = String::from_utf8(output.stdout).unwrap();
        let is_it = |f: &&str| f.lines().any(|l| l.starts_with("define ") && l.contains("\"chosen:"));
        ir.split("\n}\n").find(is_it).expect("the function is there").contains("= select i1 ")
    };
    assert!(ir("sum_behind", "i32", "if (on[i]) s += xs[i]"));
    assert!(!ir("fractions_behind", "f64", "if (on[i]) s += xs[i]"));
    assert!(!ir("break_behind", "i32", "{ if (on[i]) break; s += xs[i] }"));
}

/// LLVM takes far longer for one long function than for many short ones, and the top level runs only once. So it calls most
/// of its functions, but not those in a loop, nor those that get an arrow function.
#[test]
fn a_long_top_level_calls_its_functions() {
    let mut code = String::from("function add(xs: i64[], k: i64): i64 {\n  let sum = k\n  for (const x of xs) sum += x\n  return sum\n}\nconst xs = [1, 2, 3]\nlet t = 0\n");
    for _ in 0..70 {
        code += "t += add(xs, t)\n";
    }
    code += "for (let i = add(xs, 1); i < add(xs, 2); i += add(xs, 3)) t += add(xs, 4)\nxs.forEach(x => { t += x })\nprint(t)\n";
    let output = amy().arg("ir").arg(source("long_top_level", &code)).output().unwrap();
    let ir = String::from_utf8(output.stdout).unwrap();
    let main = ir.split("\n}\n").find(|f| f.contains("@amy.main()")).expect("the top level is there");
    let calls = |name: &str| main.lines().filter(|line| line.contains(&format!(" @\"{name}"))).map(|line| line.contains(") noinline")).collect::<Vec<_>>();
    // `xs` and `t` came first, or are no calls. The start of the `for` is outside of it.
    let adds = calls("add:");
    assert_eq!(adds.iter().position(|apart| *apart), Some(64), "{main}");
    assert!(adds[64..71].iter().all(|apart| *apart) && adds[71..].iter().all(|apart| !apart) && adds.len() > 73, "{adds:?}");
    let arrows = calls("forEach:");
    assert!(!arrows.is_empty() && !arrows.contains(&true), "{main}");
}

/// `amy run` and `amy build --quick` cut a program of this size into units. It still computes the same, and a report has the calls of all units.
#[test]
fn a_program_can_be_in_units() {
    let xs: Vec<i64> = (0..400).map(|i| i * 7).collect();
    let mut code = String::from("struct Seen { all: string[], sum: i64 }\n");
    let (mut sum, mut total, mut all) = (0, xs[399], Vec::new());
    for i in 0..400 {
        let next = if i < 399 { format!("step{}(seen, xs, at + 1)", i + 1) } else { "xs[at]".to_string() };
        write!(code, "function step{i}(mut seen: Seen, xs: i64[], at: i64): i64 {{
  for (const x of xs) if (x % {} == 0) seen.sum += x * {i}
  if (at % 50 == 0) seen.all.push(`${{at}}: ${{seen.sum}}`)
  return seen.sum + {next}
}}
", i + 2).unwrap();
        sum += xs.iter().filter(|x| *x % (i + 2) == 0).map(|x| x * i).sum::<i64>();
        total += sum;
        if i % 50 == 0 {
            all.push(format!("{i}: {sum}"));
        }
    }
    code += "let seen: Seen = { all: [], sum: 0 }
const xs: i64[] = []
for (let i = 0; i < 400; i++) xs.push(i * 7)
print(step0(seen, xs, 0))
print(seen.all.join(\", \"))
print(step100(seen, xs, 101))
";
    let path = source("units", &code);
    let program = path.with_extension("");
    assert!(amy().args(["build", "--quick"]).arg(&path).arg("-o").arg(&program).status().unwrap().success());
    let mut run = amy();
    run.arg("run").arg(&path);
    for mut command in [run, Command::new(program)] {
        let output = command.output().unwrap();
        let report = String::from_utf8(output.stderr).unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), format!("{total}\n{}\n", all.join(", ")), "{report}");
        let calls: Vec<&str> = report.lines().filter_map(|line| line.trim().strip_prefix("at ")?.split(' ').next()).collect();
        let expected: Vec<String> = (100..400).rev().map(|i| format!("step{i}")).chain(["main".to_string()]).collect();
        assert!(calls.len() > 10 && calls.iter().all(|call| expected.iter().any(|name| name == call)), "{report}");
        assert!(calls.is_sorted_by_key(|call| expected.iter().position(|name| name == call)) && calls.first() == Some(&"step399"), "{report}");
    }
}

/// The IR of the function `name` in a program, once `clang` has optimized it.
fn optimized(program: &str, code: &str, name: &str) -> String {
    let path = source(program, code).with_extension("ll");
    std::fs::write(&path, amy().arg("ir").arg(path.with_extension("amy")).output().unwrap().stdout).unwrap();
    let output = Command::new("clang").args(["-O3", "-S", "-emit-llvm", "-o", "-"]).arg(&path).output().unwrap();
    let ir = String::from_utf8(output.stdout).unwrap();
    let start = format!("@\"{name}:");
    ir.split("\n}\n").find(|f| f.lines().any(|l| l.starts_with("define") && l.contains(&start))).expect("it is called").into()
}

/// LLVM reads and writes many bytes at once, but no bits.
#[test]
fn many_bools_are_handled_at_once() {
    let code = "function invert(xs: bool[]) { __noInline(); for (let i = 0; i < xs.length; i++) xs[i] = !xs[i] }
const xs = [true, false]
invert(xs)
print(xs)\n";
    let invert = optimized("bools", code, "invert");
    assert!(invert.contains("store <"), "{invert}");
}

/// LLVM can only do that if it knows how long the checks of the indexes hold, for which a length must not be negative.
/// Of a parameter it learns that in another way than of a field.
#[test]
fn many_pixels_are_handled_at_once() {
    let sum = |from: &str| format!("({from}[i * 4] as i64 + {from}[i * 4 + 1] as i64 * 2 + {from}[i * 4 + 2] as i64) >> 2");
    let code = format!(
        "import {{ args }} from \"process\"
function grey(pixels: u8[], mut to: u8[], count: i64) {{ __noInline(); for (let i = 0; i < count; i++) to[i] = ({}) as u8 }}
struct Picture {{
  pixels: u8[]
  shades: u8[]
  mut shade(count: i64) {{ __noInline(); for (let i = 0; i < count; i++) this.shades[i] = ({}) as u8 }}
}}
// Nothing that LLVM could work out.
let pictures: Picture[] = []
for (let i = 0; i < args().length; i++) pictures.push({{ pixels: args()[i].bytes().map(x => x), shades: [0] }})
for (mut picture of pictures) {{
  picture.shade(args().length)
  grey(picture.pixels, mut picture.shades, args().length)
}}
print(pictures.length)\n",
        sum("pixels"),
        sum("this.pixels")
    );
    for name in ["grey", "Picture.shade"] {
        let loops = optimized("pixels", &code, name);
        assert!(loops.contains("store <"), "{loops}");
    }
}

/// JSON notes which fields were there: for up to 256 in place, for more elsewhere.
#[test]
fn json_has_any_number_of_fields() {
    let mut code = String::from("struct Part { id: i64\n  mut drop() { print(`free ${this.id}`) } }\n");
    code += "function read<T>(text: string): T | null { try { return try JSON.parse<T>(text) } catch (error) { print(error.message); return null } }\n";
    let mut expected = String::new();
    for n in [256, 257, 1000] {
        let last = n - 1;
        let fields = |ty: &str| (0..last).map(|i| format!("  f{i}: i64\n")).chain([format!("  f{last}: {ty}\n")]).collect::<String>();
        let values = (0..last).map(|i| format!("\"f{i}\":{i}")).collect::<Vec<_>>().join(",");
        code += &format!("struct Plain{n} {{\n{}}}\nstruct Parts{n} {{\n{}}}\n", fields("string"), fields("Part"));
        // All of them with the last one twice, and without it. Then the same with a `drop`, where the last thing is wrong.
        code += &format!("const plain{n} = read<Plain{n}>(`{{{values},\"f{last}\":\"a\",\"f{last}\":\"b\"}}`)\n");
        code += &format!("if (plain{n} != null) print(`${{plain{n}.f0}} ${{plain{n}.f{}}} ${{plain{n}.f{last}}}`)\n", last - 1);
        code += &format!("print(read<Plain{n}>(`{{{values}}}`) == null)\n");
        code += &format!("print(read<Parts{n}>(`{{{values}}}`) == null)\n");
        code += &format!("print(read<Parts{n}>(`{{{values},\"f{last}\":{{\"id\":1}},\"f{last}\":{{\"id\":2}},\"f0\":[]}}`) == null)\n");
        let missing = format!("line 1, column 1: `f{last}` is missing in this object\ntrue\n");
        let column = values.len() + format!("{{,\"f{last}\":{{\"id\":1}},\"f{last}\":{{\"id\":2}},\"f0\":[").len();
        expected += &format!("0 {} b\n{missing}{missing}free 1\nfree 2\nline 1, column {column}: expected a whole number, found `[`\ntrue\n", last - 1);
    }
    let output = amy().args(["run", "--sanitize"]).arg(source("fields", &code)).output().unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected, "{}", String::from_utf8_lossy(&output.stderr));
}

/// Apple's clang moves instructions that occur often into functions of their own, unless it is told not to. In the
/// readers of JSON, that took up to a quarter longer.
#[cfg(target_os = "macos")]
#[test]
fn readers_stay_in_one_piece() {
    let fields: String = (0..12).map(|i| format!("  text{i}: string\n  number{i}: i64\n  list{i}: f64[]\n")).collect();
    let code = format!("import {{ args }} from \"process\"\nstruct Part {{\n{fields}}}\nstruct Whole {{\n{fields}  parts: Part[]\n}}\nconst whole = try JSON.parse<Whole>(args()[0])\nprint(whole.parts.length)\n");
    let output = Command::new("otool").arg("-tV").arg(build("readers", &code)).output().unwrap();
    let code = String::from_utf8(output.stdout).unwrap();
    // A line without a space at its start is the name of what follows.
    let mut readers = code.split("\n_").filter(|f| f.starts_with("_readJson")).peekable();
    assert!(readers.peek().is_some());
    for reader in readers {
        let outlined = reader.matches("OUTLINED_FUNCTION").count();
        assert!(outlined * 50 < reader.lines().count(), "{outlined} calls in\n{reader}");
    }
}
