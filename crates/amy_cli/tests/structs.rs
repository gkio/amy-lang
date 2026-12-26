//! Structs of C: that Amy puts them in memory as `clang` does, and that both sides find them where the other one passes them.
//! `clang` compiles the other side here. For the systems that are not this one, it only says what it would do.
mod other;

use amy_codegen::abi::{argument, result, Leaf, Left, Rules, Way};
use other::Other;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The numbers: how Amy and C write them, and their size.
const NUMBERS: [(&str, &str, u64); 12] = [
    ("u8", "unsigned char", 1),
    ("i8", "signed char", 1),
    ("bool", "_Bool", 1),
    ("u16", "unsigned short", 2),
    ("i16", "short", 2),
    ("i32", "int", 4),
    ("u32", "unsigned", 4),
    ("f32", "float", 4),
    ("i64", "long long", 8),
    ("u64", "unsigned long long", 8),
    ("Ptr<u8>", "char *", 8),
    ("f64", "double", 8),
];
const F32: usize = 7;
const F64: usize = 11;

#[derive(Clone, Copy)]
enum Field {
    Number(usize),
    Array(usize, u64),
    /// One of the structs before.
    Struct(usize),
}

struct Struct {
    fields: Vec<Field>,
    size: u64,
    align: u64,
}

/// A number in a struct: how to get there in both languages, where it is, and which it is.
struct Place {
    path: String,
    at: u64,
    number: usize,
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % n
    }
}

fn measure(structs: &[Struct], fields: &[Field]) -> (u64, u64) {
    let (mut end, mut align) = (0u64, 1);
    for field in fields {
        let (size, of) = match *field {
            Field::Number(n) => (NUMBERS[n].2, NUMBERS[n].2),
            Field::Array(n, length) => (NUMBERS[n].2 * length, NUMBERS[n].2),
            Field::Struct(s) => (structs[s].size, structs[s].align),
        };
        end = end.next_multiple_of(of) + size;
        align = align.max(of);
    }
    (end.next_multiple_of(align), align)
}

/// Several of each size from 1 to 40.
fn structs() -> Vec<Struct> {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let mut structs: Vec<Struct> = Vec::new();
    for size in 1..=40 {
        for variant in 0..6 {
            let only = match variant {
                0 if size % 4 == 0 => Some(F32),
                1 if size % 8 == 0 => Some(F64),
                _ => None,
            };
            let mut fields = Vec::new();
            loop {
                let (now, align) = measure(&structs, &fields);
                if now == size && !fields.is_empty() {
                    structs.push(Struct { fields, size, align });
                    break;
                }
                if now > size {
                    fields.clear();
                    continue;
                }
                let number = only.unwrap_or_else(|| random.below(NUMBERS.len()));
                fields.push(match random.below(8) {
                    0 => Field::Array(number, 1 + random.below(4) as u64),
                    1 if only.is_none() && !structs.is_empty() => Field::Struct(random.below(structs.len())),
                    _ => Field::Number(number),
                });
            }
        }
    }
    structs
}

fn places(structs: &[Struct], of: usize) -> Vec<Place> {
    let (mut found, mut end) = (Vec::new(), 0u64);
    for (i, field) in structs[of].fields.iter().enumerate() {
        let (_, align) = measure(structs, std::slice::from_ref(field));
        end = end.next_multiple_of(align);
        match *field {
            Field::Number(number) => found.push(Place { path: format!("f{i}"), at: end, number }),
            Field::Array(number, length) => found.extend((0..length).map(|j| Place { path: format!("f{i}[{j}]"), at: end + j * NUMBERS[number].2, number })),
            Field::Struct(s) => found.extend(places(structs, s).into_iter().map(|p| Place { path: format!("f{i}.{}", p.path), at: end + p.at, number: p.number })),
        }
        end += measure(structs, std::slice::from_ref(field)).0;
    }
    found
}

