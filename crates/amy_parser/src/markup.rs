//! The tokens of elements, as in `<li class="row">Milk {count}</li>`. A tag can start where a statement can. In there HTML decides
//! what is a token, until the element is closed or a `{` leads back to code.
use crate::lex::{Lexer, Tok};
use amy_ast::intern::Name;
use amy_ast::symbol::Sym::*;
use amy_common::source::Res;

/// What a `{` or `${` is in, where its `}` leads back to.
#[derive(Clone, Copy)]
pub(crate) enum Hole {
    Template,
    /// Between the tags.
    Child,
    /// All of an attribute.
    Value,
    /// A part of an attribute in these quotes.
    Quoted(u8),
}

/// Where in an element the text goes on.
#[derive(Clone, Copy)]
pub(crate) enum Place {
    /// In a tag, before an attribute or the end.
    Tag,
    Content,
    Quoted(u8),
}

pub(crate) struct Tag {
    name: Name,
    /// Where it starts.
    at: usize,
    /// Whether code is around it.
    in_code: bool,
}

/// Elements that never have anything in them.
const EMPTY: [&str; 13] = ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"];

/// What ends a `<p>` that nobody closed.
const BLOCKS: [&str; 30] = [
    "address", "article", "aside", "blockquote", "details", "dialog", "div", "dl", "fieldset", "figcaption", "figure", "footer", "form", "h1", "h2",
    "h3", "h4", "h5", "h6", "header", "hr", "main", "menu", "nav", "ol", "p", "pre", "section", "table", "ul",
];

/// The names of characters in HTML, each with its code.
const ENTITIES: &str = include_str!("entities.txt");

/// Whether a file may leave out `</name>`.
fn ends_by_itself(name: &str) -> bool {
    matches!(name, "li" | "p" | "dt" | "dd" | "option" | "optgroup" | "tr" | "td" | "th" | "thead" | "tbody" | "tfoot")
}

/// Whether `<next>` ends an `open` element that nobody closed.
fn ends(open: &str, next: &str) -> bool {
    match open {
        "li" => next == "li",
        "p" => BLOCKS.contains(&next),
        "dt" | "dd" => matches!(next, "dt" | "dd"),
        "option" => matches!(next, "option" | "optgroup"),
        "optgroup" => next == "optgroup",
        "td" | "th" => matches!(next, "td" | "th" | "tr" | "tbody" | "tfoot"),
        "tr" => matches!(next, "tr" | "tbody" | "tfoot"),
        "thead" | "tbody" => matches!(next, "tbody" | "tfoot"),
        _ => false,
    }
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)
}

impl Lexer {
    /// Whether a `<` here starts a tag, and does not compare. That is so where a statement can start. A comparison never goes on
    /// at the start of a line with `<` and a name right behind it.
    pub(crate) fn starts_tag(&self, nl: bool) -> bool {
        if !matches!(self.peek(1), b'a'..=b'z' | b'A'..=b'Z' | b'/' | b'!') {
            return false;
        }
        let Some(before) = self.out.list.last() else { return true };
        match before.tok {
            Tok::HoleOpen => matches!(self.holes.last(), Some((Hole::Child | Hole::Value, _))),
            Tok::TagClose(_) | Tok::Sym(LBrace | RBrace | Semi | Else | Arrow) => true,
            // No value starts with `<`, so this can only be a tag. After some of these it is a mistake, which the parser explains.
            Tok::Sym(Return) if !nl => true,
            Tok::Sym(AndAnd | OrOr | Question | Colon) => true,
            Tok::Sym(LParen) if matches!(self.out.list.iter().nth_back(1).map(|token| token.tok), Some(Tok::Sym(Return | Arrow | AndAnd | OrOr | Question | Colon))) => true,
            Tok::Sym(RParen) if !nl => self.ends_condition(),
            _ => nl && self.is_in_block(),
        }
    }

