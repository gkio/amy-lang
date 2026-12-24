//! Parses a file again and again: `bench <oxc|swc|swc-next> <new|kept> <rounds> <file>`. Prints a line for each round: how
//! many nanoseconds parsing took, and freeing or resetting the memory. With `list` instead of `new` or `kept`, the file has
//! the paths of many, and a line has the nanoseconds for all together and how many were refused. The programs in other
//! languages do the same.
use std::{hint::black_box, time::Instant};

use oxc_allocator::Allocator as OxcMemory;
use oxc_parser::Parser as Oxc;
use oxc_span::SourceType;
use swc_common::BytePos;
use swc_ecma_parser::{EsSyntax, Parser as Swc, StringInput, Syntax, TsSyntax};
use swc_next_allocator::Allocator as SwcNextMemory;
use swc_next_ecma_ast::Lang;
use swc_next_ecma_parser::{NoTokenParserConfig, Options, Parser as SwcNext};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn swc_syntax(path: &str) -> Syntax {
    if path.ends_with(".ts") || path.ends_with(".tsx") {
        let dts = path.ends_with(".d.ts");
        Syntax::Typescript(TsSyntax { tsx: path.ends_with(".tsx"), dts, decorators: true, ..Default::default() })
    } else {
        Syntax::Es(EsSyntax { jsx: true, ..Default::default() })
    }
}

/// Times one round. `parse` leaves the tree in the memory it gets, and `free` gives that back.
fn run<M>(rounds: usize, mut memory: M, parse: impl Fn(&M), free: impl Fn(M) -> M) {
    for _ in 0..rounds {
        let start = Instant::now();
        parse(&memory);
        let parsed = start.elapsed();
        memory = free(memory);
        println!("{} {}", parsed.as_nanos(), (start.elapsed() - parsed).as_nanos());
    }
}

/// Parses every file of a list, with the memory kept from the one before. Without a round, it only reads them.
fn list(parser: &str, rounds: usize, paths: &str) {
    let (mut oxc, mut next) = (OxcMemory::default(), SwcNextMemory::new());
    for _ in 0..rounds.max(1) {
        let (mut nanoseconds, mut refused) = (0, 0);
        for path in paths.lines() {
            let text = black_box(std::fs::read_to_string(path).unwrap());
            if rounds == 0 {
                continue;
            }
            let start = Instant::now();
            let fine = match parser {
                "oxc" => {
                    let kind = SourceType::from_path(path).unwrap().with_unambiguous(true);
                    let fine = black_box(Oxc::new(&oxc, &text, kind).parse()).diagnostics.is_empty();
                    oxc.reset();
                    fine
                }
                "swc-next" => {
                    let options = Options { lang: Lang::from_path(path), ..Options::default() };
                    let fine = black_box(SwcNext::init(&next, &text, options, NoTokenParserConfig).parse()).diagnostics.is_empty();
                    next.reset();
                    fine
                }
                _ => {
                    let input = StringInput::new(&text, BytePos(1), BytePos(1 + text.len() as u32));
                    let mut parser = Swc::new(swc_syntax(path), input, None);
                    black_box(parser.parse_program()).is_ok() && parser.take_errors().is_empty()
                }
            };
            nanoseconds += start.elapsed().as_nanos();
            refused += !fine as u32;
        }
        println!("{nanoseconds} {refused}");
    }
}

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let [parser, memory, rounds, path] = &words[..] else { panic!("bench <parser> <new|kept|list> <rounds> <file>") };
    let text = std::fs::read_to_string(path).unwrap();
    let rounds = rounds.parse().unwrap();
    if memory == "list" {
        return list(parser, rounds, &text);
    }
    let kept = memory == "kept";
    match parser.as_str() {
        "oxc" => {
            let kind = SourceType::from_path(path).unwrap();
            let parse = |memory: &OxcMemory| {
                let result = black_box(Oxc::new(memory, black_box(&text), kind).parse());
                assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
            };
            run(rounds, OxcMemory::default(), parse, |mut memory| if kept { memory.reset(); memory } else { drop(memory); OxcMemory::default() });
        }
        "swc-next" => {
            let options = Options { lang: Lang::from_path(path), ..Options::default() };
            let parse = |memory: &SwcNextMemory| {
                let result = black_box(SwcNext::init(memory, black_box(&text), options, NoTokenParserConfig).parse());
                assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
            };
            run(rounds, SwcNextMemory::new(), parse, |mut memory| if kept { memory.reset(); memory } else { drop(memory); SwcNextMemory::new() });
        }
        "swc" => {
            // Each node has memory of its own, so there is nothing to keep.
            for _ in 0..rounds {
                let start = Instant::now();
                let input = StringInput::new(black_box(&text), BytePos(1), BytePos(1 + text.len() as u32));
                let module = black_box(Swc::new(swc_syntax(path), input, None).parse_module().unwrap());
                let parsed = start.elapsed();
                drop(module);
                println!("{} {}", parsed.as_nanos(), (start.elapsed() - parsed).as_nanos());
            }
        }
        _ => panic!("no parser {parser}"),
    }
}
