//! The JSON formatter in apps/jsonfmt. `benchmarks/jsonfmt/check.py` compares it with other programs on many more texts.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn build(name: &str, flags: &[&str]) -> PathBuf {
    let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
    let output = amy.arg("build").args(flags).arg(root().join("apps/jsonfmt/main.amy")).arg("-o").arg(&program).output().unwrap();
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
        amy.env("XDG_CACHE_HOME", env!("CARGO_TARGET_TMPDIR")).arg("run").arg(root().join("apps/jsonfmt/main.amy"));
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

/// Files that are changed in place, by several threads.
fn check_write(name: &str, flags: &[&str]) {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    let program = build(name, flags);
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-files"));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("folder")).unwrap();
    let put = |file: &str, text: &str| std::fs::write(folder.join(file), text).unwrap();
    let get = |file: &str| std::fs::read_to_string(folder.join(file)).unwrap();
    // In some containers, it is a matter of luck whether the race detector can start: see `threads.rs`.
    let output = |command: &mut Command| loop {
        let output = command.current_dir(&folder).output().unwrap();
        if !String::from_utf8_lossy(&output.stderr).contains("incompatible memory layout") {
            return output;
        }
    };
    let write = |files: &[&str]| {
        let output = output(Command::new(&program).args(["--width", "20", "--write"]).args(files));
        assert!(output.stdout.is_empty());
        (output.status.code(), String::from_utf8(output.stderr).unwrap())
    };

    // What is wrong with some of them comes in their order, and the others are formatted.
    let names: Vec<String> = (0..200).map(|i| format!("{i}.json")).collect();
    for (i, name) in names.iter().enumerate() {
        put(name, &format!("[{i}{}2]", if i % 50 == 7 { ",," } else { "," }));
    }
    let mut files: Vec<&str> = names.iter().map(String::as_str).collect();
    files.extend(["none.json", "folder"]);
    let wrong: String = [7, 57, 107, 157].map(|i| format!("{i}.json: line 1, column {}: expected a value, found `,`\n", i.to_string().len() + 3)).concat();
    assert_eq!(write(&files), (Some(1), format!("{wrong}cannot open none.json: No such file or directory\ncannot open folder: Is a directory\n")));
    for (i, name) in names.iter().enumerate() {
        assert_eq!(get(name), if i % 50 == 7 { format!("[{i},,2]") } else { format!("[{i}, 2]\n") });
    }

    // It stays the same file, and is not touched if nothing changes.
    put("real.json", "[1,2]");
    std::fs::set_permissions(folder.join("real.json"), std::fs::Permissions::from_mode(0o640)).unwrap();
    symlink("real.json", folder.join("link.json")).unwrap();
    let before = std::fs::metadata(folder.join("real.json")).unwrap();
    assert_eq!(write(&["link.json"]), (Some(0), String::new()));
    let after = std::fs::metadata(folder.join("real.json")).unwrap();
    assert_eq!((get("real.json").as_str(), after.ino(), after.mode()), ("[1, 2]\n", before.ino(), before.mode()));
    assert!(folder.join("link.json").is_symlink());
    let old = std::time::SystemTime::UNIX_EPOCH;
    std::fs::File::options().write(true).open(folder.join("real.json")).unwrap().set_modified(old).unwrap();
    assert_eq!(write(&["real.json"]).0, Some(0));
    assert_eq!(std::fs::metadata(folder.join("real.json")).unwrap().modified().unwrap(), old);

    // The same file several times, once shorter than before and once with a text that several threads share.
    let entries = |space: &str| (0..150_000).map(|i| format!("{{{space}\"id\":{space}{i}{space}}}")).collect::<Vec<_>>();
    let long = format!("[\n  {}\n]\n", entries(" ").join(",\n  "));
    for _ in 0..3 {
        put("short.json", &format!("[1,{}2]", " ".repeat(100_000)));
        put("long.json", &format!("[{}]", entries("").join(",")));
        assert_eq!(write(&["long.json", "short.json", "./short.json", "long.json", "short.json", "./long.json"]), (Some(0), String::new()));
        assert_eq!(get("short.json"), "[1, 2]\n");
        assert!(get("long.json") == long);
    }

    // Nothing can be written after so many bytes, as on a full disk. Either way, the text from before is still there.
    let longer = format!("[{}1]", "[1],".repeat(4000));
    let shorter = format!("[{}1]", "[1],     ".repeat(4000));
    for text in [longer, shorter] {
        put("full.json", &text);
        let mut limited = Command::new("sh");
        limited.args(["-c", "trap '' XFSZ; ulimit -f 8; exec \"$0\" --width 20 --write full.json"]).arg(&program);
        let output = output(&mut limited);
        assert_eq!((output.status.code(), String::from_utf8_lossy(&output.stderr).as_ref()), (Some(1), "cannot write full.json: File too large\n"));
        assert!(get("full.json") == text);
    }

    // Without `--write`, it takes one file, and with it at least one.
    for arguments in [&["real.json", "link.json"][..], &["--write"]] {
        let output = output(Command::new(&program).args(arguments));
        assert!(output.status.code() == Some(2) && output.stderr.starts_with(b"usage: "));
    }
}

#[test]
fn writes_files() {
    check_write("jsonfmt-write", &[]);
}

#[test]
fn writes_files_sanitized() {
    check_write("jsonfmt-write-sanitized", &["--sanitize"]);
}

#[test]
fn writes_files_without_races() {
    check_write("jsonfmt-write-races", &["--sanitize=thread"]);
}
