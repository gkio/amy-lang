//! Divides big files, so that several threads can compile one. Tests do not depend on each other, so the parts of a file can
//! be programs that run one after another.
//!
//! A thread leaves out the tests of the other parts, without which nothing in its own part would be different.
use super::find::Found;
use std::ops::Range;

/// A part of a file, or all of it.
pub struct Piece {
    pub file: usize,
    pub part: usize,
    /// How many parts the file has.
    pub of: usize,
    /// How many bytes that is.
    pub size: u64,
}

/// What every program has takes a while, so parts should not be smaller than this.
const SMALLEST: u64 = 16 << 10;

pub fn divide(found: &[Found], threads: usize) -> Vec<Piece> {
    let parts = |file: &Found| (file.size / SMALLEST).clamp(1, threads as u64);
    let pieces = |(number, file): (usize, &Found)| {
        let of = parts(file);
        let size = (file.size / of).max(1);
        (0..of as usize).map(move |part| Piece { file: number, part, of: of as usize, size })
    };
    found.iter().enumerate().flat_map(pieces).collect()
}

/// How tests start. Others stay in, which only takes longer.
const TEST: &[u8] = b"test(";

/// Finds tests that do not start in the range `own`. Each is between two other tests, so it is a statement for sure. After
/// something else it could belong to an `if`, and before something else that could belong to it.
pub fn others(text: &str, own: &Range<usize>) -> Vec<Range<usize>> {
    let mut scan = Scan { text: text.as_bytes(), at: 0 };
    // Whoever cannot find a part of the file its end has it all.
    scan.tests(own).unwrap_or_default()
}

/// Finds the ends of things without looking closer. If something is not closed, there is no end.
struct Scan<'a> {
    text: &'a [u8],
    at: usize,
}

impl Scan<'_> {
    fn tests(&mut self, own: &Range<usize>) -> Option<Vec<Range<usize>>> {
        let mut found: Vec<Range<usize>> = Vec::new();
        let mut after_test = false;
        // It can be left out if a test comes next, or nothing.
        let mut last = None;
        while let Some(byte) = self.next()? {
            let start = self.at;
            let is_first = start == 0 || self.text[start - 1] == b'\n';
            if is_first && self.text[start..].starts_with(TEST) {
                found.extend(last.take());
                self.at += TEST.len() - 1;
                self.skip()?;
                self.at += usize::from(self.text.get(self.at) == Some(&b';'));
                let is_alone = matches!(self.text[self.at..], [] | [b'\n', ..] | [b'\r', b'\n', ..]);
                last = (after_test && is_alone && !own.contains(&start)).then_some(start..self.at);
                after_test = is_alone;
            } else {
                (after_test, last) = (false, None);
                if matches!(byte, b')' | b']' | b'}') {
                    return None;
                }
                self.skip()?;
            }
        }
        found.extend(last);
        Some(found)
    }

    /// Goes to the next byte that is not in a comment and not a space, or to the end.
    fn next(&mut self) -> Option<Option<u8>> {
        loop {
            match self.text[self.at..] {
                [b' ' | b'\t' | b'\r' | b'\n', ..] => self.at += 1,
                [b'/', b'/', ..] => self.at += self.text[self.at..].iter().position(|b| *b == b'\n').unwrap_or(self.text.len() - self.at),
                [b'/', b'*', ..] => self.at += 4 + self.text[self.at + 2..].windows(2).position(|end| end == b"*/")?,
                [byte, ..] => return Some(Some(byte)),
                [] => return Some(None),
            }
        }
    }

    /// Goes past a text, past what is in brackets, or past one other byte.
    fn skip(&mut self) -> Option<()> {
        // What closes everything that is open. In a template, only its end and `${` count.
        let mut open: Vec<u8> = Vec::new();
        loop {
            let in_template = open.last() == Some(&b'`');
            let byte = if in_template { *self.text.get(self.at)? } else { self.next()?? };
            self.at += 1;
            match byte {
                b'\\' if in_template => self.at += 1,
                b'$' if in_template && self.text.get(self.at) == Some(&b'{') => {
                    self.at += 1;
                    open.push(b'}');
                }
                _ if in_template && byte != b'`' => {}
                b'(' => open.push(b')'),
                b'[' => open.push(b']'),
                b'{' => open.push(b'}'),
                b'`' if !in_template => open.push(b'`'),
                b')' | b']' | b'}' | b'`' => {
                    open.pop_if(|end| *end == byte)?;
                }
                b'"' | b'\'' => self.text(byte)?,
                _ => {}
            }
            if open.is_empty() {
                return Some(());
            }
        }
    }

    /// Goes past the rest of a text. It ends in its line.
    fn text(&mut self, quote: u8) -> Option<()> {
        loop {
            match *self.text.get(self.at)? {
                b'\\' => self.at += 2,
                b'\n' => return None,
                byte => {
                    self.at += 1;
                    if byte == quote {
                        return Some(());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is left without the other tests, if none of them is the own one.
    fn left(text: &str) -> String {
        let mut left = text.to_string();
        others(text, &(0..0)).into_iter().rev().for_each(|other| left.replace_range(other, "|"));
        left
    }

    #[test]
    fn leaves_out_tests_after_tests() {
        assert_eq!(left("test(1)\ntest(2);\n\n// test(\ntest(3)"), "test(1)\n|\n\n// test(\n|");
        assert_eq!(left("test('a', t => {\n  t.ok(\")\")\n})\r\ntest(`${f(`}`, { a: 1 })}\\``)\r\n"), "test('a', t => {\n  t.ok(\")\")\n})\r\n|\r\n");
        let text = "test(1)\ntest(2)\ntest(3)\n";
        assert_eq!(others(text, &(8..16)), vec![16..23; 1]);
    }

    #[test]
    fn keeps_what_could_be_something_else() {
        for text in [
            "if (a)\ntest(1)\n",
            "test(1)\nif (a)\ntest(2)\n",
            "test(1)\n  test(2)\n",
            "test(1)\ntest(2)\n  && f()\n",
            "test(1) + 1\ntest(2)\n",
            "test(1)\nconst a = 1\ntest(2)\n",
            "function f() {\ntest(1)\ntest(2)\n}\n",
            "/*\ntest(1)\ntest(2)\n*/",
            "test(1)\ntest(2)\ntest(')\n",
            "test(1)\ntest(2)\n}",
            "test(1)\ntest(2]\n",
        ] {
            assert_eq!(left(text), text);
        }
    }
}
