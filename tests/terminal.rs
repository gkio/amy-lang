//! Programs that take over a terminal. Each gets a pseudo-terminal of its own, never the one that runs the tests.
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Command, ExitStatus, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Far above any healthy run, so that one that hangs fails by name.
const TIME_LIMIT: Duration = Duration::from_secs(20);
const OPENED: &str = "\x1b[?1049h\x1b[?25l\x1b[2J\x1b[H";
const CLOSED: &str = "\x1b[0m\x1b[?25h\x1b[?1049l";

/// The parts of the C library that Rust has no functions for.
mod system {
    use std::ffi::{c_char, c_int, c_ulong};
    unsafe extern "C" {
        pub fn posix_openpt(flags: c_int) -> c_int;
        pub fn grantpt(file: c_int) -> c_int;
        pub fn unlockpt(file: c_int) -> c_int;
        pub fn ptsname(file: c_int) -> *const c_char;
        pub fn open(path: *const c_char, flags: c_int, ...) -> c_int;
        pub fn tcgetattr(file: c_int, state: *mut u8) -> c_int;
        pub fn ioctl(file: c_int, request: c_ulong, ...) -> c_int;
        pub fn fcntl(file: c_int, command: c_int, ...) -> c_int;
    }
    const MACOS: bool = cfg!(target_os = "macos");
    /// O_RDWR | O_NOCTTY
    pub const FLAGS: c_int = if MACOS { 0x20002 } else { 0x102 };
    pub const STATE_SIZE: usize = if MACOS { 72 } else { 60 };
    /// TIOCSWINSZ
    pub const RESIZE: c_ulong = if MACOS { 0x8008_7467 } else { 0x5414 };
}

/// Both ends of a pseudo-terminal: what a window would have, and what a program gets.
struct Terminal {
    window: File,
    program: File,
}

impl Terminal {
    fn new() -> Terminal {
        // SAFETY: plain calls with valid arguments. No other thread asks for the name of a terminal, since `LOCK` is held.
        unsafe {
            static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _held = LOCK.lock().unwrap();
            let window = system::posix_openpt(system::FLAGS);
            assert!(window >= 0 && system::grantpt(window) == 0 && system::unlockpt(window) == 0);
            let program = system::open(system::ptsname(window), system::FLAGS);
            assert!(program >= 0);
            // Not for the programs that other tests start.
            for file in [window, program] {
                system::fcntl(file, 2, 1);
            }
            let terminal = Terminal { window: File::from_raw_fd(window), program: File::from_raw_fd(program) };
            terminal.resize(100, 30);
            terminal
        }
    }

    fn resize(&self, columns: u16, rows: u16) {
        let shape = [rows, columns, 0, 0];
        // SAFETY: `shape` is what this request takes.
        assert_eq!(unsafe { system::ioctl(self.window.as_raw_fd(), system::RESIZE, shape.as_ptr()) }, 0);
    }

    fn state(&self) -> Vec<u8> {
        let mut state = vec![0; 128];
        // SAFETY: there is more room than any system needs.
        assert_eq!(unsafe { system::tcgetattr(self.program.as_raw_fd(), state.as_mut_ptr()) }, 0);
        state.truncate(system::STATE_SIZE);
        if cfg!(target_os = "macos") {
            // PENDIN: the system sets it while there is input that it has to look at again.
            state[27] &= !0x20;
        }
        state
    }

    /// F_GETFL
    fn flags(&self) -> i32 {
        let file: RawFd = self.program.as_raw_fd();
        // SAFETY: only reads a number. macOS sets a bit above these when a file was written to.
        unsafe { system::fcntl(file, 3) & 0xffff }
    }
}

/// Collects what comes out of a file.
struct Collected {
    pieces: Receiver<Vec<u8>>,
    all: Vec<u8>,
}

impl Collected {
    fn new(mut file: impl Read + Send + 'static) -> Collected {
        let (send, pieces) = channel();
        std::thread::spawn(move || {
            let mut piece = vec![0; 4096];
            // On Linux, the end of a terminal is an error.
            while let Ok(count @ 1..) = file.read(&mut piece) {
                if send.send(piece[..count].to_vec()).is_err() {
                    return;
                }
            }
        });
        Collected { pieces, all: Vec::new() }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.all).into_owned()
    }

    /// Waits until this came, and forgets everything up to there.
    fn wait_for(&mut self, text: &str) -> String {
        let end = Instant::now() + TIME_LIMIT;
        loop {
            if let Some(at) = self.all.windows(text.len()).position(|w| w == text.as_bytes()) {
                let rest = self.all.split_off(at + text.len());
                return String::from_utf8_lossy(&std::mem::replace(&mut self.all, rest)).into_owned();
            }
            match self.pieces.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(piece) => self.all.extend(piece),
                Err(_) => panic!("{text:?} never came, only {:?}", self.text()),
            }
        }
    }

    fn line(&mut self) -> String {
        let line = self.wait_for("\n");
        line.trim_end().to_string()
    }
}