    /// Whether the `)` before this is the one of `if (...)` or a loop.
    fn ends_condition(&self) -> bool {
        let mut open = 0;
        for (i, token) in self.out.list.iter().enumerate().rev() {
            match token.tok {
                Tok::Sym(RParen) => open += 1,
                Tok::Sym(LParen) => open -= 1,
                _ => {}
            }
            if open == 0 {
                return i > 0 && matches!(self.out.list[i - 1].tok, Tok::Sym(If | For | While));
            }
        }
        false
    }

    /// Whether the innermost open bracket holds statements.
    fn is_in_block(&self) -> bool {
        let mut closed = 0;
        for token in self.out.list.iter().rev() {
            match token.tok {
                Tok::Sym(RParen | RBracket | RBrace) | Tok::HoleClose => closed += 1,
                Tok::Sym(LParen | LBracket | LBrace) | Tok::HoleOpen if closed > 0 => closed -= 1,
                Tok::Sym(LBrace) => return true,
                Tok::HoleOpen => return matches!(self.holes.last(), Some((Hole::Child | Hole::Value, _))),
                Tok::Sym(LParen | LBracket) => return false,
                _ => {}
            }
        }
        true
    }

    /// Reads a tag that code is around, up to where code goes on.
    pub(crate) fn begin_tag(&mut self, nl: bool) -> Res<()> {
        match self.peek(1) {
            b'!' => self.skip_comment(),
            b'/' => {
                let lo = self.pos;
                self.pos += 2;
                let name = self.tag_name();
                self.pos += (self.peek(0) == b'>') as usize;
                self.mistake(self.span(lo), format!("`</{name}>` closes nothing: no `<{name}>` is open here"))
            }
            _ => {
                self.open(nl, true)?;
                self.markup(Place::Tag)
            }
        }
    }

    /// Goes on in an element until it is closed or a `{` leads to code.
    pub(crate) fn markup(&mut self, mut place: Place) -> Res<()> {
        loop {
            place = match place {
                Place::Tag => match self.attribute()? {
                    Some(place) => place,
                    None => return Ok(()),
                },
                Place::Quoted(quote) => {
                    let lo = self.pos;
                    while self.pos < self.bytes.len() && !matches!(self.bytes[self.pos], b'{') && self.bytes[self.pos] != quote {
                        self.pos += 1;
                    }
                    if self.pos > lo {
                        self.push(Tok::Str(self.decode(lo, true)), lo, false);
                    }
                    if self.peek(0) == b'{' {
                        return self.hole(Hole::Quoted(quote));
                    }
                    let end = self.pos;
                    if end == self.bytes.len() {
                        self.mistake(self.span(lo.saturating_sub(1)), "unterminated string")?;
                    }
                    self.pos = (end + 1).min(self.bytes.len());
                    self.push(Tok::TemplateClose, end, false);
                    Place::Tag
                }
                Place::Content => match self.content()? {
                    Some(place) => place,
                    None => return Ok(()),
                },
            };
        }
    }

    fn hole(&mut self, hole: Hole) -> Res<()> {
        let lo = self.pos;
        self.pos += 1;
        self.push(Tok::HoleOpen, lo, false);
        self.holes.push((hole, 0));
        Ok(())
    }

    fn skip_space(&mut self) {
        while is_space(self.peek(0)) {
            self.pos += 1;
        }
    }

    fn tag_name(&mut self) -> Name {
        let lo = self.pos;
        while matches!(self.peek(0), b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_') {
            self.pos += 1;
        }
        let name = &self.source.text[lo..self.pos];
        if name.starts_with(|c: char| c.is_ascii_lowercase()) && name.contains(|c: char| c.is_ascii_uppercase()) {
            return Name::new(name.to_ascii_lowercase().leak());
        }
        Name::new(name)
    }

    /// Reads `<name`.
    fn open(&mut self, nl: bool, in_code: bool) -> Res<()> {
        let lo = self.pos;
        self.pos += 1;
        let name = self.tag_name();
        self.push(Tok::TagOpen(name), lo, nl);
        self.tags.push(Tag { name, at: lo, in_code });
        if name.text() == "script" {
            self.mistake(self.span(lo), "JavaScript does not run here; write the code in Amy, in `{ }` or in a function")?;
        }
        Ok(())
    }

