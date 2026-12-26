//! Source text to tokens. Newlines matter only as statement terminators (`Token::nl`).
use amy_ast::intern::Name;
use amy_ast::symbol::{KEYWORDS, PUNCT};
use amy_ast::symbol::Sym::{self, *};
use amy_common::source::{err, Res, Source, Span};
use crate::markup::{Hole, Place, Tag};
use std::ops::Range;

/// For each ASCII byte, the range of `PUNCT` entries that start with it.
const BY_FIRST_BYTE: [(u8, u8); 128] = {
    let mut table = [(0, 0); 128];
    let mut i = 0;
    while i < PUNCT.len() {
        let slot = &mut table[PUNCT[i].0.as_bytes()[0] as usize];
        if slot.1 == 0 {
            slot.0 = i as u8;
        }
        slot.1 = i as u8 + 1;
        i += 1;
    }
    table
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tok {
    Ident(Name),
    Str(Name),
    Sym(Sym),
    /// The `<` of a bracketed list followed by `(`, as in `f<T>(x)`. A plain `<` compares.
    TypeArgs,
    /// Index into `Tokens::numbers`.
    Int(u32),
    /// Index into `Tokens::numbers`, which holds the bits of the `f64`.
    Float(u32),
    /// A template literal is `TemplateOpen`, then `Str` and `HoleOpen ... HoleClose` in any
    /// order, then `TemplateClose`.
    TemplateOpen,
    HoleOpen,
    HoleClose,
    TemplateClose,
    /// An element is `TagOpen`, then attributes, then `TagEnd`, what is in it, and `TagClose`. The last one is always there, also
    /// for `<br>` and where HTML lets a file leave it out. What is in it are elements, `Str`, and `HoleOpen ... HoleClose` with
    /// code. A name that starts with a small letter is in small letters.
    TagOpen(Name),
    /// Its value follows, if it has one: `Str`, `HoleOpen ... HoleClose`, or a template.
    Attr(Name),
    TagEnd,
    TagClose(Name),
    Eof,
}

#[derive(Clone, Copy, Debug)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
    /// A newline separates this token from the previous one.
    pub nl: bool,
}

const _: () = assert!(size_of::<Token>() == 20);

pub struct Tokens {
    pub list: Vec<Token>,
    pub numbers: Vec<u64>,
}

pub fn lex(source: Source) -> Res<Tokens> {
    lex_without(source, Vec::new())
}

/// Leaves out some parts of the text, given in order, each of which starts where a token does.
pub fn lex_without(source: Source, mut others: Vec<Range<usize>>) -> Res<Tokens> {
    others.reverse();
    let mut lexer = Lexer { others, ..Lexer::new(source) };
    lexer.run()?;
    Ok(lexer.out)
}

/// As much as there is of a text that someone is still writing. At the cursor, if there is one, stands a name in any
/// case: the word that it touches, or else an empty one.
pub fn lex_partly(source: Source, cursor: Option<usize>) -> Tokens {
    let mut lexer = Lexer { partly: true, cursor, ..Lexer::new(source) };
    lexer.run().expect("no mistake stops it");
    lexer.out
}

pub(crate) struct Lexer {
    pub(crate) source: Source,
    pub(crate) bytes: &'static [u8],
    pub(crate) pos: usize,
    pub(crate) out: Tokens,
    /// What each `}` ends that is not an ordinary one, and how many `{` are open inside it.
    pub(crate) holes: Vec<(Hole, u32)>,
    /// The elements that are open.
    pub(crate) tags: Vec<Tag>,
    /// Token indices of `<` that may still open type arguments.
    angles: Vec<u32>,
    /// The `<` matched by the token just pushed, if that was its `>`.
    closed: Option<u32>,
    /// Whether to go on after a mistake.
    pub(crate) partly: bool,
    cursor: Option<usize>,
    /// What to leave out, the next one last.
    others: Vec<Range<usize>>,
}

pub fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

pub fn is_number_type(name: &str) -> bool {
    matches!(name, "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f32" | "f64")
}

