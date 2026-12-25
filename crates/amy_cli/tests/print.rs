//! What a program prints is collected before it is written. None of it may get lost or come too late.
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn amy(name: &str, code: &str) -> Command {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("print_{name}.amy"));
    std::fs::write(&path, code).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_amy"));
    command.env("XDG_CACHE_HOME", env!("CARGO_TARGET_TMPDIR")).arg("run").arg(path);
    command
}

/// However a program ends, everything comes out, in order. Some of it is longer than what is collected at a time.
#[test]
fn writes_everything_before_the_end() {
    let print = "const long = \"x\".repeat(100000)
        for (let i = 0; i < 20000; i++) { print(`line ${i}`); if (i % 7000 == 0) print(long) }\n";
    let mut expected = String::new();
    for i in 0..20000 {
        expected += &format!("line {i}\n");
        if i % 7000 == 0 {
            expected += &("x".repeat(100000) + "\n");
        }
    }
    let ends = [
        ("return", "", 0),
        ("quit", "import { quit } from \"process\"\nquit(3)", 3),
        ("throw", "throw new Error(\"stop\")", 1),
        ("panic", "panic(\"stop\")", 101),
        ("bounds", "const xs = [1]\nprint(xs[long.length])", 101),
    ];
    std::thread::scope(|scope| {
        for (name, end, status) in ends {
            let expected = &expected;
            scope.spawn(move || {
                let (import, end) = end.split_once('\n').filter(|(first, _)| first.starts_with("import")).unwrap_or(("", end));
                let output = amy(name, &format!("{import}\n{print}{end}\n")).output().unwrap();
                assert_eq!(output.status.code(), Some(status), "{name}: {}", String::from_utf8_lossy(&output.stderr));
                assert!(output.stdout == expected.as_bytes(), "{name}: wrong output");
            });
        }
    });
}

/// Standard output cannot be written to here, as on a full disk. Whoever uses it must not believe that all is there.
#[test]
fn says_that_output_is_lost() {
    let lost = "error cannot write to standard output\n";
    std::thread::scope(|scope| {
        for (name, code, message, status) in [
            ("end", "print(1)", lost, 101),
            ("long_line", "print(\"x\".repeat(100000))\nprintError(\"not here\")", lost, 101),
            ("many_lines", "for (let i = 0; i < 100000; i++) print(i)\nprintError(\"not here\")", lost, 101),
            ("quit", "import { quit } from \"process\"\nprint(1)\nquit(0)", lost, 101),
            // These are more important.
            ("error", "print(1)\nprintError(\"broken\")", &format!("broken\n{lost}"), 101),
            ("panic", "print(1)\npanic(\"broken\")", "error broken\n", 101),
            ("nothing", "const x = 1", "", 0),
        ] {
            let message = message.to_string();
            scope.spawn(move || {
                let output = amy(&format!("lost_{name}"), code).stdout(std::fs::File::open("/dev/null").unwrap()).output().unwrap();
                let error = String::from_utf8(output.stderr).unwrap();
                assert_eq!(output.status.code(), Some(status), "{name}: {error}");
                assert!(error.starts_with(&message) && !error.contains("not here"), "{name}: {error}");
            });
        }
    });
}