    /// Ends the innermost element. Returns where it goes on, or nothing if that is in code.
    fn close(&mut self, lo: usize) -> Option<Place> {
        let tag = self.tags.pop().expect("an element is open");
        self.push(Tok::TagClose(tag.name), lo, false);
        (!tag.in_code).then_some(Place::Content)
    }

    /// Reads an attribute, or the end of the tag.
    fn attribute(&mut self) -> Res<Option<Place>> {
        self.skip_space();
        let lo = self.pos;
        let tag = self.tags.last().expect("an element is open");
        let name = tag.name.text();
        match (self.peek(0), self.peek(1)) {
            (b'>', _) => {
                self.pos += 1;
                self.push(Tok::TagEnd, lo, false);
                if EMPTY.contains(&name) {
                    return Ok(self.close(self.pos));
                }
                if name == "style" {
                    let from = self.pos;
                    self.pos = self.source.text[from..].find("</style").map_or(self.bytes.len(), |len| from + len);
                    self.push(Tok::Str(Name::new(&self.source.text[from..self.pos])), from, false);
                }
                return Ok(Some(Place::Content));
            }
            (b'/', b'>') => {
                self.pos += 2;
                self.push(Tok::TagEnd, lo, false);
                return Ok(self.close(self.pos));
            }
            _ => {}
        }
        while !is_space(self.peek(0)) && !matches!(self.peek(0), 0 | b'=' | b'>' | b'/' | b'"' | b'\'' | b'{' | b'}' | b'<') {
            self.pos += 1;
        }
        if self.pos == lo {
            if lo == self.bytes.len() || self.peek(0) == b'<' {
                self.mistake(self.span(tag.at), format!("`<{name}` lacks its `>`"))?;
                self.push(Tok::TagEnd, lo, false);
                return Ok(Some(Place::Content));
            }
            let c = self.source.text[lo..].chars().next().expect("not at the end");
            self.pos += c.len_utf8();
            self.mistake(self.span(lo), format!("expected an attribute such as `class=\"row\"` or `>`, found `{c}`"))?;
            return Ok(Some(Place::Tag));
        }
        self.push(Tok::Attr(Name::new(&self.source.text[lo..self.pos])), lo, false);
        let after = self.pos;
        self.skip_space();
        if self.peek(0) != b'=' {
            self.pos = after;
            return Ok(Some(Place::Tag));
        }
        self.pos += 1;
        self.skip_space();
        let lo = self.pos;
        match self.peek(0) {
            b'{' => {
                self.hole(Hole::Value)?;
                Ok(None)
            }
            quote @ (b'"' | b'\'') => {
                self.pos += 1;
                self.push(Tok::TemplateOpen, lo, false);
                Ok(Some(Place::Quoted(quote)))
            }
            _ => {
                while self.pos < self.bytes.len() && !is_space(self.peek(0)) && self.peek(0) != b'>' {
                    self.pos += 1;
                }
                if self.pos == lo {
                    self.mistake(self.span(lo), "expected a value after `=`, such as `\"row\"` or `{count}`")?;
                }
                self.push(Tok::Str(self.decode(lo, true)), lo, false);
                Ok(Some(Place::Tag))
            }
        }
    }

