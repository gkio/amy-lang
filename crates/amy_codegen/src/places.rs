//! What a compiled program knows about its source, to say where it failed. Kept as rows of text, which `std/core.amy`
//! reads: there is nothing in them that a loader would have to adjust, and only failures look at them.
use amy_ast::intern::Map;
use amy_common::excerpt::Excerpts;
use amy_common::look::MARGIN;
use amy_common::source::{Source, Sources, Span};
use std::collections::HashMap;

/// How many cells of a line are shown, on screens with 120, 80 and 40 columns.
const WIDTHS: [usize; 3] = [120 - MARGIN, 80 - MARGIN, 40 - MARGIN];

/// The calls that a failure can come from. They only become text when that is needed, which takes much longer.
#[derive(Default)]
pub struct Places {
    /// The names of the functions with such calls, each once.
    functions: Vec<String>,
    numbers: Map<String, u32>,
    /// The names of those that can have called themselves without a trace of it.
    repeating: Vec<String>,
    calls: Vec<Call>,
    known: Map<Call, u32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Call {
    /// Index into `functions`.
    function: u32,
    span: Span,
    /// Whether a report can point at it.
    points: bool,
}

/// Where there is no place.
const NOWHERE: u32 = 0;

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
    /// The number of a call in the function with this name. A report can point at it if what it calls is not the program's
    /// own.
    pub fn call(&mut self, sources: &Sources, function: &str, span: Span, points: bool) -> u32 {
        if span == Span::default() {
            return NOWHERE;
        }
        let points = points && !sources.is_standard(span);
        // Without marks, only the start shows.
        let span = if points { span } else { Span { lo: span.lo, hi: span.lo } };
        let call = Call { function: self.function(function), span, points };
        *self.known.entry(call).or_insert_with(|| {
            self.calls.push(call);
            self.calls.len() as u32
        })
    }

    fn function(&mut self, name: &str) -> u32 {
        if let Some(number) = self.numbers.get(name) {
            return *number;
        }
        self.functions.push(name.into());
        self.numbers.insert(name.into(), self.functions.len() as u32 - 1);
        self.functions.len() as u32 - 1
    }

    /// Notes that a function can have run several times where a trace shows it once.
    pub fn repeats(&mut self, function: &str) {
        if !self.repeating.iter().any(|name| name == function) {
            self.repeating.push(function.into());
        }
    }

    /// Four texts:
    /// - For each function `program` or `library`, path, name.
    /// - For each call function, row and column. For what a report can point at, there follow start and number of the marks
    ///   and the line, once for each width at which it looks different. Row 0 is for calls that are not in any file.
    /// - Lines of source as they are shown.
    /// - The names of functions that repeat.
    pub fn texts(&self, sources: &Sources) -> [String; 4] {
        let (mut functions, mut calls, mut lines) = (Rows::default(), String::from("\n"), Rows::default());
        let mut last = Excerpts::default();
        for Call { function, span, points } in &self.calls {
            let position = sources.position(*span);
            let whose = if sources.is_standard(*span) { "library" } else { "program" };
            let function = functions.number(format!("{whose}\t{}\t{}", position.path, self.functions[*function as usize]));
            calls += &format!("{function}\t{}\t{}", position.row, position.column);
            let mut shown = Vec::new();
            for width in WIDTHS.into_iter().filter(|_| *points) {
                let excerpt = sources.next_excerpt(&mut last, *span, width);
                if shown.last() != Some(&excerpt) {
                    shown.push(excerpt);
                }
            }
            // The widest comes first. One that is there for a width also fits all others that have none of their own.
            for excerpt in shown {
                calls += &format!("\t{}\t{}\t{}", excerpt.start, excerpt.count, lines.number(excerpt.text));
            }
            calls.push('\n');
        }
        let repeating = self.repeating.iter().map(|name| format!("\n{name}\n")).collect();
        [functions.text, calls, lines.text, repeating]
    }