impl Lexer {
    fn new(source: Source) -> Lexer {
        // Some editors mark a file as UTF-8 this way.
        let mark = if source.text.starts_with('\u{feff}') { 3 } else { 0 };
        // A first line like `#!/usr/bin/env -S amy run` tells the system how to run the file, and nothing else.
        let script = source.text[mark..].starts_with("#!");
        Lexer {
            source,
            bytes: source.text.as_bytes(),
            pos: if script { source.text.find('\n').unwrap_or(source.text.len()) } else { mark },
            // Code averages a token per three or four bytes; guessing low costs one regrowth.
            out: Tokens { list: Vec::with_capacity(source.text.len() / 4 + 1), numbers: Vec::new() },
            holes: Vec::new(),
            tags: Vec::new(),
            angles: Vec::new(),
            closed: None,
            partly: false,
            cursor: None,
            others: Vec::new(),
        }
    }

    pub(crate) fn peek(&self, ahead: usize) -> u8 {
        self.bytes.get(self.pos + ahead).copied().unwrap_or(0)
    }

    pub(crate) fn span(&self, lo: usize) -> Span {
        Span { lo: self.source.base + lo as u32, hi: self.source.base + self.pos as u32 }
    }

    pub(crate) fn mistake(&self, span: Span, msg: impl Into<String>) -> Res<()> {
        if self.partly { Ok(()) } else { err(span, msg) }
    }

    pub(crate) fn push(&mut self, tok: Tok, lo: usize, nl: bool) {
        self.match_angles(tok);
        self.out.list.push(Token { tok, span: self.span(lo), nl });
    }

    /// Pairs `<` with `>` as tokens arrive, so telling a generic call from a comparison costs
    /// the parser no lookahead. Anything that cannot occur in a type rules out every open `<`.
    fn match_angles(&mut self, tok: Tok) {
        let closed = self.closed.take();
        match tok {
            Tok::Sym(Lt) => self.angles.push(self.out.list.len() as u32),
            Tok::Sym(Gt) => self.closed = self.angles.pop(),
            Tok::Sym(LParen) => {
                if let Some(open) = closed {
                    self.out.list[open as usize].tok = Tok::TypeArgs;
                }
            }
            Tok::Ident(_) | Tok::Sym(Comma | LBracket | RBracket | Pipe | Null | RParen | Arrow | Colon) => {}
            Tok::Int(_) if self.is_length() => {}
            _ => self.angles.clear(),
        }
    }

    /// Whether a number here is the length of a type, as in `u8[4]`, and not a place, as in `f(a < b[4], c > (d))`.
    fn is_length(&self) -> bool {
        let [.., Token { tok: Tok::Ident(name), .. }, Token { tok: Tok::Sym(LBracket), .. }] = &self.out.list[..] else { return false };
        let name = name.text();
        // `Point` is a type, but `LIMITS` is a constant.
        is_number_type(name) || name == "bool" || name.starts_with(char::is_uppercase) && name.contains(char::is_lowercase)
    }

    fn run(&mut self) -> Res<()> {
        loop {
            let nl = self.skip_trivia()?;
            let lo = self.pos;
            if self.cursor == Some(lo) && !is_word(self.peek(0)) {
                self.cursor = None;
                self.push(Tok::Ident(Name::new("")), lo, nl);
                continue;
            }
            if lo == self.bytes.len() {
                match self.holes.last() {
                    Some((Hole::Template, _)) => self.mistake(self.span(lo), "unterminated `${` in template literal")?,
                    Some(_) => self.mistake(self.span(lo), "expected `}`, found end of input")?,
                    None => {}
                }
                self.push(Tok::Eof, lo, nl);
                return Ok(());
            }
            let tok = match self.bytes[lo] {
                b'`' => {
                    self.pos += 1;
                    self.push(Tok::TemplateOpen, lo, nl);
                    self.template_text(lo)?;
                    continue;
                }
                b'0'..=b'9' => self.number()?,
                quote @ (b'"' | b'\'') => {
                    self.pos += 1;
                    let text = self.text(lo, "unterminated string", |s| s.peek(0) == quote, true)?;
                    self.pos += (self.peek(0) == quote) as usize;
                    Tok::Str(text)
                }
                b if is_word(b) => self.word(),
                b'<' if self.starts_tag(nl) => {
                    self.begin_tag(nl)?;
                    continue;
                }
                _ => Tok::Sym(self.punct()?),
            };
            match (tok, self.holes.last_mut()) {
                (Tok::Sym(RBrace), Some((hole, 0))) => {
                    let hole = *hole;
                    self.holes.pop();
                    self.push(Tok::HoleClose, lo, nl);
                    match hole {
                        Hole::Template => self.template_text(lo)?,
                        Hole::Child => self.markup(Place::Content)?,
                        Hole::Value => self.markup(Place::Tag)?,
                        Hole::Quoted(quote) => self.markup(Place::Quoted(quote))?,
                    }
                    continue;
                }
                (Tok::Sym(LBrace), Some((_, open))) => *open += 1,
                (Tok::Sym(RBrace), Some((_, open))) => *open -= 1,
                _ => {}
            }
            self.push(tok, lo, nl);
        }
    }