    /// Reads text up to the next tag or code, and what is there.
    fn content(&mut self) -> Res<Option<Place>> {
        let lo = self.pos;
        loop {
            match self.peek(0) {
                b'{' | b'}' => break,
                b'<' if matches!(self.peek(1), b'a'..=b'z' | b'A'..=b'Z' | b'/' | b'!') => break,
                _ if self.pos == self.bytes.len() => break,
                _ => self.pos += 1,
            }
        }
        if self.pos > lo {
            let inside = self.tags.iter().rev().take_while(|tag| !tag.in_code).chain(self.tags.iter().rev().find(|tag| tag.in_code));
            let as_it_is = inside.into_iter().any(|tag| matches!(tag.name.text(), "pre" | "textarea"));
            self.push(Tok::Str(self.decode(lo, as_it_is)), lo, false);
        }
        let lo = self.pos;
        let tag = self.tags.last().expect("an element is open");
        match (self.peek(0), self.peek(1)) {
            (b'{', _) => {
                self.hole(Hole::Child)?;
                Ok(None)
            }
            (b'<', b'!') => {
                self.skip_comment()?;
                Ok(Some(Place::Content))
            }
            (b'<', b'/') => self.end_tag(),
            (b'<', _) => {
                let open = tag.name;
                self.pos += 1;
                let next = self.tag_name();
                self.pos = lo;
                if ends(open.text(), next.text()) {
                    // The next one may end what is around it as well, as a row does with a cell in the last one.
                    return Ok(self.close(lo));
                }
                self.open(false, false)?;
                Ok(Some(Place::Tag))
            }
            _ => {
                let (name, at) = (tag.name, tag.at);
                let start = at..at + 1 + name.text().len();
                if self.peek(0) == b'}' && !self.partly {
                    self.pos += 1;
                    let msg = format!("`<{name}>` is still open here; close it with `</{name}>` first, or write `&#125;` for a `}}` that people see");
                    self.mistake(self.span(lo), msg)?;
                }
                let end = std::mem::replace(&mut self.pos, start.end);
                let span = self.span(start.start);
                self.pos = end;
                self.mistake(span, format!("`<{name}>` is never closed; write `</{name}>` where it ends"))?;
                // Whoever is still writing gets all that is open closed.
                while self.close(lo).is_some() {}
                Ok(None)
            }
        }
    }

    /// Reads `</name>`.
    fn end_tag(&mut self) -> Res<Option<Place>> {
        let lo = self.pos;
        self.pos += 2;
        let name = self.tag_name();
        self.skip_space();
        if self.peek(0) == b'>' {
            self.pos += 1;
        } else {
            self.mistake(self.span(lo), format!("`</{name}` lacks its `>`"))?;
        }
        let end = self.pos;
        // Up to the element that code is around.
        let depth = self.tags.iter().rev().position(|tag| tag.name == name || tag.in_code).expect("code is around the first one");
        let at = self.tags.len() - 1 - depth;
        let between = self.tags[at + 1..].iter().rev().find(|tag| !ends_by_itself(tag.name.text())).map(|tag| tag.name);
        if self.tags[at].name != name || between.is_some() {
            let open = between.unwrap_or(self.tags.last().expect("an element is open").name);
            self.mistake(self.span(lo), format!("`</{name}>` is not what is open here; close `<{open}>` first"))?;
            if self.tags[at].name != name {
                return Ok(Some(Place::Content));
            }
        }
        for _ in 0..depth {
            self.pos = lo;
            self.close(lo);
        }
        self.pos = end;
        Ok(self.close(lo))
    }

    /// Skips `<!-- ... -->`, and what HTML files start with: `<!doctype html>`.
    fn skip_comment(&mut self) -> Res<()> {
        let lo = self.pos;
        let rest = &self.source.text[lo..];
        let end = if rest.starts_with("<!--") { "-->" } else { ">" };
        let Some(len) = rest[2..].find(end) else {
            self.pos += 2;
            self.mistake(self.span(lo), "unterminated comment")?;
            self.pos = self.bytes.len();
            return Ok(());
        };
        self.pos = lo + 2 + len + end.len();
        Ok(())
    }

    /// The text from `lo` as people see it. Unless it stays `as_it_is`, any amount of space is one.
    fn decode(&self, lo: usize, as_it_is: bool) -> Name {
        let text = &self.source.text[lo..self.pos];
        let bytes = text.as_bytes();
        let spaces = !as_it_is && (0..bytes.len()).any(|i| is_space(bytes[i]) && (bytes[i] != b' ' || bytes.get(i + 1) == Some(&b' ')));
        if !spaces && !text.contains('&') {
            return Name::new(text);
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            if c == '&' && let Some((decoded, len)) = entity(rest) {
                out.push_str(&decoded);
                rest = &rest[len..];
                continue;
            }
            rest = &rest[c.len_utf8()..];
            if spaces && c.is_ascii() && is_space(c as u8) {
                rest = rest.trim_start_matches(|c: char| c.is_ascii() && is_space(c as u8));
                out.push(' ');
            } else {
                out.push(c);
            }
        }
        Name::new(out.leak())
    }
}

