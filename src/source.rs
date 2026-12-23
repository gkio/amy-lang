//! Loaded files. All of them share one position space, so a `Span` needs no file number.
use std::io;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    pub lo: u32,
    pub hi: u32,
}

#[derive(Debug)]
pub struct Diag {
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
}

#[derive(Default)]
pub struct Sources {
    files: Vec<(String, Source)>,
}

impl Sources {
    pub fn load(&mut self, path: &str) -> io::Result<Source> {
        self.add(path, std::fs::read_to_string(path)?.leak())
    }

    pub fn add(&mut self, path: &str, text: &'static str) -> io::Result<Source> {
        // One past the previous end, so end-of-file positions stay distinct.
        let base = self.files.last().map_or(0, |(_, s)| s.base as usize + s.text.len() + 1);
        if base + text.len() >= u32::MAX as usize {
            return Err(io::Error::other("the program's source exceeds 4 GB"));
        }
        let source = Source { text, base: base as u32 };
        self.files.push((path.to_string(), source));
        Ok(source)
    }

    fn file(&self, span: Span) -> &(String, Source) {
        &self.files[self.files.partition_point(|(_, s)| s.base <= span.lo) - 1]
    }

    /// `path:line`, for messages the compiled program prints.
    pub fn line(&self, span: Span) -> String {
        let (path, Source { text, base }) = self.file(span);
        let before = &text.as_bytes()[..(span.lo - base) as usize];
        format!("{path}:{}", before.iter().filter(|b| **b == b'\n').count() + 1)
    }

    pub fn report(&self, d: &Diag) -> String {
        let note = d.note.map(|(span, msg)| self.excerpt("note", msg, span));
        self.excerpt("error", &d.msg, d.span) + &note.unwrap_or_default()
    }

    fn excerpt(&self, kind: &str, msg: &str, span: Span) -> String {
        let (path, Source { text, base }) = self.file(span);
        let lo = (span.lo - base) as usize;
        let start = text[..lo].rfind('\n').map_or(0, |i| i + 1);
        let line = text[start..].lines().next().unwrap_or("");
        let row = text[..start].matches('\n').count() + 1;
        let col = text[start..lo].chars().count();
        let end = (span.hi - base) as usize;
        let marked = text.get(lo..end.min(start + line.len())).unwrap_or("");
        let marks = "^".repeat(marked.chars().count().max(1));
        format!("{kind}: {msg}\n --> {path}:{row}:{}\n  | {line}\n  | {}{marks}\n", col + 1, " ".repeat(col))
    }
}