    /// What `texts` needs, for another process. It starts with its size. Functions that repeat are not in it, since only
    /// optimized programs have them.
    pub fn pack(&self, sources: &Sources) -> Vec<u8> {
        let mut packed = Vec::with_capacity(16 * self.calls.len() + 1024);
        add_number(&mut packed, 0);
        let mut files: Vec<(&str, Source)> = Vec::new();
        for Call { span, .. } in &self.calls {
            if !files.iter().rev().any(|(_, file)| file.contains(*span)) {
                files.push(sources.file_of(*span));
            }
        }
        files.sort_by_key(|(_, file)| file.base);
        add_number(&mut packed, files.len() as u32);
        for (path, Source { text, base, standard }) in files {
            add_text(&mut packed, path);
            add_number(&mut packed, base);
            add_number(&mut packed, standard.into());
            // The other process also has the standard library.
            add_text(&mut packed, if standard { "" } else { text });
        }
        add_number(&mut packed, self.functions.len() as u32);
        self.functions.iter().for_each(|name| add_text(&mut packed, name));
        add_number(&mut packed, self.calls.len() as u32);
        for Call { function, span, points } in &self.calls {
            [*function, span.lo, span.hi, (*points).into()].into_iter().for_each(|number| add_number(&mut packed, number));
        }
        let size = packed.len() as u32;
        packed[..size_of::<u32>()].copy_from_slice(&size.to_le_bytes());
        packed
    }

    /// The `texts` of places that were packed. `standard` knows what is in the files of the standard library.
    pub fn unpack(mut packed: &[u8], standard: impl Fn(&str) -> &'static str) -> [String; 4] {
        let packed = &mut packed;
        number(packed);
        let mut sources = Sources::default();
        for _ in 0..number(packed) {
            let path = text(packed).to_string();
            let (base, is_standard) = (number(packed), number(packed) == 1);
            let own = text(packed);
            let text = if is_standard { standard(&path) } else { own.to_string().leak() };
            sources.put(path, Source { text, base, standard: is_standard });
        }
        let functions = (0..number(packed)).map(|_| text(packed).to_string()).collect();
        let calls = 0..number(packed);
        let calls = calls.map(|_| Call { function: number(packed), span: Span { lo: number(packed), hi: number(packed) }, points: number(packed) == 1 });
        Places { functions, calls: calls.collect(), ..Places::default() }.texts(&sources)
    }
}

fn add_number(packed: &mut Vec<u8>, number: u32) {
    packed.extend_from_slice(&number.to_le_bytes());
}

fn add_text(packed: &mut Vec<u8>, text: &str) {
    add_number(packed, text.len() as u32);
    packed.extend_from_slice(text.as_bytes());
}

fn number(packed: &mut &[u8]) -> u32 {
    let (number, rest) = packed.split_first_chunk().expect("`pack` wrote it");
    *packed = rest;
    u32::from_le_bytes(*number)
}

fn text<'a>(packed: &mut &'a [u8]) -> &'a str {
    let size = number(packed) as usize;
    let (text, rest) = packed.split_at(size);
    *packed = rest;
    str::from_utf8(text).expect("`pack` wrote it")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_say_where_calls_are() {
        let mut sources = Sources::default();
        sources.standard("std/a.amy".as_ref(), "f(1)\ng(2)").unwrap();
        let mut places = Places::default();
        let mut call = |function, lo, hi| places.call(&sources, function, Span { lo, hi }, true);
        assert_eq!([call("", 0, 0), call("f", 5, 9), call("f", 5, 9), call("f", 0, 4), call("g", 5, 9)], [0, 1, 1, 2, 3]);
        places.repeats("f");
        let texts = ["library\tstd/a.amy\tf\nlibrary\tstd/a.amy\tg\n", "\n0\t2\t1\n0\t1\t1\n1\t2\t1\n", "", "\nf\n"];
        assert_eq!(places.texts(&sources), texts);
        assert_eq!(Places::unpack(&places.pack(&sources), |_| "f(1)\ng(2)")[..3], texts[..3]);
    }
}