    /// Skips whitespace and comments; reports whether a newline was crossed.
    fn skip_trivia(&mut self) -> Res<bool> {
        let mut nl = false;
        loop {
            if self.cursor == Some(self.pos) {
                return Ok(nl);
            }
            if let Some(other) = self.others.pop_if(|other| other.start == self.pos) {
                self.pos = other.end;
            }
            match (self.peek(0), self.peek(1)) {
                (b'\n', _) => {
                    nl = true;
                    self.pos += 1;
                }
                (b' ' | b'\t' | b'\r', _) => self.pos += 1,
                (b'/', b'/') => {
                    while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
                        self.pos += 1;
                    }
                    // The end of the line still belongs to the comment.
                    self.cursor = self.cursor.filter(|cursor| *cursor != self.pos);
                }
                (b'/', b'*') => {
                    let lo = self.pos;
                    let Some(len) = self.source.text[lo + 2..].find("*/") else {
                        self.pos += 2;
                        self.mistake(self.span(lo), "unterminated comment")?;
                        self.pos = self.bytes.len();
                        return Ok(nl);
                    };
                    self.pos = lo + 2 + len + 2;
                    nl |= self.bytes[lo..self.pos].contains(&b'\n');
                }
                _ => return Ok(nl),
            }
        }
    }

    fn word(&mut self) -> Tok {
        let lo = self.pos;
        while is_word(self.peek(0)) {
            self.pos += 1;
        }
        let name = Name::new(&self.source.text[lo..self.pos]);
        // `for` may become `format`.
        let unfinished = self.cursor.take_if(|cursor| (lo..=self.pos).contains(cursor)).is_some();
        match KEYWORDS.get(name.index()) {
            Some((_, sym)) if !unfinished => Tok::Sym(*sym),
            _ => Tok::Ident(name),
        }
    }

    fn punct(&mut self) -> Res<Sym> {
        let lo = self.pos;
        let rest = &self.bytes[lo..];
        let (start, end) = BY_FIRST_BYTE.get(rest[0] as usize).copied().unwrap_or((0, 0));
        let group = &PUNCT[start as usize..end as usize];
        // The last entry of a group is the single byte that selected it, so only longer
        // spellings need comparing.
        let Some(((_, single), longer)) = group.split_last() else {
            let c = self.source.text[lo..].chars().next().unwrap();
            self.pos += c.len_utf8();
            self.mistake(self.span(lo), format!("unexpected character `{c}`"))?;
            return Ok(Semi);
        };
        let hit = longer.iter().find(|(text, _)| rest.starts_with(text.as_bytes()));
        let (len, sym) = hit.map_or((1, *single), |(text, sym)| (text.len(), *sym));
        self.pos += len;
        Ok(sym)
    }

    fn number(&mut self) -> Res<Tok> {
        let lo = self.pos;
        let radix = match (self.peek(0), self.peek(1)) {
            (b'0', b'x') => 16,
            (b'0', b'o') => 8,
            (b'0', b'b') => 2,
            _ => 10,
        };
        if radix != 10 {
            self.pos += 2;
        }
        let digits = self.pos;
        let mut float = false;
        loop {
            match self.peek(0) {
                b'.' if radix == 10 && !float && self.peek(1).is_ascii_digit() => float = true,
                b'e' | b'E' if radix == 10 => {
                    float = true;
                    if matches!(self.peek(1), b'+' | b'-') {
                        self.pos += 1;
                    }
                }
                b if is_word(b) => {}
                _ => break,
            }
            self.pos += 1;
        }
        let text = self.source.text[digits..self.pos].replace('_', "");
        let bits = if float { text.parse().ok().map(f64::to_bits) } else { u64::from_str_radix(&text, radix).ok() };
        if bits.is_none() {
            self.mistake(self.span(lo), "invalid number literal, or it does not fit in 64 bits")?;
        }
        let index = self.out.numbers.len() as u32;
        self.out.numbers.push(bits.unwrap_or(0));
        Ok(if float { Tok::Float(index) } else { Tok::Int(index) })
    }

    /// Lexes template text up to the closing backtick or the next `${`.
    fn template_text(&mut self, open: usize) -> Res<()> {
        let lo = self.pos;
        let ends = |s: &Self| s.peek(0) == b'`' || (s.peek(0) == b'$' && s.peek(1) == b'{');
        let text = self.text(open, "unterminated template literal", ends, false)?;
        if self.pos > lo {
            self.push(Tok::Str(text), lo, false);
        }
        let lo = self.pos;
        if self.peek(0) != b'$' {
            self.pos = (lo + 1).min(self.bytes.len());
            self.push(Tok::TemplateClose, lo, false);
        } else {
            self.pos += 2;
            self.push(Tok::HoleOpen, lo, false);
            self.holes.push((Hole::Template, 0));
        }
        Ok(())
    }

    /// Reads characters until `ends`. Text without escapes is borrowed from the source.
    fn text(&mut self, open: usize, unterminated: &str, ends: impl Fn(&Self) -> bool, one_line: bool) -> Res<Name> {
        let mut run = self.pos;
        let mut decoded = String::new();
        while !ends(self) {
            if self.pos == self.bytes.len() || (one_line && self.bytes[self.pos] == b'\n') {
                self.mistake(self.span(open), unterminated)?;
                break;
            }
            if self.bytes[self.pos] != b'\\' {
                self.pos += 1;
                continue;
            }
            decoded.push_str(&self.source.text[run..self.pos]);
            decoded.push(self.escape()?);
            run = self.pos;
        }
        let last = &self.source.text[run..self.pos];
        if decoded.is_empty() {
            return Ok(Name::new(last));
        }
        decoded.push_str(last);
        Ok(Name::new(decoded.leak()))
    }

    fn escape(&mut self) -> Res<char> {
        let lo = self.pos;
        let code = self.peek(1);
        self.pos += 2;
        Ok(match code {
            b'n' => '\n',
            b't' => '\t',
            b'r' => '\r',
            b'0' => '\0',
            b'\\' | b'"' | b'\'' | b'`' | b'$' => code as char,
            // The number of a character, as in JavaScript, and not a byte of the text.
            b'x' => {
                let digits = (0..2).take_while(|&i| self.peek(i).is_ascii_hexdigit()).count();
                let code = u8::from_str_radix(&self.source.text[self.pos..self.pos + digits], 16);
                self.pos += digits;
                if digits < 2 {
                    self.mistake(self.span(lo), "`\\x` needs two hexadecimal digits")?;
                }
                code.map_or(char::REPLACEMENT_CHARACTER, char::from)
            }
            b'u' if self.peek(0) == b'{' => {
                let hex = self.source.text[self.pos + 1..].split('}').next().unwrap();
                let decoded = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
                self.pos = (self.pos + hex.len() + 2).min(self.bytes.len());
                if decoded.is_none() {
                    self.mistake(self.span(lo), "invalid unicode escape")?;
                }
                decoded.unwrap_or(char::REPLACEMENT_CHARACTER)
            }
            _ => {
                self.pos = lo + 1;
                self.mistake(self.span(lo), "unknown escape sequence")?;
                '\\'
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lex_str(src: &str) -> Res<Tokens> {
        lex(Source { text: src.to_string().leak(), base: 0, standard: false })
    }

    fn toks(src: &str) -> Vec<Tok> {
        lex_str(src).unwrap().list.into_iter().map(|t| t.tok).collect()
    }

    #[test]
    fn every_symbol_lexes_to_itself() {
        for (text, sym) in KEYWORDS.iter().chain(PUNCT) {
            assert_eq!(toks(text), [Tok::Sym(*sym), Tok::Eof], "{text}");
        }
    }

    #[test]
    fn numbers() {
        let t = lex_str("0xff 1_000 7 2.5 1e-3").unwrap();
        assert_eq!(t.numbers, [255, 1000, 7, 2.5f64.to_bits(), 0.001f64.to_bits()]);
        assert_eq!(t.list.iter().filter(|t| matches!(t.tok, Tok::Float(_))).count(), 2);
    }

    #[test]
    fn method_call_on_integer_is_not_a_float() {
        assert_eq!(toks("1.x"), [Tok::Int(0), Tok::Sym(Dot), Tok::Ident(Name::new("x")), Tok::Eof]);
    }

    #[test]
    fn template_holes_may_contain_braces_and_templates() {
        use Tok::*;
        let a = Name::new("a");
        let b = Name::new("}");
        assert_eq!(
            toks("`a${ {`}`} }`"),
            [TemplateOpen, Str(a), HoleOpen, Sym(LBrace), TemplateOpen, Str(b), TemplateClose, Sym(RBrace), HoleClose, TemplateClose, Eof]
        );
    }

    #[test]
    fn angle_brackets_are_paired() {
        let opens = |src| toks(src).iter().filter(|t| **t == Tok::TypeArgs).count();
        for (src, n) in [
            ("f<A<B>>(x)", 1), ("x < f<T>(y)", 1), ("a < b && c > (d)", 0), ("a<b>c", 0), ("a < b", 0),
            ("f<u64[4], Point[2]>(x)", 1), ("f(a < b[4], c > (d))", 0), ("f(a < LIMITS[0], c > (d))", 0),
        ] {
            assert_eq!(opens(src), n, "{src}");
        }
    }

    #[test]
    fn escapes() {
        assert_eq!(toks(r#""a\n\u{e9}b""#)[0], Tok::Str(Name::new("a\néb")));
        assert_eq!(toks(r#"'é"x'"#)[0], Tok::Str(Name::new("é\"x")));
    }

    #[test]
    fn hexadecimal_escapes() {
        let text = |src: &str| match toks(src)[..] {
            [Tok::Str(text), Tok::Eof] | [Tok::TemplateOpen, Tok::Str(text), Tok::TemplateClose, Tok::Eof] => text.text(),
            ref other => panic!("{src}: {other:?}"),
        };
        for quote in ['"', '\'', '`'] {
            let decoded = |inside: &str| text(&format!("{quote}{inside}{quote}"));
            assert_eq!(decoded(r"\x1b[0m\x1B"), "\u{1b}[0m\u{1b}");
            assert_eq!(decoded(r"\x00\x7f\x7F\x80\xff\xFF"), "\0\u{7f}\u{7f}\u{80}\u{ff}\u{ff}");
            // Only two digits belong to it, and a backslash of its own does not start one.
            assert_eq!(decoded(r"\x411\x4a\u{1b}"), "A1J\u{1b}");
            assert_eq!(decoded(r"\\x41"), r"\x41");
        }
    }

    #[test]
    fn short_hexadecimal_escapes_are_marked_exactly() {
        for (src, marked) in [
            (r#""a\x""#, r"\x"), (r#""\x4""#, r"\x4"), (r#""\xg1""#, r"\x"), (r"'\x4é'", r"\x4"), (r"`\xé`", r"\x"),
            (r"`\x4${1}`", r"\x4"), (r#""\x"#, r"\x"), (r#""\x4"#, r"\x4"), (r#""\x+1""#, r"\x"), (r#""\x 1""#, r"\x"),
        ] {
            let Err(error) = lex_str(src) else { panic!("{src} should be rejected") };
            assert_eq!(&src[error.span.lo as usize..error.span.hi as usize], marked, "{src}");
            assert_eq!(error.msg, "`\\x` needs two hexadecimal digits");
        }
    }

    #[test]
    fn newline_flag_crosses_comments() {
        let t = lex_str("a /* x\n */ b // c\nd").unwrap();
        assert_eq!(t.list.iter().map(|t| t.nl).collect::<Vec<_>>(), [false, true, true, false]);
    }

    #[test]
    fn malformed_input_is_an_error_not_a_crash() {
        let deep = "`${".repeat(100_000);
        for src in [&deep, "\"abc", "'a\n'", "`a${1", "`a", "/* x", "99999999999999999999", "0x", "\"\\q\"", "\"\\", "\"\\u{", "\"\\é\"", "§", "1e", "é"] {
            assert!(lex_str(src).is_err(), "{:?} should be rejected", &src[..src.len().min(20)]);
        }
        let deep = "<b>".repeat(100_000);
        for src in [&deep, "<b", "<b a", "<b a=", "<b a=\"x", "<b>{1", "<b>{1</b>", "<b>}</b>", "<b></i>", "</b>", "<!--", "<style>", "<script></script>", "<b>&#"] {
            assert!(lex_str(src).is_err(), "{:?} should be rejected", &src[..src.len().min(20)]);
            // Whoever is still writing it gets tokens anyway.
            lex_partly(Source { text: src.to_string().leak(), base: 0, standard: false }, None);
        }
    }
}
