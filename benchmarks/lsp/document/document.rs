// The document workload in Rust, twice: `amy` runs the code of Amy's language server, and `rust` what a small program
// would do instead, as in Go and TypeScript. See trace.py for the format.
use std::time::Instant;

#[path = "../../../crates/amy_lsp/src/text.rs"]
mod amy;

trait Document: Sized {
    fn new(content: &str) -> Self;
    fn content(&self) -> &str;
    fn offset(&self, line: u32, character: u32) -> usize;
    fn position(&self, offset: usize) -> (u32, u32);
    fn edit(&self, from: (u32, u32), to: (u32, u32), with: &str) -> Self;
}

impl Document for amy::Text {
    fn new(content: &str) -> Self {
        amy::Text::new(content)
    }

    fn content(&self) -> &str {
        &self.content
    }

    fn offset(&self, line: u32, character: u32) -> usize {
        self.offset(amy::Position { line, character })
    }

    fn position(&self, offset: usize) -> (u32, u32) {
        let at = self.position(offset);
        (at.line, at.character)
    }

    fn edit(&self, from: (u32, u32), to: (u32, u32), with: &str) -> Self {
        let at = |(line, character)| amy::Position { line, character };
        self.edit(at(from), at(to), with).expect("the right order")
    }
}

struct Text {
    content: Vec<u8>,
    starts: Vec<u32>,
}

impl Text {
    fn from(content: Vec<u8>) -> Text {
        let mut starts = Vec::with_capacity(content.len() / 32 + 1);
        starts.push(0);
        for (i, b) in content.iter().enumerate() {
            if *b == b'\n' || *b == b'\r' && content.get(i + 1) != Some(&b'\n') {
                starts.push(i as u32 + 1);
            }
        }
        Text { content, starts }
    }
}

fn size(first: u8) -> usize {
    match first {
        0..0x80 => 1,
        0..0xe0 => 2,
        0..0xf0 => 3,
        _ => 4,
    }
}

impl Document for Text {
    fn new(content: &str) -> Self {
        Text::from(content.as_bytes().to_vec())
    }

    fn content(&self) -> &str {
        std::str::from_utf8(&self.content).unwrap()
    }

    fn offset(&self, line: u32, character: u32) -> usize {
        let Some(start) = self.starts.get(line as usize) else { return self.content.len() };
        let (mut at, mut units) = (*start as usize, 0);
        while let Some(b) = self.content.get(at).filter(|b| !matches!(b, b'\n' | b'\r')) {
            let size = size(*b);
            units += if size == 4 { 2 } else { 1 };
            if units > character {
                break;
            }
            at += size;
        }
        at
    }

    fn position(&self, offset: usize) -> (u32, u32) {
        let line = self.starts.partition_point(|start| *start as usize <= offset) - 1;
        let (mut at, mut units) = (self.starts[line] as usize, 0);
        while at < offset {
            let size = size(self.content[at]);
            units += if size == 4 { 2 } else { 1 };
            at += size;
        }
        (line as u32, units)
    }

    fn edit(&self, from: (u32, u32), to: (u32, u32), with: &str) -> Self {
        let (from, to) = (self.offset(from.0, from.1), self.offset(to.0, to.1));
        assert!(from <= to, "the wrong order");
        Text::from([&self.content[..from], with.as_bytes(), &self.content[to..]].concat())
    }
}

enum Record<'a> {
    Open(&'a str),
    Edit((u32, u32), (u32, u32), &'a str),
    Ask((u32, u32), usize, u32),
    Close(usize, u64),
}

fn read(mut trace: &str) -> Vec<Record<'_>> {
    let mut records = Vec::new();
    while let Some((line, mut rest)) = trace.split_once('\n') {
        let fields: Vec<_> = line.split(' ').collect();
        let number = |i: usize| fields[i].parse::<u32>().unwrap();
        let mut text = |length: u32| {
            let text = &rest[..length as usize];
            rest = &rest[length as usize + 1..];
            text
        };
        records.push(match fields[0] {
            "O" => Record::Open(text(number(1))),
            "E" => Record::Edit((number(1), number(2)), (number(3), number(4)), text(number(5))),
            "Q" => Record::Ask((number(1), number(2)), number(3) as usize, number(4)),
            _ => Record::Close(number(1) as usize, u64::from_str_radix(fields[2], 16).unwrap()),
        });
        trace = rest;
    }
    records
}

fn hash(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf29ce484222325, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}

fn replay<D: Document>(records: &[Record], check: bool) -> usize {
    let mut sum = 0;
    let mut text = D::new("");
    for record in records {
        match *record {
            Record::Open(content) => text = D::new(content),
            Record::Edit(from, to, with) => text = text.edit(from, to, with),
            Record::Ask((line, character), offset, back) => {
                let at = text.offset(line, character);
                let place = text.position(at);
                assert!(!check || (at, place) == (offset, (line, back)), "{line}:{character} is at {at} ({place:?}) and not at {offset} ({back})");
                sum += at + place.1 as usize;
            }
            Record::Close(length, wanted) => {
                let content = text.content().as_bytes();
                assert!(!check || content.len() == length && hash(content) == wanted, "the final text is wrong");
                sum += content.len();
                text = D::new("");
            }
        }
    }
    sum
}

fn measure<D: Document>(records: &[Record], rounds: usize) {
    let expected = replay::<D>(records, true);
    for _ in 0..rounds {
        let from = Instant::now();
        assert_eq!(replay::<D>(records, false), expected);
        println!("{}", from.elapsed().as_nanos());
    }
}

fn main() {
    let arguments: Vec<_> = std::env::args().collect();
    let trace = std::fs::read_to_string(&arguments[2]).unwrap();
    let (records, rounds) = (read(&trace), arguments[3].parse().unwrap());
    match &arguments[1][..] {
        "amy" => measure::<amy::Text>(&records, rounds),
        _ => measure::<Text>(&records, rounds),
    }
}
