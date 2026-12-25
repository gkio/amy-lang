//! Text as an editor sees it. An editor counts lines and UTF-16 units, the compiler counts bytes. Whatever crosses
//! between them does so here.
use std::sync::Arc;

/// Both count from 0. `character` is the number of UTF-16 units before a place in its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub line: u32,
    pub character: u32,
}

/// One revision of a text. It never changes: an edit makes another one.
#[derive(Clone)]
pub struct Text {
    pub content: Arc<str>,
    /// The offset at which each line starts.
    starts: Arc<[u32]>,
}

impl Text {
    pub fn new(content: impl Into<Arc<str>>) -> Text {
        let content = content.into();
        let bytes = content.as_bytes();
        let ends_line = |i: &usize| match bytes[*i] {
            b'\n' => true,
            b'\r' => bytes.get(i + 1) != Some(&b'\n'),
            _ => false,
        };
        let starts = std::iter::once(0).chain((0..bytes.len()).filter(ends_line).map(|i| i as u32 + 1)).collect();
        Text { content, starts }
    }

    /// The offset of a position. As the protocol says, one past the end of a line means that end. One past the last
    /// line means the end of the text, and one inside of a character the start of that.
    pub fn offset(&self, at: Position) -> usize {
        let Some(start) = self.starts.get(at.line as usize) else { return self.content.len() };
        let start = *start as usize;
        let mut units = 0;
        for (i, c) in self.content[start..].char_indices() {
            units += c.len_utf16();
            if matches!(c, '\n' | '\r') || units > at.character as usize {
                return start + i;
            }
        }
        self.content.len()
    }

    pub fn position(&self, offset: usize) -> Position {
        let line = self.starts.partition_point(|start| *start as usize <= offset) - 1;
        let before = &self.content[self.starts[line] as usize..self.content.floor_char_boundary(offset)];
        Position { line: line as u32, character: before.encode_utf16().count() as u32 }
    }

    /// The text with another one in place of what is between two positions, or `None` if they are in the wrong order.
    pub fn edit(&self, from: Position, to: Position, with: &str) -> Option<Text> {
        let (from, to) = (self.offset(from), self.offset(to));
        if from > to {
            return None;
        }
        let content = [&self.content[..from], with, &self.content[to..]].concat();
        let line = self.starts.partition_point(|start| *start as usize <= from);
        let same_line = self.starts.get(line).is_none_or(|start| (*start as usize) > to);
        // Removing the text between CR and LF joins two line breaks into one.
        let joins_crlf = with.is_empty()
            && from > 0
            && self.content.as_bytes()[from - 1] == b'\r'
            && self.content.as_bytes().get(to) == Some(&b'\n');
        if !same_line || joins_crlf || content.len() > u32::MAX as usize
            || self.content.len() > u32::MAX as usize
            || with.bytes().any(|byte| matches!(byte, b'\r' | b'\n'))
        {
            return Some(Text::new(content));
        }
        let starts = if with.len() == to - from || line == self.starts.len() {
            self.starts.clone()
        } else {
            let removed = to - from;
            self.starts.iter().enumerate().map(|(i, &start)| {
                if i < line { start } else { (start as usize - removed + with.len()) as u32 }
            }).collect()
        };
        Some(Text { content: content.into(), starts })
    }
}

#[cfg(test)]
mod tests {
    use super::{Position, Text};

    #[test]
    fn edited_line_starts_match_a_fresh_index() {
        let at = |line, character| Position { line, character };
        for (old, from, to, with, expected) in [
            ("hi\r\nworld", at(0, 0), at(0, 2), "é", "é\r\nworld"),
            ("hi\nworld", at(0, 0), at(0, 2), "xy", "xy\nworld"),
            ("hi\n🌱", at(1, 0), at(1, 1), "x", "hi\nx🌱"),
            ("\rx\nlast", at(1, 0), at(1, 1), "", "\r\nlast"),
            ("abc", at(0, 1), at(0, 2), "\r\n", "a\r\nc"),
        ] {
            let got = Text::new(old).edit(from, to, with).unwrap();
            let fresh = Text::new(expected);
            assert_eq!(got.content, fresh.content);
            assert_eq!(got.starts, fresh.starts);
        }
    }
}
