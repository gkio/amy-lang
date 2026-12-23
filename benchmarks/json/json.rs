// `json read|write|show <times> <file>`, with sonic-rs or serde_json, whichever is chosen when compiling.
include!(env!("TYPES"));
#[cfg(feature = "serde_json")]
use serde_json::{from_str, to_string};
#[cfg(feature = "sonic-rs")]
use sonic_rs::{from_str, to_string};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let times: usize = args[2].parse().unwrap();
    let text = std::fs::read_to_string(&args[3]).unwrap();
    let mut bytes = 0;
    if args[1] == "read" {
        for _ in 0..times {
            std::hint::black_box(from_str::<Root>(&text).unwrap());
        }
    }
    let root: Root = from_str(&text).unwrap();
    if args[1] == "write" {
        for _ in 0..times {
            bytes += std::hint::black_box(to_string(&root).unwrap()).len();
        }
    }
    println!("{}", if args[1] == "show" { to_string(&root).unwrap() } else { bytes.to_string() });
}