struct Session {
    terminal: Terminal,
    child: Child,
    screen: Collected,
    said: Collected,
}

fn program() -> &'static Path {
    static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
    PROGRAM.get_or_init(|| {
        let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join("terminal-program");
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/terminal/program.amy");
        let built = Command::new(env!("CARGO_BIN_EXE_amy")).arg("build").arg(source).arg("-o").arg(&program).output().unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        program
    })
}

fn start(how: &str, terminal: &Terminal, kind: &str) -> Child {
    let mut command = Command::new(program());
    command.arg(how).env("TERM", kind).env("AMY_WORKERS", "4");
    command.stdin(terminal.program.try_clone().unwrap()).stdout(terminal.program.try_clone().unwrap()).stderr(Stdio::piped());
    command.spawn().unwrap()
}

impl Session {
    fn start(how: &str) -> Session {
        Session::with(how, Terminal::new(), "xterm-256color")
    }

    fn with(how: &str, terminal: Terminal, kind: &str) -> Session {
        let mut child = start(how, &terminal, kind);
        let said: ChildStderr = child.stderr.take().unwrap();
        let screen = Collected::new(terminal.window.try_clone().unwrap());
        Session { said: Collected::new(said), screen, child, terminal }
    }

    fn send(&mut self, bytes: &[u8]) {
        self.terminal.window.write_all(bytes).unwrap();
    }

