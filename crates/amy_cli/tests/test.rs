//! `amy test`: what it runs, what it says, and that nothing passes that did not.
use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const IMPORT: &str = "import { test } from \"test\"\n";

/// A folder with tests, and a cache of its own next to it.
struct Project {
    folder: PathBuf,
    cache: PathBuf,
}

struct Ran {
    out: String,
    err: String,
    status: Option<i32>,
}

impl Project {
    fn new(name: &str) -> Project {
        let around = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("amy-test-{name}"));
        let _ = fs::remove_dir_all(&around);
        let (folder, cache) = (around.join("a project"), around.join("cache"));
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(&cache).unwrap();
        Project { folder, cache }
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// A file with these tests in it.
    fn tests(&self, name: &str, tests: &str) {
        self.write(name, &(IMPORT.to_string() + tests));
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_amy"));
        command.args(args).current_dir(&self.folder).env("XDG_CACHE_HOME", &self.cache).stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[&str]) -> Ran {
        ran(&mut self.command(args))
    }

    /// A command to use instead of clang.
    fn clang(&self, script: &str) -> PathBuf {
        let clang = self.cache.join("clang");
        fs::write(&clang, format!("#!/bin/sh\n{script}")).unwrap();
        fs::set_permissions(&clang, Permissions::from_mode(0o755)).unwrap();
        clang
    }
}

fn ran(command: &mut Command) -> Ran {
    let output = command.output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    let out = text(output.stdout);
    // The one thing that differs between runs is how long they take.
    let words: Vec<&str> = out.trim_end_matches('\n').rsplitn(3, ' ').collect();
    let out = match words[..] {
        ["ms" | "s", number, rest] if number.parse::<f64>().is_ok() => format!("{rest} TIME\n"),
        _ => out,
    };
    Ran { out, err: text(output.stderr), status: output.status.code() }
}

fn has(ran: &Ran, wanted: &[&str]) {
    for text in wanted {
        assert!(ran.out.contains(text) || ran.err.contains(text), "no `{text}` in:\n{}\n{}", ran.out, ran.err);
    }
}

/// The example of the README, and what the README says it prints.
#[test]
fn the_first_example() {
    let readme = include_str!("../../../README.md");
    let example = readme.split("```ts\n").find(|block| block.starts_with(IMPORT)).expect("the README has tests").split("```").next().unwrap();
    let project = Project::new("example");
    project.write("math.test.amy", example);
    for args in [&["test"][..], &["test", "math.test.amy"], &["test", "./math.test.amy"], &["test", "--sanitize"]] {
        let ran = project.run(args);
        assert_eq!((&*ran.out, &*ran.err, ran.status), ("  ✔ adds two numbers\n  ✔ keeps the sign\n\n  2 passed   2 total   TIME\n", "", Some(0)), "{args:?}");
    }
    project.write("math.test.amy", &example.replace("add(2, 3), 5", "add(2, 3), 6"));
    let ran = project.run(&["test"]);
    let expected = "  ✖ adds two numbers
    math.test.amy:6:3
    t.is(add(2, 3), 6)

    Expected   6
    Actual     5

  ✔ keeps the sign

  1 passed   1 failed   2 total   TIME\n";
    assert_eq!((&*ran.out, &*ran.err, ran.status), (expected, "", Some(1)));
    let shown = expected.replace("TIME", "7 ms");
    assert!(readme.contains(shown.trim_end()), "the README shows something else than\n{shown}");
}

/// The files of the README that it says are in `shop`.
#[test]
fn the_second_example() {
    let readme = include_str!("../../../README.md");
    let project = Project::new("second_example");
    for name in ["shop/cart.amy", "shop/cart.test.amy"] {
        let (_, after) = readme.split_once(&format!("n `{name}`:\n\n```ts\n")).expect("the README has it");
        project.write(name, after.split("```").next().unwrap());
    }
    for path in ["shop", "shop/cart.test.amy"] {
        let ran = project.run(&["test", path]);
        let expected = "  ✔ gives change\n  ✔ refuses a wallet that is too thin\n\n  2 passed   2 total   TIME\n";
        assert_eq!((&*ran.out, &*ran.err, ran.status), (expected, "", Some(0)), "{path}");
    }
}

#[test]
fn finds_tests() {
    let project = Project::new("finds");
    let passes = |name: &str| project.tests(name, &format!("test(\"in {name}\", t => t.ok(true))"));
    for name in ["b.test.amy", "a folder/deeper/a test.test.amy", "a.test.amy", "b/c.test.amy"] {
        passes(name);
    }
    // None of these may run.
    for name in ["test.amy", "plain.amy", "test/test.amy", "x.test.amy.bak", ".hidden.test.amy", ".git/x.test.amy", "target/x.test.amy", "b/node_modules/x.test.amy"] {
        project.write(name, "panic(\"this ran by accident\")");
    }
    symlink(&project.folder, project.folder.join("b/around")).unwrap();
    symlink(project.folder.join("b"), project.folder.join("folder.test.amy")).unwrap();
    let ran = project.run(&["test"]);
    let line = |name: &str| format!("  ✔ {name} › in {name}\n");
    let expected = ["a folder/deeper/a test.test.amy", "a.test.amy", "b/c.test.amy", "b.test.amy"].map(line).concat();
    assert_eq!((ran.out, &*ran.err, ran.status), (format!("{expected}\n  4 passed   4 total   TIME\n"), "", Some(0)));

    let ran = project.run(&["test", "b"]);
    assert_eq!((&*ran.out, ran.status), ("  ✔ in b/c.test.amy\n\n  1 passed   1 total   TIME\n", Some(0)));
    // A file that is asked for can have any name.
    passes("checks.amy");
    assert_eq!(project.run(&["test", "checks.amy"]).status, Some(0));
}

