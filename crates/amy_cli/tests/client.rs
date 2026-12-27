//! The client of `"http"` against a server that does what real ones do, and what only bad ones do.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::Duration;

const CLIENT: &str = r##"
import { FetchOptions, fetch, get, post } from "http"
import { args } from "process"
import { Group } from "tasks"

const at = `http://127.0.0.1:${args()[0]}`

function show(at: string, path: string, own options: FetchOptions = {}) {
  try {
    let answer = try fetch(path.startsWith("http") ? path : at + path, options)
    print(`${path}: ${answer.status} ${answer.header("X-One") ?? "-"} ${JSON.stringify(try answer.text())}`)
  } catch (e) { print(`${path}: ${e.code}`) }
}

for (const path of ["/sized", "/chunked", "/open", "/early", "/none", "/not-there", "/moved/a/b", "/round"]) show(at, path)
for (const path of ["/short", "/short-chunk", "/bad-chunk", "/two-lengths", "/garbage", "/folded"]) show(at, path)
show(at, "/silent", { patience: 150 })
show(at, "/stops", { patience: 150 })
show(at, "/sized", { method: "HEAD" })
show(at, "/moved/a/b", { redirects: 0 })
// The server ends this connection after its answer, without a word. The next request notices, or is sent again.
for (let i = 0; i < 3; i++) show(at, "/once")

const headers: [string, string][] = [["Authorization", "secret"], ["x-mine", "1"]]
print(try (try get(`${at}/echo?q=a b#part`, { headers: headers.clone() })).text())
print(try (try get(`${at}/away`, { headers })).text())
print(try (try post(`${at}/echo`, "{}", { headers: [["content-type", "application/json"]] })).text())
print(try (try post(`${at}/see-other`, "body")).text())
print((try (try post(`${at}/echo`, "0123456789".repeat(100000))).text()).length)

for (const path of ["ftp://a", "nothing", "http://", "http://a:b@c/", "http://a:99999/", "http://a b/"]) show(at, path)
show(at, "/sized", { headers: [["x", "a\r\nb: c"]] })
show(at, "/sized", { method: "GET / HTTP/1.1\r\n" })

struct Point { x: i64, y: i64 }
const point: Point = try (try get(`${at}/json`)).json()
print(point)

// Many at once, more than there are threads.
let sum = 0
{
  const all = new Group()
  let [one, two] = [all.task(() => many(at, 100)), all.task(() => many(at, 100))]
  sum = one.join() + two.join()
}
print(sum)
function many(at: string, count: i64): i64 {
  let right = 0
  for (let i = 0; i < count; i++) try { if (try (try get(`${at}/sized`)).text() == "hello") right += 1 } catch (e) { print(e.message) }
  return right
}
"##;

/// Reads a request. `None` once the client is gone.
fn request(stream: &mut TcpStream) -> Option<String> {
    let mut text = Vec::new();
    let mut room = [0; 65536];
    loop {
        if let Some(end) = text.windows(4).position(|part| part == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&text[..end]).to_lowercase();
            let length = head.lines().find_map(|line| line.strip_prefix("content-length: ")).map_or(0, |size| size.parse().unwrap());
            if text.len() >= end + 4 + length {
                return Some(String::from_utf8(text).unwrap());
            }
        }
        match stream.read(&mut room) {
            Ok(0) | Err(_) => return None,
            Ok(count) => text.extend_from_slice(&room[..count]),
        }
    }
}

fn sized(body: &str) -> String {
    format!("HTTP/1.1 200 OK\r\nx-one:  1 \r\nContent-Length: {}\r\n\r\n{body}", body.len())
}

