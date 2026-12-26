//! Lines of source as they are shown: each character with a known number of cells, so that marks below them are right.
use crate::look::escape_char;
use std::ops::Range;

/// Tabs lead to the next multiple of this.
const TAB: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Excerpt {
    pub text: String,
    /// The first marked cell, and how many are.
    pub start: usize,
    pub count: usize,
}

/// The line that was shown last. Often the next one is the same, and a line can be long.
#[derive(Default)]
pub struct Excerpts<'a> {
    /// Without the spaces it starts with.
    line: &'a str,
    starts: Option<Vec<Start>>,
}

/// Where a character of a line starts: at which byte, and in which cell.
struct Start {
    byte: usize,
    cell: usize,
}

impl<'a> Excerpts<'a> {
    /// Shows a line in up to `columns` cells, of which there should be at least 16, without the spaces it starts with.
    /// `marked` are its bytes to mark.
    pub fn show(&mut self, line: &'a str, marked: Range<usize>, columns: usize) -> Excerpt {
        let spaces = (line.len() - line.trim_start().len()).min(marked.start);
        let (line, marked) = (&line[spaces..], marked.start - spaces..marked.end - spaces);
        if !std::ptr::eq(line, self.line) {
            *self = Self { line, starts: starts(line) };
        }
        match &self.starts {
            None => plain_excerpt(line, marked, columns),
            Some(starts) => wide_excerpt(line, starts, marked, columns),
        }
    }
}

/// Where each character starts, and the end of the line. On printable ASCII, for which this is `None`, byte offsets are terminal columns.
fn starts(line: &str) -> Option<Vec<Start>> {
    if line.as_bytes().iter().all(|&b| (b' '..=b'~').contains(&b)) {
        return None;
    }
    Some(all_starts(line))
}

fn all_starts(line: &str) -> Vec<Start> {
    let mut starts = Vec::with_capacity(line.len() + 1);
    let mut cell = 0;
    for (byte, c) in line.char_indices() {
        starts.push(Start { byte, cell });
        cell += cells(c).unwrap_or_else(|| show(c, cell).1);
    }
    starts.push(Start { byte: line.len(), cell });
    starts
}

fn plain_excerpt(line: &str, marked: Range<usize>, columns: usize) -> Excerpt {
    let start = marked.start.min(line.len());
    let count = marked.end.min(line.len()).saturating_sub(start).max(1);
    let total = line.len().max(start + 1);
    if total <= columns {
        return Excerpt { text: line.into(), start, count };
    }
    let left = start.saturating_sub(columns / 3).min(total - columns);
    let right = left + columns;
    let inner = left + usize::from(left > 0)..right - usize::from(right < total);
    let mut text = String::new();
    if left > 0 { text.push('…'); }
    text += &line[inner.start.min(line.len())..inner.end.min(line.len())];
    if right < total { text.push('…'); }
    Excerpt { text, start: start - left, count: count.min(inner.end.max(start + 1) - start) }
}

fn wide_excerpt(line: &str, starts: &[Start], marked: Range<usize>, columns: usize) -> Excerpt {
    let end = starts[starts.len() - 1].cell;
    let cell_of = |byte| starts.get(starts.partition_point(|start| start.byte < byte)).map_or(end, |start| start.cell);
    let start = cell_of(marked.start);
    let count = cell_of(marked.end).saturating_sub(start).max(1);
    // A mark can be right behind the line.
    let total = end.max(start + 1);
    // What is shown for the characters from the one at `first` on that end in or before the cell `last`, and in which cells.
    let pieces = |first: usize, last: usize| {
        let all = line[starts[first].byte..].chars().zip(starts[first..].windows(2)).map(|(c, at)| (at[0].cell..at[1].cell, c));
        all.take_while(move |(cells, _)| cells.end <= last).map(|(cells, c)| (show(c, cells.start).0, cells))
    };
    if total <= columns {
        return Excerpt { text: pieces(0, end).map(|(shown, _)| shown).collect(), start, count };
    }

    // The part of the line around the marks, with a dot in place of what is cut off.
    let left = start.saturating_sub(columns / 3).min(total - columns);
    let right = left + columns;
    let inner = left + usize::from(left > 0)..right - usize::from(right < total);
    let mut text = String::from(if left > 0 { "…" } else { "" });
    let mut at = inner.start;
    for (shown, cells) in pieces(starts.partition_point(|start| start.cell < inner.start), inner.end) {
        // Something wide may have been cut in half.
        text.extend(std::iter::repeat_n(' ', cells.start - at));
        text += &shown;
        at = cells.end;
    }
    if right < total {
        text.extend(std::iter::repeat_n(' ', inner.end - at));
        text.push('…');
    }
    Excerpt { text, start: start - left, count: count.min(inner.end.max(start + 1) - start) }
}