#[test]
fn refuses_what_it_cannot_test() {
    let project = Project::new("refuses");
    project.write("notes.txt", "");
    fs::create_dir(project.folder.join("empty")).unwrap();
    for (args, message) in [
        (&["test", "missing.test.amy"][..], "cannot test missing.test.amy"),
        (&["test", "notes.txt"], "neither a folder nor an Amy file"),
        (&["test", "empty"], "there are no tests in empty"),
        (&["test", "--watch"], "usage:"),
        (&["test", "a", "b"], "usage:"),
    ] {
        let ran = project.run(args);
        assert_eq!((&*ran.out, ran.status), ("", Some(2)), "{args:?}");
        has(&ran, &[message]);
    }
    project.write("none.test.amy", "print(1)");
    let ran = project.run(&["test"]);
    assert_eq!((&*ran.out, ran.status), ("1\n  ✖ none.test.amy\n    It has no tests\n\n  0 passed   1 file without tests   0 total   TIME\n", Some(2)));
    // Next to others, a file whose tests were all lost is a mistake.
    project.tests("some.test.amy", "test(\"one\", t => t.ok(true))");
    assert_eq!(project.run(&["test"]).status, Some(1));
}

#[test]
fn never_leaves_out_what_is_broken() {
    let project = Project::new("broken");
    project.tests("a.test.amy", "test(\"first\", t => t.ok(true))");
    project.tests("b.test.amy", "test(\"types\", t => {\n  t.is(1, \"1\")\n})");
    project.tests("c.test.amy", "import { helper } from \"./missing\"\ntest(\"imports\", t => t.ok(true))");
    symlink("nowhere", project.folder.join("d.test.amy")).unwrap();
    project.tests("e.test.amy", "test(\"last\", t => t.ok(true))");
    let ran = project.run(&["test"]);
    has(&ran, &["✔ a.test.amy › first", "✔ e.test.amy › last", "  2 passed   3 files not compiled   2 total"]);
    has(&ran, &["error expected integer, found string\n  b.test.amy:3:11\n", "error cannot read ./missing.amy: No such file or directory (os error 2)\n  c.test.amy:2:1\n", "error cannot read d.test.amy: No such file or directory (os error 2)\n\n"]);
    assert_eq!(ran.status, Some(1));

    // A folder that cannot be read could have tests in it. Whoever may read everything cannot check this.
    let closed = project.folder.join("closed");
    fs::create_dir(&closed).unwrap();
    fs::set_permissions(&closed, Permissions::from_mode(0o000)).unwrap();
    let readable = fs::read_dir(&closed).is_ok();
    let ran = project.run(&["test"]);
    fs::set_permissions(&closed, Permissions::from_mode(0o755)).unwrap();
    assert!(readable || ran.err.contains("error cannot read closed: Permission denied"), "{}", ran.err);
}

#[test]
fn reports_failures_and_goes_on() {
    let project = Project::new("failures");
    project.write("helper.amy", "import { Test } from \"test\"\nexport function positive(t: Test, n: i64) {\n  t.ok(n > 0)\n}\n");
    project.tests(
        "a.test.amy",
        r#"import { positive } from "./helper"
import { readFile } from "fs"
function next(mut n: i64): i64 { n += 1; return n }
function pairs(count: i64): string { let text = ""; for (let i = 0; i < count; i++) text += "ab"; return text }
let calls = 0
test("fails", t => { t.is(next(mut calls), next(mut calls)) })
test("evaluated once and in order", t => { t.is(calls, 2) })
test("texts from two places", t => { t.is(pairs(2), "abab"); t.is(pairs(0), "") })
test("text", t => { t.is("say \"hi\"\n", "") })
test("bool", t => { t.is(1 > 2, true) })
test("a helper", t => { positive(t, -1) })
test("nothing", t => {})
test("error", t => { t.is(try readFile("missing.txt"), "") })
test("handled error", t => { t.is(try readFile("missing.txt") catch "none", "none") })
test("the same name", t => t.ok(true))
test("the same name", t => t.ok(false))
test("many", t => { for (let i = 0; i < 1000; i++) t.is(i, -1) })
test("long", t => { t.is(pairs(5000) + "x", pairs(5000) + "y") })
test("late", t => t.ok(true))
"#,
    );
    let ran = project.run(&["test"]);
    let block = |name: &str, place: &str, code: &str, expected: &str, actual: &str| {
        format!("  ✖ {name}\n    {place}\n    {code}\n\n    Expected   {expected}\n    Actual     {actual}\n\n")
    };
    has(&ran, &[
        &block("fails", "a.test.amy:7:22", "t.is(next(mut calls), next(mut calls))", "2", "1"),
        &block("text", "a.test.amy:10:21", "t.is(\"say \\\"hi\\\"\\n\", \"\")", "\"\"", "\"say \\\"hi\\\"\\n\""),
        &block("bool", "a.test.amy:11:21", "t.is(1 > 2, true)", "true", "false"),
        &block("a helper", "helper.amy:3:3", "t.ok(n > 0)", "true", "false"),
        "  ✖ nothing\n    a.test.amy:13:1\n    It checked nothing\n\n",
        "  ✖ error\n    a.test.amy:14:1\n    An error left the test: cannot open missing.txt: No such file or directory\n\n",
        &block("the same name", "a.test.amy:17:28", "t.ok(false)", "true", "false"),
        "    and 995 more\n\n",
        "ababy\" (10001 bytes)\n",
        "ababx\" (10001 bytes)\n",
        "  5 passed   9 failed   14 total   TIME\n",
    ]);
    assert_eq!((&*ran.err, ran.status), ("", Some(1)));
    assert!(ran.out.len() < 4000, "too long:\n{}", ran.out);
}

