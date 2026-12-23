// Collects the output by hand. `println!` writes every line on its own.
use std::io::{BufWriter, Write};
fn main() {
    let mut out = BufWriter::new(std::io::stdout().lock());
    for i in 0..2_000_000i64 {
        writeln!(out, "{} {}", i, i * i).unwrap();
    }
}