/// Answers the requests of one connection. `other` is the port of another server.
fn serve(mut stream: TcpStream, other: u16) {
    stream.set_nodelay(true).unwrap();
    while let Some(text) = request(&mut stream) {
        let path = text.split(' ').nth(1).unwrap();
        let chunked = "HTTP/1.1 200 OK\r\ntransfer-encoding: Chunked\r\n\r\n";
        let moved = |status: u16, to: &str| format!("HTTP/1.1 {status} Moved\r\nlocation: {to}\r\ncontent-length: 3\r\n\r\nout");
        // Whether the connection ends after the answer.
        let (answer, ends) = match path {
            "/chunked" => (format!("{chunked}4\r\nWiki\r\n5;x=\"y\"\r\npedia\r\nA\r\n0123456789\r\n0\r\nTrailer: a\r\n\r\n"), false),
            "/open" => ("HTTP/1.1 200\r\n\r\nuntil the end".into(), true),
            "/early" => (format!("HTTP/1.1 103 Early Hints\r\nlink: </a>\r\n\r\n{}", sized("late")), false),
            "/none" => ("HTTP/1.1 204 No Content\r\n\r\n".into(), false),
            "/not-there" => ("HTTP/1.1 404 Not Found\r\ncontent-length: 2\r\n\r\nno".into(), false),
            "/moved/a/b" => (moved(302, "../../x/./../sized#here"), false),
            "/round" => (moved(301, "/round"), false),
            "/away" => (moved(307, &format!("http://127.0.0.1:{other}/echo")), false),
            "/see-other" => (moved(303, "/echo"), false),
            "/short" => ("HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\nhello".into(), true),
            "/short-chunk" => (format!("{chunked}5\r\nhello\r\n"), true),
            "/bad-chunk" => (format!("{chunked}5\r\nhello!\r\n0\r\n\r\n"), true),
            "/two-lengths" => ("HTTP/1.1 200 OK\r\ncontent-length: 5\r\ncontent-length: 6\r\n\r\nhello!".into(), true),
            "/garbage" => ("SSH-2.0-OpenSSH_9.9\r\n\r\n".into(), true),
            "/folded" => ("HTTP/1.1 200 OK\r\na: b\r\n c: d\r\n\r\n".into(), true),
            "/silent" => (String::new(), false),
            "/stops" => ("HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\nhello".into(), false),
            "/once" => (sized("once"), true),
            "/json" => (sized("{\"y\": 2, \"x\": 1}"), false),
            path if path.starts_with("/echo") => (sized(&text), false),
            _ if text.starts_with("HEAD") => (sized("hello").replace("\r\nhello", "\r\n"), false),
            _ => (sized("hello"), false),
        };
        // One byte after the other, so that every place is one where the client has to wait.
        let pieces: Vec<&[u8]> = if ["/chunked", "/early"].contains(&path) { answer.as_bytes().chunks(1).collect() } else { vec![answer.as_bytes()] };
        if pieces.into_iter().any(|piece| stream.write_all(piece).is_err()) || ends {
            return;
        }
    }
}

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        std::fs::create_dir_all(&folder).unwrap();
        Place(folder)
    }

    fn build(&self, program: &str) -> PathBuf {
        let (source, binary) = (self.0.join("main.amy"), self.0.join("main"));
        std::fs::write(&source, program).unwrap();
        let built = Command::new(env!("CARGO_BIN_EXE_amy")).args(["build", "--sanitize"]).arg(&source).arg("-o").arg(&binary).output().unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        binary
    }
}

fn output(program: &Path, args: &[&str]) -> String {
    let output = Command::new(program).args(args).output().unwrap();
    assert!(output.status.success(), "{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn talks_to_good_and_bad_servers() {
    let program = Place::new("client").build(CLIENT);
    let connections = Arc::new(AtomicUsize::new(0));
    let listen = |other: u16| {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let (port, count) = (listener.local_addr().unwrap().port(), connections.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                count.fetch_add(1, SeqCst);
                std::thread::spawn(move || serve(stream.unwrap(), other));
            }
        });
        port
    };
    let other = listen(0);
    let port = listen(other);
    let expected = include_str!("client.txt").replace("PORT", &port.to_string()).replace("OTHER", &other.to_string());
    assert_eq!(output(&program, &[&port.to_string()]).replace('\r', ""), expected);
    // 200 requests of two tasks and all those before share a few connections. Only what ended or was broken takes a new one.
    let connections = connections.load(SeqCst);
    assert!(connections < 30, "{connections} connections");
}

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// With a certificate that only this test knows.
#[test]
fn encrypts_and_trusts_only_whom_it_should() {
    let place = Place::new("client-tls");
    let program = place.build(
        r#"
import { get } from "http"
import { readFile } from "fs"
import { args } from "process"

const [port, trust] = [args()[0], try readFile("cert.pem")]
for (const [host, known] of [["localhost", trust], ["localhost", ""], ["127.0.0.1", trust]] as [string, string][]) {
  try {
    let answer = try get(`https://${host}:${port}/page.txt`, { trust: known.clone() })
    print(`${answer.status} ${(try answer.text()).length}`)
  } catch (e) { print(e.code) }
}
"#,
    );
    std::fs::write(place.0.join("page.txt"), "0123456789".repeat(100_000)).unwrap();
    std::fs::write(place.0.join("settings"), "[req]\ndistinguished_name=name\nx509_extensions=more\nprompt=no\n[name]\nCN=localhost\n[more]\nsubjectAltName=DNS:localhost\nextendedKeyUsage=serverAuth\nbasicConstraints=critical,CA:TRUE\n").unwrap();
    let openssl = |args: &[&str]| {
        let mut openssl = Command::new("openssl");
        openssl.current_dir(&place.0).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        openssl
    };
    assert!(openssl(&["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "key.pem", "-out", "cert.pem", "-days", "30", "-config", "settings"]).status().unwrap().success());
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port().to_string();
    let _server = Running(openssl(&["s_server", "-accept", &port, "-cert", "cert.pem", "-key", "key.pem", "-WWW"]).spawn().unwrap());
    for _ in 0..100 {
        if TcpStream::connect(format!("127.0.0.1:{port}")).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let output = Command::new(program).current_dir(&place.0).arg(&port).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "200 1000000\nCERTIFICATE\nCERTIFICATE\n", "{}", String::from_utf8_lossy(&output.stderr));
}