/// Whatever ends the program, its tests do not pass, and other files still run.
#[test]
fn survives_what_ends_a_program() {
    let project = Project::new("ends");
    let late = "\ntest(\"late\", t => t.ok(true))\n";
    for (name, source, status) in [
        ("a quit", "import { quit } from \"process\"\ntest(\"ends\", t => { t.ok(true); quit(0) })", "exit status: 0"),
        ("b panic", "const xs = [1]\ntest(\"ends\", t => { t.is(xs[xs.length], 1) })", "exit status: 101"),
        ("c overflow", "function deep(n: i64): i64 { return n == 0 ? 0 : deep(n + 1) + deep(n + 2) }\ntest(\"ends\", t => { t.is(deep(1), 0) })", "exit status: 101"),
        ("d top level", "test(\"works\", t => t.ok(true))\nthrow new Error(\"no more\")", "exit status: 1"),
        ("e quit between", "import { quit } from \"process\"\ntest(\"works\", t => t.ok(true))\nif (1 > 0) quit(0)", "exit status: 0"),
    ] {
        project.tests(&format!("{name}.test.amy"), &(source.to_string() + late));
        let ran = project.run(&["test", &format!("{name}.test.amy")]);
        has(&ran, &["1 file incomplete", &format!("  ✖ {name}.test.amy\n    The rest of the file did not run, {status}")]);
        assert!(!ran.out.contains("late") && !ran.out.contains("✔ ends"), "{}", ran.out);
        assert_eq!(ran.status, Some(1), "{name}");
    }
    // These end when their variables are freed, after the last test. That must not be blamed on the next file.
    for (name, status) in [("f after", 3), ("f fine", 0)] {
        let source = format!("import {{ quit }} from \"process\"\nstruct Last {{\n  x: i64\n  mut drop() {{ quit({status}) }}\n}}\nconst last: Last = {{ x: 1 }}\ntest(\"done\", t => t.is(last.x, 1))");
        project.tests(&format!("{name}.test.amy"), &source);
    }
    project.tests("g last.test.amy", "test(\"last\", t => t.ok(true))");
    let ran = project.run(&["test"]);
    has(&ran, &["✔ g last.test.amy › last", "  ✖ f after.test.amy\n    Its program failed after the last test, exit status: 3\n", "✔ f fine.test.amy › done", "  5 passed   3 failed   6 files incomplete   8 total", "error Index 1 is outside an array of length 1\n  b panic.test.amy:3:26\n  3 │ test(\"ends\", t => { t.is(xs[xs.length], 1) })\n    │                          ^^^^^^^^^^^^^\n\n  at arrow function  b panic.test.amy:3:26\n  at main            b panic.test.amy:3:1\n"]);
    assert_eq!(ran.status, Some(1));
}