    fn end(&mut self) -> ExitStatus {
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            if start.elapsed() > TIME_LIMIT {
                self.child.kill().unwrap();
                panic!("the program did not end: {:?} {:?}", self.screen.text(), self.said.text());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// What the headers of the system say the state should become, and the numbers in the standard library.
fn raw(state: &[u8]) -> (Vec<u8>, String) {
    static HELPER: OnceLock<PathBuf> = OnceLock::new();
    let helper = HELPER.get_or_init(|| {
        let helper = Path::new(env!("CARGO_TARGET_TMPDIR")).join("terminal-raw");
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/terminal/raw.c");
        assert!(Command::new("clang").arg(source).arg("-o").arg(&helper).status().unwrap().success());
        helper
    });
    let mut child = Command::new(helper).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(state).unwrap();
    let output = child.wait_with_output().unwrap();
    (output.stdout, String::from_utf8(output.stderr).unwrap())
}

#[test]
fn everything_is_as_before_however_the_program_ends() {
    for (how, status, last) in [
        ("returns", 0, ""),
        ("quit", 3, ""),
        ("error", 1, "error something failed"),
        ("panic", 101, "error on purpose"),
        ("bounds", 101, "error Index 6 is outside an array of length 1"),
        ("thread", 101, "error on a thread"),
    ] {
        let terminal = Terminal::new();
        let (before, flags) = (terminal.state(), terminal.flags());
        let mut session = Session::with(how, terminal, "xterm");
        assert_eq!(session.screen.wait_for("ready"), format!("{OPENED}ready"), "{how}");
        let (expected, numbers) = raw(&before);
        assert_eq!(session.terminal.state(), expected, "{how}");
        assert_ne!(expected, before);
        let known = if cfg!(target_os = "macos") { "72 0x40087468 1 0" } else { "60 0x5413 0 0" };
        assert_eq!(numbers, known);
        assert_eq!(session.terminal.flags(), flags, "{how}");
        session.send(b"x");
        assert_eq!(session.said.line(), "text x 1", "{how}");
        assert_eq!(session.end().code(), Some(status), "{how}");
        assert_eq!(session.terminal.state(), before, "{how}");
        assert_eq!(session.terminal.flags(), flags, "{how}");
        // Nothing of the frame that was never shown, except when the terminal is closed in an orderly way.
        let end = session.screen.wait_for(CLOSED);
        assert!(end == CLOSED || how == "error" && end == format!("half a frame{CLOSED}"), "{how}: {end:?}");
        if !last.is_empty() {
            assert_eq!(session.said.line(), last, "{how}");
        }
    }
}

#[test]
fn keys_have_names() {
    let mut session = Session::start("keys");
    session.screen.wait_for("ready");
    let mut check = |sent: &[u8], names: &[&str]| {
        session.send(sent);
        for name in names {
            assert_eq!(session.said.line(), *name, "{sent:?}");
        }
    };
    check(b"a", &["text a 1"]);
    check(b" Z~", &["text   1", "text Z 1", "text ~ 1"]);
    check(b"\x1b[A\x1b[B\x1b[C\x1b[D", &["up", "down", "right", "left"]);
    check(b"\x1bOA\x1bOD", &["up", "left"]);
    // With Ctrl held, and a key that has no name here.
    check(b"\x1b[1;5C\x1b[3~a", &["right", "unknown", "text a 1"]);
    check(b"\r\n\t\x7f\x08\x03\x01", &["enter", "enter", "tab", "backspace", "backspace", "interrupt", "unknown"]);
    check("é€😀".as_bytes(), &["text é 2", "text € 3", "text 😀 4"]);
    // Nothing follows, or something that is no part of it.
    check(b"\x1b", &["escape"]);
    check(b"\x1b\x1bx", &["escape", "escape", "text x 1"]);
    // Bytes that are no text: alone, cut off, an overlong slash, half of a pair, and too large.
    check(b"\xff\x80a", &["unknown", "unknown", "text a 1"]);
    check(b"\xe2\x82", &["unknown"]);
    check(b"\xc3b", &["unknown", "text b 1"]);
    check(b"\xe0\x80\xafc", &["unknown", "unknown", "unknown", "text c 1"]);
    check(b"\xed\xa0\x80d", &["unknown", "unknown", "unknown", "text d 1"]);
    check(b"\xf4\x90\x80\x80e", &["unknown", "unknown", "unknown", "unknown", "text e 1"]);
    // A sequence that never ends is given up, and one that is cut off as well.
    check(b"\x1b[1;1", &["unknown"]);
    session.send(&[b"\x1b[".as_slice(), &[b'1'; 300], b"q"].concat());
    let mut lines = 0;
    while session.said.line() != "text q 1" {
        lines += 1;
        assert!(lines < 300);
    }
    assert_eq!(session.end().code(), Some(0));
}

/// The parts of a sequence can come one by one. If the computer is busy, the program can take them for several keys, so
/// this tries a few times.
#[test]
fn sequences_can_come_in_parts() {
    let mut session = Session::start("keys");
    session.screen.wait_for("ready");
    for (parts, name) in [([&b"\x1b"[..], &b"[A"[..]], "up"), ([b"\x1b[1;", b"2D"], "left"), ([b"\xe2\x82", b"\xac"], "text € 3")] {
        let worked = (0..20).any(|_| {
            session.send(parts[0]);
            std::thread::sleep(Duration::from_millis(3));
            session.send(parts[1]);
            session.send(b".");
            let mut lines = Vec::new();
            while lines.last().is_none_or(|l| l != "text . 1") {
                lines.push(session.said.line());
            }
            lines == [name, "text . 1"]
        });
        assert!(worked, "{name}");
    }
    session.send(b"q");
    assert_eq!(session.end().code(), Some(0));
}

#[test]
fn waits_no_longer_than_asked() {
    let mut session = Session::start("waits");
    session.screen.wait_for("ready");
    assert_eq!(session.said.line(), "nothing");
    assert_eq!(session.said.line(), "nothing true");
    session.send(b"w");
    assert_eq!(session.said.line(), "text w 1");
    assert_eq!(session.end().code(), Some(0));
}

#[test]
fn notices_a_new_size() {
    let mut session = Session::start("size");
    session.screen.wait_for("ready");
    session.send(b"x");
    assert_eq!(session.said.line(), "text x 1");
    assert_eq!(session.said.line(), "100 30");
    for (columns, rows, size) in [(40, 10, "40 10"), (300, 90, "300 90"), (0, 0, "80 24")] {
        session.terminal.resize(columns, rows);
        session.send(b"x");
        assert_eq!(session.said.line(), size);
    }
    session.send(b"q");
    assert_eq!(session.end().code(), Some(0));
}

#[test]
fn draws_a_frame_at_once_and_in_order() {
    let mut session = Session::start("draws");
    session.screen.wait_for("ready");
    session.send(b"x");
    assert_eq!(session.said.line(), "text x 1");
    assert_eq!(session.said.line(), "nothing yet");
    // Far more than a terminal takes at once.
    let frame = format!("\x1b[2J\x1b[H\x1b[2;3Ha\r\nb\x1b[?25h{}<end>", "0123456789".repeat(20000));
    assert_eq!(session.screen.wait_for("printed first\r\n"), "printed first\r\n");
    session.send(b"x");
    assert!(session.screen.wait_for("<end>") == frame);
    assert_eq!(session.screen.wait_for(CLOSED), format!("printed last\r\n{CLOSED}"));
    assert_eq!(session.end().code(), Some(0));
}

#[test]
fn only_one_at_a_time() {
    let terminal = Terminal::new();
    let before = terminal.state();
    let mut session = Session::with("nested", terminal, "xterm");
    assert_eq!(session.screen.wait_for("ready"), format!("{OPENED}ready"));
    session.send(b"x");
    assert_eq!(session.said.line(), "text x 1");
    assert_eq!(session.said.line(), "EBUSY: the terminal is open already");
    // Closed, so there are no keys.
    assert_eq!(session.said.line(), "nothing");
    assert_eq!(session.said.line(), "opened");
    assert_eq!(session.end().code(), Some(0));
    assert_eq!(session.screen.wait_for(CLOSED), CLOSED);
    assert_eq!(session.screen.wait_for(CLOSED), format!("{OPENED}{CLOSED}"));
    assert_eq!(session.terminal.state(), before);
}

/// What was typed but not read is not left for whatever runs next.
#[test]
fn drops_the_rest_of_the_input() {
    let mut session = Session::start("returns");
    session.screen.wait_for("ready");
    session.send(b"xyz\r");
    assert_eq!(session.end().code(), Some(0));
    // FIONREAD
    let request = if cfg!(target_os = "macos") { 0x4004_667f } else { 0x541b };
    let mut left = -1i32;
    // SAFETY: `left` is what this request writes to.
    assert_eq!(unsafe { system::ioctl(session.terminal.program.as_raw_fd(), request, &raw mut left) }, 0);
    assert_eq!(left, 0);
}

#[test]
fn notices_that_the_window_is_gone() {
    let mut terminal = Terminal::new();
    let mut child = start("keys", &terminal, "xterm");
    let mut said = Collected::new(child.stderr.take().unwrap());
    let mut seen = Vec::new();
    while !seen.ends_with(b"ready") {
        let mut piece = [0; 256];
        let count = terminal.window.read(&mut piece).unwrap();
        seen.extend(&piece[..count]);
    }
    drop(terminal);
    assert_eq!(said.line(), "closed");
    assert_eq!(child.wait().unwrap().code(), Some(0));
}

/// `amy watch` kills a program to start the next one, so it has to clean up in its place.
#[test]
fn watch_gives_the_terminal_back() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("terminal-watch");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("main.amy");
    let draws = "import { Terminal } from \"terminal\"\nlet terminal = try Terminal.open()\nterminal.write(\"ready\")\nterminal.flush()\nterminal.readKey(-1)\n";
    std::fs::write(&file, draws).unwrap();
    let terminal = Terminal::new();
    let before = terminal.state();
    let mut command = Command::new(env!("CARGO_BIN_EXE_amy"));
    command.arg("watch").arg(&file).env("XDG_CACHE_HOME", &folder).env("TERM", "xterm");
    command.stdin(terminal.program.try_clone().unwrap()).stdout(terminal.program.try_clone().unwrap()).stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    let mut screen = Collected::new(terminal.window.try_clone().unwrap());
    screen.wait_for("ready");
    assert_ne!(terminal.state(), before);
    std::fs::write(&file, "print(\"plain\")\n").unwrap();
    assert!(screen.wait_for("plain").starts_with(CLOSED));
    assert_eq!(terminal.state(), before);
    // And at its own end.
    std::fs::write(&file, draws).unwrap();
    screen.wait_for("ready");
    assert!(Command::new("kill").arg(child.id().to_string()).status().unwrap().success());
    child.wait().unwrap();
    assert_eq!(terminal.state(), before);
    screen.wait_for(CLOSED);
}

/// Nothing but a terminal gets control sequences.
#[test]
fn refuses_anything_else() {
    let mut session = Session::with("refused", Terminal::new(), "dumb");
    assert_eq!(session.said.line(), "true ENOTSUP: this terminal can only print lines");
    assert_eq!(session.screen.wait_for("\n"), "a line\r\n");
    assert_eq!(session.end().code(), Some(0));

    let terminal = Terminal::new();
    let refused = "false ENOTTY: the input and the output have to be a terminal\n";
    for half in [true, false] {
        let mut command = Command::new(program());
        command.arg("refused").env("TERM", "xterm").stdin(Stdio::null());
        if half {
            command.stdin(terminal.program.try_clone().unwrap());
        }
        let output = command.output().unwrap();
        assert_eq!((output.status.code(), output.stdout.as_slice()), (Some(0), &b"a line\n"[..]));
        assert_eq!(String::from_utf8_lossy(&output.stderr), refused);
    }
}
