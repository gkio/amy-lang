//! Text as an editor sees it. An editor counts lines and UTF-16 units, the compiler counts bytes. Whatever crosses
//! between them does so here.
use std::ops::Range;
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
        let starts = std::iter::once(0).chain(starts_after(content.as_bytes(), 0..content.len())).collect();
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
        let content: Arc<str> = [&self.content[..from], with, &self.content[to..]].concat().into();
        // Whether a line starts somewhere depends on the bytes before and after that place only. So all starts before the
        // edit stay, and those after it move.
        let end = from + with.len();
        let (before, after) = (self.starts.partition_point(|start| (*start as usize) < from).max(1), self.starts.partition_point(|start| *start as usize <= to));
        let mut starts = Vec::with_capacity(self.starts.len() + 1);
        starts.extend_from_slice(&self.starts[..before]);
        starts.extend(starts_after(content.as_bytes(), from.saturating_sub(1)..end));
        starts.extend(self.starts[after..].iter().map(|start| (*start as usize - to + end) as u32));
        Some(Text { content, starts: starts.into() })
    }
}

/// The offsets behind those of these places that end a line.
fn starts_after(bytes: &[u8], places: Range<usize>) -> impl Iterator<Item = u32> {
    let ends_line = |i: &usize| match bytes[*i] {
        b'\n' => true,
        b'\r' => bytes.get(i + 1) != Some(&b'\n'),
        _ => false,
    };
    places.filter(ends_line).map(|i| i as u32 + 1)
}
