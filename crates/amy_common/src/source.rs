//! Loaded files. All of them share one position space, so a `Span` needs no file number.
use crate::excerpt::{Excerpt, Excerpts};
use crate::look::{self, CYAN, INDENT, MARGIN, RESET};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    pub lo: u32,
    pub hi: u32,
}

#[derive(Debug)]
pub struct Diag {
    /// The default is for mistakes that are not in any file.
    pub span: Span,
    pub msg: String,
    /// Another place that explains the error.
    pub note: Option<(Span, &'static str)>,
}

impl Diag {
    pub fn new(span: Span, msg: impl Into<String>) -> Self {
        Diag { span, msg: msg.into(), note: None }
    }
}

pub type Res<T> = Result<T, Diag>;

pub fn err<T>(span: Span, msg: impl Into<String>) -> Res<T> {
    Err(Diag::new(span, msg))
}

#[derive(Clone, Copy)]
pub struct Source {
    pub text: &'static str,
    /// Position of the first byte in the shared space.
    pub base: u32,
    /// Whether it belongs to the standard library.
    pub standard: bool,
}

impl Source {
    pub fn contains(&self, span: Span) -> bool {
        span.lo >= self.base && span.lo as usize <= self.base as usize + self.text.len()
    }
}

#[derive(Clone, Default)]
pub struct Sources {
    /// How messages name each file, and what is in it.
    files: Vec<(String, Source)>,
    paths: Vec<PathBuf>,
    /// Where the lines of each file start.
    lines: Vec<Vec<u32>>,
}

/// A place in a file, as editors and terminals understand it.
pub struct Position<'a> {
    pub path: &'a str,
    pub row: usize,
    pub column: usize,
}

impl fmt::Display for Position<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}:{}:{}", self.path, self.row, self.column)
    }
}

impl Sources {
    pub fn load(&mut self, path: &Path) -> io::Result<Source> {
        self.open(path, std::fs::read_to_string(path)?.leak())
    }

    /// Adds a file with this text instead of the one on the disk.
    pub fn open(&mut self, path: &Path, text: &'static str) -> io::Result<Source> {
        self.add(path, shown(path), text, false)
    }

    /// Adds a file of the standard library.
    pub fn standard(&mut self, path: &Path, text: &'static str) -> io::Result<Source> {
        self.add(path, path.to_string_lossy().into(), text, true)
    }

    fn add(&mut self, path: &Path, shown: String, text: &'static str, standard: bool) -> io::Result<Source> {
        // One past the previous end, so end-of-file positions stay distinct.
        let base = self.files.last().map_or(0, |(_, s)| s.base as usize + s.text.len() + 1);
        if base + text.len() >= u32::MAX as usize {
            return Err(io::Error::other("the program's source exceeds 4 GB"));
        }
        let source = Source { text, base: base as u32, standard };
        self.put(shown, source);
        self.paths.push(path.into());
        Ok(source)
    }

    /// Adds a file with the position that it has in another `Sources`, after those with smaller ones.
    pub fn put(&mut self, shown: String, source: Source) {
        self.files.push((shown, source));
        self.lines.push([0].into_iter().chain(source.text.match_indices('\n').map(|(at, _)| at as u32 + 1)).collect());
    }

    /// The file that `span` is in, and how messages name it.
    pub fn file_of(&self, span: Span) -> (&str, Source) {
        let (path, source) = &self.files[self.file(span)];
        (path, *source)
    }

    pub fn path(&self, source: Source) -> &str {
        &self.files[self.file(Span { lo: source.base, hi: source.base })].0
    }

    /// Forgets all but the first `count` files.
    pub fn truncate(&mut self, count: usize) {
        self.files.truncate(count);
        self.paths.truncate(count);
        self.lines.truncate(count);
    }

    /// The file that `span` is in, and where that was read from.
    pub fn source(&self, span: Span) -> (&Path, Source) {
        let file = self.file(span);
        (&self.paths[file], self.files[file].1)
    }

    /// The number of the file.
    fn file(&self, span: Span) -> usize {
        self.files.partition_point(|(_, s)| s.base <= span.lo) - 1
    }

    /// `path:line:column`, and below it the first line of what is written there, for the messages of tests.
    pub fn place(&self, span: Span) -> String {
        const LONGEST: usize = 120;
        let (line, marked, _) = self.first_line(span);
        let written = &line[marked];
        let shown = written.char_indices().nth(LONGEST).map_or(written, |(end, _)| &written[..end]);
        let more = if shown.len() < (span.hi - span.lo) as usize { " …" } else { "" };
        let Position { path, row, column } = self.position(span);
        [path, ":", &row.to_string(), ":", &column.to_string(), "\n", shown, more].concat()
    }

