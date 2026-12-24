//! The JSON formatter in examples/jsonfmt. `benchmarks/jsonfmt/check.py` compares it with other programs on many more texts.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn build(name: &str, flags: &[&str]) -> PathBuf {
    let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
    let output = amy.arg("build").args(flags).arg(root().join("examples/jsonfmt/main.amy")).arg("-o").arg(&program).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    program
}

fn run(mut command: Command, options: &[&str], text: &[u8]) -> Output {
    let mut child = command.args(options).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    std::thread::scope(|scope| {
        // It may stop reading, but not before all is there.
        scope.spawn(move || input.write_all(text).unwrap());
        child.wait_with_output().unwrap()
    })
}

const EXPANDED: &[&str] = &[];
const WIDTH: &[&str] = &["--width", "20"];
const BIOME: &[&str] = &["--biome", "20"];

/// Options, a text, and what it becomes.
const GOOD: &[(&[&str], &str, &str)] = &[
    (EXPANDED, " \r\n1\t", "1\n"),
    (EXPANDED, "[ ]", "[]\n"),
    (EXPANDED, r#"{"a":[1,{}, {"a":-0.50E+07}],"a" : "\u00E9\/"}"#, "{\n  \"a\": [\n    1,\n    {},\n    {\n      \"a\": -0.50E+07\n    }\n  ],\n  \"a\": \"\\u00E9\\/\"\n}\n"),
    // Lines that have what is expected in front of them, and then more or less.
    (EXPANDED, "[\n  1,\n  2,\n   3,\n 4,\n\n  5\n]", "[\n  1,\n  2,\n  3,\n  4,\n  5\n]\n"),
    (EXPANDED, "[\n\t[\n\t\t1\n\t]\n]", "[\n  [\n    1\n  ]\n]\n"),
    (WIDTH, r#"{"a":[1,2]}"#, "{ \"a\": [1, 2] }\n"),
    (WIDTH, "{\n\"a\":[1,2]}", "{\n  \"a\": [1, 2]\n}\n"),
    // Exactly as wide as the line, and one more.
    (WIDTH, r#"["12345678901234567"]"#, "[\n  \"12345678901234567\"\n]\n"),
    (WIDTH, r#"["1234567890123456"]"#, "[\"1234567890123456\"]\n"),
    // An empty array that does not fit any more.
    (WIDTH, r#"{"1234567890123456":[]}"#, "{\n  \"1234567890123456\": []\n}\n"),
    (WIDTH, "[1000,2000,3000,4000]", "[\n  1000, 2000, 3000,\n  4000\n]\n"),
    (WIDTH, "[1000,2000,3000,\"4\"]", "[\n  1000,\n  2000,\n  3000,\n  \"4\"\n]\n"),
    (WIDTH, "[1,\n\n2]", "[\n  1,\n\n  2\n]\n"),
    (WIDTH, "[[1,2],[3,4]]", "[\n  [1, 2],\n  [3, 4]\n]\n"),
    (BIOME, "[[1,2],[3,4]]", "[[1, 2], [3, 4]]\n"),
    // Two columns each, one for all, and a family that is one picture.
    (WIDTH, "[\"日本日本日本日本\"]", "[\"日本日本日本日本\"]\n"),
    (WIDTH, "[\"日本日本日本日本x\"]", "[\n  \"日本日本日本日本x\"\n]\n"),
    (WIDTH, "[\"👨\u{200d}👩\u{200d}👧12345678901234\"]", "[\"👨\u{200d}👩\u{200d}👧12345678901234\"]\n"),
    (BIOME, "[\"👨\u{200d}👩\u{200d}👧12345678901234\"]", "[\n  \"👨\u{200d}👩\u{200d}👧12345678901234\"\n]\n"),
];

const BAD: &[(&[u8], &str)] = &[
    (b"", "line 1, column 1: expected a value, found the end"),
    (b"[1,\n 2,]", "line 2, column 4: expected a value, found `]`"),
    (b"[1 2]", "line 1, column 4: expected `,` or `]`, found `2`"),
    (b"{\"a\":1,}", "line 1, column 8: expected a key in double quotes, found `}`"),
    (b"[01]", "line 1, column 3: expected `,` or `]`, found `1`"),
    (b"[1.]", "line 1, column 4: expected a digit, found `]`"),
    (b"[nul]", "line 1, column 2: expected a value, found `n`"),
    (b"[\"\\x\"]", "line 1, column 3: expected one of"),
    (b"[\"\n\"]", "line 1, column 3: expected `\"` at the end of a text, found byte 10"),
    (b"[] []", "line 1, column 4: expected nothing more, found `[`"),
    (b"[", "line 1, column 2: expected"),
    (b"\xef\xbb\xbf[]", "line 1, column 1: expected a value"),
];

fn check(start: &dyn Fn() -> Command) {
    for (options, text, expected) in GOOD {
        let output = run(start(), options, text.as_bytes());
        assert_eq!((String::from_utf8(output.stdout).unwrap().as_str(), output.status.code()), (*expected, Some(0)), "{options:?} {text}: {}", String::from_utf8_lossy(&output.stderr));
        let again = run(start(), options, expected.as_bytes());
        assert_eq!(String::from_utf8(again.stdout).unwrap(), *expected, "a second time");
    }
    for (text, message) in BAD {
        for options in [EXPANDED, WIDTH] {
            let output = run(start(), options, text);
            let error = String::from_utf8(output.stderr).unwrap();
            assert!(error.starts_with(&format!("standard input: {message}")), "{options:?} {:?}: {error}", String::from_utf8_lossy(text));
            assert_eq!((output.stdout.len(), output.status.code()), (0, Some(1)));
        }
    }
    // A character that is cut off after so many bytes, where the quote comes too early.
    for length in 0..40 {
        for (character, is_right) in [("é".as_bytes(), true), (b"\xc3", false), (b"\xe6\x97", false), (b"\xed\xa0\x80", false), (b"\xc0\xaf", false), (b"\xf4\x90\x80\x80", false), (b"\x80", false)] {
            let text = [b"\"", "a".repeat(length).as_bytes(), character, b"\""].concat();
            let output = run(start(), EXPANDED, &text);
            assert_eq!(output.status.success(), is_right, "{length} {character:?}");
        }
    }
}

#[test]
fn formats() {
    let program = build("jsonfmt", &[]);
    check(&|| Command::new(&program));
}

#[test]
fn formats_sanitized() {
    let program = build("jsonfmt-sanitized", &["--sanitize"]);
    check(&|| Command::new(&program));
}

/// From memory, where nothing is optimized and some of the library is replaced.
#[test]
fn formats_at_once() {
    let start = || {
        let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
        amy.env("XDG_CACHE_HOME", env!("CARGO_TARGET_TMPDIR")).arg("run").arg(root().join("examples/jsonfmt/main.amy"));
        amy
    };
    for (options, text, expected) in GOOD {
        let output = run(start(), options, text.as_bytes());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), *expected, "{options:?} {text}: {}", String::from_utf8_lossy(&output.stderr));
    }
}

/// Long enough for all processors to share the work, with commas and brackets inside of texts.
#[test]
fn formats_long_texts() {
    let program = build("jsonfmt-long", &[]);
    let entry = |i: usize| format!("{{\"id\":{i},\"text\":\"],{{\\\"[,{}\",\"list\":[{i},[]]}}", "é".repeat(i % 50));
    let text = format!("[{}]", (0..20_000).map(entry).collect::<Vec<_>>().join(","));
    let lines = |i: usize| format!("  {{\n    \"id\": {i},\n    \"text\": \"],{{\\\"[,{}\",\n    \"list\": [\n      {i},\n      []\n    ]\n  }}", "é".repeat(i % 50));
    let expected = format!("[\n{}\n]\n", (0..20_000).map(lines).collect::<Vec<_>>().join(",\n"));
    let output = run(Command::new(&program), EXPANDED, text.as_bytes());
    assert!(output.stdout == expected.as_bytes(), "{}", String::from_utf8_lossy(&output.stderr));
    // As much as before, so that a short text in the middle of a line is wrong.
    let damaged = text.replace("{\"id\":15000,", "{\"id\":1500x,");
    let column = damaged[..damaged.find("1500x").unwrap()].chars().count() + 5;
    let output = run(Command::new(&program), EXPANDED, damaged.as_bytes());
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.starts_with(&format!("standard input: line 1, column {column}: ")), "{error}, not {column}");
    assert!(output.stdout.is_empty());
}