/// Another program may only go on after it has read what was printed.
#[test]
fn writes_before_it_waits() {
    let code = "import { readFile } from \"fs\"
        print(\"your name?\")
        const name = try readFile(\"/dev/stdin\")
        print(`hello ${name}`)\n";
    let mut child = amy("waits", code).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut question = String::new();
    out.read_line(&mut question).unwrap();
    assert_eq!(question, "your name?\n");
    child.stdin.take().unwrap().write_all(b"Ann").unwrap();
    let mut rest = String::new();
    out.read_to_string(&mut rest).unwrap();
    assert_eq!(rest, "hello Ann\n");
    assert!(child.wait().unwrap().success());
}

/// The same for each way in which threads and tasks wait. These programs never end by themselves.
#[test]
fn writes_before_threads_wait() {
    let ways = [
        ("sleep", "print(\"here\")\ntry sleep(1000000)"),
        ("receive", "let lines = new Channel<string>(1)\nconst out = lines.sender()\nprint(\"here\")\ntry lines.receive()\ntry out.send(\"\")"),
        ("join", "const task = try group.task(() => { try sleep(1000000); return 1 })\nprint(\"here\")\nprint(try task.join())"),
        ("group", "try group.task(() => { try sleep(1000000) })\nprint(\"here\")"),
        ("task", "try group.task(() => { try sleep(20); print(\"here\"); try sleep(1000000) })\ntry sleep(1000000)"),
        ("thread", "try group.thread(() => { try sleep(20); print(\"here\") })\ntry sleep(1000000)"),
        ("run", "group.run(() => { let i = 0; while (i < 100000000) i++; print(\"here\"); return i })\ntry sleep(1000000)"),
    ];
    std::thread::scope(|scope| {
        for (name, way) in ways {
            scope.spawn(move || {
                let code = format!("import {{ Channel }} from \"channels\"\nimport {{ Group, sleep }} from \"tasks\"\nconst group = new Group()\n{way}\n");
                let mut child = amy(&format!("waits_{name}"), &code).stdout(Stdio::piped()).spawn().unwrap();
                let (said, hear) = std::sync::mpsc::channel();
                let mut output = BufReader::new(child.stdout.take().unwrap());
                std::thread::spawn(move || {
                    let mut line = String::new();
                    output.read_line(&mut line).unwrap();
                    said.send(line)
                });
                let line = hear.recv_timeout(std::time::Duration::from_secs(60));
                child.kill().unwrap();
                child.wait().unwrap();
                assert_eq!(line.as_deref(), Ok("here\n"), "{name}");
            });
        }
    });
}

/// Errors go somewhere else, and after what was printed before them.
#[test]
fn writes_errors_in_order() {
    let mut command = amy("errors", "print(1)\nprintError(`${2} is wrong`)\nprint(3)\n");
    let output = command.output().unwrap();
    assert_eq!((&output.stdout[..], &output.stderr[..]), (&b"1\n3\n"[..], &b"2 is wrong\n"[..]));
    // Both into one file, as a terminal shows them.
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("print_errors.txt");
    let file = std::fs::File::create(&path).unwrap();
    assert!(command.stdout(file.try_clone().unwrap()).stderr(file).status().unwrap().success());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "1\n2 is wrong\n3\n");
}

/// Input arrives whole from a pipe and from a file whose beginning another program has read. Output has what was printed
/// before in front of it, and says at once if it cannot be written.
#[test]
fn copies_input_to_output() {
    let code = "import { readInput, writeOutput } from \"fs\"
        print(\"before\")
        const text = try readInput()
        try { try writeOutput(text) } catch (e) { printError(e.code); throw e }
        print(\"after\")\n";
    let text = "zeile ü\n".repeat(30000) + "no line break";
    let expected = format!("before\n{text}after\n");
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("print_input.txt");
    std::fs::write(&path, format!("skipped{text}")).unwrap();
    let mut file = std::fs::File::open(&path).unwrap();
    file.read_exact(&mut [0; 7]).unwrap();
    let output = amy("from_file", code).stdin(file).output().unwrap();
    assert!(output.stdout == expected.as_bytes(), "{}", String::from_utf8_lossy(&output.stderr));

    let mut child = amy("from_pipe", code).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    let sent = text.clone();
    let writer = std::thread::spawn(move || input.write_all(sent.as_bytes()).unwrap());
    assert!(child.wait_with_output().unwrap().stdout == expected.as_bytes());
    writer.join().unwrap();

    if cfg!(target_os = "linux") {
        let full = std::fs::File::options().write(true).open("/dev/full").unwrap();
        let output = amy("to_full", &code.replace("print(\"before\")", "")).stdin(Stdio::null()).stdout(full).output().unwrap();
        // There was nothing to write.
        assert!(output.stderr.starts_with(b"error cannot write"), "{}", String::from_utf8_lossy(&output.stderr));
        let full = std::fs::File::options().write(true).open("/dev/full").unwrap();
        let output = amy("to_full_text", code).stdin(std::fs::File::open(&path).unwrap()).stdout(full).output().unwrap();
        assert!(output.stderr.starts_with(b"ENOSPC\n"), "{}", String::from_utf8_lossy(&output.stderr));
    }
}

#[test]
fn reads_empty_input() {
    let code = "import { readInput, writeOutput } from \"fs\"\ntry writeOutput(try readInput())\nprint(7)";
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("print_empty_input.txt");
    std::fs::write(&path, "abc").unwrap();
    for offset in [3, 10] {
        let mut file = std::fs::File::open(&path).unwrap();
        file.seek(SeekFrom::Start(offset)).unwrap();
        let output = amy("empty_input_file", code).stdin(file).output().unwrap();
        assert!(output.status.success() && output.stderr.is_empty());
        assert_eq!(output.stdout, b"7\n");
    }
    let output = amy("empty_input_pipe", code).stdin(Stdio::piped()).output().unwrap();
    assert!(output.status.success() && output.stderr.is_empty());
    assert_eq!(output.stdout, b"7\n");
}