    pub fn is_standard(&self, span: Span) -> bool {
        self.files[self.file(span)].1.standard
    }

    pub fn position(&self, span: Span) -> Position<'_> {
        let (line, marked, row) = self.first_line(span);
        Position { path: &self.files[self.file(span)].0, row, column: line[..marked.start].chars().count() + 1 }
    }

    /// The line that `span` starts in, the part of it that belongs to `span`, and its number.
    fn first_line(&self, span: Span) -> (&'static str, std::ops::Range<usize>, usize) {
        let file = self.file(span);
        let (_, Source { text, base, .. }) = self.files[file];
        let (lo, hi) = ((span.lo - base) as usize, (span.hi - base) as usize);
        let row = self.lines[file].partition_point(|start| *start as usize <= lo);
        let start = self.lines[file][row - 1] as usize;
        let end = self.lines[file].get(row).map_or(text.len(), |next| *next as usize - 1);
        let line = &text[start..end];
        let line = line.strip_suffix('\r').unwrap_or(line);
        let from = (lo - start).min(line.len());
        (line, from..(hi - start).clamp(from, line.len()), row)
    }

    /// The first line of what is at `span`, as shown in up to `columns` cells.
    pub fn excerpt(&self, span: Span, columns: usize) -> Excerpt {
        self.next_excerpt(&mut Excerpts::default(), span, columns)
    }

    /// The same for one of many: `last` is the one before it.
    pub fn next_excerpt(&self, last: &mut Excerpts, span: Span, columns: usize) -> Excerpt {
        let (line, marked, _) = self.first_line(span);
        last.show(line, marked, columns)
    }

    /// What is wrong and where, for a screen of that many columns.
    pub fn report(&self, d: &Diag, columns: usize) -> String {
        let mut report = look::error(&d.msg);
        if d.span != Span::default() {
            report += &self.show(d.span, columns);
        }
        if let Some((span, msg)) = d.note {
            report += &format!("\n{INDENT}{msg}\n{}", self.show(span, columns));
        }
        report
    }

    fn show(&self, span: Span, columns: usize) -> String {
        let position = self.position(span);
        let code = look::code(position.row, &self.excerpt(span, columns.max(MIN_COLUMNS) - MARGIN));
        format!("{INDENT}{CYAN}{position}{RESET}\n{code}")
    }
}

/// On screens that are even smaller, lines wrap.
const MIN_COLUMNS: usize = 40;

/// How messages name a file: from the current folder if it is in there, and without the name of the home folder.
pub fn shown(path: &Path) -> String {
    let mut short = std::path::PathBuf::new();
    for part in path.components() {
        // `a/..` is not always the folder that `a` is in.
        if part != std::path::Component::CurDir {
            short.push(part);
        }
    }
    let within = |folder: Option<std::path::PathBuf>, name: &str| {
        let rest = short.strip_prefix(folder.filter(|folder| folder.is_absolute())?).ok()?;
        Some(Path::new(name).join(rest))
    };
    let short = within(std::env::current_dir().ok(), "").or_else(|| within(std::env::home_dir(), "~")).unwrap_or(short.clone());
    // Tabs are between the parts of what a program knows about its source.
    look::escape(&short.to_string_lossy()).replace('\t', "\\t")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(text: &'static str, lo: u32, hi: u32, columns: usize) -> String {
        let mut sources = Sources::default();
        sources.open(Path::new("a.amy"), text).unwrap();
        let report = sources.report(&Diag::new(Span { lo, hi }, "it is wrong"), columns);
        look::plain(&report)
    }

    #[test]
    fn points_at_the_place() {
        let expected = "error it is wrong\n  a.amy:2:4\n  2 │ b(c)\n    │   ^\n";
        assert_eq!(report("a\r\n\tb(c)\r\nd", 6, 7, 80), expected);
        // A mistake can be at the end of the file, and one can go on for lines.
        assert!(report("ab\n", 3, 3, 80).ends_with("a.amy:2:1\n  2 │ \n    │ ^\n"));
        assert!(report("a {\n b\n}", 2, 8, 80).ends_with("  1 │ a {\n    │   ^\n"));
        assert!(report("a", 0, 1, 10).contains("a.amy:1:1"));
    }

    #[test]
    fn paths_are_short() {
        let here = std::env::current_dir().unwrap();
        assert_eq!(shown(Path::new("./src/./a.amy")), "src/a.amy");
        assert_eq!(shown(&here.join("a.amy")), "a.amy");
        assert_eq!(shown(Path::new("../a.amy")), "../a.amy");
        assert_eq!(shown(&std::env::home_dir().unwrap().join("no such/a\x1b.amy")), "~/no such/a\\u{1b}.amy");
        assert_eq!(shown(Path::new("/tmp/a.amy")), "/tmp/a.amy");
    }
}
