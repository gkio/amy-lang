//! `amy watch` runs a program again when one of its files changes, and leaves nothing running.
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(60);

fn signal(process: &str, signal: &str) -> bool {
    Command::new("kill").args([signal, process]).stderr(Stdio::null()).status().unwrap().success()
}

/// `amy watch`, which also ends if a test fails. It would go on for ever, and so would the program that it runs.
struct Watching(Child);

impl Drop for Watching {
    fn drop(&mut self) {
        if let Ok(None) = self.0.try_wait() {
            signal(&self.0.id().to_string(), "-TERM");
            let _ = self.0.wait();
        }
    }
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
    let mut amy = Watching(command.spawn().unwrap());
    let (output, errors) = (lines(amy.0.stdout.take().unwrap()), lines(amy.0.stderr.take().unwrap()));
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

    assert!(signal(&amy.0.id().to_string(), "-TERM"));
    amy.0.wait().unwrap();
    let start = Instant::now();
    while signal(&last, "-0") {
        assert!(start.elapsed() < PATIENCE, "the program runs on without `amy watch`");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn leaves_nothing_behind() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("watch-end-test");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let main = folder.join("main.amy");
    fs::write(folder.join("own.c"), "int own(void) { return 0; }\n").unwrap();
    for command in ["clang -c own.c", "ar rcs libown.a own.o"] {
        assert!(Command::new("sh").current_dir(&folder).args(["-c", command]).status().unwrap().success());
    }
    // Amy makes the first program itself. The second one has a library that only `clang` can find.
    for (signal_name, clang, library, own) in [("-HUP", "/nonexistent", "", "0"), ("-TERM", "clang", "extern library \"own\"\nextern function own(): i32\n", "own()")] {
        let program = |text: &str| {
            format!("{library}extern function getpid(): i32\nextern function sleep(seconds: i32): i32\nunsafe {{ print(`{text} ${{getpid() + {own}}}`); sleep(1000) }}\n")
        };
        fs::write(&main, program("one")).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_amy"));
        command.env("AMY_CLANG", clang).env("LIBRARY_PATH", &folder);
        let mut amy = Watching(command.env("XDG_CACHE_HOME", &folder).arg("watch").arg(&main).stdout(Stdio::piped()).spawn().unwrap());
        let output = lines(amy.0.stdout.take().unwrap());
        output.recv_timeout(PATIENCE).unwrap();
        // Someone may clean up while it runs.
        fs::remove_dir_all(folder.join("amy")).unwrap();
        fs::write(&main, program("two")).unwrap();
        let line = output.recv_timeout(PATIENCE).unwrap();
        let id = line.strip_prefix("two ").unwrap();

        assert!(signal(&amy.0.id().to_string(), signal_name));
        amy.0.wait().unwrap();
        assert!(!signal(id, "-0"), "the program runs on after {signal_name}");
        let files: Vec<_> = fs::read_dir(folder.join("amy")).unwrap().map(|file| file.unwrap().file_name()).collect();
        assert!(!files.iter().any(|name| name.to_string_lossy().contains("unfinished")), "{files:?}");
    }
}

/// Threads and tasks that never end do not keep a program from being replaced.
#[test]
fn stops_programs_with_threads() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("watch-threads-test");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let main = folder.join("main.amy");
    // One task waits for a socket, one for time, and a thread of its own calculates.
    let program = |word: &str, end: &str| {
        format!(
            "import {{ connectTo, listen }} from \"net\";
import {{ Group, sleep }} from \"tasks\";
extern function getpid(): i32;
let ear = try listen(0);
const port = ear.port;
const group = new Group();
try group.task(() => {{ let socket = try connectTo(port); let text = \"\"; while (try socket.read(mut text) > 0) {{}} }});
try group.task(() => {{ while (true) try sleep(1); }});
group.thread(() => {{ let x: u64 = 1; while (x != 0) x = x * 3 | 1; }});
let socket = try ear.accept();
unsafe {{ print(`{word}${{[1, 2, 3].parallelMap(x => x * x)[2]}} ${{getpid()}}`); }}
{end}
"
        )
    };
    let wait = "try sleep(1000000);";
    fs::write(&main, program("one", wait)).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_amy"));
    command.env("XDG_CACHE_HOME", &folder).arg("watch").arg(&main).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut amy = Watching(command.spawn().unwrap());
    let (output, errors) = (lines(amy.0.stdout.take().unwrap()), lines(amy.0.stderr.take().unwrap()));
    let expect = |text: &str| {
        let line = output.recv_timeout(PATIENCE).unwrap_or_else(|_| panic!("the program never said {text}"));
        line.strip_prefix(text).unwrap_or_else(|| panic!("{line} instead of {text}")).trim().to_string()
    };

    let first = expect("one9");
    fs::write(&main, program("two", wait)).unwrap();
    let second = expect("two9");
    assert!(!signal(&first, "-0"), "the program from before the change is still running");
    fs::write(&main, program("three", "panic(\"end\");")).unwrap();
    expect("three9");
    assert!(!signal(&second, "-0"), "the second program is still running");
    while !errors.recv_timeout(PATIENCE).expect("the end").contains("exit status: 101, waiting for a change") {}
    fs::write(&main, program("four", wait)).unwrap();
    let last = expect("four9");

    assert!(signal(&amy.0.id().to_string(), "-TERM"));
    amy.0.wait().unwrap();
    assert!(!signal(&last, "-0"), "the program runs on without `amy watch`");
}

/// On macOS each watched file is an open one. Whatever else the program opens has to fit next to them, and programs that it starts do not get them.
#[test]
fn watching_leaves_files_to_open() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("watch-many");
    fs::create_dir_all(&folder).unwrap();
    let (main, program) = (folder.join("main.amy"), folder.join("main"));
    fs::write(
        &main,
        "import { readFile, watchFiles, writeFile } from \"fs\";
extern function system(command: Ptr<u8>): i32;
let watcher = try watchFiles();
let watched: i64[] = [];
for (let i = 0; i < 100; i++) { try writeFile(`${i}.txt`, \"old\"); watched.push(watcher.add(`${i}.txt`)); }
try writeFile(\"0.txt\", \"new\");
let changed: i64[] = [];
print(watcher.signal().wait(5000, mut changed) && changed.includes(watched[0]));
print(try readFile(\"0.txt\"));
const look = `test ! -e /dev/fd/${watched[30]}\\0`;
unsafe { print(system(__address(look.bytes()[0]))); }
",
    )
    .unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_amy")).arg("build").arg(&main).arg("-o").arg(&program).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let output = Command::new("sh").args(["-c", "ulimit -n 64; exec ./main"]).current_dir(&folder).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "true\nnew\n0\n", "{}", String::from_utf8_lossy(&output.stderr));
}
