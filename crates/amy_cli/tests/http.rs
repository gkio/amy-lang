//! Talks to servers written in Amy over plain sockets. They run with memory checks and have to free everything before
//! they end. One answers requests one by one, the other one many at the same time.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const ONE_BY_ONE: &str = r#"
import { Request, Response, Server } from "http";

let server = try new Server(0);
print(server.port);
let running = true;
while (running) {
  server.answer(app => {
    app.all("/echo", request => Response.text(request.body().clone()));
    app.get("/large", () => Response.text("0123456789".repeat(3000000)));
    app.get("/none", () => ({ body: "ignored", status: 204 }));
    app.get("/status", request => Response.text("ignored".repeat(20000), parseInt(after(request)) ?? 500));
    app.get("/silent", () => { throw new Error("no answer"); });
    app.get("/quit", () => { running = false; return Response.text("bye"); });
    app.get("/header", request => ({ headers: [["x-one", "1"], ["x-two", request.query("value") ?? "-"]], type: "" }));
    app.all("/*", request => ({ body: `${request.method()} ${request.path()} [${after(request)}] ${request.header("x-Test") ?? "-"}`, status: 201, type: "text/html" }));
  });
}

/// What was sent behind the `?`.
function after(request: Request): ref string { const url = request.url(); return url.slice((url.indexOf("?") ?? url.length - 1) + 1, url.length); }
"#;

const AT_ONCE: &str = r#"
import { Channel } from "channels";
import { exists } from "fs";
import { Request, Response, serve } from "http";
import { Group, sleep } from "tasks";

function run() throws {
  const stops = new Channel<bool>(1);
  const stop = stops.sender();
  const group = new Group();
  try group.task(() => {
    try serve(0, app => {
      app.all("/echo", request => Response.text(request.body().clone()));
      app.get("/large", () => Response.text("0123456789".repeat(3000000)));
      app.get("/none", () => ({ body: "ignored", status: 204 }));
      app.get("/status", request => Response.text("ignored".repeat(20000), parseInt(after(request)) ?? 500));
      app.get("/silent", () => { throw new Error("no answer"); });
      app.get("/quit", () => { try stop.send(true); return Response.text("bye"); });
      app.get("/busy", request => { while (!exists(after(request))) {} return Response.text("done"); });
      app.get("/sleep", request => { try sleep(parseInt(after(request)) ?? 0); return Response.text("slept"); });
      app.get("/header", request => ({ headers: [["x-one", "1"], ["x-two", request.query("value") ?? "-"]], type: "" }));
      app.all("/*", request => ({ body: `${request.method()} ${request.path()} [${after(request)}] ${request.header("x-Test") ?? "-"}`, status: 201, type: "text/html" }));
    }, { listening: port => print(port) });
  });
  try stops.receive();
  try group.cancel();
}

function after(request: Request): ref string { const url = request.url(); return url.slice((url.indexOf("?") ?? url.length - 1) + 1, url.length); }

try { try run(); } catch (error) { if (error.code != "CANCELLED") throw error; }
"#;

/// The second one, for clients that have only so many milliseconds.
fn with_patience(milliseconds: i64) -> String {
    let usual = "{ listening: port => print(port) }";
    assert!(AT_ONCE.contains(usual));
    AT_ONCE.replace(usual, &format!("{{ listening: port => print(port), patience: {milliseconds} }}"))
}

/// Runs each check with both servers.
macro_rules! with_both {
    ($($check:ident)*) => {
        mod one_by_one { $(#[test] fn $check() { super::$check(super::Server::start(concat!("one-", stringify!($check)), super::ONE_BY_ONE)) })* }
        mod at_once { $(#[test] fn $check() { super::$check(super::Server::start(concat!("all-", stringify!($check)), super::AT_ONCE)) })* }
    };
}

with_both! {
    answers_requests
    takes_bodies_in_chunks
    writes_headers_and_nothing_that_ends_one
    closes_connections_when_asked
    leaves_out_large_bodies_where_none_belongs
    moves_large_bodies_for_slow_clients
    asks_for_a_body_that_waits
    refuses_what_others_could_understand_differently
    rests_after_a_client_leaves_in_the_middle_of_an_answer
    goes_on_when_there_are_too_many_connections
    survives_damaged_requests
}

struct Server {
    process: Child,
    port: u16,
}

impl Server {
    fn start(name: &str, program: &str) -> Server {
        Server::start_with(name, program, &["--sanitize"], &[])
    }

    fn start_with(name: &str, program: &str, options: &[&str], settings: &[(&str, &str)]) -> Server {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("http-{name}"));
        std::fs::create_dir_all(&folder).unwrap();
        let (source, binary) = (folder.join("main.amy"), folder.join("main"));
        std::fs::write(&source, program).unwrap();
        let built = Command::new(env!("CARGO_BIN_EXE_amy")).envs(settings.iter().copied()).arg("build").args(options).arg(&source).arg("-o").arg(&binary).output().unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        // With room for few connections, so that a test can use them up. For more than 40, the server has to ask the system.
        let mut limited = Command::new("sh");
        limited.args(["-c", "ulimit -n ${FILES:-128}; ulimit -Sn 40; exec \"$0\""]).arg(&binary);
        let mut process = limited.envs(settings.iter().copied()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(process.stdout.as_mut().unwrap()).read_line(&mut line).unwrap();
        Server { process, port: line.trim().parse().unwrap() }
    }

    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        stream
    }

    /// Sends bytes on a new connection and returns everything until the server closes it.
    fn send(&self, bytes: &[u8]) -> String {
        let mut stream = self.connect();
        stream.write_all(bytes).unwrap();
        stream.shutdown(Shutdown::Write).unwrap();
        let mut text = String::new();
        stream.read_to_string(&mut text).unwrap();
        text
    }

    /// Kilobytes of memory it uses.
    fn memory(&self) -> u64 {
        let output = Command::new("ps").args(["-o", "rss=", "-p", &self.process.id().to_string()]).output().unwrap();
        String::from_utf8(output.stdout).unwrap().trim().parse().unwrap()
    }

    /// Seconds of processor time used so far.
    fn effort(&self) -> f64 {
        let output = Command::new("ps").args(["-o", "time=", "-p", &self.process.id().to_string()]).output().unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        text.trim().split(':').fold(0.0, |sum, part| sum * 60.0 + part.parse::<f64>().unwrap())
    }

    /// Ends the server, which fails if it touched invalid memory or kept any. Its last answer has to
    /// arrive nevertheless.
    fn stop(mut self) {
        assert!(self.send(b"GET /quit HTTP/1.1\r\nHost: x\r\n\r\n").ends_with("\r\n\r\nbye"));
        let status = self.process.wait().unwrap();
        let mut errors = String::new();
        self.process.stderr.take().unwrap().read_to_string(&mut errors).unwrap();
        assert!(status.success(), "{status}\n{errors}");
    }
}

/// A test that fails should not leave its server behind.
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let status = self.process.wait();
        // What it said helps, if a test fails because it ended.
        if let Some(mut errors) = self.process.stderr.take() {
            let mut text = String::new();
            let _ = errors.read_to_string(&mut text);
            eprintln!("the server: {status:?}\n{text}");
        }
    }
}

/// Reads one answer with a `Content-Length` and returns its head and body.
fn read_answer(stream: &mut BufReader<TcpStream>) -> (String, String) {
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        assert!(stream.read_line(&mut head).unwrap() > 0, "closed after {head:?}");
    }
    let length = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).map_or(0, |n| n.parse().unwrap());
    let mut body = vec![0; length];
    stream.read_exact(&mut body).unwrap();
    (head, String::from_utf8(body).unwrap())
}