fn declare_c(structs: &[Struct]) -> String {
    let mut c = String::new();
    for (s, of) in structs.iter().enumerate() {
        c.push_str("typedef struct { ");
        for (i, field) in of.fields.iter().enumerate() {
            match *field {
                Field::Number(n) => write!(c, "{} f{i}; ", NUMBERS[n].1),
                Field::Array(n, length) => write!(c, "{} f{i}[{length}]; ", NUMBERS[n].1),
                Field::Struct(inner) => write!(c, "S{inner} f{i}; "),
            }
            .unwrap();
        }
        writeln!(c, "}} S{s};").unwrap();
    }
    c
}

/// A struct whose numbers follow from `seed`, as Amy writes it.
fn made(structs: &[Struct], of: usize, next: &mut u32) -> String {
    let mut number = |n: usize| {
        *next += 1;
        match NUMBERS[n].0 {
            "bool" => format!("(seed + {next}) % 2 == 0"),
            "Ptr<u8>" => format!("pointer(seed * {next} + {next})"),
            ty => format!("(seed * {next} + {next}) as {ty}"),
        }
    };
    let fields: Vec<_> = structs[of].fields.iter().map(|field| match *field {
        Field::Number(n) => number(n),
        Field::Array(n, length) => format!("[{}]", (0..length).map(|_| number(n)).collect::<Vec<_>>().join(", ")),
        Field::Struct(_) => String::new(),
    }).collect();
    let fields: Vec<_> = fields.into_iter().enumerate().map(|(i, text)| match structs[of].fields[i] {
        Field::Struct(inner) => format!("f{i}: {}", made(structs, inner, next)),
        _ => format!("f{i}: {text}"),
    }).collect();
    format!("{{ {} }}", fields.join(", "))
}