/// What is shown for a character that comes after `before` cells, and how many it takes.
fn show(c: char, before: usize) -> (String, usize) {
    match cells(c) {
        Some(cells) => (c.into(), cells),
        None if c == '\t' => {
            let cells = TAB - before % TAB;
            (" ".repeat(cells), cells)
        }
        None => {
            let mut shown = String::new();
            escape_char(c, &mut shown);
            let cells = shown.len();
            (shown, cells)
        }
    }
}

/// How many cells of a terminal a character takes, or `None` if it does something else or terminals disagree. From
/// EastAsianWidth.txt and the general categories of Unicode 17, joined where nothing is defined in between.
fn cells(c: char) -> Option<usize> {
    Some(match c {
        ' '..='~' => 1,
        // They join what is around them, change its width, or reorder it.
        '\u{ad}' | '\u{61c}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{e0000}'..='\u{e0fff}' => return None,
        _ if c.is_control() => return None,
        // Marks on the character before.
        '\u{300}'..='\u{36f}' | '\u{483}'..='\u{489}' | '\u{591}'..='\u{5bd}' | '\u{610}'..='\u{61a}' | '\u{64b}'..='\u{65f}'
        | '\u{93c}' | '\u{94d}' | '\u{e31}' | '\u{e34}'..='\u{e3a}' | '\u{e47}'..='\u{e4e}' | '\u{1ab0}'..='\u{1aff}'
        | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}' | '\u{302a}'..='\u{302d}' | '\u{3099}' | '\u{309a}' | '\u{fe20}'..='\u{fe2f}' => 0,
        '\u{1100}'..='\u{115f}' | '\u{231a}' | '\u{231b}' | '\u{23e9}'..='\u{23ec}' | '\u{23f0}' | '\u{23f3}' | '\u{25fd}' | '\u{25fe}'
        | '\u{2614}' | '\u{2615}' | '\u{2648}'..='\u{2653}' | '\u{267f}' | '\u{2693}' | '\u{26a1}' | '\u{26aa}' | '\u{26ab}'
        | '\u{26bd}' | '\u{26be}' | '\u{26c4}' | '\u{26c5}' | '\u{26ce}' | '\u{26d4}' | '\u{26ea}' | '\u{26f2}' | '\u{26f3}'
        | '\u{26f5}' | '\u{26fa}' | '\u{26fd}' | '\u{2705}' | '\u{270a}' | '\u{270b}' | '\u{2728}' | '\u{274c}' | '\u{274e}'
        | '\u{2753}'..='\u{2755}' | '\u{2757}' | '\u{2795}'..='\u{2797}' | '\u{27b0}' | '\u{27bf}' | '\u{2b1b}' | '\u{2b1c}'
        | '\u{2b50}' | '\u{2b55}' | '\u{2e80}'..='\u{303e}' | '\u{3041}'..='\u{4dbf}' | '\u{4e00}'..='\u{a4cf}' | '\u{a960}'..='\u{a97c}'
        | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}' | '\u{fe10}'..='\u{fe19}' | '\u{fe30}'..='\u{fe6b}' | '\u{ff01}'..='\u{ff60}'
        | '\u{ffe0}'..='\u{ffe6}' | '\u{16fe0}'..='\u{18dff}' | '\u{1b000}'..='\u{1b2fb}' | '\u{1f004}' | '\u{1f0cf}' | '\u{1f18e}'
        | '\u{1f191}'..='\u{1f19a}' | '\u{1f200}'..='\u{1f320}' | '\u{1f32d}'..='\u{1f335}' | '\u{1f337}'..='\u{1f37c}'
        | '\u{1f37e}'..='\u{1f393}' | '\u{1f3a0}'..='\u{1f3ca}' | '\u{1f3cf}'..='\u{1f3d3}' | '\u{1f3e0}'..='\u{1f3f0}' | '\u{1f3f4}'
        | '\u{1f3f8}'..='\u{1f43e}' | '\u{1f440}' | '\u{1f442}'..='\u{1f4fc}' | '\u{1f4ff}'..='\u{1f53d}' | '\u{1f54b}'..='\u{1f54e}'
        | '\u{1f550}'..='\u{1f567}' | '\u{1f57a}' | '\u{1f595}' | '\u{1f596}' | '\u{1f5a4}' | '\u{1f5fb}'..='\u{1f64f}'
        | '\u{1f680}'..='\u{1f6c5}' | '\u{1f6cc}' | '\u{1f6d0}'..='\u{1f6d2}' | '\u{1f6d5}'..='\u{1f6df}' | '\u{1f6eb}' | '\u{1f6ec}'
        | '\u{1f6f4}'..='\u{1f6fc}' | '\u{1f7e0}'..='\u{1f7f0}' | '\u{1f90c}'..='\u{1f93a}' | '\u{1f93c}'..='\u{1f945}'
        | '\u{1f947}'..='\u{1f9ff}' | '\u{1fa70}'..='\u{1faff}' | '\u{20000}'..='\u{3fffd}' => 2,
        _ => 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The marked part of a line, in brackets, and what is shown with a mark for each cell of it.
    fn shown(line: &str, columns: usize) -> (String, String) {
        let (before, rest) = line.split_once('[').unwrap();
        let (marked, after) = rest.split_once(']').unwrap();
        let line = [before, marked, after].concat();
        let Excerpt { text, start, count } = Excerpts::default().show(&line, before.len()..before.len() + marked.len(), columns);
        (text, " ".repeat(start) + &"^".repeat(count))
    }

    #[test]
    fn marks_are_below_what_they_mark() {
        let same = |line, text: &str, marks: &str| assert_eq!(shown(line, 72), (text.into(), marks.into()));
        same("return [at(i)]", "return at(i)", "       ^^^^^");
        same("\ta\t[b]", "a   b", "    ^");
        same("日本 [é] x", "日本 é x", "     ^");
        same("e\u{301} [x]", "e\u{301} x", "  ^");
        same("👩\u{200d}💻[x]", "👩\\u{200d}💻x", "            ^");
        same("[日本]", "日本", "^^^^");
        same("f([\x1b])", "f(\\u{1b})", "  ^^^^^^");
        // Behind the end, and nothing at all.
        same("let x =[]", "let x =", "       ^");
        same("[]", "", "^");
    }

    #[test]
    fn long_lines_are_cut() {
        let line = format!("{}[needle]{}", "a".repeat(100), "b".repeat(100));
        assert_eq!(shown(&line, 32), (format!("…{}needle{}…", "a".repeat(9), "b".repeat(15)), format!("{}^^^^^^", " ".repeat(10))));
        assert_eq!(shown(&format!("[needle]{}", "b".repeat(100)), 32).0, format!("needle{}…", "b".repeat(25)));
        assert_eq!(shown(&format!("{}[needle]", "a".repeat(100)), 32), (format!("…{}needle", "a".repeat(25)), format!("{}^^^^^^", " ".repeat(26))));
        // Marks do not go on where the line does not.
        assert_eq!(shown(&format!("[{}]", "a".repeat(100)), 32).1, "^".repeat(31));
    }

    #[test]
    fn printable_ascii_matches_cell_renderer() {
        let line = "amy[0] += 42; ".repeat(6);
        for columns in [16, 32, 74, 120] {
            for start in 0..=line.len() {
                for end in start..=line.len() {
                    let marked = start..end;
                    assert_eq!(plain_excerpt(&line, marked.clone(), columns), wide_excerpt(&line, &all_starts(&line), marked, columns));
                }
            }
        }
    }

    /// Whatever is in a line, it fits, and the marks are within it or right behind.
    #[test]
    fn every_window_fits() {
        let line = "\tif (名前 == \"é👩\u{200d}💻\") 日本語日本語日本語\t+ e\u{301}\u{301}x()";
        for columns in 16..80 {
            for (from, _) in line.char_indices() {
                for (to, _) in line.char_indices().filter(|(to, _)| *to >= from) {
                    let Excerpt { text, start, count } = Excerpts::default().show(line, from..to, columns);
                    let mut width = 0;
                    for c in text.chars() {
                        width += cells(c).expect("nothing uncertain is shown");
                    }
                    assert!(width <= columns && start + count <= width.max(start + 1), "{from}..{to} in {columns}: {text}");
                }
            }
        }
    }
}