/// What the system thinks the date is, as HTTP writes it.
fn date() -> String {
    let output = Command::new("date").args(["-u", "+%a, %d %b %Y %H:%M:%S GMT"]).env("LC_ALL", "C").output().unwrap();
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

fn answers_requests(server: Server) {
    let mut stream = BufReader::new(server.connect());

    let before = date();
    stream.get_mut().write_all(b"GET /a/b?c=d&e HTTP/1.1\r\nHost: x\r\nX-TEST:  some value \r\n\r\n").unwrap();
    let (head, body) = read_answer(&mut stream);
    let lines: Vec<&str> = head.lines().collect();
    assert_eq!(lines[0], "HTTP/1.1 201 Created");
    let told = lines[1].strip_prefix("Date: ").unwrap();
    // On a busy computer, seconds can pass between asking for the date and the answer.
    let (after, day) = (date(), 24 * 60 * 60);
    let second = |date: &str| date[17..25].split(':').fold(0, |all, part| all * 60 + part.parse::<u32>().unwrap());
    let since = |date: &str| (second(date) + day - second(&before)) % day;
    assert!([&before, &after].iter().any(|date| date[..16] == told[..16]) && told.len() == after.len() && since(told) <= since(&after), "{before}, {told}, {after}");
    assert_eq!(lines[2..], ["Content-Type: text/html", "Content-Length: 27", "Connection: keep-alive", ""]);
    assert_eq!(body, "GET /a/b [c=d&e] some value");

    // On the same connection, one byte at a time.
    for byte in b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\nh\r\nlo" {
        stream.get_mut().write_all(&[*byte]).unwrap();
        std::thread::sleep(Duration::from_micros(300));
    }
    assert_eq!(read_answer(&mut stream).1, "h\r\nlo");

    // Several at once are answered in order, and the last one is cut in the middle.
    let mut many = Vec::new();
    for i in 0..200 {
        many.extend(format!("GET /{i} HTTP/1.1\r\nHost: x\r\n\r\n").bytes());
    }
    let cut = many.len() - 10;
    stream.get_mut().write_all(&many[..cut]).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    stream.get_mut().write_all(&many[cut..]).unwrap();
    for i in 0..200 {
        assert_eq!(read_answer(&mut stream).1, format!("GET /{i} [] -"));
    }

    stream.get_mut().write_all(b"GET /silent HTTP/1.1\r\nHost: x\r\n\r\nGET /none HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    assert!(read_answer(&mut stream).0.starts_with("HTTP/1.1 500 "));
    let (head, _) = read_answer(&mut stream);
    assert!(head.starts_with("HTTP/1.1 204 ") && !head.contains("Content-"), "{head}");
    server.stop();
}

/// Programs that do not know how long a body gets send it like this.
fn takes_bodies_in_chunks(server: Server) {
    let ask = "POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: Chunked\r\n\r\n";
    let mut stream = BufReader::new(server.connect());
    for byte in format!("{ask}5\r\nh\r\nlo\r\nA;name=value\r\n0123456789\r\n000\r\nX-Sum: 1\r\n\r\n").bytes() {
        stream.get_mut().write_all(&[byte]).unwrap();
        std::thread::sleep(Duration::from_micros(300));
    }
    assert_eq!(read_answer(&mut stream).1, "h\r\nlo0123456789");
    // Several at once, with another request behind them, and nothing in the first one.
    write!(stream.get_mut(), "{ask}0\r\n\r\n{ask}1\r\na\r\n1\r\nb\r\n0\r\n\r\nGET /after HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    for body in ["", "ab", "GET /after [] -"] {
        assert_eq!(read_answer(&mut stream).1, body);
    }
    let body = "0123456789abcdef".repeat(100_000);
    let sent: String = body.as_bytes().chunks(7001).map(|part| format!("{:x}\r\n{}\r\n", part.len(), String::from_utf8_lossy(part))).collect();
    write!(stream.get_mut(), "{}", ask.replace("Host", "Expect: 100-continue\r\nHost")).unwrap();
    assert_eq!(read_answer(&mut stream).0, "HTTP/1.1 100 Continue\r\n\r\n");
    write!(stream.get_mut(), "{sent}0\r\n\r\n").unwrap();
    assert!(read_answer(&mut stream).1 == body);
    // More than fits, in pieces that each would.
    let much = format!("100000\r\n{}\r\n", "a".repeat(1 << 20)).repeat(17);
    let mut stream = server.connect();
    let _ = write!(stream, "{ask}{much}");
    let mut start = [0; 12];
    stream.read_exact(&mut start).unwrap();
    assert_eq!(&start, b"HTTP/1.1 413");
    server.stop();
}

fn writes_headers_and_nothing_that_ends_one(server: Server) {
    let text = server.send(b"GET /header?value=a+b%21 HTTP/1.1\r\nHost: x\r\n\r\n");
    assert!(text.contains("\r\nx-one: 1\r\nx-two: a b!\r\nContent-Length: 0\r\n"), "{text}");
    let text = server.send(b"GET /header?value=a%0d%0aSet-Cookie:b HTTP/1.1\r\nHost: x\r\n\r\n");
    assert!(text.starts_with("HTTP/1.1 500 ") && !text.contains("Set-Cookie"), "{text}");
    server.stop();
}

fn closes_connections_when_asked(server: Server) {
    let ending = "GET /1 HTTP/1.1\r\nHost: x\r\nConnection: Close\r\n\r\nGET /2 HTTP/1.1\r\nHost: x\r\n\r\n";
    let text = server.send(ending.as_bytes());
    assert!(text.contains("Connection: close") && text.contains("GET /1") && !text.contains("GET /2"), "{text}");
    assert!(server.send(b"GET / HTTP/1.0\r\n\r\n").contains("Connection: close"));
    assert!(server.send(b"GET / HTTP/1.0\r\nConnection: keep-alive\r\n\r\n").contains("Connection: keep-alive"));
    let text = server.send(b"HEAD /abc HTTP/1.1\r\nHost: x\r\n\r\n");
    assert!(text.contains("Content-Length: 14") && text.ends_with("\r\n\r\n"), "{text}");
    server.stop();
}

/// Large bodies go another way than small ones, and the last request of several another one than those before it.
fn leaves_out_large_bodies_where_none_belongs(server: Server) {
    let asks = ["GET /status?204", "GET /status?304", "HEAD /status?200", "HEAD /status?204"].map(|ask| format!("{ask} HTTP/1.1\r\nHost: x\r\n\r\n"));
    let mut stream = server.connect();
    for sent in asks.iter().cloned().chain([asks.concat()]) {
        stream.write_all(sent.as_bytes()).unwrap();
        stream.write_all(b"GET /after HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut got = String::new();
        while !got.ends_with("GET /after [] -") {
            let mut bytes = [0; 4096];
            let count = stream.read(&mut bytes).unwrap();
            got.push_str(std::str::from_utf8(&bytes[..count]).unwrap());
            assert!(count > 0 && !got.contains("ignored"), "{got}");
        }
        assert_eq!(got.matches("HTTP/1.1 ").count(), sent.matches("HTTP/1.1").count() + 1, "{got}");
        assert_eq!(got.matches("Content-Length: 140000\r\n").count(), sent.matches("?200").count(), "{got}");
    }
    server.stop();
}

fn moves_large_bodies_for_slow_clients(server: Server) {
    let mut slow = BufReader::new(server.connect());
    slow.get_mut().write_all(b"GET /large HTTP/1.1\r\nHost: x\r\n\r\nGET /after HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    std::thread::sleep(Duration::from_millis(50));

    // While that client does not read, others are served.
    let body = "abcdefgh".repeat(500_000);
    let mut other = BufReader::new(server.connect());
    write!(other.get_mut(), "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n", body.len()).unwrap();
    let mut writer = other.get_ref().try_clone().unwrap();
    let sent = body.clone();
    let sending = std::thread::spawn(move || writer.write_all(sent.as_bytes()).unwrap());
    assert!(read_answer(&mut other).1 == body);
    sending.join().unwrap();

    assert!(read_answer(&mut slow).1 == "0123456789".repeat(3_000_000));
    assert_eq!(read_answer(&mut slow).1, "GET /after [] -");

    // One that leaves in the middle of an answer or of a request.
    server.connect().write_all(b"GET /large HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    server.connect().write_all(b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 100\r\n\r\nabc").unwrap();
    // macOS lets no more than 128 connections wait while the server is busy.
    let all: Vec<_> = (0..100).map(|_| server.connect()).collect();
    for mut stream in all.iter().rev() {
        stream.write_all(b"GET /many HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    }
    for stream in all {
        assert_eq!(read_answer(&mut BufReader::new(stream)).1, "GET /many [] -");
    }
    server.stop();
}

/// `curl` waits a second for this before it sends a large body.
fn asks_for_a_body_that_waits(server: Server) {
    let ask = |version: &str, length: usize| format!("POST /echo HTTP/{version}\r\nHost: x\r\nexpect: 100-Continue\r\nContent-Length: {length}\r\n\r\n");
    let mut stream = BufReader::new(server.connect());
    // The client only takes the large answer after a while, and then the server looks at what follows it again.
    write!(stream.get_mut(), "GET /large HTTP/1.1\r\nHost: x\r\n\r\n{}", ask("1.1", 5)).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(read_answer(&mut stream).1.len(), 30_000_000);
    for next in [&ask("1.1", 5), "GET /after HTTP/1.1\r\nHost: x\r\n\r\n"] {
        assert_eq!(read_answer(&mut stream).0, "HTTP/1.1 100 Continue\r\n\r\n");
        write!(stream.get_mut(), "hello{next}").unwrap();
        assert_eq!(read_answer(&mut stream).1, "hello");
    }
    assert_eq!(read_answer(&mut stream).1, "GET /after [] -");

    // Who does not wait, cannot understand it, or gets another answer at once.
    assert!(server.send(format!("{}hello", ask("1.1", 5)).as_bytes()).starts_with("HTTP/1.1 200 "));
    assert!(server.send(ask("1.1", 0).as_bytes()).starts_with("HTTP/1.1 200 "));
    assert!(server.send(ask("1.1", 99_999_999).as_bytes()).starts_with("HTTP/1.1 413 "));
    assert_eq!(server.send(ask("1.0", 5).as_bytes()), "");
    server.stop();
}

fn refuses_what_others_could_understand_differently(server: Server) {
    let cases = [
        (400, "GET / HTTP/1.1\r\n\r\n"),
        (400, "GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n"),
        (400, "GET  / HTTP/1.1\r\nHost: a\r\n\r\n"),
        (400, "GET /\r\nHost: a\r\n\r\n"),
        (400, "\r\n\r\n"),
        (400, "G@T / HTTP/1.1\r\nHost: a\r\n\r\n"),
        (400, "GET /a\tb HTTP/1.1\r\nHost: a\r\n\r\n"),
        (505, "GET / HTTP/1.1 \r\nHost: a\r\n\r\n"),
        (400, "GET / HTTP/1.1\r\nHost : a\r\n\r\n"),
        (400, "GET / HTTP/1.1\r\nHost: a\r\n folded: b\r\n\r\n"),
        (400, "GET / HTTP/1.1\r\nHost: a\r\nnothing\r\n\r\n"),
        (400, "GET / HTTP/1.1\r\nHost: a\r\nX: a\nb: c\r\n\r\n"),
        (400, "GET / HTTP/1.1\r\nHost: a\r\nX: a\rb\r\n\r\n"),
        (400, "GET / HTTP/1.1\r\nHost: a\r\nX:\nContent-Length: 40\r\n\r\n"),
        (400, "GET / HTTP/1.1\r\nHost: a\r\nX: a\r\r\n\r\n"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: \u{b}chunked\r\n\r\n0\r\n\r\n"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\na"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: +1\r\n\r\na"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: -1\r\n\r\na"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 1, 1\r\n\r\na"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nContent-Length:\r\n\r\na"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 99999999999999999999\r\n\r\na"),
        (413, "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 99999999\r\n\r\na"),
        (501, "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: gzip, chunked\r\n\r\n0\r\n\r\n"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\nContent-Length: 5\r\n\r\n0\r\n\r\n"),
        (400, "POST / HTTP/1.0\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n+1\r\na\r\n0\r\n\r\n"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n1 \r\na\r\n0\r\n\r\n"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n1\na\r\n0\r\n\r\n"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n1;a\nb\r\na\r\n0\r\n\r\n"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nab\r\n0\r\n\r\n"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n10000000000000001\r\na\r\n0\r\n\r\n"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nno header\r\n\r\n"),
        (413, "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\nfffffff\r\na"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 5\r\nTransfer-Encoding : x\r\ntransfer-encoding: x\r\n\r\n"),
        (505, "GET / HTTP/2.0\r\nHost: a\r\n\r\n"),
    ];
    let mut wrong = Vec::new();
    for (status, request) in cases {
        // Whatever follows a refused request must not be looked at.
        let text = server.send(format!("{request}GET /next HTTP/1.1\r\nHost: a\r\n\r\n").as_bytes());
        if !text.starts_with(&format!("HTTP/1.1 {status} ")) || text.matches("HTTP/1.1 ").count() != 1 || !text.contains("Connection: close") {
            wrong.push(format!("{request:?} should get {status}:\n{text}"));
        }
    }
    let endless = format!("GET / HTTP/1.1\r\nHost: a\r\nX: {}", "a".repeat(70_000));
    let text = server.send(endless.as_bytes());
    if !text.starts_with("HTTP/1.1 431 ") {
        wrong.push(format!("a head without end: {text}"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    server.stop();
}

fn rests_after_a_client_leaves_in_the_middle_of_an_answer(server: Server) {
    let mut stream = server.connect();
    stream.write_all(b"GET /large HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    stream.read_exact(&mut [0; 100]).unwrap();
    drop(stream);
    std::thread::sleep(Duration::from_millis(500));
    let before = server.effort();
    std::thread::sleep(Duration::from_millis(1700));
    let used = server.effort() - before;
    // Some systems only count whole seconds.
    assert!(used <= 1.0, "{used} s while there was nothing to do");
    server.stop();
}

fn goes_on_when_there_are_too_many_connections(server: Server) {
    let mut first = BufReader::new(server.connect());
    // Once the last one of these has its answer, none of them waits, and there is room for the next ones.
    let mut others: Vec<TcpStream> = (0..60).map(|_| server.connect()).collect();
    others[59].write_all(b"GET /last HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    assert_eq!(read_answer(&mut BufReader::new(others[59].try_clone().unwrap())).1, "GET /last [] -");
    others.extend((0..120).map(|_| server.connect()));
    // Many requests at once make a server want more threads, for which there are no files either.
    for mut stream in &others[..20] {
        stream.write_all(b"GET /other HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    }
    for _ in 0..3 {
        first.get_mut().write_all(b"GET /first HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        assert_eq!(read_answer(&mut first).1, "GET /first [] -");
    }
    let before = server.effort();
    std::thread::sleep(Duration::from_millis(1700));
    let used = server.effort() - before;
    assert!(used <= 1.0, "{used} s while there was nothing to do");
    drop(others);
    assert!(server.send(b"GET /last HTTP/1.1\r\nHost: x\r\n\r\n").ends_with("GET /last [] -"));
    server.stop();
}

fn survives_damaged_requests(server: Server) {
    let mut state = 88172645463325252u64;
    let mut below = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n as u64) as usize
    };
    let whole = [
        "GET /a/b?c=d HTTP/1.1\r\nHost: x\r\nX-Test: value\r\n\r\n",
        "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 11\r\nConnection: keep-alive, x\r\n\r\nhello world",
        "HEAD / HTTP/1.0\r\nConnection: keep-alive\r\n\r\n",
        "GET /none HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
        "POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n5;x\r\nhello\r\n0\r\nA: b\r\n\r\n",
        "GET /large HTTP/1.1\r\nHost: x\r\n\r\n",
    ];
    let pieces = ["\r", "\n", "\r\n", "\r\n\r\n", " ", "\t", ":", "?", "0", "9", "-", ",", "\0", "\u{e9}", "/", "HTTP/1.1", "Content-Length: 3\r\n", "Host: y\r\n"];
    let mut steady = BufReader::new(server.connect());
    // Both servers, and the test of memory below, need a port of this computer for each connection. macOS has 16,000 and
    // keeps each for half a minute after its end.
    for round in 0..2000 {
        // The large answer takes a while, so it is asked for less often.
        let kinds = if round % 100 == 0 { 6 } else { 5 };
        let mut bytes = Vec::new();
        for _ in 0..1 + below(3) {
            bytes.extend(whole[below(kinds)].bytes());
        }
        for _ in 0..below(5) {
            let (at, length) = (below(bytes.len()), below(6));
            let end = (at + length).min(bytes.len());
            match below(3) {
                0 => drop(bytes.drain(at..end)),
                1 => bytes.splice(at..at, pieces[below(pieces.len())].bytes()).for_each(drop),
                _ => {
                    let part = bytes[at..end].to_vec();
                    bytes.splice(at..at, part).for_each(drop);
                }
            }
            if bytes.is_empty() {
                bytes.push(b'\n');
            }
        }
        let mut stream = server.connect();
        let cut = below(bytes.len());
        stream.write_all(&bytes[..cut]).unwrap();
        // The server may have refused the first part and closed already.
        let _ = stream.write_all(&bytes[cut..]);
        let _ = stream.shutdown(Shutdown::Write);
        let mut answer = Vec::new();
        if below(4) > 0 {
            stream.read_to_end(&mut answer).unwrap_or_else(|e| panic!("{e} after {:?}", String::from_utf8_lossy(&bytes)));
        }
        assert!(answer.is_empty() || answer.starts_with(b"HTTP/1.1 "), "{:?}", String::from_utf8_lossy(&bytes));
        if round % 50 == 0 {
            steady.get_mut().write_all(b"GET /steady HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            assert_eq!(read_answer(&mut steady).1, "GET /steady [] -");
        }
    }
    drop(steady);
    server.stop();
}

/// What a site needs: routes, JSON, forms, cookies, files, and answers in pieces.
const SITE: &str = r#"
import { cookie, Response, serve } from "http";
import { args } from "process";
import { Group, sleep } from "tasks";

struct User { name: string }

try serve(0, app => {
  app.header("x-all", "1");
  app.use(request => request.path() == "/secret" ? { status: 401 } : null);
  app.get("/users/:id/:part", request => Response.json([request.param("id"), request.param("part"), request.query("q") ?? "-", request.cookie("seen") ?? "-", request.address()]));
  app.post("/users", request => { const user: User = try request.json(); return Response.json(user, 201); });
  app.post("/form", request => ({ body: request.form("a b") ?? "none", headers: [cookie("seen", "a;b", { maxAge: 60 })] }));
  app.delete("/form", () => ({ status: 204 }));
  app.post("/:any", () => ({ status: 204 }));
  app.all("/away", () => Response.redirect("/users/1/a"));
  app.get("/pieces", (request, reply) => {
    try reply.start({ type: "text/event-stream" });
    for (let i = 0; i < 3; i++) { try reply.write(`piece ${i}\n`); try sleep(5); }
    return { body: "end" };
  });
  app.get("/endless", (request, reply) => { while (true) { try reply.write("more"); try sleep(5); } });
  app.get("/caught", (request, reply) => {
    try reply.start({});
    try { const group = new Group(); try group.limit(200); try reply.write("x".repeat(30000000)); } catch (late) {}
    return { body: "end" };
  });
  app.get("/late-file", (request, reply) => { try reply.start({}); return try Response.file(`${args()[0]}/a.css`); });
  app.get("/breaks", (request, reply) => { try reply.write("some"); throw new Error("on purpose"); });
  app.files("/assets/*", args()[0]);
}, { listening: port => print(port), largestBody: 100 });
"#;

#[test]
fn serves_a_site() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("http-site-files");
    std::fs::create_dir_all(folder.join("sub")).unwrap();
    let large = "0123456789".repeat(30_000);
    for (name, text) in [("a.css", "body{}"), ("sub/index.html", "<p>"), (".env", "secret"), ("empty.txt", ""), ("large.bin", &large)] {
        std::fs::write(folder.join(name), text).unwrap();
    }
    let program = SITE.replace("args()[0]", &format!("{:?}", folder.to_str().unwrap())).replace("import { args } from \"process\";\n", "");
    let server = Server::start("site", &program);
    // The first line, the headers and the body of one answer. The connection stays open, so this also shows that each ends where it says.
    let mut stream = BufReader::new(server.connect());
    let mut ask = |line: &str, more: &str| {
        let (headers, body) = more.split_once("\n\n").unwrap_or((more, ""));
        let headers: String = headers.lines().map(|header| format!("{header}\r\n")).collect();
        write!(stream.get_mut(), "{line} HTTP/1.1\r\nHost: x\r\n{headers}Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        read_answer(&mut stream)
    };
    assert_eq!(ask("GET /users/a%2Fb/%C3%A9?q=x+y&q=2", "cookie: a=1; seen=q%3B").1, r#"["a/b","é","x y","q;","127.0.0.1"]"#);
    for path in ["GET /users/1", "GET /users//a", "GET /users/1/a/", "GET /users%2F1/a"] {
        let (head, _) = ask(path, "");
        assert!(head.starts_with("HTTP/1.1 404 ") && head.contains("x-all: 1\r\n"), "{path}: {head}");
    }
    let (head, _) = ask("GET /form", "");
    assert!(head.starts_with("HTTP/1.1 405 ") && head.contains("allow: POST, DELETE\r\n"), "{head}");
    assert!(ask("GET /secret", "").0.starts_with("HTTP/1.1 401 "));
    let (head, body) = ask("POST /users", "\n\n{\"name\":\"Ann\"}");
    assert!(head.starts_with("HTTP/1.1 201 ") && head.contains("Content-Type: application/json") && body == r#"{"name":"Ann"}"#, "{head}{body}");
    let (head, body) = ask("POST /users", "\n\n{\"nam\":1}");
    assert!(head.starts_with("HTTP/1.1 400 ") && body.contains("name"), "{head}{body}");
    let (head, body) = ask("POST /form", "\n\nx=1&a+b=c%26d");
    assert!(head.contains("set-cookie: seen=a%3Bb; Path=/; SameSite=Lax; Max-Age=60; HttpOnly\r\n") && body == "c&d", "{head}{body}");
    let (head, _) = ask("GET /away", "");
    assert!(head.starts_with("HTTP/1.1 303 ") && head.contains("location: /users/1/a\r\n"), "{head}");

    let (head, body) = ask("GET /assets/a.css", "");
    assert!(head.contains("Content-Type: text/css") && body == "body{}", "{head}{body}");
    let tag = head.lines().find_map(|line| line.strip_prefix("etag: ")).unwrap().to_string();
    assert!(ask("GET /assets/a.css", &format!("If-None-Match: \"other\", {tag}")).0.starts_with("HTTP/1.1 304 "));
    assert_eq!(ask("GET /assets/sub/", "").1, "<p>");
    assert!(ask("GET /assets/sub", "").0.contains("location: ./sub/\r\n"));
    assert_eq!(ask("GET /assets/empty.txt", "").1, "");
    assert!(ask("GET /assets/large.bin", "").1 == large);
    for (range, status, body) in [("1-3", 206, "ody"), ("4-", 206, "{}"), ("-2", 206, "{}"), ("2-99", 206, "dy{}"), ("6-", 416, ""), ("3-1", 200, "body{}"), ("a-", 200, "body{}")] {
        let (head, got) = ask("GET /assets/a.css", &format!("Range: bytes={range}"));
        assert!(head.starts_with(&format!("HTTP/1.1 {status} ")) && got == body, "{range}: {head}{got}");
    }
    for path in [".env", "../http-site-files/a.css", "%2e%2e/http-site-files/a.css", "sub%2F..%2F.env", "none", "a.css%00", "sub%5C..%5Ca.css"] {
        assert!(ask(&format!("GET /assets/{path}"), "").0.starts_with("HTTP/1.1 404 "), "{path}");
    }
    assert!(ask("POST /users", &format!("\n\n{}", "a".repeat(101))).0.starts_with("HTTP/1.1 413 "));

    let get = |path: &str, version: &str| server.send(format!("GET {path} HTTP/{version}\r\nHost: x\r\nConnection: close\r\n\r\n").as_bytes());
    let text = get("/pieces", "1.1");
    assert!(text.contains("Transfer-Encoding: chunked") && text.ends_with("\r\n\r\n8\r\npiece 0\n\r\n8\r\npiece 1\n\r\n8\r\npiece 2\n\r\n3\r\nend\r\n0\r\n\r\n"), "{text}");
    // Who only knows HTTP/1.0 gets them as they are, up to the end of the connection.
    let text = get("/pieces", "1.0");
    assert!(!text.contains("chunked") && text.ends_with("\r\n\r\npiece 0\npiece 1\npiece 2\nend"), "{text}");
    assert!(server.send(b"HEAD /pieces HTTP/1.1\r\nHost: x\r\n\r\n").ends_with("\r\n\r\n"));
    // No last chunk, so nobody takes this for all.
    assert!(get("/breaks", "1.1").ends_with("4\r\nsome\r\n"));
    assert!(!get("/late-file", "1.1").ends_with("0\r\n\r\n"));
    // Nothing is sent that could fail, and the handler has to end nevertheless. The connection goes on.
    let text = server.send(b"HEAD /endless HTTP/1.1\r\nHost: x\r\n\r\nGET http://x/away HTTP/1.1\r\nHost: x\r\n\r\n");
    assert!(text.starts_with("HTTP/1.1 200 ") && text.contains("\r\n\r\nHTTP/1.1 303 "), "{text}");
    // What was sent in part is not sent again, and nothing follows it.
    let mut stream = server.connect();
    stream.write_all(b"GET /caught HTTP/1.1\r\nHost: x\r\n\r\nGET /away HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let mut got = Vec::new();
    let _ = stream.read_to_end(&mut got);
    let text = String::from_utf8(got).unwrap();
    let body = text.split_once("\r\n\r\n1c9c380\r\n").unwrap().1;
    assert!(body.len() < 30_000_000 && body.bytes().all(|byte| byte == b'x'));
}

#[test]
fn waits_in_many_answers_at_once() {
    let server = Server::start("waits", AT_ONCE);
    let mut slow = BufReader::new(server.connect());
    slow.get_mut().write_all(b"GET /sleep?700 HTTP/1.1\r\nHost: x\r\n\r\nGET /after HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let start = Instant::now();
    let mut all: Vec<_> = (0..50).map(|_| BufReader::new(server.connect())).collect();
    for stream in &mut all {
        stream.get_mut().write_all(b"GET /sleep?100 HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    }
    for stream in &mut all {
        assert_eq!(read_answer(stream).1, "slept");
    }
    // One after the other, they would take five seconds.
    assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
    // On one connection, answers have the order of the requests, however long they take.
    assert_eq!(read_answer(&mut slow).1, "slept");
    assert_eq!(read_answer(&mut slow).1, "GET /after [] -");
    server.stop();
}

/// A thread that calculates does not look at the connections, so another one has to. This one goes on until there is a file,
/// which comes after all other answers.
#[test]
fn others_go_on_while_one_calculates() {
    let end = Path::new(env!("CARGO_TARGET_TMPDIR")).join("http-busy-end");
    let server = Server::start("busy", AT_ONCE);
    let mut before: Vec<_> = (0..10).map(|_| BufReader::new(server.connect())).collect();
    let ask = |stream: &mut BufReader<TcpStream>| {
        stream.get_mut().write_all(b"GET /a HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        assert_eq!(read_answer(stream).1, "GET /a [] -");
    };
    before.iter_mut().for_each(ask);
    // With a new connection, several threads have something to do. If all sleep, one that was there wakes only the thread
    // that waits for all of them.
    for mut busy in [BufReader::new(server.connect()), before.pop().unwrap()] {
        let _ = std::fs::remove_file(&end);
        std::thread::sleep(Duration::from_millis(100));
        write!(busy.get_mut(), "GET /busy?{} HTTP/1.1\r\nHost: x\r\n\r\n", end.display()).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        for _ in 0..5 {
            before.iter_mut().for_each(ask);
            ask(&mut BufReader::new(server.connect()));
        }
        std::fs::write(&end, "").unwrap();
        assert_eq!(read_answer(&mut busy).1, "done");
    }
    server.stop();
}

#[test]
fn stops_with_connections_in_every_state() {
    let server = Server::start("stops", AT_ONCE);
    let send = |text: &str| {
        let mut stream = server.connect();
        stream.write_all(text.as_bytes()).unwrap();
        stream
    };
    let streams = [
        send(""),
        send("GET / HT"),
        send("POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 100\r\n\r\nabc"),
        send("GET /sleep?3600000 HTTP/1.1\r\nHost: x\r\n\r\n"),
        send("GET /large HTTP/1.1\r\nHost: x\r\n\r\nGET /after HTTP/1.1\r\nHost: x\r\n\r\n"),
        send("GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"),
    ];
    std::thread::sleep(Duration::from_millis(300));
    let start = Instant::now();
    server.stop();
    assert!(start.elapsed() < Duration::from_secs(10), "{:?}", start.elapsed());
    drop(streams);
}

/// Otherwise they would keep all connections that the system allows. Only the client's time counts, not that of the program.
#[test]
fn closes_connections_of_silent_clients() {
    let server = Server::start("silent", &with_patience(1000));
    let send = |text: &str| {
        let mut stream = server.connect();
        stream.write_all(text.as_bytes()).unwrap();
        stream
    };
    let mut large = send("GET /large HTTP/1.1\r\nHost: x\r\n\r\n");
    // Its answer takes a while to make, and only then does the client have to take it.
    large.read_exact(&mut [0]).unwrap();
    let silent = [
        send(""),
        send("GET / HT"),
        send("POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 100\r\n\r\nabc"),
        large,
    ];
    let mut trickles = send("GET /");
    let mut waits = BufReader::new(send("GET /sleep?2500 HTTP/1.1\r\nHost: x\r\n\r\n"));
    let mut busy = BufReader::new(server.connect());
    let start = Instant::now();
    let mut refused = false;
    while start.elapsed() < Duration::from_millis(2500) {
        busy.get_mut().write_all(b"GET /busy-one HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        assert_eq!(read_answer(&mut busy).1, "GET /busy-one [] -");
        refused |= trickles.write_all(b"a").is_err();
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(refused, "a client can send its request as slowly as it likes");
    assert_eq!(read_answer(&mut waits).1, "slept");
    for mut stream in silent {
        let mut got = Vec::new();
        // An error if the system threw away what was on its way.
        let _ = stream.read_to_end(&mut got);
        assert!(got.len() < 30_000_000, "{} bytes", got.len());
    }
    server.stop();
}

/// Head and body of a large answer go to the system together, and it may take any part of them. Here it takes one byte more each
/// time, so that it stops once at each place in the answer before, in the head and in the beginning of the body.
#[test]
fn goes_on_wherever_the_system_stopped() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("http-library");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("parts.c"), r#"
#include <errno.h>
#include <sys/uio.h>
#include <unistd.h>
static size_t calls;
int parts(void) { return 1; }
ssize_t writev(int file, const struct iovec *all, int count) {
    size_t left = calls++, sent = 0;
    for (int i = 0; i < count && left > 0; i++) {
        size_t part = left < all[i].iov_len ? left : all[i].iov_len;
        if (write(file, all[i].iov_base, part) != (ssize_t)part) _exit(3);
        left -= part;
        sent += part;
    }
    if (sent > 0) return (ssize_t)sent;
    errno = EAGAIN;
    return -1;
}
"#).unwrap();
    assert!(Command::new("clang").current_dir(&folder).args(["-O2", "-c", "parts.c"]).status().unwrap().success());
    assert!(Command::new("ar").current_dir(&folder).args(["rcs", "libparts.a", "parts.o"]).status().unwrap().success());
    // What the program asks for comes before what the system has.
    let program = format!("extern library \"parts\"\nextern function parts(): i32\nunsafe {{ if (parts() != 1) panic(\"another library\") }}\n{AT_ONCE}");
    let server = Server::start_with("parts", &program, &[], &[("LIBRARY_PATH", folder.to_str().unwrap())]);

    let mut stream = BufReader::new(server.connect());
    let body = "0123456789".repeat(500);
    for cut in 0..500 {
        write!(stream.get_mut(), "GET /{cut} HTTP/1.1\r\nHost: x\r\n\r\nPOST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 5000\r\n\r\n{body}").unwrap();
        assert_eq!(read_answer(&mut stream).1, format!("GET /{cut} [] -"));
        let (head, back) = read_answer(&mut stream);
        assert!(head.starts_with("HTTP/1.1 200 ") && back == body, "{cut}: {head}{back}");
    }
    server.stop();
}

/// Most connections are idle, and there can be thousands of them.
#[test]
fn idle_connections_keep_no_large_buffers() {
    let server = Server::start_with("idle", AT_ONCE, &[], &[("AMY_WORKERS", "1")]);
    let body = "abcdefgh".repeat(250_000);
    let before = server.memory();
    let ask = |_| {
        let mut stream = BufReader::new(server.connect());
        write!(stream.get_mut(), "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        assert!(read_answer(&mut stream).1 == body);
        stream
    };
    let idle: Vec<_> = (0..40).map(ask).collect();
    // The memory stays for a moment, in case that the client goes on.
    std::thread::sleep(std::time::Duration::from_millis(500));
    let grown = server.memory().saturating_sub(before);
    assert!(grown < 40_000, "{grown} KB for {} connections that did something once", idle.len());
    server.stop();
}

/// If there are many connections, those that say nothing for a while have no task any more. So the next ones use the same stacks again, of
/// which the handler needs 190 KB here. That changes nothing for the clients: some go on, some leave, and some take too long.
#[test]
fn silent_connections_need_no_stack() {
    let deep = "function deep(n: i64): i64 {\n  if (n == 0) return 1;\n  const parts = [n, n + 1, n + 2, n + 3, n + 4, n + 5, n + 6, n + 7];\n  return parts[deep(n - 1) % 8] % 8;\n}\n";
    let first = "const path = request.path();";
    let program = with_patience(5000).replace(first, &format!("{first}\n      if (path == \"/deep\") return {{ body: `${{deep(2400)}}` }};"));
    let server = Server::start_with("silence", &format!("{deep}{program}"), &[], &[("AMY_WORKERS", "1"), ("FILES", "1024")]);
    allow_many_files();
    let before = server.memory();
    let ask = |stream: &mut BufReader<TcpStream>, path: &str| {
        // In one piece. Linux holds a second one back for 40 ms, and then the others would be silent for too long.
        stream.get_mut().write_all(format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes()).unwrap();
        read_answer(stream);
    };
    // More than 256, or all keep their tasks.
    let mut streams: Vec<_> = (0..300).map(|_| BufReader::new(server.connect())).collect();
    streams.iter_mut().for_each(|stream| ask(stream, "/"));
    std::thread::sleep(Duration::from_millis(1000));
    let mut start = Instant::now();
    for some in streams.chunks_mut(100) {
        start = Instant::now();
        some.iter_mut().for_each(|stream| ask(stream, "/deep"));
        std::thread::sleep(Duration::from_millis(1000));
    }
    // 100 deep stacks are 20 MB, and 300 would be 59.
    let grown = server.memory().saturating_sub(before);
    assert!(grown < 40_000, "{grown} KB for 300 connections that say nothing");

    let mut late = streams.split_off(260);
    drop(streams.split_off(230));
    streams[200..].iter_mut().for_each(|stream| ask(stream, "/deep"));
    for stream in &mut late {
        assert_eq!(stream.read(&mut [0]).unwrap(), 0, "a silent connection gets something");
    }
    assert!((5000..20_000).contains(&start.elapsed().as_millis()), "{:?}", start.elapsed());
    server.stop();
}

/// On a Mac, a program may only open 256 files until it asks for more.
fn allow_many_files() {
    unsafe extern "C" {
        fn getrlimit(what: i32, limit: *mut [u64; 2]) -> i32;
        fn setrlimit(what: i32, limit: *const [u64; 2]) -> i32;
    }
    let files = if cfg!(target_os = "macos") { 8 } else { 7 };
    let mut limit = [0; 2];
    unsafe {
        getrlimit(files, &mut limit);
        limit[0] = limit[0].max(limit[1].min(1024));
        setrlimit(files, &limit);
    }
}

/// With `next`, all connections share a buffer, and a few bytes can ask for a lot.
#[test]
fn keeps_only_what_clients_are_too_slow_for() {
    let server = Server::start_with("slow", ONE_BY_ONE, &[], &[]);
    let ask = "GET /large HTTP/1.1\r\nHost: x\r\n\r\n";
    let start = server.memory();
    let mut many = BufReader::new(server.connect());
    many.get_mut().write_all(ask.repeat(10).as_bytes()).unwrap();
    for _ in 0..10 {
        assert_eq!(read_answer(&mut many).1.len(), 30_000_000);
        let grown = server.memory().saturating_sub(start);
        assert!(grown < 150_000, "{grown} KB while a client takes 10 answers of 30 MB");
    }

    // Ten slow clients at a time need 30 MB each. Afterwards the system may keep that or not, but the next ten have to get it, while
    // the ones before are still there.
    let mut all = Vec::new();
    for round in 1..=4 {
        let mut slow: Vec<_> = (0..10).map(|_| BufReader::new(server.connect())).collect();
        slow.iter_mut().for_each(|stream| stream.get_mut().write_all(ask.as_bytes()).unwrap());
        slow.iter_mut().for_each(|stream| assert_eq!(read_answer(stream).1.len(), 30_000_000));
        all.extend(slow);
        let grown = server.memory().saturating_sub(start);
        assert!(grown < 600_000, "{grown} KB after {round} times 10 slow clients");
    }
    server.stop();
}

/// A server runs for months. What a connection needed has to be free again long before its group is over.
#[test]
fn needs_no_more_memory_after_many_connections() {
    // Every thread keeps some freed memory for itself, so with many of them it grows for the first 10,000 connections.
    let server = Server::start_with("churn", AT_ONCE, &[], &[("AMY_WORKERS", "1")]);
    let churn = || {
        for _ in 0..1000 {
            assert!(server.send(b"GET /a HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").ends_with("GET /a [] -"));
        }
        server.memory()
    };
    // Each thread needs some memory for its first connections, and on a busy machine that can take a few rounds. But if
    // every connection leaves 300 bytes behind, no round is without them.
    let mut sizes = vec![churn()];
    while sizes.len() < 2 || sizes[sizes.len() - 1] >= sizes[sizes.len() - 2] + 300 {
        assert!(sizes.len() < 6, "KB after every 1000 connections: {sizes:?}");
        sizes.push(churn());
    }
    server.stop();
}
