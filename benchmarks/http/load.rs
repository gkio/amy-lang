//! Sends requests to a server as fast as it answers them: `load <port> <connections> <seconds>`.
//! Prints how many it answered per second.
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

const THREADS: usize = 4;
const REQUEST: &[u8] = b"GET /hello HTTP/1.1\r\nHost: 127.0.0.1\r\nUser-Agent: load\r\nAccept: */*\r\n\r\n";

fn main() {
    let args: Vec<u64> = std::env::args().skip(1).map(|a| a.parse().unwrap()).collect();
    let [port, connections, seconds] = args[..] else { panic!("load <port> <connections> <seconds>") };
    let end = Instant::now() + Duration::from_secs(seconds);
    let threads: Vec<_> = (0..THREADS).map(|_| std::thread::spawn(move || {
        let mut streams: Vec<_> = (0..connections as usize / THREADS).map(|_| {
            let stream = TcpStream::connect(("127.0.0.1", port as u16)).unwrap();
            stream.set_nodelay(true).unwrap();
            stream
        }).collect();
        let (mut count, mut buffer) = (0u64, [0; 4096]);
        while Instant::now() < end {
            for stream in &mut streams {
                stream.write_all(REQUEST).unwrap();
            }
            for stream in &mut streams {
                let mut length = 0;
                while !buffer[..length].ends_with(b"\r\n\r\nHello, World!") {
                    let more = stream.read(&mut buffer[length..]).unwrap();
                    assert!(more > 0, "the server closed the connection");
                    length += more;
                }
                assert!(buffer.starts_with(b"HTTP/1.1 200 OK\r\n"));
                count += 1;
            }
        }
        count
    })).collect();
    let count: u64 = threads.into_iter().map(|t| t.join().unwrap()).sum();
    println!("{}", count / seconds);
}