/// What `&name;` or `&#number;` at the start of the text stands for, and how long that is.
fn entity(text: &str) -> Option<(String, usize)> {
    let end = text.bytes().take(40).position(|b| b == b';')?;
    let name = &text[1..end];
    let decoded = if let Some(number) = name.strip_prefix('#') {
        let code = number.strip_prefix(['x', 'X']).map_or_else(|| number.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok())?;
        char::from_u32(code).filter(|c| *c != '\0').unwrap_or(char::REPLACEMENT_CHARACTER).to_string()
    } else {
        let codes = ENTITIES.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(' '))?;
        codes.split(' ').filter_map(|code| char::from_u32(u32::from_str_radix(code, 16).ok()?)).collect()
    };
    Some((decoded, end + 1))
}

#[cfg(test)]
mod tests {
    use crate::lex::{lex, Tok};
    use amy_common::source::Source;

    /// The tokens in short: names, what is quoted, and the brackets of tags and holes.
    fn show(src: &str) -> String {
        let tokens = lex(Source { text: src.to_string().leak(), base: 0, standard: false }).unwrap_or_else(|e| panic!("{src}: {}", e.msg));
        let show = |tok: &Tok| match tok {
            Tok::TagOpen(name) => format!("<{name}"),
            Tok::Attr(name) => format!("{name}="),
            Tok::TagEnd => ">".into(),
            Tok::TagClose(name) => format!("/{name}"),
            Tok::Str(text) => format!("{:?}", text.text()),
            Tok::HoleOpen => "{".into(),
            Tok::HoleClose => "}".into(),
            Tok::TemplateOpen | Tok::TemplateClose => "`".into(),
            Tok::Ident(name) => name.text().into(),
            Tok::Sym(sym) => sym.text().into(),
            Tok::Int(_) => "0".into(),
            _ => "?".into(),
        };
        let shown: Vec<_> = tokens.list[..tokens.list.len() - 1].iter().map(|t| show(&t.tok)).collect();
        shown.join(" ")
    }

    #[test]
    fn elements() {
        for (src, tokens) in [
            ("<b>Hi {a}!</b>", r#"<b > "Hi " { a } "!" /b"#),
            ("<b class=\"x {a ? \"y\" : `}`}\" on=1 off c={{d: 1}}>\n</b>", r#"<b class= ` "x " { a ? "y" : ` "}" ` } ` on= "1" off= c= { { d : 0 } } > " " /b"#),
            // HTML closes these by itself.
            ("<br>\n<img src=x/><hr/>", r#"<br > /br <img src= "x/" > /img <hr > /hr"#),
            ("<ul><li>a<li>b</ul>", r#"<ul > <li > "a" /li <li > "b" /li /ul"#),
            ("<p>a<p>b</p>", r#"<p > "a" /p <p > "b" /p"#),
            ("<table><tr><td>a<tr><td>b</table>", r#"<table > <tr > <td > "a" /td /tr <tr > <td > "b" /td /tr /table"#),
            ("<b>a \n b &amp;&#x41;&nope; 1 < 2</b>", r#"<b > "a b &A&nope; 1 < 2" /b"#),
            ("<pre>a \n b</pre>", r#"<pre > "a \n b" /pre"#),
            ("<!doctype html>\n<style>b { a: <c }</style><!-- <i> -->", r#"<style > "b { a: <c }" /style"#),
            // Where a tag can start, and where it compares.
            ("if (a) <b/> else <i/>", "if ( a ) <b > /b else <i > /i"),
            ("<b>{for (x of y) <i/>}{x => <i/>}</b>", "<b > { for ( x of y ) <i > /i } { x => <i > /i } /b"),
            ("f(a)\n<b/>", "f ( a ) <b > /b"),
            ("(a) <b\nf(a\n<b)", "( a ) < b f ( a < b )"),
        ] {
            assert_eq!(show(src), tokens, "{src}");
        }
    }
}
