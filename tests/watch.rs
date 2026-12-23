//! `amy watch` runs a program again when one of its files changes, and leaves nothing running.
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(60);

fn signal(process: &str, signal: &str) -> bool {
    Command::new("kill").args([signal, process]).stderr(Stdio::null()).status().unwrap().success()
}

/// Every line that arrives at `from`, as it does.
fn lines(from: impl Read + Send + 'static) -> mpsc::Receiver<String> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || BufReader::new(from).lines().map_while(Result::ok).try_for_each(|line| send.send(line)));
    receive
}

#[test]
fn runs_again_after_every_change() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("watch-test");
    fs::create_dir_all(&folder).unwrap();
    let (main, word) = (folder.join("main.amy"), folder.join("word.amy"));
    // Says who it is and then waits to be stopped.
    let program = "import { word } from \"./word\";
extern function getpid(): i32;
extern function sleep(seconds: i32): i32;
unsafe { print(`${word()} ${getpid()}`); sleep(1000); }\n";
    fs::write(&main, program).unwrap();
    let say = |text: &str| format!("export function word(): string {{ return \"{text}\".clone(); }}\n");
    fs::write(&word, say("one")).unwrap();

    let mut command = Command::new(env!("CARGO_BIN_EXE_amy"));
    command.env("XDG_CACHE_HOME", &folder).arg("watch").arg(&main).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut amy = command.spawn().unwrap();
    let (output, errors) = (lines(amy.stdout.take().unwrap()), lines(amy.stderr.take().unwrap()));
    let expect = |text: &str| {
        let line = output.recv_timeout(PATIENCE).unwrap_or_else(|_| panic!("the program never said {text}"));
        let (said, id) = line.split_once(' ').unwrap();
        assert_eq!(said, text);
        id.to_string()
    };
    let expect_error = |text: &str| while !errors.recv_timeout(PATIENCE).expect(text).contains(text) {};

    let first = expect("one");
    fs::write(&word, say("two")).unwrap();
    let second = expect("two");
    assert!(!signal(&first, "-0"), "the program from before the change is still running");

    // It outlives mistakes, also a missing file, and editors that replace a file instead of writing to it.
    fs::write(&word, "export function word(").unwrap();
    expect_error("word.amy:1");
    assert!(!signal(&second, "-0"), "the program from before the mistake is still running");
    fs::remove_file(&word).unwrap();
    expect_error("cannot read");
    fs::write(folder.join("new"), say("three")).unwrap();
    fs::rename(folder.join("new"), &word).unwrap();
    expect("three");

    // And the end of the program.
    fs::write(&main, "import { word } from \"./word\";\nprint(`${word()} -`);\npanic(\"end\");\n").unwrap();
    expect("three");
    expect_error("exit status: 101, waiting for a change");
    fs::write(&main, program).unwrap();
    let last = expect("three");

    assert!(signal(&amy.id().to_string(), "-TERM"));
    amy.wait().unwrap();
    let start = Instant::now();
    while signal(&last, "-0") {
        assert!(start.elapsed() < PATIENCE, "the program runs on without `amy watch`");
        std::thread::sleep(Duration::from_millis(20));
    }
}
