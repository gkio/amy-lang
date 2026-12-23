//! Talks to a server written in Amy over plain sockets. The server runs with memory checks and has to
//! free everything before it ends.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const PROGRAM: &str = r#"
import { serve } from "http";

let server = serve(0);
if (server == null) panic("no port");
print(server.port);
let running = true;
while (running) {
  const request = server.next();
  const path = request.path();
  if (path == "/echo") server.respond(request, request.body());
  else if (path == "/large") server.respond(request, "0123456789".repeat(3000000));
  else if (path == "/none") server.respond(request, "ignored", 204);
  else if (path == "/silent") continue;
  else if (path == "/quit") { server.respond(request, "bye"); running = false; }
  else server.respond(request, `${request.method()} ${path} [${request.query()}] ${request.header("x-Test") ?? "-"}`, 201, "text/html");
}
"#;

struct Server {
    process: Child,
    port: u16,
}

impl Server {
    fn start(name: &str) -> Server {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("http-{name}"));
        std::fs::create_dir_all(&folder).unwrap();
        let (source, binary) = (folder.join("main.amy"), folder.join("main"));
        std::fs::write(&source, PROGRAM).unwrap();
        let built = Command::new(env!("CARGO_BIN_EXE_amy")).args(["build", "--sanitize"]).arg(&source).arg("-o").arg(&binary).output().unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        // With room for few connections, so that a test can use them up.
        let mut limited = Command::new("sh");
        limited.args(["-c", "ulimit -n 128; exec \"$0\""]).arg(&binary);
        let mut process = limited.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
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
        let _ = self.process.wait();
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

#[test]
fn answers_requests() {
    let server = Server::start("answers");
    let mut stream = BufReader::new(server.connect());

    let before = date();
    stream.get_mut().write_all(b"GET /a/b?c=d&e HTTP/1.1\r\nHost: x\r\nX-TEST:  some value \r\n\r\n").unwrap();
    let (head, body) = read_answer(&mut stream);
    let lines: Vec<&str> = head.lines().collect();
    assert_eq!(lines[0], "HTTP/1.1 201 Created");
    let told = lines[1].strip_prefix("Date: ").unwrap();
    assert!([before, date()].iter().any(|date| date == told), "{told}");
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

#[test]
fn closes_connections_when_asked() {
    let server = Server::start("closes");
    let ending = "GET /1 HTTP/1.1\r\nHost: x\r\nConnection: Close\r\n\r\nGET /2 HTTP/1.1\r\nHost: x\r\n\r\n";
    let text = server.send(ending.as_bytes());
    assert!(text.contains("Connection: close") && text.contains("GET /1") && !text.contains("GET /2"), "{text}");
    assert!(server.send(b"GET / HTTP/1.0\r\n\r\n").contains("Connection: close"));
    assert!(server.send(b"GET / HTTP/1.0\r\nConnection: keep-alive\r\n\r\n").contains("Connection: keep-alive"));
    let text = server.send(b"HEAD /abc HTTP/1.1\r\nHost: x\r\n\r\n");
    assert!(text.contains("Content-Length: 14") && text.ends_with("\r\n\r\n"), "{text}");
    server.stop();
}

#[test]
fn moves_large_bodies_for_slow_clients() {
    let server = Server::start("large");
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

#[test]
fn refuses_what_others_could_understand_differently() {
    let server = Server::start("refuses");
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
        (400, "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\na"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: +1\r\n\r\na"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: -1\r\n\r\na"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 1, 1\r\n\r\na"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nContent-Length:\r\n\r\na"),
        (400, "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 99999999999999999999\r\n\r\na"),
        (413, "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 99999999\r\n\r\na"),
        (501, "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"),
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

#[test]
fn rests_after_a_client_leaves_in_the_middle_of_an_answer() {
    let server = Server::start("rests");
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

#[test]
fn goes_on_when_there_are_too_many_connections() {
    let server = Server::start("many");
    let mut first = BufReader::new(server.connect());
    let others: Vec<TcpStream> = (0..200).map(|_| server.connect()).collect();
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

#[test]
fn survives_damaged_requests() {
    let server = Server::start("damaged");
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
        "GET /large HTTP/1.1\r\nHost: x\r\n\r\n",
    ];
    let pieces = ["\r", "\n", "\r\n", "\r\n\r\n", " ", "\t", ":", "?", "0", "9", "-", ",", "\0", "\u{e9}", "/", "HTTP/1.1", "Content-Length: 3\r\n", "Host: y\r\n"];
    let mut steady = BufReader::new(server.connect());
    for round in 0..3000 {
        // The large answer takes a while, so it is asked for less often.
        let kinds = if round % 100 == 0 { 5 } else { 4 };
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
