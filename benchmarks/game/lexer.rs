//! How fast one version of the compiler reads source text. run.py puts the folder of that version in for SOURCES.
#![allow(dead_code)]
#[path = "SOURCES/intern.rs"]
mod intern;
#[path = "SOURCES/lex.rs"]
mod lex;
#[path = "SOURCES/source.rs"]
mod source;

fn main() {
    // `new` for escapes that the version from before does not have.
    let new = std::env::args().nth(1).as_deref() == Some("new");
    let line = |text: &str| format!("const text = \"{text}\" + name // é€😀\n").repeat(40000);
    let plain = line("The quick brown fox, é€😀, jumps over it");
    let escaped = line("\\u{1b}[38;5;196mred\\u{1b}[0m\\t\\n\\u{1f600}\\\\");
    let hex = line("\\x1b[38;5;196mred\\x1b[0m\\t\\n\\xe9\\\\");
    for (name, text) in [("plain", plain), ("escaped", escaped), ("hex", hex)] {
        if name == "hex" && !new {
            continue;
        }
        let text: &'static str = text.leak();
        let source = source::Sources::default().add("text", text).unwrap();
        let mut line = String::new();
        for i in 0..40 {
            let start = std::time::Instant::now();
            let tokens = lex::lex(source).ok().unwrap();
            let time = start.elapsed().as_nanos() as f64;
            assert_eq!(tokens.list.len(), 40000 * 6 + 1);
            if i >= 9 {
                line += &format!(" {}", time / text.len() as f64);
            }
        }
        println!("lexer.{name} {}{line}", text.len());
    }
}
