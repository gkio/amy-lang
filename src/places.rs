//! What a compiled program knows about its source, to say where it failed. Kept as rows of text, which `std/core.amy`
//! reads: there is nothing in them that a loader would have to adjust, and only failures look at them.
use crate::look::MARGIN;
use crate::source::{Sources, Span};
use std::collections::HashMap;

/// How many cells of a line are shown, on screens with 120, 80 and 40 columns.
const WIDTHS: [usize; 3] = [120 - MARGIN, 80 - MARGIN, 40 - MARGIN];

pub struct Places {
    /// `program` or `library`, path, name.
    functions: Rows,
    /// The names of those that can have called themselves without a trace of it.
    repeating: Vec<String>,
    /// Function, row and column. For what a report can point at, there follow start and number of the marks and the line,
    /// once for each width at which it looks different. Row 0 is for calls that are not in any file.
    calls: Rows,
    /// Lines of source as they are shown.
    lines: Rows,
    known: HashMap<(usize, Span, bool), usize>,
}

/// Where there is no place.
const NOWHERE: usize = 0;

/// Rows of text, each of them once.
#[derive(Default)]
struct Rows {
    text: String,
    numbers: HashMap<String, usize>,
}

impl Rows {
    fn number(&mut self, row: String) -> usize {
        let next = self.numbers.len();
        *self.numbers.entry(row).or_insert_with_key(|row| {
            self.text += row;
            self.text.push('\n');
            next
        })
    }
}

impl Places {
    pub fn new() -> Places {
        let mut calls = Rows::default();
        assert_eq!(calls.number(String::new()), NOWHERE);
        Places { functions: Rows::default(), repeating: Vec::new(), calls, lines: Rows::default(), known: HashMap::new() }
    }

    /// The number of a call in `function`. A report can point at it if what it calls is not the program's own.
    pub fn call(&mut self, sources: &Sources, function: &str, span: Span, points: bool) -> usize {
        if span == Span::default() {
            return NOWHERE;
        }
        let position = sources.position(span);
        let points = points && !sources.is_standard(span);
        let whose = if sources.is_standard(span) { "library" } else { "program" };
        let function = self.functions.number(format!("{whose}\t{}\t{function}", position.path));
        if let Some(number) = self.known.get(&(function, span, points)) {
            return *number;
        }
        let mut row = format!("{function}\t{}\t{}", position.row, position.column);
        let mut shown = Vec::new();
        for width in WIDTHS.into_iter().filter(|_| points) {
            let excerpt = sources.excerpt(span, width);
            if shown.last() != Some(&excerpt) {
                shown.push(excerpt);
            }
        }
        // The widest comes first. One that is there for a width also fits all others that have none of their own.
        for excerpt in shown {
            row += &format!("\t{}\t{}\t{}", excerpt.start, excerpt.count, self.lines.number(excerpt.text));
        }
        let number = self.calls.number(row);
        self.known.insert((function, span, points), number);
        number
    }

    /// Notes that a function can have run several times where a trace shows it once.
    pub fn repeats(&mut self, function: &str) {
        if !self.repeating.iter().any(|name| name == function) {
            self.repeating.push(function.into());
        }
    }

    /// The rows about functions, calls and lines, and the names of functions that repeat.
    pub fn texts(&self) -> [String; 4] {
        let repeating = self.repeating.iter().map(|name| format!("\n{name}\n")).collect();
        [self.functions.text.clone(), self.calls.text.clone(), self.lines.text.clone(), repeating]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_say_where_calls_are() {
        let mut sources = Sources::default();
        sources.standard("std/a.amy".as_ref(), "f(1)\ng(2)").unwrap();
        let mut places = Places::new();
        let mut call = |function, lo, hi| places.call(&sources, function, Span { lo, hi }, true);
        assert_eq!([call("", 0, 0), call("f", 5, 9), call("f", 5, 9), call("f", 0, 4), call("g", 5, 9)], [0, 1, 1, 2, 3]);
        places.repeats("f");
        let texts = ["library\tstd/a.amy\tf\nlibrary\tstd/a.amy\tg\n", "\n0\t2\t1\n0\t1\t1\n1\t2\t1\n", "", "\nf\n"];
        assert_eq!(places.texts(), texts);
    }
}
