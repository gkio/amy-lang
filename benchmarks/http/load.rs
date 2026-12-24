//! Sends requests to a server: `load <port> <connections> <seconds> [requests per second]`.
//!
//! `THREADS` is how many threads send without a rate, 4 unless it says otherwise.
//!
//! Without a rate, it sends the next request when the last one is answered, and prints how many were answered per
//! second. With one, it prints how many microseconds an answer took: the P50, P90, P99 and P99.9.
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

const REQUEST: &[u8] = b"GET /hello HTTP/1.1\r\nHost: 127.0.0.1\r\nUser-Agent: load\r\nAccept: */*\r\n\r\n";

fn main() {
    let args: Vec<u64> = std::env::args().skip(1).map(|a| a.parse().unwrap()).collect();
    match args[..] {
        [port, connections, seconds] => {
            let threads = std::env::var("THREADS").map_or(4, |n| n.parse().unwrap());
            let answered: Vec<u64> = on_threads(threads, |_| flood(port, connections as usize / threads, seconds));
            println!("{}", answered.iter().sum::<u64>() / seconds);
        }
        [port, connections, seconds, rate] => {
            let pause = Duration::from_secs(connections) / rate as u32;
            let first = |i| Instant::now() + Duration::from_millis(100) + pause * i as u32 / connections as u32;
            let waits = on_threads(connections as usize, |i| ask(port, first(i), pause, rate * seconds / connections));
            let mut waits = waits.concat();
            waits.sort_unstable();
            let at = |share: f64| waits[(waits.len() as f64 * share) as usize].as_nanos() as f64 / 1000.0;
            println!("{:.1} {:.1} {:.1} {:.1}", at(0.5), at(0.9), at(0.99), at(0.999));
        }
        _ => panic!("load <port> <connections> <seconds> [requests per second]"),
    }
}

fn on_threads<T: Send>(count: usize, run: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let run = &run;
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..count).map(|i| scope.spawn(move || run(i))).collect();
        threads.into_iter().map(|thread| thread.join().unwrap()).collect()
    })
}

/// Sends as much as is answered, and returns how many answers there were.
fn flood(port: u64, connections: usize, seconds: u64) -> u64 {
    let end = Instant::now() + Duration::from_secs(seconds);
    let mut streams: Vec<_> = (0..connections).map(|_| connect(port)).collect();
    let mut count = 0;
    while Instant::now() < end {
        for stream in &mut streams {
            stream.write_all(REQUEST).unwrap();
        }
        for stream in &mut streams {
            answer(stream);
            count += 1;
        }
    }
    count
}

/// Sends `count` requests, one every `pause`, and returns how long each answer took. A request that is due while the
/// last one is still being answered has been waiting since then. Leaving that out is the mistake known as
/// "coordinated omission": a server that stops for a second would only seem slow once.
fn ask(port: u64, first: Instant, pause: Duration, count: u64) -> Vec<Duration> {
    let mut stream = connect(port);
    (0..count).map(|i| {
        let mut due = first + pause * i as u32;
        if let Some(early) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(early);
            // That this thread wakes up late is not the server's fault.
            due = Instant::now();
        }
        stream.write_all(REQUEST).unwrap();
        answer(&mut stream);
        due.elapsed()
    }).collect()
}

fn connect(port: u64) -> TcpStream {
    let stream = TcpStream::connect(("127.0.0.1", port as u16)).unwrap();
    stream.set_nodelay(true).unwrap();
    stream
}

fn answer(stream: &mut TcpStream) {
    let (mut buffer, mut length) = ([0; 4096], 0);
    while !buffer[..length].ends_with(b"\r\n\r\nHello, World!") {
        let more = stream.read(&mut buffer[length..]).unwrap();
        assert!(more > 0, "the server closed the connection");
        length += more;
    }
    assert!(buffer.starts_with(b"HTTP/1.1 200 OK\r\n"));
}
