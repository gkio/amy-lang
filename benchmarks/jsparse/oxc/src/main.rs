//! Does with Oxc what batch.amy does with the parser in Amy, to compare the trees: `jsparse-oxc <file>`.
use std::io::Write;

use oxc_allocator::Allocator;
use oxc_ast_visit::utf8_to_utf16::Utf8ToUtf16;
use oxc_parser::{ParseOptions, Parser};
use oxc_span::SourceType;

fn main() {
    let all = std::fs::read(std::env::args().nth(1).unwrap()).unwrap();
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let mut at = 0;
    while at < all.len() {
        let line = at + all[at..].iter().position(|&byte| byte == b'\n').unwrap();
        let head = std::str::from_utf8(&all[at..line]).unwrap();
        let words: Vec<&str> = head.split(' ').collect();
        at = line + 1 + words[3].parse::<usize>().unwrap();
        let Ok(text) = std::str::from_utf8(&all[line + 1..at]) else {
            writeln!(out, "error 0 this is no UTF-8").unwrap();
            continue;
        };
        let kind = match words[0] {
            "0" => SourceType::mjs(),
            "1" => SourceType::jsx(),
            "2" => SourceType::ts(),
            "3" => SourceType::tsx(),
            _ => SourceType::d_ts(),
        };
        let kind = match words[1] {
            "0" => kind.with_script(true),
            "1" => kind.with_module(true),
            _ => kind.with_unambiguous(true),
        };
        let memory = Allocator::default();
        let options = ParseOptions { preserve_parens: words[2] != "ts", ..ParseOptions::default() };
        let mut result = Parser::new(&memory, text, kind).with_options(options).parse();
        if let Some(problem) = result.diagnostics.first() {
            writeln!(out, "error 0 {}", problem.message.replace('\n', " ")).unwrap();
            continue;
        }
        if words[2] == "none" {
            writeln!(out, "ok 0\n").unwrap();
            continue;
        }
        Utf8ToUtf16::new(text).convert_program(&mut result.program);
        let json = result.program.to_estree_json(words[2] == "ts", false);
        writeln!(out, "ok {}\n{json}", json.len()).unwrap();
    }
}
