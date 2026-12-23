struct Counts { lines: i64, words: i64, bytes: i64 }

fn count(text: &[u8]) -> Counts {
    let mut counts = Counts { lines: 0, words: 0, bytes: text.len() as i64 };
    let mut in_word = false;
    for &byte in text {
        if byte == b'\n' { counts.lines += 1; }
        let space = byte == b' ' || (9..=13).contains(&byte);
        if in_word && space { counts.words += 1; }
        in_word = !space;
    }
    if in_word { counts.words += 1; }
    counts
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