/// What both sides do with every struct: make a number of all that is in it, and change all that is in it.
fn amy_side(structs: &[Struct]) -> String {
    let mut amy = String::from(
        "extern library \"structs\"\nextern function to_pointer(at: i64): Ptr<u8>\nfunction pointer(at: i64): Ptr<u8> { unsafe { return to_pointer(at) } }\n",
    );
    let mut calls = String::new();
    for (s, of) in structs.iter().enumerate() {
        write!(amy, "extern struct S{s} {{ ").unwrap();
        for (i, field) in of.fields.iter().enumerate() {
            match *field {
                Field::Number(n) => write!(amy, "f{i}: {}, ", NUMBERS[n].0),
                Field::Array(n, length) => write!(amy, "f{i}: {}[{length}], ", NUMBERS[n].0),
                Field::Struct(inner) => write!(amy, "f{i}: S{inner}, "),
            }
            .unwrap();
        }
        writeln!(amy, "}}\nfunction make{s}(seed: i64): S{s} {{ return {} }}", made(structs, s, &mut 0)).unwrap();
        let (mut sum, mut change) = (String::new(), String::new());
        for Place { path, number, .. } in places(structs, s) {
            let ty = NUMBERS[number].0;
            let (value, changed) = match ty {
                "bool" => (format!("(s.{path} ? 1 : 0)"), format!("!s.{path}")),
                "Ptr<u8>" => (format!("(s.{path} as i64 as u64)"), format!("pointer(s.{path} as i64 + 3)")),
                "f32" | "f64" => (format!("(s.{path} as i64 as u64)"), format!("s.{path} + 3")),
                _ => (format!("(s.{path} as u64)"), format!("s.{path} + 3")),
            };
            write!(sum, "sum = sum * 31 + {value}; ").unwrap();
            write!(change, "s.{path} = {changed}; ").unwrap();
        }
        writeln!(
            amy,
            "function sum{s}(s: S{s}): u64 {{ let sum: u64 = 7; {sum}return sum }}
function change{s}(s: S{s}): S{s} {{ let made = s; put{s}(mut made); return made }}
function put{s}(mut s: S{s}) {{ {change}}}
extern function take{s}(s: S{s}): u64
extern function give{s}(s: S{s}): S{s}
extern function many{s}(a: i32, s: S{s}, b: f64, t: S{s}, c: u8, u: S{s}, d: f32, v: S{s}, e: i64, w: S{s}): u64
extern function call{s}(back: (a: i64, s: S{s}, b: f64, t: S{s}, c: f32, u: S{s}) => S{s}, s: S{s}): u64
extern function name{s}(s: S{s}): u64
extern function change_there{s}(mut s: S{s}): void
extern function second{s}(mut s: S{s}[2]): u64
extern function named{s}(a: f64, s: S{s}, b: i64, t: S{s}, c: bool): S{s} {{ return b == 5 && a == 1.5 && c && sum{s}(s) == sum{s}(t) ? change{s}(t) : s }}
function test{s}(seed: i64) {{
  const s = make{s}(seed)
  const t = make{s}(seed + 1)
  const [one, two, changed] = [sum{s}(s), sum{s}(t), sum{s}(change{s}(s))]
  unsafe {{
    check(take{s}(s) == one, \"take\", {s})
    check(sum{s}(give{s}(s)) == changed, \"give\", {s})
    check(many{s}(1, s, 2.5, t, 3, s, 4.5, t, 5, s) == (((one * 3 + two) * 3 + one) * 3 + two) * 3 + one + 16, \"many\", {s})
    check(call{s}((a, s, b, t, c, u) => a == 1 && b == 2.5 && c == 3.5 && sum{s}(s) == sum{s}(t) && sum{s}(t) == sum{s}(u) ? change{s}(u) : s, s) == changed, \"call\", {s})
    check(name{s}(s) == changed, \"name\", {s})
    let there = s
    change_there{s}(mut there)
    check(sum{s}(there) == changed, \"there\", {s})
    let both: S{s}[2] = [s, t]
    check(second{s}(mut both) == two, \"second\", {s})
    check(sum{s}(s) == one, \"kept\", {s})
  }}
}}"
        )
        .unwrap();
        writeln!(calls, "test{s}(3)\ntest{s}(1234567)").unwrap();
    }
    amy + "function check(right: bool, what: string, struct_: i64) { if (!right) print(`${what} ${struct_}`) }\n" + &calls + "print(\"done\")\n"
}

fn c_side(structs: &[Struct]) -> String {
    let mut c = declare_c(structs);
    c.push_str("typedef unsigned long long u64;\nchar *to_pointer(long long at) { return (char *)at; }\n");
    for s in 0..structs.len() {
        let (mut sum, mut change) = (String::new(), String::new());
        for Place { path, number, .. } in places(structs, s) {
            let (value, changed) = match NUMBERS[number].0 {
                "bool" => (format!("s.{path}"), format!("!s.{path}")),
                _ => (format!("(u64)(long long)s.{path}"), format!("s.{path} + 3")),
            };
            write!(sum, "sum = sum * 31 + {value}; ").unwrap();
            write!(change, "s.{path} = {changed}; ").unwrap();
        }
        writeln!(
            c,
            "static u64 sum{s}(S{s} s) {{ u64 sum = 7; {sum}return sum; }}
u64 take{s}(S{s} s) {{ return sum{s}(s); }}
S{s} give{s}(S{s} s) {{ {change}return s; }}
u64 many{s}(int a, S{s} s, double b, S{s} t, unsigned char c, S{s} u, float d, S{s} v, long long e, S{s} w) {{
  return (((sum{s}(s) * 3 + sum{s}(t)) * 3 + sum{s}(u)) * 3 + sum{s}(v)) * 3 + sum{s}(w) + (u64)(a + b + c + d + e);
}}
u64 call{s}(S{s} (*back)(long long, S{s}, double, S{s}, float, S{s}), S{s} s) {{ return sum{s}(back(1, s, 2.5, s, 3.5, s)); }}
S{s} named{s}(double, S{s}, long long, S{s}, _Bool);
u64 name{s}(S{s} s) {{ return sum{s}(named{s}(1.5, s, 5, s, 1)); }}
void change_there{s}(S{s} *s) {{ *s = give{s}(*s); }}
u64 second{s}(S{s} *s) {{ return sum{s}(s[1]); }}"
        )
        .unwrap();
    }
    c
}

fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn run(command: &mut Command) -> String {
    let output = command.output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{command:?}: {}", said.lines().take(30).collect::<Vec<_>>().join("\n"));
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn go_to_c_and_come_back() {
    let folder = folder("structs");
    let structs = structs();
    fs::write(folder.join("structs.c"), c_side(&structs)).unwrap();
    fs::write(folder.join("program.amy"), amy_side(&structs)).unwrap();
    run(Command::new("clang").current_dir(&folder).args(["-O1", "-w", "-c", "structs.c"]));
    run(Command::new("ar").current_dir(&folder).args(["rcs", "libstructs.a", "structs.o"]));
    std::thread::scope(|scope| {
        for args in [&["build", "program.amy", "-o", "fast"][..], &["build", "--sanitize", "program.amy", "-o", "checked"]] {
            let folder = &folder;
            scope.spawn(move || {
                run(Command::new(env!("CARGO_BIN_EXE_amy")).current_dir(folder).env("LIBRARY_PATH", folder).args(args));
                assert_eq!(run(&mut Command::new(folder.join(args.last().unwrap()))), "done\n");
            });
        }
    });
}

/// The same on the processor that this computer does not have, whose rules differ.
#[test]
fn go_to_c_on_the_other_processor() {
    let Some(other) = Other::new() else { return };
    let folder = folder("structs-other");
    let structs = structs();
    fs::write(folder.join("structs.c"), c_side(&structs)).unwrap();
    fs::write(folder.join("program.amy"), amy_side(&structs)).unwrap();
    run(Command::new("clang").current_dir(&folder).args([&format!("--target={}", other.triple), "-O1", "-w", "-c", "structs.c"]));
    run(Command::new("ar").current_dir(&folder).args(["rcs", "libstructs.a", "structs.o"]));
    run(Command::new(env!("CARGO_BIN_EXE_amy")).current_dir(&folder).env("LIBRARY_PATH", &folder).args(["build", &format!("--target={}", other.name), "program.amy", "-o", "program"]));
    assert_eq!(run(&mut other.command(&folder.join("program"))), "done\n");
}

#[test]
fn a_library_serves_c() {
    let (folder, sources) = (folder("structs-library"), Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/foreign"));
    fs::copy(sources.join("shapes.amy"), folder.join("shapes.amy")).unwrap();
    let library = format!("libshapes.{}", std::env::consts::DLL_EXTENSION);
    let [amy, clang] = [env!("CARGO_BIN_EXE_amy"), "clang"].map(|program| {
        let folder = folder.clone();
        move |args: &[&str]| run(Command::new(program).current_dir(&folder).args(args))
    });
    amy(&["build", "--library", "shapes.amy"]);
    let (host, linked) = (sources.join("host.c"), format!("-Wl,-rpath,{}", folder.display()));
    let late = format!("-DLATE=\"{}\"", folder.join(&library).display());
    clang(&["-pthread", "-o", "linked", host.to_str().unwrap(), "-L.", "-lshapes", &linked]);
    clang(&["-pthread", "-o", "late", host.to_str().unwrap(), &late]);

    let shown = "-4 3, 2 5 7, 1 2.5, 5 10, 10, ";
    for program in ["linked", "late"] {
        let output = Command::new(folder.join(program)).arg("one").output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "hello 0\nhello 1\n".to_string() + &"hello 0\n".repeat(4), "{program}");
        assert_eq!(String::from_utf8_lossy(&output.stderr), format!("{shown}1\n"), "{program}");
        // A failure ends the program, and says where.
        let output = Command::new(folder.join(program)).args(["one", "7"]).output().unwrap();
        assert_eq!(output.status.code(), Some(101), "{output:?}");
        let error = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(error.contains("Index 7 is outside an array of length 3") && error.contains("at item  shapes.amy:34:"), "{error}");
        // What was printed before is not lost.
        assert_eq!(String::from_utf8_lossy(&output.stdout).lines().count(), 6);
    }

    for (text, message) in [("print(1)\n", "only the file being run can have top-level statements"), ("function one(): i64 { return 1 }\n", "has nothing that C could call")] {
        fs::write(folder.join("wrong.amy"), text).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_amy")).current_dir(&folder).args(["build", "--library", "wrong.amy"]).output().unwrap();
        assert!(!output.status.success() && String::from_utf8_lossy(&output.stderr).contains(message), "{output:?}");
    }
}

/// `amy test` and `amy watch` translate most programs themselves. There is no `clang` here that could do it for them.
#[test]
fn go_to_c_from_memory() {
    let folder = folder("structs-in-memory");
    let start = "import { test } from \"test\"\ntest(\"structs\", t => t.ok(true))\n";
    let program = "extern struct Complex { re: f64, im: f64 }
extern struct Division { quotient: i64, rest: i64 }
extern function csqrt(z: Complex): Complex
extern function ldiv(a: i64, b: i64): Division
extern function snprintf(to: Ptr<u8>, size: i64, format: Ptr<u8>, ...): i32
const text = [0 as u8, 0, 0, 0, 0, 0, 0, 0]
const format = \"%d %.1f\\0\".bytes()
unsafe {
  const [z, d] = [csqrt({ re: 3, im: -4 }), ldiv(-47, 10)]
  print(`${z.re} ${z.im} ${d.quotient} ${d.rest} ${snprintf(__address(text[0]), 8, __address(format[0]), 7 as i32, 2.5)} ${text}`)
}\n";
    fs::write(folder.join("system.test.amy"), [start, program].concat()).unwrap();
    // On x86-64, some are on the stack, which only `clang` can do.
    let all = if cfg!(target_arch = "aarch64") { structs() } else { Vec::new() };
    // Nothing finds functions of a program in memory by their names, so C cannot call those here.
    let without = |text: String, what: &str| text.lines().filter(|line| !line.contains(what)).collect::<Vec<_>>().join("\n");
    fs::write(folder.join("all.test.amy"), [start, &without(without(amy_side(&all), "extern library"), "\"name\"")].concat()).unwrap();
    fs::write(folder.join("structs.c"), without(c_side(&all), "u64 name")).unwrap();
    run(Command::new("clang").current_dir(&folder).args(["-O1", "-w", "-shared", "-fPIC", "-o", "structs.so", "structs.c"]));
    let loaded = if cfg!(target_os = "macos") { "DYLD_INSERT_LIBRARIES" } else { "LD_PRELOAD" };
    for (name, expected) in [("system", "2 -1 -4 -7 5 [55, 32, 50, 46, 53, 0, 0, 0]\n"), ("all", "done\n")] {
        let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
        let said = run(amy.current_dir(&folder).env("AMY_CLANG", "/nonexistent").env(loaded, folder.join("structs.so")).args(["test", &format!("{name}.test.amy")]));
        assert!(said.contains(&format!("structs\n{expected}")), "{said}");
    }
}

/// What `clang` or Amy passes, without what does not matter: which name a register of eight bytes has, or how many of its
/// bytes are used.
fn plain(ty: &str, name: &str, rules: Rules) -> String {
    let ty = ty.trim();
    let word = |ty: &str| match ty {
        "ptr" => "i64".to_string(),
        "double" | "float" | "<2 x float>" if rules == Rules::X86 => "double".into(),
        ty if ty.starts_with('i') => "i64".into(),
        ty => ty.into(),
    };
    if ty.contains("byval") {
        return format!("stack {}", ty.rsplit("align ").next().unwrap());
    }
    if ty.contains("sret") {
        return "result".into();
    }
    if ty.starts_with("ptr") && !name.contains("coerce") {
        return "address".into();
    }
    match ty.strip_prefix('[').and_then(|array| array.split_once(']')) {
        Some((array, stack)) => {
            let (count, of) = array.split_once(" x ").unwrap();
            let one = if count == "1" { word(of) } else { format!("[{count} x {}]", word(of)) };
            one + stack
        }
        None => word(ty.split(' ').next_back().filter(|_| !ty.starts_with('<')).unwrap_or(ty)),
    }
}

#[test]
fn are_passed_as_clang_does_it() {
    let folder = folder("structs-elsewhere");
    let structs = structs();
    let mut c = declare_c(&structs);
    for s in 0..structs.len() {
        // The second function has too few registers left for some.
        writeln!(c, "S{s} one{s}(S{s} s) {{ return s; }}\nvoid many{s}(long a, long b, double c, S{s} s, S{s} t, S{s} u, S{s} v) {{}}").unwrap();
    }
    fs::write(folder.join("structs.c"), c).unwrap();
    for (rules, target) in [(Rules::X86, "x86_64-linux-gnu"), (Rules::X86, "x86_64-apple-macosx"), (Rules::Arm, "aarch64-linux-gnu"), (Rules::Apple, "arm64-apple-macosx")] {
        let ir = run(Command::new("clang").current_dir(&folder).args(["-w", "-O0", "-S", "-emit-llvm", "-o", "-", "-target", target, "structs.c"]));
        let mut compared = 0;
        for line in ir.lines().filter_map(|line| line.strip_prefix("define ")) {
            let (before, rest) = line.split_once(" @").unwrap();
            let (name, rest) = rest.split_once('(').unwrap();
            let (many, s) = match name.strip_prefix("many") {
                Some(s) => (true, s),
                None => (false, name.strip_prefix("one").unwrap()),
            };
            let s: usize = s.parse().unwrap();
            let Struct { size, align, .. } = structs[s];
            let leaves: Vec<_> = places(&structs, s).iter().map(|p| Leaf { at: p.at, size: NUMBERS[p.number].2, float: [F32, F64].contains(&p.number) }).collect();

            let end = rest.rfind(") #").or(rest.rfind(") local")).unwrap_or_else(|| panic!("{line}"));
            let theirs: Vec<_> = split(&rest[..end]).iter().map(|p| {
                let (ty, name) = p.rsplit_once('%').unwrap();
                // Then the pointer is that number, and not where the struct is.
                let name = if leaves.len() == 1 && size == 8 { "coerce" } else { name };
                plain(&ty.replace(" noundef", "").replace(" dead_on_return", "").replace(" noalias", "").replace(" writable", ""), name, rules)
            }).collect();
            let back = result(rules, &leaves, size);
            let mut left = Left::new(back == Way::Address && !many);
            let mut ours = Vec::new();
            if many {
                [false, false, true].into_iter().for_each(|float| left.take(float));
                ours.extend(["i64", "i64", "double"].map(String::from));
            } else if back == Way::Address {
                ours.push("result".into());
            }
            for _ in 0..if many { 4 } else { 1 } {
                let way = argument(rules, &leaves, size, &mut left);
                let name = if way == Way::Address { "" } else { "coerce" };
                ours.extend(way.parameters(rules, size, align).iter().map(|ty| plain(ty, name, rules)));
            }
            assert_eq!(ours, theirs, "{target} {:?} {line}", leaves);

            if !many {
                let ty = before.split("local ").last().unwrap().replace("dso_", "");
                let ours = back.returned();
                let same = match &back {
                    // The struct itself, which LLVM takes apart in the same way.
                    Way::Registers(parts) if ty.contains('%') => rules != Rules::X86 && parts.iter().all(|part| part.float),
                    Way::Registers(parts) => {
                        let words: Vec<_> = split(ty.trim_matches(|c| "{} ".contains(c))).iter().flat_map(|ty| match ty.trim().strip_prefix("[2 x ") {
                            Some(_) => vec!["i64".to_string(); 2],
                            None => vec![plain(ty, "coerce", rules)],
                        }).collect();
                        let own: Vec<_> = split(ours.trim_matches(|c| "{} ".contains(c))).iter().map(|ty| plain(ty, "coerce", rules)).collect();
                        assert_eq!(parts.len(), own.len());
                        words == own
                    }
                    _ => ty.trim() == "void",
                };
                assert!(same, "{target} {leaves:?}: {ours} for {line}");
            }
            compared += 1;
        }
        assert_eq!(compared, structs.len() * 2, "{target}");
    }
}

/// Splits at commas that are not in brackets.
fn split(list: &str) -> Vec<&str> {
    let (mut found, mut start, mut depth) = (Vec::new(), 0, 0);
    for (i, c) in list.char_indices() {
        match c {
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' | '>' => depth -= 1,
            ',' if depth == 0 => {
                found.push(&list[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    found.push(&list[start..]);
    found
}
