//! The parser in apps/jsparse. `benchmarks/jsparse/conform.py` compares it on all of Test262 and TypeScript's tests, and with
//! Oxc; the trees here are a few of those, chosen so that every field of every kind of node is in one of them.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Languages and goals, as `batch` numbers them.
const JS: u64 = 0;
const JSX: u64 = 1;
const TS: u64 = 2;
const TSX: u64 = 3;
const DECLARATIONS: u64 = 4;
const SCRIPT: u64 = 0;
const MODULE: u64 = 1;
const EITHER: u64 = 2;

struct Program { language: u64, goal: u64, form: &'static str, text: Vec<u8> }

fn program(language: u64, goal: u64, text: impl Into<Vec<u8>>) -> Program {
    Program { language, goal, form: if language >= TS { "ts" } else { "js" }, text: text.into() }
}

fn build(name: &str, flags: &[&str]) -> PathBuf {
    let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks/jsparse/batch.amy");
    let output = Command::new(env!("CARGO_BIN_EXE_amy")).arg("build").args(flags).arg(source).arg("-o").arg(&program).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    program
}

/// The JSON of each program, or its error: `place message`.
fn parse(batch: &Path, programs: &[Program]) -> Vec<Result<Vec<u8>, String>> {
    let mut all = Vec::new();
    for Program { language, goal, form, text } in programs {
        all.extend(format!("{language} {goal} {form} {}\n", text.len()).into_bytes());
        all.extend(text);
    }
    let file = batch.with_extension("texts");
    std::fs::write(&file, all).unwrap();
    let output = Command::new(batch).arg(&file).output().unwrap();
    let (mut rest, mut answers) = (&output.stdout[..], Vec::new());
    while let Some(end) = rest.iter().position(|b| *b == b'\n') {
        let line = String::from_utf8_lossy(&rest[..end]).into_owned();
        rest = &rest[end + 1..];
        answers.push(match line.split_once(' ').unwrap() {
            ("ok", size) => {
                let (json, more) = rest.split_at(size.parse().unwrap());
                rest = &more[1..];
                Ok(json.to_vec())
            }
            (_, error) => Err(error.to_string()),
        });
    }
    if answers.len() < programs.len() || !output.status.success() {
        let Program { language, goal, text, .. } = &programs[answers.len().min(programs.len() - 1)];
        let start = String::from_utf8_lossy(&text[..text.len().min(300)]);
        panic!("{} at language {language}, goal {goal}, {start:?}:\n{}", output.status, String::from_utf8_lossy(&output.stderr));
    }
    answers
}

/// The programs in trees.jsonl with their names and trees.
fn samples() -> Vec<(String, Program, Value)> {
    include_str!("jsparse/trees.jsonl").lines().map(|line| {
        let mut line: Value = serde_json::from_str(line).unwrap();
        let form = if line["form"] == "ts" { "ts" } else { "js" };
        let program = Program { form, ..program(line["language"].as_u64().unwrap(), line["goal"].as_u64().unwrap(), line["text"].as_str().unwrap()) };
        (line["name"].as_str().unwrap().to_string(), program, line["tree"].take())
    }).collect()
}

/// Where two trees differ first.
fn difference(have: &Value, want: &Value, path: &str) -> Option<String> {
    match (have, want) {
        (Value::Object(a), Value::Object(b)) => {
            let missing = a.keys().find(|key| !b.contains_key(*key)).map(|key| format!("{path}.{key} is too much"));
            missing.or_else(|| b.iter().find_map(|(key, value)| difference(a.get(key).unwrap_or(&Value::String("nothing".into())), value, &format!("{path}.{key}"))))
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a.iter().zip(b).enumerate().find_map(|(i, (a, b))| difference(a, b, &format!("{path}[{i}]"))),
        (Value::Number(a), Value::Number(b)) if a.as_f64() == b.as_f64() => None,
        _ => (have != want).then(|| format!("{path} is {have}, but should be {want}")),
    }
}

#[test]
fn trees() {
    let batch = build("jsparse", &[]);
    let (names, (programs, trees)): (Vec<_>, (Vec<_>, Vec<_>)) = samples().into_iter().map(|(name, program, tree)| (name, (program, tree))).unzip();
    let mut wrong = Vec::new();
    for ((name, tree), answer) in names.iter().zip(&trees).zip(parse(&batch, &programs)) {
        let found = match answer {
            Ok(json) => difference(&serde_json::from_slice(&json).unwrap(), tree, "tree"),
            Err(error) => Some(error),
        };
        wrong.extend(found.map(|found| format!("{name}: {found}")));
    }
    assert!(wrong.is_empty(), "{} of {}\n{}", wrong.len(), names.len(), wrong.join("\n"));
    // What `check` refuses in JavaScript has the same tree as in TypeScript.
    let text = "function f(this) {}";
    let same = parse(&batch, &[Program { form: "ts-parse", ..program(JS, EITHER, text) }, program(TS, EITHER, text)]);
    assert!(same[0].is_ok() && same[0] == same[1], "{same:?}");
}

/// Programs, and what is wrong where. Without a message, nothing is.
const PROGRAMS: &[(u64, u64, &str, &str)] = &[
    (JS, SCRIPT, "", ""),
    (JS, SCRIPT, "\u{feff}#!/bin/node\n", ""),
    (JS, SCRIPT, "let a = ;", "8 this is not expected here"),
    (JS, SCRIPT, "a b", "2 expected `;` or a new line"),
    (JS, SCRIPT, "f(1, 2", "6 expected `,` or `)`"),
    (JS, SCRIPT, "'a\nb'", "0 this string does not end"),
    (JS, SCRIPT, "`a${b", "5 expected `}`"),
    (JS, SCRIPT, "/* a", "0 this comment does not end"),
    (JS, SCRIPT, "a = /b", "4 this regular expression does not end"),
    (JS, SCRIPT, "/(?<a>b)(?<a>c)/", "8 another group has this name"),
    (JS, SCRIPT, "/a/gg", "4 this flag is there twice"),
    (JS, SCRIPT, "3in []", "1 a number cannot be right in front of a name"),
    (JS, SCRIPT, "1__0", "1 a separator has to be between two digits"),
    (JS, SCRIPT, "'\\u{110000}'", "1 this escape means nothing"),
    (JS, SCRIPT, "a ?? b || c", "5 put parentheses around one of them, since `??` is as strong as `||` and `&&`"),
    (JS, SCRIPT, "-a ** b", "3 put parentheses around what is in front of `**`"),
    (JS, SCRIPT, "({ a = 1 })", "3 only a pattern can have a default here"),
    (JS, SCRIPT, "({ a = 1 } = {})", ""),
    (JS, SCRIPT, "(a, b) = c", "0 nothing can be assigned to this"),
    (JS, SCRIPT, "a() = 1", ""),
    (JS, SCRIPT, "'use strict'; a() = 1", "14 nothing can be assigned to this"),
    (JS, SCRIPT, "class {}", "6 a class needs a name"),
    (JS, SCRIPT, "a = function ()", "15 expected `{`"),
    (JS, SCRIPT, "class A extends B { constructor() { new super() } }", "40 `super` itself cannot be made with `new`"),
    (JS, SCRIPT, "@a?.b class A {}", "1 put parentheses around this"),
    (JS, EITHER, "for await (const a of b); <!-- c", "26 this is not expected here"),
    (JS, SCRIPT, "() + 1", "3 expected `=>`"),
    (JS, SCRIPT, "a\n=> 1", "2 this is not expected here"),
    (JS, SCRIPT, "return 1", "0 `return` can only be in a function"),
    (JS, SCRIPT, "break", "0 `break` can only be in a loop or `switch`"),
    (JS, SCRIPT, "a: { continue a }", "14 this label is not that of a loop"),
    (JS, SCRIPT, "'use strict'; with (a) {}", "14 strict code cannot have `with`"),
    (JS, SCRIPT, "'use strict'; 010", "14 a number in strict code cannot start with 0"),
    (JS, SCRIPT, "'use strict'; delete a", "14 strict code cannot delete a variable"),
    (JS, SCRIPT, "class A { constructor() {} constructor() {} }", "27 a class has only one constructor"),
    (JS, SCRIPT, "class A { a() { this.#b } }", "21 no class around this has this name"),
    (JS, SCRIPT, "class A { constructor() { super() } }", "26 `super()` can only be in the constructor of a class that extends another"),
    (JS, SCRIPT, "function f() { new.target; super.a }", "27 `super` can only be in a method"),
    (JS, SCRIPT, "async () => { for await (const a in b); }", "37 expected `of`"),
    (JS, SCRIPT, "function* f(a = yield) {}", "16 parameters cannot wait for something"),
    (JS, SCRIPT, "function f(a, this) {}", "14 only TypeScript has `this` as a parameter"),
    (JS, SCRIPT, "a = { set b({ [this.c]: d }) {}, set e({ this: f }) {} }", ""),
    (JS, SCRIPT, "a = { get b({ [this.c]: d }) {} }", "11 a getter cannot have parameters"),
    (JS, SCRIPT, "import a from 'b'", "7 only a module can have this"),
    (JS, MODULE, "import a from 'b'; export { a as default }", ""),
    (JS, MODULE, "export { if }", "9 this can only be exported from another module"),
    (JS, MODULE, "await = 1", "6 this is not expected here"),
    (JS, EITHER, "await = 1", ""),
    (JS, EITHER, "await 1; export {}", ""),
    (JS, SCRIPT, "<a/>", "0 this is not expected here"),
    (JSX, SCRIPT, "<a></b>", "3 this closes another element"),
    (JSX, SCRIPT, "<a/><b/>", "7 this is not expected here"),
    (JSX, SCRIPT, "<a b=c/>", "5 expected a value"),
    (JS, SCRIPT, "let a: b", "5 expected `;` or a new line"),
    (TS, EITHER, "let a: = 1", "7 expected a type"),
    (TS, EITHER, "type A = { a: b", "15 expected `}`"),
    (TS, EITHER, "enum A { a b }", "11 expected `,` or `}`"),
    (TS, EITHER, "abstract class A { abstract a(): void {} }", "19 what is abstract has no body and no value"),
    (TS, EITHER, "a<b>>c; a<b>(c); a <!--b", ""),
    (TS, EITHER, "a + b as c * d", "11 put parentheses around what is in front of this"),
    (TS, EITHER, "<a>b = c", "0 nothing can be assigned to this"),
    (TS, EITHER, "type A = b | () => c", "14 expected a type"),
    (TS, EITHER, "interface A { [a: string, b: string]: c }", "26 there can only be one parameter here"),
    (TS, EITHER, "interface A { [a: string]: b; readonly c(): d }", "30 only a field can have this"),
    (TS, EITHER, "namespace A", "11 expected `{`"),
    (TS, EITHER, "namespace A { import a from 'b' }", "14 a namespace cannot import a module"),
    (TS, EITHER, "class A { readonly private a = 1 }", "19 this has to be in front of the other words"),
    (TS, EITHER, "class A { private\nb() {} static accessor c = 1 }", ""),
    (TS, EITHER, "class A { a(private b: c) {} }", "12 only the constructor of a class can have this"),
    (TS, EITHER, "class A { constructor(private readonly b?: c, d = 1) {} }", ""),
    (TS, EITHER, "class A { @b constructor() {} }", "10 a decorator cannot be here"),
    (TS, EITHER, "class A { abstract b(): void }", "10 only an abstract class can have this"),
    (TS, EITHER, "function f(a?: b, c: d) {}", "18 a parameter without `?` cannot be behind one with it"),
    (TS, EITHER, "function f(a = 1): void", "11 only a function with a body can have a default here"),
    (TS, EITHER, "enum A { [b] = 1 }", "10 the name in an enum cannot be worked out"),
    (TS, EITHER, "type A = [b?, c]", "14 what is always there has to be in front of what can be missing"),
    (TS, EITHER, "interface string {}", "10 this is the name of a type that exists already"),
    (TS, EITHER, "declare namespace A { b() }", "22 nothing is run here, so only declarations can be here"),
    (TS, EITHER, "declare function f() {}", "0 what is only declared cannot have a body"),
    (TS, EITHER, "declare const a = 1, b: c = 2", "28 what is only declared cannot have a value"),
    (DECLARATIONS, EITHER, "const a: 1", "0 this needs `declare` or `export` in front"),
    (TS, EITHER, "<T>(a: T) => a", ""),
    (TSX, EITHER, "<T>(a: T) => a", "11 write `{'>'}` for this"),
    (TSX, EITHER, "<T,>(a: T) => a", ""),
    (DECLARATIONS, EITHER, "declare const a: 1; export function f(): void", ""),
];

#[test]
fn errors() {
    let batch = build("jsparse-errors", &[]);
    let programs: Vec<_> = PROGRAMS.iter().map(|(language, goal, text, _)| program(*language, *goal, *text)).collect();
    let answers = parse(&batch, &programs).into_iter().map(|answer| answer.err().unwrap_or_default());
    let have: Vec<_> = PROGRAMS.iter().zip(answers).map(|((language, goal, text, _), answer)| (*language, *goal, *text, answer)).collect();
    let want: Vec<_> = PROGRAMS.iter().map(|(language, goal, text, error)| (*language, *goal, *text, error.to_string())).collect();
    assert_eq!(have, want);
}

/// What is missing at the end, or is no UTF-8, never makes it read or write anything that is not its own.
#[test]
fn damaged_programs() {
    let batch = build("jsparse-sanitized", &["--sanitize"]);
    let mut programs = Vec::new();
    for (_, whole, _) in samples() {
        for end in 0..whole.text.len() {
            programs.push(Program { form: whole.form, ..program(whole.language, whole.goal, &whole.text[..end]) });
            if end % 5 == 0 {
                let mut text = whole.text.clone();
                text[end] = [0xff, 0x80, 0xe2, 0][end / 5 % 4];
                programs.push(Program { form: whole.form, ..program(whole.language, whole.goal, text) });
            }
        }
    }
    parse(&batch, &programs);
}

/// What can contain itself: before, in the middle, behind.
const NESTED: &[(u64, &str, &str, &str)] = &[
    (JS, "(", "1", ")"), (JS, "[...", "a", "]"), (JS, "({a:", "1", "})"), (JS, "f(", "", ")"), (JS, "a[", "1", "]"), (JS, "`${", "1", "}`"),
    (JS, "- ", "1", ""), (JS, "a?", "1", ":1"), (JS, "a?1:", "1", ""), (JS, "a=>", "1", ""), (JS, "(a=", "1", ")=>1"), (JS, "a**", "1", ""),
    (JS, "{", "", "}"), (JS, "if(a);else ", ";", ""), (JS, "function f(){", "", "}"), (JS, "(class{a=", "1", "})"), (JS, "[", "a", "]=1"),
    (JS, "1+", "1", ""), (JS, "a.", "b", ""), (JS, "a||", "b", ""), (JS, "1,", "1", ""),
    (JSX, "<a>", "", "</a>"), (JSX, "<a b=", "<c/>", "/>"), (JSX, "<a>{", "1", "}</a>"),
    (TS, "a as (", "b", ")"), (TS, "a as A<", "b", ">"), (TS, "a as (b:", "c", ")=>d"), (TS, "a as {b:", "c", "}"), (TS, "<a>", "1", ""),
    (TS, "a as b extends c?d:", "e", ""), (TS, "namespace a{", "", "}"), (TS, "", "1", " as a"), (TS, "", "1", "!"),
];

/// Where the parser tries one meaning after the other, and what is inside has two again. Each time doubled the work once.
const GUESSES: &[&str] = &["(a=", "async(a=", "<T>(a=", "async<T>(a=", "a<{[", "a<(b=", "a?(b=", "(a):b=>"];

/// Parts of parts of parts, so deep that the stack would not do, are an error, and what is merely long is none.
#[test]
fn deep_programs() {
    let batch = build("jsparse-deep", &[]);
    let nested = |depth: usize| NESTED.iter().map(|(language, before, middle, behind)| {
        // Only the first `as` needs something in front of it.
        let inner = before.strip_prefix("a as ").unwrap_or(before);
        program(*language, EITHER, [*before, &inner.repeat(depth - 1), middle, &behind.repeat(depth)].concat())
    }).collect::<Vec<_>>();
    for (answer, form) in parse(&batch, &nested(150)).iter().zip(NESTED) {
        assert!(answer.is_ok(), "{form:?}: {answer:?}");
    }
    for (answer, form) in parse(&batch, &nested(100_000)).iter().zip(NESTED) {
        assert!(answer.as_ref().map_or_else(|error| error.ends_with("this is nested too deeply"), |json| json.len() > 1_000_000), "{form:?}: {:?}", answer.as_ref().err());
    }
    let start = std::time::Instant::now();
    parse(&batch, &GUESSES.iter().map(|part| program(TS, EITHER, part.repeat(200))).collect::<Vec<_>>());
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

/// The program in the README imports the parser as others do.
#[test]
fn readme() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("jsparse-readme");
    std::fs::create_dir_all(&folder).unwrap();
    let _ = std::os::unix::fs::symlink(root.join("apps/jsparse"), folder.join("jsparse"));
    let text = std::fs::read_to_string(root.join("apps/jsparse/README.md")).unwrap();
    let file = folder.join("sum.ts");
    std::fs::write(&file, "a + b").unwrap();
    for (block, expected) in text.split("```ts\n").skip(1).zip(["add\n", "6\n"]) {
        let program = folder.join("example.amy");
        std::fs::write(&program, block.split("```").next().unwrap()).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_amy")).arg("run").arg(program).arg(&file).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected, "{}", String::from_utf8_lossy(&output.stderr));
    }
}