/// Nothing that a program prints is lost or taken for a result, and it stays in order.
#[test]
fn keeps_what_programs_print() {
    let project = Project::new("prints");
    // Messages start with this byte, and go on with a number that only this run knows.
    project.tests(
        "a.test.amy",
        "extern function write(file: i32, bytes: Ptr<u8>, size: i64): i64
test(\"fakes\", t => { print(\"\x1eC\"); printError(\"\x1e0123456789abcdefT1:x\"); t.ok(false) })
test(\"no line\", t => { t.ok(true); const text = [104 as u8, 105]; unsafe { write(2, __address(text[0]), 2) } })
test(\"fails after that\", t => t.ok(false))",
    );
    let ran = project.run(&["test"]);
    has(&ran, &["\x1eC\n\x1e0123456789abcdefT1:x\n  ✖ fakes\n", "\n\nhi\n  ✔ no line\n  ✖ fails after that\n", "  1 passed   2 failed   3 total"]);
    assert_eq!(ran.status, Some(1));
}

#[test]
fn says_little_when_all_is_well() {
    let project = Project::new("compact");
    let loops = |count: usize| format!("for (let i = 0; i < {count}; i++) test(`number ${{i}}`, t => {{ t.ok(i != 500) }})");
    project.tests("a.test.amy", &loops(20));
    assert_eq!(project.run(&["test"]).out.lines().count(), 22);
    project.tests("a.test.amy", &loops(400));
    assert_eq!(project.run(&["test"]).out, "  400 passed   400 total   TIME\n");
    project.tests("a.test.amy", &loops(1000));
    let ran = project.run(&["test"]);
    has(&ran, &["  ✖ number 500\n", "  999 passed   1 failed   1000 total   TIME\n"]);
    assert!(ran.out.lines().count() < 12, "{}", ran.out);
}

/// Colors only go to a terminal that wants them, and nothing in a test can send its own.
#[test]
fn colors() {
    let project = Project::new("colors");
    project.tests("a.test.amy", "test(\"red \x1b[31m\", t => { t.is(\"\x1b[2J\", \"\") })\ntest(\"fine\", t => t.ok(true))");
    // `script` gives it a terminal.
    let terminal = |variables: &[(&str, &str)]| {
        let amy = env!("CARGO_BIN_EXE_amy");
        let mut script = Command::new("script");
        script.arg("-q").current_dir(&project.folder).stdin(Stdio::null());
        if cfg!(target_os = "macos") { script.args(["/dev/null", amy, "test"]) } else { script.args(["-ec", &format!("'{amy}' test"), "/dev/null"]) };
        script.env_remove("NO_COLOR").env("TERM", "xterm").envs(variables.iter().copied());
        String::from_utf8(script.output().unwrap().stdout).unwrap().replace("\r\n", "\n")
    };
    let colored = terminal(&[]);
    for text in [
        "  \x1b[31m✖\x1b[0m \x1b[1mred \\u{1b}[31m\x1b[0m\n",
        "    \x1b[2ma.test.amy:2:26\x1b[0m\n    t.is(\"\\u{1b}[2J\", \"\")\n",
        "    Actual     \"\\u{1b}[2J\"\n",
        "  \x1b[32m✔\x1b[0m fine\n",
        "  \x1b[32m1 passed\x1b[0m   \x1b[31m1 failed\x1b[0m   2 total   \x1b[2m",
    ] {
        assert!(colored.contains(text), "no {text:?} in {colored:?}");
    }
    assert!(terminal(&[("NO_COLOR", "")]).contains("\x1b[32m"), "an empty NO_COLOR means nothing");
    for plain in [terminal(&[("NO_COLOR", "1")]), terminal(&[("TERM", "dumb")]), project.run(&["test"]).out] {
        assert!(!plain.contains('\x1b') && plain.contains("Expected   \"\"\n") && plain.contains("  ✔ fine\n"), "{plain:?}");
    }
}

/// Every run is about the files as they are now, and leaves nothing behind.
#[test]
fn sees_every_change() {
    let project = Project::new("changes");
    let passed = |count: usize| (format!("  {count} passed   {count} total   TIME\n"), Some(0));
    let run = || { let ran = project.run(&["test"]); (ran.out, ran.status) };
    let compact = "for (let i = 0; i < 21; i++) test(\"more\", t => t.ok(true))\n";
    project.write("shared.amy", "export function one(): i64 { return 1 }");
    project.tests("a.test.amy", &(compact.to_string() + "import { one } from \"./shared\"\ntest(\"one\", t => t.is(one(), 1))"));
    project.tests("b.test.amy", "import { one } from \"./shared\"\ntest(\"two\", t => t.is(one() + 1, 2))");
    project.tests("c.test.amy", "import { readFile } from \"fs\"\ntest(\"outside\", t => t.is(try readFile(\"input.txt\"), \"yes\"))");
    project.write("input.txt", "yes");
    assert_eq!(run(), passed(24));
    assert_eq!(run(), passed(24));
    project.write("input.txt", "no");
    let (out, status) = run();
    assert!(out.contains("Actual     \"no\"") && status == Some(1), "an old result: {out}");
    project.write("input.txt", "yes");

    project.tests("b.test.amy", "import { one } from \"./shared\"\ntest(\"two\", t => t.is(one() + 2, 3))");
    assert_eq!(run(), passed(24));
    project.write("shared.amy", "export function one(): i64 { return 2 }");
    let (out, status) = run();
    assert!(out.contains("2 failed") && status == Some(1), "{out}");
    project.write("shared.amy", "export function one(): i64 { return 1 }");
    project.tests("b.test.amy", "test(\"two\", t => t.ok(true))\ntest(\"three\", t => t.ok(true))");
    assert_eq!(run(), passed(25));
    fs::remove_file(project.folder.join("b.test.amy")).unwrap();
    assert_eq!(run(), passed(23));
    assert_eq!(fs::read_dir(&project.cache).unwrap().count(), 0, "it wrote something");
}

/// Files that are compiled together mean the same as if each was a program of its own.
#[test]
fn files_do_not_see_each_other() {
    let project = Project::new("together");
    project.write("shared.amy", "export function next(mut n: i64): i64 { n += 1; return n }\nexport struct Thing { x: i64 }");
    for i in 0..30 {
        project.tests(&format!("many/{i:02}.test.amy"), &format!(
            "import {{ next, Thing }} from \"../shared\"\nlet total = 1\nexport function value(): i64 {{ return {i} }}\nextend Thing {{ own(): i64 {{ return this.x + {i} }} }}
            test(\"own things\", t => {{ t.is(next(mut total), 2); t.is(value(), {i}); const thing: Thing = {{ x: 5 }}; t.is(thing.own(), {}) }})", i + 5,
        ));
    }
    assert_eq!(project.run(&["test"]).out, "  30 passed   30 total   TIME\n");
    // Those with a mistake do not keep the others from running.
    project.tests("many/12.test.amy", "test(\"wrong\", t => t.is(total, 1))");
    project.tests("many/imports.test.amy", "import { value } from \"./07.test\"\ntest(\"other\", t => t.is(value(), 7))");
    let ran = project.run(&["test"]);
    has(&ran, &["  29 passed   2 files not compiled   29 total   TIME\n", "error `total` is not defined\n  many/12.test.amy:2:", "error only the file being run can have"]);
    assert_eq!((ran.err.matches("error ").count(), ran.status), (2, Some(1)), "{}", ran.err);
}

/// If tests take a while, those that only calculate run next to others. Nothing shows it, whatever ends a file or fills the log,
/// and files that could disturb each other still run one after another, here with a function that they import and keep.
#[test]
fn files_that_run_next_to_others_stay_in_order() {
    let project = Project::new("beside");
    project.write("store.amy", "import { readFile, writeFile } from \"fs\"
export struct Store {
  save: (text: string, wait: () => bool) => bool
}
export function open(): Store {
  return { save: (text, wait) => {
    try writeFile(\"shared.txt\", text) catch print(\"cannot write\")
    return wait() && (try readFile(\"shared.txt\") catch \"\") == text
  } }
}");
    let mut wanted = String::new();
    for i in 0..48 {
        let (test, last) = match i % 8 {
            0 | 4 => (format!("const store = open()\ntest(\"alone\", t => t.ok(store.save(\"{i}\", () => work({i}))))"), ""),
            1 if i > 40 => ("test(\"ends\", t => t.is([1][work(1) ? 1 : 0], 1))".into(), "incomplete"),
            2 if i > 40 => ("import { quit } from \"process\"\nif (work(1)) quit(0)".into(), "incomplete"),
            3 if i < 20 => ("test(\"much\", t => { for (let i = 0; i < 20000; i++) print(`${i} is a line of which there are many`); t.ok(true) })".into(), ""),
            _ => (format!("test(\"calculates\", t => t.ok(work({i})))"), ""),
        };
        let import = if i % 4 == 0 { "import { open } from \"./store\"\n" } else { "" };
        project.tests(&format!("{i:02}.test.amy"), &format!("{import}function work(n: i64): bool {{ let s = n; for (let i = 0; i < 1000000; i++) s = s * 31 + (s >> 7) + i; return s != 0 }}\nprint(\"start {i}\")\n{test}\nprint(\"end {i}\")"));
        wanted += &format!("start {i}\n{}\n", if last.is_empty() { format!("end {i}") } else { format!("  ✖ {i:02}.test.amy") });
    }
    let ran = project.run(&["test"]);
    let lines = ran.out.lines().filter(|line| ["start", "end", "  ✖ 4"].iter().any(|start| line.starts_with(start)) && !line.contains('›'));
    assert_eq!(lines.map(|line| line.to_string() + "\n").collect::<String>(), wanted);
    has(&ran, &["  46 passed   1 failed   2 files incomplete   47 total   TIME\n"]);
    let alone = project.run(&["test", "--one-by-one"]);
    assert!((alone.out, alone.err, alone.status) == (ran.out, ran.err, ran.status), "it prints something else one by one");
}

/// Whatever ends a file that runs next to others, such as a system without memory: alone, it passes.
#[test]
fn a_file_that_only_fails_next_to_others_passes() {
    let project = Project::new("killed");
    // On a crowded computer, only a lot to read gets a helper. The block at the end keeps each file in one piece.
    let much = "// something to read\n".repeat(8000);
    for name in ["a", "b"] {
        project.tests(&format!("{name}.test.amy"), &format!("{much}test(\"calculates\", t => {{ let s = 1; for (let i = 0; i < 400000000; i++) s = s * 31 + (s >> 7) + i; t.ok(s != 0) }})\n{{ }}"));
    }
    // The first process runs `a`, and its helper `b`, which it has to be doing when it is killed. On a busy computer it needs longer
    // to begin, and on a fast one `b` is over after a second, so this tries several times. If it had not begun, or was over, all passes
    // without a word. `b` cannot say that it has begun: whatever others could notice never runs next to them.
    let killed_after = |time: u64| {
        let mut running = project.command(&["test"]).stdout(Stdio::piped()).spawn().unwrap();
        let helper = loop {
            let children = Command::new("pgrep").args(["-P", &running.id().to_string()]).output().unwrap();
            if let Some(helper) = String::from_utf8(children.stdout).unwrap().lines().nth(1) {
                break helper.to_string();
            }
            // On a busy computer, all of it can be over before `pgrep` has looked.
            if let Some(status) = running.try_wait().unwrap() {
                assert!(status.success());
                return false;
            }
        };
        std::thread::sleep(Duration::from_millis(time));
        Command::new("kill").args(["-9", &helper]).output().unwrap();
        let output = running.wait_with_output().unwrap();
        let out = String::from_utf8(output.stdout).unwrap();
        assert!(output.status.success() && out.contains("\n  2 passed   2 total"), "{out}");
        out.contains("b.test.amy\n    It failed next to other files, but passes alone")
    };
    assert!([100, 300, 600, 100, 300, 600].into_iter().any(killed_after), "nothing says that a file failed");
}

/// Several threads compile a big file, each a part of it. Nobody can tell. A block at the end keeps the same file in one piece.
#[test]
fn big_files_run_in_order() {
    let project = Project::new("big");
    let start = r#"import { quit } from "process"
struct Loud {
  name: string
  mut drop() { print(`drop ${this.name}`) }
}
function make(name: string): Loud { print(`make ${name}`); return { name } }
function spend(own loud: Loud) { print(`spend ${loud.name}`) }
function fails(n: i64): i64 { if (n > 3) throw new Error(`${n} is too much`); return n }
"#;
    let values = "const seed = [1, 2].length\nconst names = [\"ann\", `bob ${seed}`]\nconst first = make(\"first\")\nconst last: Loud = make(names[1])\nconst maybe: string | null = names.length > 1 ? \"yes\" : null\n";
    let uses = |i: usize| format!("test(\"number {i}\", t => {{\n  print(`in {i} ${{first.name}} ${{last.name}} ${{maybe ?? \"no\"}}`)\n  t.is(seed * {i}, {})\n  t.is(names[{i} % 2].length, {})\n}})\n", 2 * i, [3, 5][i % 2]);
    let many: String = (0..90).map(uses).collect();
    // Comments count as well, so all of these are cut into parts.
    let size = "// something to read\n".repeat(5000);
    let check = |name: &str, code: &str, wanted: &[&str], status: i32| {
        let [whole, parts] = ["\n{ }\n", "\n"].map(|end| {
            project.write("big.test.amy", &format!("{IMPORT}{start}{code}{size}{end}"));
            let ran = project.run(&["test", "big.test.amy"]);
            (ran.out, ran.err, ran.status)
        });
        assert_eq!(whole, parts, "{name}");
        has(&Ran { out: parts.0, err: parts.1, status: parts.2 }, wanted);
        assert_eq!(parts.2, Some(status), "{name}");
    };
    check("values", &format!("{values}{many}"), &["make first\nmake bob 2\nin 0 first bob 2 yes\n", "in 89 first bob 2 yes\n", "drop bob 2\ndrop first\n", "  90 passed   90 total"], 0);
    let kept = "const kept: Loud = { name: \"kept\" }\nconst all: Loud[] = [{ name: \"one\" }]\n";
    check("constants with a drop", &format!("{values}{kept}{many}"), &["in 89 first bob 2 yes\n", "drop one\ndrop kept\n", "  90 passed   90 total"], 0);
    check("nothing shared", &many.replace("${first.name} ${last.name} ${maybe ?? \"no\"}", "").replace("seed", "2").replace("names", "[\"ann\", \"bob 2\"]"), &["  90 passed   90 total"], 0);
    check("a failure", &format!("{values}{many}{}{many}", "test(\"wrong\", t => t.is(seed, 3))\n"), &["  180 passed   1 failed   181 total", "Expected   3\n    Actual     2\n"], 1);
    check("the end", &format!("{values}{many}test(\"ends\", t => quit(0))\n{many}"), &["1 file incomplete", "in 89 "], 1);
    check("a panic", &format!("{values}{many}test(\"ends\", t => t.is(names[seed], \"\"))\n{many}"), &["1 file incomplete", "Index 2 is outside an array of length 2"], 1);
    check("changes", &format!("let sum = 0\nfunction add(mut sum: i64): i64 {{ sum += 1; return sum }}\n{}", (1..200).map(|i| format!("test(\"{i}\", t => t.is(add(mut sum), {i}))\n")).collect::<String>()), &["  199 passed   199 total"], 0);
    check("later values", &format!("{values}{many}const later = make(\"later\")\n{}", many.replace("first", "later")), &["in 89 first bob 2 yes\n", "make later\nin 0 later "], 0);
    check("moved", &format!("{values}{}spend(first)\n", many.replace("${first.name}", "")), &["spend first\ndrop first\n"], 0);
    check("moved too early", &format!("{values}spend(first)\n{many}"), &["  1 file not compiled   0 total", "first"], 1);
    check("mistakes", &format!("{values}{many}test(\"wrong\", t => t.is(seed, \"\"))\n{many}test(\"other\", t => t.is(nothing, 1))\n"), &["  1 file not compiled   0 total", "error expected i64, found string"], 1);
    check("no tests", &format!("{values}{}", "print(names[0])\n".repeat(50)), &["It has no tests", "ann\nann\n"], 2);
    // An error at the top level ends the file. What was made before it is only freed if the file is in one piece.
    project.write("big.test.amy", &format!("{IMPORT}{start}{many}try fails(seed)\ntry fails(5)\n{many}{size}").replace("${first.name} ${last.name} ${maybe ?? \"no\"}", "").replace("seed", "2").replace("names", "[\"ann\", \"bob 2\"]"));
    let ran = project.run(&["test"]);
    has(&ran, &["error 5 is too much", "  90 passed   1 file incomplete   90 total"]);
}

/// With memory checks, tests are programs that clang makes.
#[test]
fn survives_interrupted_and_simultaneous_builds() {
    let project = Project::new("interrupted");
    project.tests("a.test.amy", "test(\"one\", t => t.ok(true))");
    // Writes half of its output and is stopped.
    let clang = project.clang("for last; do :; done\necho half > \"$last\"\nkill -9 $$\n");
    let ran_ = ran(project.command(&["test", "--sanitize"]).env("AMY_CLANG", &clang));
    assert_eq!(ran_.status, Some(1));
    has(&ran_, &["1 file not compiled", "error clang could not compile the generated code"]);
    assert_eq!(project.run(&["test", "--sanitize"]).status, Some(0));

    for name in ["b", "c", "d"] {
        project.tests(&format!("{name}.test.amy"), "test(\"one\", t => t.ok(true))");
    }
    let start = || project.command(&["test", "--sanitize"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    for child in [start(), start(), start()] {
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    }
}

/// Tests with memory checks, and other programs without anything of the tests.
#[test]
fn stays_out_of_other_programs() {
    let project = Project::new("others");
    project.tests("a.test.amy", "test(\"one\", t => t.ok(true))");
    let ran = project.run(&["run", "a.test.amy"]);
    assert_eq!((&*ran.out, ran.status), ("", Some(101)));
    has(&ran, &["run them with `amy test`"]);
    // Neither has what talks to `amy test`.
    project.write("plain.amy", "print(\"plain\")");
    for file in ["a.test.amy", "plain.amy"] {
        let ran = project.run(&["ir", file]);
        assert!(ran.status == Some(0) && !ran.out.contains("AMY_TEST"), "{}", ran.err);
    }

    project.tests(
        "leak.test.amy",
        "extern function malloc(size: i64): Ptr<u8>\ntest(\"leaks\", t => { unsafe { t.ok(malloc(100) != null) } })",
    );
    assert_eq!(project.run(&["test", "leak.test.amy"]).status, Some(0));
    let ran = project.run(&["test", "--sanitize"]);
    has(&ran, &["✔ a.test.amy › one", "error some memory was not freed", "  ✖ leak.test.amy\n    Its program failed after the last test, exit status: 101\n", "2 passed   1 file incomplete"]);
    assert_eq!(ran.status, Some(1));
}

/// Both ways of running count the same, name the line that was one too many, and are content once it is gone.
#[test]
fn budgets_count_what_work_needs() {
    let project = Project::new("budgets");
    let library = "export function add(mut list: i64[], n: i64) {
  list.clear()
  list.push(n)
}

export function chain(depth: i64): Node | null {
  if (depth == 0) return null
  return { next: chain(depth - 1) }
}

export struct Node { next: Node | null }
";
    let tests = "import { test } from \"test\"
import { add, chain } from \"./work\"

test(\"reuses\", t => {
  let list: i64[] = []
  t.within({ allocations: 0, copies: 0 }, () => add(mut list, 1))
})

test(\"at the limit\", t => {
  t.within({ allocations: 3 }, () => { chain(3) })
})

test(\"one over\", t => {
  t.within({ allocations: 3 }, () => { chain(4) })
})

test(\"a text behind another\", t => {
  let text = \"x\".repeat(1000)
  text.clear()
  t.within({ allocations: 0, copies: 0 }, () => {
    text += `number ${text.length} of ${\"a list\"}`
    text = text + \", and \" + 2 + \" others\"
    text = `${text} of ${text.length}, `
  })
  let texts = [text]
  t.within({ allocations: 0, copies: 0 }, () => {
    texts[0] = texts[0] + \"and one\"
    texts[texts.length - 1] = `${texts[texts.length - 1]}${1.5} of ${texts.length}`
  })
  const found = new Map<string, string>()
  found.set(\"a\", texts.pop() ?? \"\")
  t.within({ allocations: 0, copies: 0 }, () => {
    found.set(\"a\", (found.get(\"a\") ?? \"\") + \", \" + found.size)
    found.set(\"a\", `${found.get(\"a\") ?? \"\"}, and ${1.5}`)
  })
})

test(\"counts without a list\", t => {
  const list = [1, 2, 3]
  t.within({ allocations: 0, copies: 0 }, () => { list.filter(x => x > 1).length })
  t.within({ allocations: 0, copies: 0 }, () => {
    const pairs = [[1, 2], [3, 4]]
    t.is(pairs[list.length - 2][0], 3)
  })
  const row = \"a part with more than 23 bytes;b\".repeat(9)
  t.within({ allocations: 0, copies: 0 }, () => {
    let size = row.split(\";\").length + row.split(\";\")[1].length
    for (const part of row.split(\";\")) size += part.trim().length
    t.is(size, 320)
  })
})
";
    project.write("work.test.amy", tests);
    project.write("work.amy", library);
    // Without a budget, nothing is there to count.
    for (tests, counts) in [(tests.to_string(), true), (tests.replace("t.within({ allocations: 3 }, ", "call(").replace("t.within({ allocations: 0, copies: 0 }, ", "call(") + "function call(work: () => void) { work() }\n", false)] {
        project.write("other.test.amy", &tests);
        let ir = project.run(&["ir", "other.test.amy"]);
        assert_eq!((ir.status, ir.out.contains("@amy.spent")), (Some(0), counts), "{}", ir.err);
    }
    fs::remove_file(project.folder.join("other.test.amy")).unwrap();
    let over = "  ✖ one over
    work.test.amy:14:3
    t.within({ allocations: 3 }, () => { chain(4) })

    Expected   at most 3 allocations
    Actual     4 allocations
    Exceeded   work.amy:8:10 in chain\n\n";
    let injected = "    Expected   no allocations
    Actual     1 allocation
    Exceeded   work.amy:3:17 in add

    work.test.amy:6:3
    t.within({ allocations: 0, copies: 0 }, () => add(mut list, 1))

    Expected   no copies
    Actual     1 copy
    Exceeded   work.amy:3:17 in add\n\n";
    for args in [&["test"][..], &["test", "--sanitize"]] {
        project.write("work.amy", library);
        let ran = project.run(args);
        assert_eq!((ran.out, &*ran.err, ran.status), (format!("  ✔ reuses\n  ✔ at the limit\n{over}  ✔ a text behind another\n  ✔ counts without a list\n\n  4 passed   1 failed   5 total   TIME\n"), "", Some(1)), "{args:?}");
        project.write("work.amy", &library.replace("push(n)", "push(n + \"a text that is too long to be stored in place\".clone().length)"));
        let ran = project.run(args);
        assert!(ran.out.contains(injected) && ran.status == Some(1), "{args:?}\n{}", ran.out);
    }
}

/// What the documentation says about memory: in place, borrowed, or only the result.
#[test]
fn the_library_allocates_at_most_the_result() {
    let project = Project::new("budget_library");
    project.tests(
        "a.test.amy",
        "const long = \"a text that is too long to be stored in place, \".repeat(3)
let words = [\"b\".repeat(30), \"a\", \"c\".repeat(40)]
test(\"nothing\", t => t.within({ allocations: 0 }, () => {
  t.ok(long.lastIndexOf(\"place\") == 134 && long.slice(100).length == 41)
  for (const c of long.characters()) if (c == \"é\") t.ok(false)
  t.is((-1234.565).toFixed(2), \"-1234.57\"); t.is((255).toString(16), \"ff\")
  words.keep(word => word != \"a\"); words.reverse(); words.insert(1, words.remove(0)); words.truncate(5)
}))
test(\"one\", t => {
  t.within({ allocations: 1 }, () => long.replace(\"text\", \"line of text\").length)
  t.within({ allocations: 1 }, () => long.padStart(200, \"-\").length)
  t.within({ allocations: 1 }, () => long.toUpperCase().length)
  t.within({ allocations: 1 }, () => (0.1).toFixed(50).length)
  t.within({ allocations: 1 }, () => [1, 2].concat([3, 4, 5]).length)
})",
    );
    let ran = project.run(&["test"]);
    assert_eq!((ran.out, ran.status), ("  ✔ nothing\n  ✔ one\n\n  2 passed   2 total   TIME\n".into(), Some(0)));
}

/// A borrowed value that may be missing is passed on as it is, so showing it makes nothing but the text.
#[test]
fn showing_what_is_borrowed_and_may_be_missing_allocates_nothing() {
    let project = Project::new("budget_borrowed");
    project.tests(
        "a.test.amy",
        "test(\"shows\", t => {\n  const lists = [[1, 2], [3]]\n  let out = \"x\".repeat(100)\n  out.clear()\n  t.within({ allocations: 0 }, () => {\n    out.clear()\n    lists.at(0).format(mut out)\n    lists.at(5).format(mut out)\n  })\n  t.is(out, \"[1, 2]null\")\n})\n",
    );
    let ran = project.run(&["test"]);
    assert_eq!(ran.status, Some(0), "{}{}", ran.out, ran.err);
}

/// What the compiler makes cheaper by itself. Each line had more allocations or copies before.
#[test]
fn what_costs_no_memory_stays_so() {
    let project = Project::new("budget_wins");
    project.tests(
        "a.test.amy",
        "struct Person { name: string, age: i64 }
function word(i: i64): string { return \"a text that needs memory of its own\".slice(i, 35).clone() }
test(\"a chain is one loop\", t => {
  const xs = [1, 2, 3, 4]
  t.within({ allocations: 0 }, () => { t.is(xs.map(x => x * 2).filter(x => x > 2).reduce((sum, x) => sum + x, 0), 18) })
})
test(\"a short array that is only read is on the stack\", t => {
  t.within({ allocations: 0 }, () => { let sum = 0; for (let i = 0; i < 9; i++) for (const x of [i, i * 2, 7]) sum += x; t.is(sum, 171) })
})
test(\"the last use of a text moves it\", t => {
  let names: string[] = Array.withRoom(1)
  t.within({ allocations: 1, copies: 1 }, () => { names.clear(); const person: Person = { name: word(0), age: 1 }; names.push(person.name) })
  t.is(names.length, 1)
})
struct Page { text: string | null }
function add(own text: string, i: i64): string { return i == 5 ? text : `${text}${i} ` }
test(\"a text that is extended by its last use grows in place\", t => {
  const words: string[] = []
  for (let i = 0; i < 1000; i++) words.push(\"word\")
  const page: Page = { text: null }
  t.within({ allocations: 12, copies: 1 }, () => { t.is(words.reduce((out, w) => out + w + \" \", \"\").length, 5000) })
  t.within({ allocations: 12, copies: 1 }, () => { page.text = null; for (const w of words) page.text = (page.text ?? \"\") + w + \" \"; t.is((page.text ?? \"\").length, 5000) })
  t.within({ allocations: 12, copies: 1 }, () => { let out = \"\"; for (let i = 0; i < 1000; i++) out = add(out, i); t.is(out.length, 3888) })
})
function behind(text: string, start: string): string { let rest = text; while (rest.startsWith(start)) rest = rest.slice(start.length, rest.length); return rest }
test(\"a text that gets shorter is not copied\", t => {
  const text = word(0)
  t.within({ allocations: 0, copies: 0 }, () => { let n = 0; let rest = text; while (rest.length > 0) { rest = rest.slice(1, rest.length); n += 1 } t.is(n, 35) })
  t.within({ allocations: 1, copies: 1 }, () => { let rest = word(0); while (rest.length > 30) rest = rest.slice(1, rest.length); t.is(rest.length, 30) })
  t.within({ allocations: 1, copies: 1 }, () => { t.is(behind(text, \"a \").length, 33) })
})
test(\"a small map that becomes empty keeps its memory\", t => {
  const map = new Map<i64, i64>()
  const use = () => { for (let i = 0; i < 20; i++) map.set(i, i); map.clear(); map.set(1, 1); map.delete(1) }
  use()
  t.within({ allocations: 0 }, use)
})
interface Titled { title(): string }
struct Doc { text: string, hint: string | null
  source(): string { return this.text }
  title(): string { return this.hint ?? this.source() }
}
function lengthOf<T extends Titled>(it: T): i64 { return it.title().length }
test(\"a method that returns a text lends it to who only looks at it\", t => {
  const doc: Doc = { text: word(0), hint: null }
  t.within({ allocations: 0, copies: 0 }, () => { const text = doc.source(); t.is(text.length + lengthOf(doc), 70) })
  t.within({ allocations: 1, copies: 1 }, () => { let text = doc.title(); t.is(text.length, 35) })
})
struct File { name: string, folder: string | null }
test(\"a text is compared with one that can be null where both are\", t => {
  const files: File[] = [{ name: word(0), folder: word(0) }, { name: word(1), folder: null }]
  t.within({ allocations: 0, copies: 0 }, () => { let n = 0; for (const file of files) if (file.folder == file.name || file.name != file.folder) n += 1; t.is(n, 2) })
})
",
    );
    let ran = project.run(&["test"]);
    assert_eq!(ran.status, Some(0), "{}{}", ran.out, ran.err);
}

/// What a function changes around a text is no reason to copy the text. If it changes the text itself, that is one.
#[test]
fn a_text_stays_where_it_is_while_functions_change_what_is_around_it() {
    let project = Project::new("spared_texts");
    project.tests(
        "a.test.amy",
        "import { Test } from \"test\"
struct Place { column: i64
  mut next() { this.column += 1 }
}
struct Lexer { text: string, place: Place, words: string[], at: i64
  mut skip() { this.at += 1; this.place.next() }
  mut skipTo(end: i64) { if (this.at < end) this.skipFrom(end) }
  mut skipFrom(end: i64) { this.skip(); this.skipTo(end) }
  mut named(): i64 { const text = this.text; while (text[this.at] != \" \") this.skip(); return text.length }
  mut taken(): i64 { const { text, words } = this; const word = words[0]; this.skipTo(6); return text.length + word.length }
  mut part(): i64 { const word = this.text.slice(this.at, this.text.length); this.skipTo(6); return word.length }
  mut inside(): i64 { const text = this.text; twice(() => this.skip()); return text.length }
  mut given(): i64 { return this.skipIn(this.text) }
  mut skipIn(text: string): i64 { while (text[this.at] != \" \") this.skip(); return text.length }
  mut cleared(): i64 { const text = this.text; this.clear(); return text.length }
  mut clear() { this.text = \"\" }
}
function twice(work: () => void) { work(); work() }
function lexer(): Lexer {
  return { text: \"a-word that is followed by others\".clone(), place: { column: 1 }, words: [\"a word that does not fit in place\".clone()], at: 0 }
}
function check(t: Test, work: (mut lexer: Lexer) => i64) {
  let used = lexer()
  t.within({ allocations: 0, copies: 0 }, () => { work(mut used) }, 0)
}
test(\"named\", t => check(t, lexer => lexer.named()))
test(\"taken\", t => check(t, lexer => lexer.taken()))
test(\"part\", t => check(t, lexer => lexer.part()))
test(\"inside\", t => check(t, lexer => lexer.inside()))
test(\"given\", t => check(t, lexer => lexer.given()))
test(\"cleared\", t => check(t, lexer => lexer.cleared()))
",
    );
    let ran = project.run(&["test"]);
    has(&ran, &["✔ named", "✔ taken", "✔ part", "✔ inside", "✔ given", "✖ cleared", "Exceeded   a.test.amy:16:37 in Lexer.cleared"]);
}

#[test]
fn budgets_count_in_all_threads_until_the_work_ends() {
    let project = Project::new("budget_threads");
    project.tests(
        "a.test.amy",
        "import { Group } from \"tasks\"
function lists(count: i64) { for (let i = 0; i < count; i++) { const list: i64[] = []; list.push(i) } }
function label(n: i64): string { return `an order with a rather long name ${n}` }
const name = \"a name that is too long to be stored in place\"
function constant(): string { return `an order with a rather long name ${name}` }
function fails(n: i64) throws { if (n > 0) throw new Error(\"stop\") }

// Three tasks need 600, so the group has started all of them by then, and only a task can be the one that needs too much.
test(\"threads\", t => {
  t.within({ allocations: 700 }, () => {
    const group = new Group()
    for (let i = 0; i < 4; i++) group.run(i => lists(200), i)
  })
})
test(\"error\", t => { try t.within({ allocations: 0 }, () => { try fails(1) }) })
test(\"after the error\", t => {
  lists(5)
  t.within({ allocations: 5 }, () => lists(5))
})
test(\"no limit\", t => { t.within({}, () => lists(5)) })
// The fixed part alone does not fit in place, so the number has to be thought of from the start.
test(\"a long text\", t => { t.within({ allocations: 1 }, () => { label(12345) }) })
// What is known while compiling needs no memory at all.
test(\"constants\", t => { t.within({ allocations: 0 }, () => { constant() }) })
test(\"inside\", t => { t.within({ copies: 0 }, () => t.within({ copies: 0 }, () => {})) })
",
    );
    let ran = project.run(&["test"]);
    has(&ran, &["Exceeded   a.test.amy:3:88 in lists", "An error left the test: stop", "✔ after the error", "✔ a long text", "✔ constants", "It checked nothing", "this work is part of other work that has a budget"]);
    assert_eq!(ran.status, Some(1));
    // A task needs some memory itself, and how much depends on what others have given back.
    let made = ran.out.split("Actual     ").nth(1).and_then(|rest| rest.split(' ').next()?.parse().ok());
    assert!(made.is_some_and(|made: u32| (800..900).contains(&made)), "{}", ran.out);
}

/// The body of a test is only called by the library, and what it starts counts all the same.
#[test]
fn threads_of_a_test_can_print() {
    let project = Project::new("printing_threads");
    project.tests(
        "a.test.amy",
        "import { Group } from \"tasks\"
function many() { for (let i = 0; i < 20000; i++) print(\"abcdefghij\") }

test(\"prints\", t => {
  {
    const group = new Group()
    for (let i = 0; i < 8; i++) group.thread(i => many(), i)
  }
  t.ok(true)
})
",
    );
    let ran = project.run(&["test"]);
    assert_eq!((ran.out.lines().filter(|line| *line == "abcdefghij").count(), ran.status), (160_000, Some(0)));
}
