// Keeps `in_word` as a number, which LLVM can handle for several bytes at a time.
struct Counts { lines: i64, words: i64, bytes: i64 }

fn count(text: &[u8]) -> Counts {
    let (mut lines, mut words, mut in_word) = (0, 0, 0u8);
    for &byte in text {
        lines += (byte == b'\n') as i64;
        let space = (byte == b' ') as u8 | (byte.wrapping_sub(9) < 5) as u8;
        words += (in_word & space) as i64;
        in_word = space ^ 1;
    }
    Counts { lines, words: words + in_word as i64, bytes: text.len() as i64 }
}

fn main() {
    let mut failed = false;
    for path in std::env::args().skip(1) {
        // `fs::read`, since `read_to_string` would also check the encoding, which Amy does not.
        let Ok(text) = std::fs::read(&path) else {
            println!("{path}: cannot be read");
            failed = true;
            continue;
        };
        let counts = count(&text);
        println!("{} {} {} {path}", counts.lines, counts.words, counts.bytes);
    }
    if failed { std::process::exit(1); }
}
