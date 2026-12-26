//! Elements, as in `<li class="row" onclick={count++}>Milk {count}</li>`. They become calls of `std/html.amy`, in the order they are
//! written: `tag(...)`, what is in it, `close()`. So nothing is built up that would have to be compared, and what is in a tag is
//! ordinary code of the function around it.
//!
//! What `on...` says runs right behind its element, and then the function returns: `if (hit()) { count++; leave(2); return }`. The
//! window is described again anyway, so nobody sees the rest. In exchange, a row can remove itself from the list that is walked.
use crate::lex::Tok;
use crate::parse::Parser;
use crate::vector::Lines;
use amy_ast::intern::Name;
use amy_ast::symbol::Sym::*;
use amy_ast::*;
use amy_common::pool::{Id, List};
use amy_common::source::{Res, Span};

/// The module that has what tags become.
const LIBRARY: &str = "html";

/// What of it can be used, by names that no program can write.
const FUNCTIONS: [&str; 30] = [
    "<tag", "<write", "<words", "<close", "<hit", "<closeHit", "<closeSubmit", "<picture", "<drawing", "<twice", "<came", "<body", "<focused", "<blurred", "<leave",
    "<ends", "<within", "<row", "<out", "<more", "<motion", "<field", "<check", "<pick", "<range", "<sheet", "<window", "<pulled", "<happened", "<shortcut",
];

/// What people see in one line with the text around it, so that a space before or behind it counts.
const INLINE: [&str; 38] = [
    "a", "abbr", "b", "bdi", "bdo", "br", "button", "canvas", "cite", "code", "data", "del", "dfn", "em", "i", "img", "input", "ins", "kbd", "label", "mark",
    "meter", "output", "progress", "q", "s", "samp", "select", "small", "span", "strong", "sub", "sup", "textarea", "time", "u", "var", "wbr",
];

/// The attributes that `tag` and `write` take themselves. All others go to `more`, which most elements do not need.
const COMMON: [&str; 3] = ["class", "id", "style"];

/// What moves an element, as in Motion, and what each is called in the library.
const MOTION: [(&str, &str); 10] = [
    ("initial", "initial"), ("animate", "animate"), ("exit", "exit"), ("transition", "transition"), ("while-hover", "hover"), ("whileHover", "hover"),
    ("while-tap", "tap"), ("whileTap", "tap"), ("while-focus", "focus"), ("whileFocus", "focus"),
];

/// What starts with `on` and is no event, as a component can have it.
const WORDS: [&str; 7] = ["on", "once", "one", "ones", "ongoing", "online", "only"];

/// Attributes that are numbers. Written as text, as in `width="300"`, they mean the same.
const NUMBERS: [&str; 9] = ["width", "height", "minWidth", "minHeight", "min", "max", "step", "rows", "tabindex"];

struct Attribute {
    name: Name,
    /// Where all of it is.
    span: Span,
    value: Option<Expr>,
}

/// An `on...` attribute, whose code is still to be read once the element is over.
struct Handler {
    name: Name,
    span: Span,
    /// The token behind its `{`.
    from: usize,
}

/// What is in an element, piece by piece.
enum Piece {
    /// Text, with whether it starts and ends with a space.
    Text(Expr),
    Code(Vec<Stmt>),
    /// An element that is a part of the line around it, or a block of its own.
    Element(Vec<Stmt>, bool),
}

/// What a name stands for that only the compiler writes.
fn hidden(name: &str) -> Name {
    Name::new(FUNCTIONS.iter().find(|hidden| hidden[1..] == *name).expect("it is one of them"))
}

fn kebab(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

impl Parser<'_> {
    /// Imports what tags in this file became, if there are any.
    pub(crate) fn library_of_tags(&self, m: &mut Module) {
        let Some(span) = self.tagged else { return };
        let names = FUNCTIONS.iter().map(|name| (Name::new(name), span)).collect();
        let sources = FUNCTIONS.iter().map(|name| Name::new(&name[1..])).collect();
        m.imports.push(amy_ast::Import { names, sources, path: Name::new(LIBRARY), exported: false, span });
    }

    fn name_expr(&mut self, name: Name, span: Span) -> Id<Expr> {
        self.ast.exprs.add(Expr { kind: ExprKind::Ident(name), span })
    }

    fn call(&mut self, name: &str, args: Vec<Expr>, span: Span) -> Expr {
        let callee = self.name_expr(hidden(name), span);
        let args = self.ast.exprs.add_list(args);
        Expr { kind: ExprKind::Call(callee, args), span }
    }

    fn do_call(&mut self, name: &str, args: Vec<Expr>, span: Span) -> Stmt {
        let call = self.call(name, args, span);
        self.do_expr(call)
    }

    fn do_expr(&mut self, e: Expr) -> Stmt {
        Stmt { span: e.span, kind: StmtKind::Expr(self.ast.exprs.add(e)) }
    }

    fn named(&mut self, name: &str, value: Expr) -> Expr {
        let span = value.span;
        Expr { kind: ExprKind::Named(Name::new(name.to_string().leak()), self.ast.exprs.add(value)), span }
    }

    fn int(value: usize, span: Span) -> Expr {
        Expr { kind: ExprKind::Int(value as u64), span }
    }

    fn string(text: &str, span: Span) -> Expr {
        Expr { kind: ExprKind::Str(Name::unique(text.to_string())), span }
    }

    /// Several texts in a row as one. Every part may be a text, a template or any value.
    fn joined_text(&mut self, parts: Vec<Expr>, span: Span) -> Expr {
        let mut flat: Vec<Expr> = Vec::new();
        for part in parts {
            let several = if let ExprKind::Template(inner) = part.kind { self.ast.exprs[inner].to_vec() } else { vec![part] };
            for part in several {
                match (flat.last_mut(), part.kind) {
                    (Some(Expr { kind: ExprKind::Str(a), .. }), ExprKind::Str(b)) => *a = Name::unique(format!("{}{}", a.text(), b.text())),
                    _ => flat.push(part),
                }
            }
        }
        match flat[..] {
            [] => Self::string("", span),
            [text @ Expr { kind: ExprKind::Str(_), .. }] => text,
            _ => Expr { kind: ExprKind::Template(self.ast.exprs.add_list(flat)), span },
        }
    }

    /// An element where a statement can be.
    pub(crate) fn element_stmt(&mut self) -> Res<StmtKind> {
        let mut out = Vec::new();
        self.element(&mut out)?;
        Ok(StmtKind::Block(self.ast.stmts.add_list(out)))
    }

    /// What `return`, `break` and `continue` need first if they leave elements that are open: those end here.
    pub(crate) fn leaving(&mut self, open: usize, kind: StmtKind, span: Span) -> StmtKind {
        if open == 0 {
            return kind;
        }
        let ends = self.do_call("ends", vec![Self::int(open, span)], span);
        StmtKind::Block(self.ast.stmts.add_list(vec![ends, Stmt { kind, span }]))
    }

    /// Reads an element and adds what it does to `out`. Returns whether it is a part of the line around it.
    fn element(&mut self, out: &mut Vec<Stmt>) -> Res<bool> {
        self.nested(|p| p.element_inside(out))
    }

    fn element_inside(&mut self, out: &mut Vec<Stmt>) -> Res<bool> {
        let (lo, Tok::TagOpen(tag)) = (self.span(), self.peek()) else { unreachable!("asked before") };
        self.tagged.get_or_insert(lo);
        let start = self.pos;
        self.bump();
        let name = tag.text();
        if name.starts_with(|c: char| c.is_ascii_uppercase()) {
            self.component(tag, lo, out)?;
            return Ok(false);
        }
        if !self.in_function && name != "html" {
            self.mistake(lo, format!("`<{name}>` has no window here; put it in `<html>`, or in a function that something in there calls"))?;
        }
        match name {
            "html" => self.html(lo, out)?,
            "head" | "body" => self.part_of_window(name, lo, out)?,
            // It was read before, see `html`.
            "title" => self.skip_element(start),
            "meta" | "link" | "base" => {
                self.mistake(lo, format!("`<{name}>` does nothing here; a style goes into `<style>`, and a program is one file or several that `import` each other"))?;
                self.skip_element(start);
            }
            "style" => {
                self.attributes(&mut Vec::new())?;
                let text = if let Tok::Str(text) = self.peek() { text } else { Name::new("") };
                let span = self.span();
                self.bump();
                self.end_of(tag)?;
                let sheet = self.do_call("sheet", vec![Expr { kind: ExprKind::Str(text), span }], span);
                out.push(sheet);
            }
            "input" | "textarea" => self.field(tag, lo, out)?,
            "img" => self.picture(tag, lo, out)?,
            "svg" => self.drawing(tag, lo, out)?,
            _ => self.plain(tag, lo, out)?,
        }
        Ok(INLINE.contains(&name))
    }

    fn picture(&mut self, tag: Name, lo: Span, out: &mut Vec<Stmt>) -> Res<()> {
        let mut handlers = Vec::new();
        let mut attributes = self.attributes(&mut handlers)?;
        self.end_of(tag)?;
        if !attributes.iter().any(|a| a.name.text() == "src") {
            self.mistake(lo, "a picture needs a file: `<img src=\"face.png\" alt=\"Ada\">`")?;
        }
        let args = self.sized(&mut attributes);
        self.with_rest("picture", args, attributes, &handlers, lo, out)
    }

    /// Takes what `<img>` and `<svg>` know themselves.
    fn sized(&mut self, attributes: &mut Vec<Attribute>) -> Vec<Expr> {
        let (own, rest) = std::mem::take(attributes).into_iter().partition(|a| matches!(a.name.text(), "src" | "alt" | "width" | "height"));
        *attributes = rest;
        let own: Vec<Attribute> = own;
        own.into_iter().filter_map(|a| Some(self.named(a.name.text(), a.value?))).collect()
    }

    fn with_rest(&mut self, name: &str, mut args: Vec<Expr>, attributes: Vec<Attribute>, handlers: &[Handler], lo: Span, out: &mut Vec<Stmt>) -> Res<()> {
        let mut attributes = attributes;
        let keys = self.keys(&mut attributes, handlers)?;
        let keyed = self.key(&attributes, out);
        let rest = self.rest_of(attributes, lo)?;
        args.extend(rest.common);
        out.push(self.do_call(name, args, lo));
        out.extend(rest.after);
        self.events(handlers, keys, false, lo, out)?;
        if keyed {
            self.open -= 1;
            out.push(self.do_call("out", Vec::new(), lo));
        }
        Ok(())
    }

    /// `<svg>` with lines, as icons have them. The compiler works out all places.
    fn drawing(&mut self, tag: Name, lo: Span, out: &mut Vec<Stmt>) -> Res<()> {
        let mut handlers = Vec::new();
        let mut attributes = self.attributes(&mut handlers)?;
        let (mut view, mut thick) = ([0.0, 0.0, 24.0, 24.0], 1.0);
        let mut mistakes = Vec::new();
        attributes.retain(|Attribute { name, span, value }| {
            match name.text() {
                "viewBox" | "viewbox" => {
                    let numbers: Vec<f64> = plain_text(value).split([' ', ',']).filter_map(|n| n.parse().ok()).collect();
                    match <[f64; 4]>::try_from(numbers) {
                        Ok(read) if read[2] > 0.0 && read[3] > 0.0 => view = read,
                        _ => mistakes.push((*span, "`viewBox` has four numbers, as in `0 0 24 24`".to_string())),
                    }
                }
                "stroke-width" => match plain_number(value) {
                    Some(read) => thick = read,
                    None => mistakes.push((*span, "`stroke-width` is a plain number here".to_string())),
                },
                "fill" if plain_text(value) == "none" => {}
                "stroke" if plain_text(value) == "currentColor" => {}
                "fill" | "stroke" => mistakes.push((*span, "an `<svg>` has lines in the color of the text: `fill=\"none\" stroke=\"currentColor\"`".to_string())),
                "stroke-linecap" | "stroke-linejoin" | "xmlns" => {}
                _ => return true,
            }
            false
        });
        let mut lines = Lines::default();
        loop {
            match self.peek() {
                Tok::TagOpen(shape) => {
                    let span = self.span();
                    self.bump();
                    let parts = self.attributes(&mut Vec::new())?;
                    self.end_of(shape)?;
                    let number = |name: &str| parts.iter().find(|a| a.name.text() == name).and_then(|a| plain_number(&a.value)).unwrap_or(0.0);
                    let text = |name: &str| parts.iter().find(|a| a.name.text() == name).map_or("", |a| plain_text(&a.value));
                    let d = match shape.text() {
                        "path" => text("d").to_string(),
                        "line" => format!("M{} {}L{} {}", number("x1"), number("y1"), number("x2"), number("y2")),
                        "polyline" => format!("M{}", text("points")),
                        "polygon" => format!("M{}z", text("points")),
                        "circle" => {
                            let (x, y, r) = (number("cx"), number("cy"), number("r"));
                            format!("M{} {y}a{r} {r} 0 1 0 {} 0a{r} {r} 0 1 0 {} 0", x - r, 2.0 * r, -2.0 * r)
                        }
                        "rect" => {
                            let (x, y, w, h, r) = (number("x"), number("y"), number("width"), number("height"), number("rx"));
                            let (a, b) = (w - 2.0 * r, h - 2.0 * r);
                            format!("M{} {y}h{a}a{r} {r} 0 0 1 {r} {r}v{b}a{r} {r} 0 0 1 {} {r}h{}a{r} {r} 0 0 1 {} {}v{}a{r} {r} 0 0 1 {r} {}z", x + r, -r, -a, -r, -r, -b, -r)
                        }
                        other => {
                            mistakes.push((span, format!("there is no `<{other}>` in an `<svg>` here; there are `path`, `line`, `polyline`, `polygon`, `circle` and `rect`")));
                            String::new()
                        }
                    };
                    if !lines.path(&d) {
                        mistakes.push((span, format!("this `<{shape}>` has no lines that can be followed; its places have to be plain text")));
                    }
                }
                Tok::Str(text) if text.text().trim().is_empty() => self.bump(),
                _ => break,
            }
            if self.cut {
                break;
            }
        }
        self.end_of(tag)?;
        for (span, mistake) in mistakes {
            self.mistake(span, mistake)?;
        }
        let points = lines.points.iter().map(|n| Expr { kind: ExprKind::Float((n * 1000.0).round() / 1000.0), span: lo }).collect();
        let points = Expr { kind: ExprKind::Array(self.ast.exprs.add_list(points)), span: lo };
        let float = |n: f64| Expr { kind: ExprKind::Float(n), span: lo };
        let mut args = vec![points, float(view[2]), float(view[3]), float(thick), float(view[0]), float(view[1])];
        args.extend(self.sized(&mut attributes));
        self.with_rest("drawing", args, attributes, &handlers, lo, out)
    }

    /// Goes behind the element that starts with the token `start`.
    fn skip_element(&mut self, start: usize) {
        let mut open = 0;
        self.pos = start;
        loop {
            match self.peek() {
                Tok::TagOpen(_) => open += 1,
                Tok::TagClose(_) => open -= 1,
                Tok::Eof => return,
                _ => {}
            }
            self.bump();
            if open == 0 {
                return;
            }
        }
    }

    fn end_of(&mut self, tag: Name) -> Res<()> {
        if !matches!(self.peek(), Tok::TagClose(_)) {
            return self.unexpected(&format!("`</{tag}>`"));
        }
        self.bump();
        Ok(())
    }

    /// Reads the attributes and the end of the tag. The code of handlers stays for later.
    fn attributes(&mut self, handlers: &mut Vec<Handler>) -> Res<Vec<Attribute>> {
        let mut all: Vec<Attribute> = Vec::new();
        while let Tok::Attr(name) = self.peek() {
            let lo = self.span();
            self.bump();
            if all.iter().any(|a| a.name == name) || handlers.iter().any(|h| h.name == name) {
                self.mistake(lo, format!("`{name}` is there twice"))?;
            }
            let is_event = name.text().starts_with("on") && !WORDS.contains(&name.text());
            if is_event && self.peek() == Tok::HoleOpen {
                self.bump();
                handlers.push(Handler { name, span: lo, from: self.pos });
                self.skip_hole();
                continue;
            }
            if is_event {
                self.mistake(lo, format!("`{name}` needs code in Amy: `{name}={{count++}}`"))?;
            }
            let value = self.value_of_attribute(name)?;
            all.push(Attribute { name, span: self.since(lo), value });
        }
        if self.peek() == Tok::TagEnd {
            self.bump();
        } else {
            self.unexpected("`>`")?;
        }
        Ok(all)
    }

    /// Goes behind the `}` of the `{` before this.
    fn skip_hole(&mut self) {
        let mut open = 1;
        while open > 0 && self.peek() != Tok::Eof {
            match self.peek() {
                Tok::HoleOpen => open += 1,
                Tok::HoleClose => open -= 1,
                _ => {}
            }
            self.bump();
        }
    }

    fn value_of_attribute(&mut self, name: Name) -> Res<Option<Expr>> {
        let lo = self.span();
        let is_number = NUMBERS.contains(&name.text());
        let as_number = |text: Name| {
            let number = is_number.then(|| text.text().trim().trim_end_matches("px").parse::<f64>().ok()).flatten();
            Expr { kind: number.map_or(ExprKind::Str(text), ExprKind::Float), span: lo }
        };
        Ok(Some(match self.peek() {
            Tok::Str(text) => {
                self.bump();
                as_number(text)
            }
            Tok::TemplateOpen => {
                self.bump();
                let kind = self.template()?;
                if let ExprKind::Str(text) = kind { as_number(text) } else { self.node(lo, kind) }
            }
            Tok::HoleOpen => {
                self.bump();
                let value = self.argument()?;
                self.close_hole()?;
                value
            }
            _ => return Ok(None),
        }))
    }

    fn close_hole(&mut self) -> Res<()> {
        if self.peek() != Tok::HoleClose {
            self.unexpected("`}`")?;
        }
        self.bump();
        Ok(())
    }

    /// Runs the code of `handler` if `asks` says so, and leaves the function then.
    fn handle(&mut self, handler: &Handler, asks: Expr) -> Res<Stmt> {
        let end = self.pos;
        self.pos = handler.from;
        // Between here and the elements around it is nothing that this could leave open.
        let loops = self.loops.clone();
        self.loops.iter_mut().for_each(|(_, open)| *open = 0);
        let around = (std::mem::take(&mut self.open), loops);
        let code = self.handler_code();
        (self.open, self.loops) = around;
        let mut code = code?;
        self.pos = end;
        if self.asks_for_event(handler) {
            let (name, happened) = (self.name_expr(Name::new("event"), handler.span), self.call("happened", Vec::new(), handler.span));
            let init = Some(self.ast.exprs.add(happened));
            code.insert(0, Stmt { kind: StmtKind::Let { bind: amy_ast::Bind::Const, name, ty: None, init }, span: handler.span });
        }
        if !self.has_result {
            let leave = self.do_call("leave", vec![Self::int(self.open, handler.span)], handler.span);
            let value = if self.generator { Some(self.name_true(handler.span)) } else { None };
            code.extend([leave, Stmt { kind: StmtKind::Return(value), span: handler.span }]);
        }
        let (cond, then) = (self.ast.exprs.add(asks), self.ast.stmts.add_list(code));
        Ok(Stmt { kind: StmtKind::If(cond, then, List::default()), span: handler.span })
    }

    /// `shortcut="space"` presses an element with a key.
    fn keys(&mut self, attributes: &mut Vec<Attribute>, handlers: &[Handler]) -> Res<Option<Expr>> {
        let Some(at) = attributes.iter().position(|a| a.name.text() == "shortcut") else { return Ok(None) };
        let Attribute { span, value, .. } = attributes.remove(at);
        if value.is_none() || !handlers.iter().any(|h| matches!(h.name.text(), "onclick" | "onsubmit")) {
            self.mistake(span, "`shortcut` says which keys do the same as a click, as in `<button shortcut=\"main+z\" onclick={undo()}>`")?;
        }
        Ok(value)
    }

    /// Whether the code of a handler says `event` somewhere.
    fn asks_for_event(&self, handler: &Handler) -> bool {
        let mut open = 1;
        self.tokens.list[handler.from..].iter().map(|token| token.tok).take_while(|tok| {
            match tok {
                Tok::HoleOpen => open += 1,
                Tok::HoleClose => open -= 1,
                _ => {}
            }
            open > 0
        }).any(|tok| matches!(tok, Tok::Ident(name) if name.text() == "event"))
    }

    fn name_true(&mut self, span: Span) -> Id<Expr> {
        self.ast.exprs.add(Expr { kind: ExprKind::Bool(true), span })
    }

    /// The statements of a handler up to its `}`. `{save}` calls `save`, and `{() => save()}` runs what is behind the arrow, as
    /// people write it for JavaScript.
    fn handler_code(&mut self) -> Res<Vec<Stmt>> {
        if self.peek() == Tok::Sym(LParen) && self.at(1).tok == Tok::Sym(RParen) && self.at(2).tok == Tok::Sym(Arrow) {
            (0..3).for_each(|_| self.bump());
        }
        if let Tok::Ident(_) = self.peek() && self.at(1).tok == Tok::HoleClose {
            let lo = self.span();
            let callee = self.name_id()?;
            self.close_hole()?;
            let call = self.node(lo, ExprKind::Call(callee, List::default()));
            return Ok(vec![self.do_expr(call)]);
        }
        let code = self.statements()?;
        self.close_hole()?;
        Ok(code)
    }

    /// Statements up to the `}` of a hole.
    fn statements(&mut self) -> Res<Vec<Stmt>> {
        let mut out = Vec::new();
        while self.peek() != Tok::HoleClose && !self.is_over() {
            if let Tok::TagOpen(_) = self.peek() {
                self.element(&mut out)?;
            } else {
                out.extend(self.part(Self::stmt)?);
            }
        }
        Ok(out)
    }

    /// Whether the code in this hole is a value to show, and not statements to run.
    fn is_shown(&self) -> bool {
        // A loop with a label.
        if matches!(self.peek(), Tok::Ident(_)) && self.at(1).tok == Tok::Sym(Colon) {
            return false;
        }
        if matches!(self.peek(), Tok::Sym(If | For | While | Switch | Const | Let | LBrace | Unsafe | Try | Return | Break | Continue | Throw | Semi) | Tok::HoleClose | Tok::TagOpen(_)) {
            return false;
        }
        if self.is_word("mut") && matches!(self.at(1).tok, Tok::Ident(_)) {
            return false;
        }
        // `{children()}` and `{Sidebar()}` show something themselves.
        if let Tok::Ident(name) = self.peek()
            && self.next_is(LParen)
            && (self.shows.contains(&name) || name.text().starts_with(|c: char| c.is_ascii_uppercase()))
        {
            return false;
        }
        // A `;` or a new line with something else makes it statements, and so does an assignment.
        let mut open = 0;
        for token in &self.tokens.list[self.pos..] {
            match token.tok {
                Tok::HoleOpen | Tok::Sym(LParen | LBracket | LBrace) => open += 1,
                Tok::HoleClose if open == 0 => return true,
                Tok::HoleClose | Tok::Sym(RParen | RBracket | RBrace) => open -= 1,
                Tok::Sym(Semi | Eq | PlusEq | MinusEq | PlusPlus | MinusMinus) if open == 0 => return false,
                Tok::Eof => return true,
                _ => {}
            }
        }
        true
    }

    /// Reads what is between the tags, up to `</name>`.
    fn pieces(&mut self, tag: Name) -> Res<Vec<Piece>> {
        let mut out = Vec::new();
        loop {
            let lo = self.span();
            match self.peek() {
                Tok::Str(text) => {
                    self.bump();
                    out.push(Piece::Text(Expr { kind: ExprKind::Str(text), span: lo }));
                }
                Tok::HoleOpen => {
                    self.bump();
                    if self.is_shown() {
                        let value = self.expr()?;
                        self.close_hole()?;
                        // Alone in a template, so that numbers become text too.
                        let kind = if let ExprKind::Str(_) = value.kind { value.kind } else { ExprKind::Template(self.ast.exprs.add_list(vec![value])) };
                        out.push(Piece::Text(Expr { kind, span: value.span }));
                    } else {
                        let code = self.statements()?;
                        self.close_hole()?;
                        if !code.is_empty() {
                            out.push(Piece::Code(code));
                        }
                    }
                }
                Tok::TagOpen(_) => {
                    let mut code = Vec::new();
                    let inline = self.element(&mut code)?;
                    if !code.is_empty() {
                        out.push(Piece::Element(code, inline));
                    }
                }
                _ => {
                    self.end_of(tag)?;
                    return Ok(out);
                }
            }
            if self.cut {
                return Ok(out);
            }
        }
    }

    /// The pieces as statements, with the texts between them as elements of their own.
    fn show(&mut self, pieces: Vec<Piece>, as_it_is: bool, out: &mut Vec<Stmt>) {
        let mut text: Vec<Expr> = Vec::new();
        // Whether a space before the next text would be seen.
        let mut inline = false;
        for piece in pieces {
            match piece {
                Piece::Text(part) => text.push(part),
                Piece::Code(code) => {
                    self.words(&mut text, inline, false, as_it_is, out);
                    out.extend(code);
                    inline = false;
                }
                Piece::Element(code, is_inline) => {
                    self.words(&mut text, inline, is_inline, as_it_is, out);
                    out.extend(code);
                    inline = is_inline;
                }
            }
        }
        self.words(&mut text, inline, false, as_it_is, out);
    }

    fn words(&mut self, text: &mut Vec<Expr>, before: bool, after: bool, as_it_is: bool, out: &mut Vec<Stmt>) {
        let Some(span) = text.first().map(|e| e.span) else { return };
        let all = self.joined_text(std::mem::take(text), span);
        let all = if as_it_is { all } else { self.trimmed(all, !before, !after) };
        if !matches!(all.kind, ExprKind::Str(text) if text.text().is_empty()) {
            let mut args = vec![all];
            if before || after {
                args.push(Expr { kind: ExprKind::Bool(true), span });
            }
            let words = self.do_call("words", args, span);
            out.push(words);
        }
    }

    /// Takes the space away that is written before or behind a text only to lay out the code.
    fn trimmed(&mut self, text: Expr, start: bool, end: bool) -> Expr {
        let cut = |text: Name, start: bool, end: bool| {
            let mut left = text.text();
            if start {
                left = left.trim_start_matches(' ');
            }
            if end {
                left = left.trim_end_matches(' ');
            }
            Name::unique(left.to_string())
        };
        match text.kind {
            ExprKind::Str(all) => Expr { kind: ExprKind::Str(cut(all, start, end)), ..text },
            ExprKind::Template(parts) => {
                let mut parts = self.ast.exprs[parts].to_vec();
                let last = parts.len() - 1;
                for (i, part) in parts.iter_mut().enumerate() {
                    if let ExprKind::Str(text) = part.kind {
                        part.kind = ExprKind::Str(cut(text, start && i == 0, end && i == last));
                    }
                }
                parts.retain(|part| !matches!(part.kind, ExprKind::Str(text) if text.text().is_empty()));
                Expr { kind: ExprKind::Template(self.ast.exprs.add_list(parts)), ..text }
            }
            _ => text,
        }
    }

    /// Any element that is only itself: `<div>`, `<h1>`, `<button>` and so on.
    fn plain(&mut self, tag: Name, lo: Span, out: &mut Vec<Stmt>) -> Res<()> {
        let mut handlers = Vec::new();
        let mut attributes = self.attributes(&mut handlers)?;
        let keys = self.keys(&mut attributes, &handlers)?;
        let keyed = self.key(&attributes, out);
        let rest = self.rest_of(attributes, lo)?;
        let mut args = vec![Self::string(tag.text(), lo)];
        // As much as `tag` and `write` need of their own is known only when it is clear which one it is.
        self.open += 1;
        let pieces = self.pieces(tag);
        self.open -= 1;
        let mut pieces = pieces?;
        let as_it_is = tag.text() == "pre";
        // A line that ends right after `<pre>` is not one of the text.
        if as_it_is && let Some(Piece::Text(Expr { kind: ExprKind::Str(text), .. })) = pieces.first_mut() && let Some(rest) = text.text().strip_prefix('\n') {
            *text = Name::new(rest.to_string().leak());
        }
        let is_text = tag.text() == "br" || !pieces.is_empty() && pieces.iter().all(|piece| matches!(piece, Piece::Text(_)));
        if is_text {
            let parts = pieces.into_iter().map(|piece| if let Piece::Text(part) = piece { part } else { unreachable!("asked before") }).collect();
            let all = self.joined_text(parts, lo);
            args.push(if as_it_is { all } else { self.trimmed(all, true, true) });
            args.extend(rest.common);
            out.push(self.do_call("write", args, lo));
            out.extend(rest.after);
        } else {
            args.extend(rest.common);
            out.push(self.do_call("tag", args, lo));
            out.extend(rest.after);
            self.show(pieces, as_it_is, out);
        }
        self.events(&handlers, keys, !is_text, lo, out)?;
        if keyed {
            self.open -= 1;
            out.push(self.do_call("out", Vec::new(), lo));
        }
        Ok(())
    }

    /// Runs what `on...` says, and closes the element if it `is_open`.
    fn events(&mut self, handlers: &[Handler], keys: Option<Expr>, is_open: bool, lo: Span, out: &mut Vec<Stmt>) -> Res<()> {
        let mut click = None;
        self.open += is_open as usize;
        for handler in handlers {
            let asks = match handler.name.text() {
                "onclick" | "onsubmit" => {
                    click = Some(handler);
                    continue;
                }
                "ondblclick" => "twice",
                "onload" | "onappear" => "came",
                "onfocus" => "focused",
                "onblur" => "blurred",
                "onpointerdown" | "ondragstart" | "ondrag" | "ondragend" => "pulled",
                other => {
                    let known = "`onclick`, `ondblclick`, `onsubmit`, `onpointerdown`, `ondragstart`, `ondrag`, `ondragend`, `onappear`, `onfocus` and `onblur`; fields have `oninput` and `onchange` too";
                    self.mistake(handler.span, format!("there is no `{other}`; there are {known}"))?;
                    continue;
                }
            };
            let mut args = if is_open { vec![Expr { kind: ExprKind::Bool(true), span: handler.span }] } else { Vec::new() };
            let what = match handler.name.text() {
                "onpointerdown" => 1,
                "ondragstart" => 2,
                "ondrag" => 4,
                "ondragend" => 8,
                _ => 0,
            };
            if what > 0 {
                args.insert(0, Self::int(what, handler.span));
            }
            let asks = self.call(asks, args, handler.span);
            out.push(self.handle(handler, asks)?);
        }
        self.open -= is_open as usize;
        match click {
            Some(handler) => {
                let asks = self.call(if handler.name.text() == "onsubmit" { "closeSubmit" } else if is_open { "closeHit" } else { "hit" }, Vec::new(), handler.span);
                // The element ends first, whoever asks for it.
                let asks = match keys {
                    Some(keys) => {
                        let pressed = self.call("shortcut", vec![keys], keys.span);
                        let (hit, pressed) = (self.ast.exprs.add(asks), self.ast.exprs.add(pressed));
                        Expr { kind: ExprKind::Logic(amy_ast::Logic::Or, hit, pressed), span: handler.span }
                    }
                    None => asks,
                };
                out.push(self.handle(handler, asks)?);
            }
            None if is_open => out.push(self.do_call("close", Vec::new(), lo)),
            None => {}
        }
        Ok(())
    }

    /// `key={todo.id}` says which one an element in a loop is, so that it keeps what it is when others come or go.
    fn key(&mut self, attributes: &[Attribute], out: &mut Vec<Stmt>) -> bool {
        let Some(key) = attributes.iter().find(|a| a.name.text() == "key") else { return false };
        let value = key.value.unwrap_or(Expr { kind: ExprKind::Bool(true), span: key.span });
        out.push(self.do_call("row", vec![value], key.span));
        self.open += 1;
        true
    }

    /// Sorts attributes by who takes them.
    fn rest_of(&mut self, attributes: Vec<Attribute>, lo: Span) -> Res<Rest> {
        let (mut common, mut more, mut motion) = (Vec::new(), Vec::new(), Vec::new());
        for Attribute { name, span, value } in attributes {
            let text = name.text();
            if text == "key" {
                continue;
            }
            if let Some((_, of)) = MOTION.iter().find(|(written, _)| *written == text) {
                let Some(value) = value else {
                    self.mistake(span, format!("`{text}` needs a style, as in `{text}=\"opacity: 0\"` or `{text}={{{{ opacity: 0 }}}}`"))?;
                    continue;
                };
                let value = if *of == "transition" { self.transition(value)? } else { self.style_of(value)? };
                motion.push(self.named(of, value));
                continue;
            }
            let value = value.unwrap_or(Expr { kind: ExprKind::Bool(true), span });
            if COMMON.contains(&text) {
                common.push(self.named(text, value));
            } else if text.contains('-') && !text.starts_with("aria-") && !text.starts_with("data-") {
                self.mistake(span, format!("there is no attribute `{text}`; your own ones start with `data-`"))?;
            } else {
                let name = text.replace('-', "_");
                let named = self.named(if name.starts_with("data_") { "data" } else { &name }, value);
                more.push(Expr { span, ..named });
            }
        }
        let mut after = Vec::new();
        for (name, args) in [("more", more), ("motion", motion)] {
            if !args.is_empty() {
                after.push(self.do_call(name, args, lo));
            }
        }
        Ok(Rest { common, after })
    }

    /// `<input>` and `<textarea>`, which change a variable: `value={mut name}`.
    fn field(&mut self, tag: Name, lo: Span, out: &mut Vec<Stmt>) -> Res<()> {
        let mut handlers = Vec::new();
        let mut attributes = self.attributes(&mut handlers)?;
        if matches!(self.peek(), Tok::Str(_) | Tok::HoleOpen) {
            self.mistake(self.span(), format!("what is in a `<{tag}>` is a variable: `<{tag} value={{mut text}}></{tag}>`"))?;
        }
        self.end_of(tag)?;
        let of = attributes.iter().position(|a| a.name.text() == "type").map(|i| attributes.remove(i));
        let kind = match of {
            Some(Attribute { value: Some(Expr { kind: ExprKind::Str(kind), .. }), .. }) => kind.text(),
            Some(Attribute { span, .. }) => {
                self.mistake(span, "`type` has to be a plain text here, such as `type=\"checkbox\"`")?;
                "text"
            }
            None => "text",
        };
        let (call, bound) = match kind {
            "checkbox" => ("check", "checked"),
            "radio" => ("pick", "group"),
            "range" => ("range", "value"),
            "text" | "search" | "email" | "url" | "tel" => ("field", "value"),
            "submit" | "button" | "reset" => return self.mistake(lo, format!("write `<button>` instead of `<input type=\"{kind}\">`")),
            other => {
                self.mistake(lo, format!("there is no `<input type=\"{other}\">` yet; there are `text`, `checkbox`, `radio` and `range`"))?;
                ("field", "value")
            }
        };
        let keyed = self.key(&attributes, out);
        let mut args = Vec::new();
        if tag.text() == "textarea" && !attributes.iter().any(|a| a.name.text() == "rows") {
            args.push(self.named("rows", Expr { kind: ExprKind::Float(2.0), span: lo }));
        }
        match attributes.iter().find(|a| a.name.text() == bound) {
            Some(Attribute { value: Some(Expr { kind: ExprKind::Mut(_), .. }), .. }) => {}
            Some(Attribute { span, .. }) => self.mistake(*span, format!("this field changes a variable, so say which: `{bound}={{mut ...}}`"))?,
            None => self.mistake(lo, format!("this field needs a variable that it changes: `{bound}={{mut ...}}`"))?,
        }
        let mut after = Vec::new();
        for Attribute { name, span, value } in attributes {
            let text = name.text();
            if text == "key" {
                continue;
            }
            if let Some((_, of)) = MOTION.iter().find(|(written, _)| *written == text) {
                if let Some(value) = value {
                    let value = if *of == "transition" { self.transition(value)? } else { self.style_of(value)? };
                    after.push(self.named(of, value));
                }
                continue;
            }
            let value = value.unwrap_or(Expr { kind: ExprKind::Bool(true), span });
            let value = if text == "rows" && let ExprKind::Int(n) = value.kind { Expr { kind: ExprKind::Float(n as f64), ..value } } else { value };
            let named = self.named(&text.replace('-', "_"), value);
            args.push(Expr { span, ..named });
        }
        let changed = handlers.iter().position(|h| matches!(h.name.text(), "oninput" | "onchange")).map(|i| handlers.remove(i));
        let asks = self.call(call, args, lo);
        let motion = if after.is_empty() { None } else { Some(self.do_call("motion", after, lo)) };
        match changed {
            Some(handler) => out.push(self.handle(&handler, asks)?),
            None => {
                let run = self.do_expr(asks);
                out.push(run);
            }
        }
        out.extend(motion);
        self.events(&handlers, None, false, lo, out)?;
        if keyed {
            self.open -= 1;
            out.push(self.do_call("out", Vec::new(), lo));
        }
        Ok(())
    }

    /// `<Card title="Sound">...</Card>` calls `Card(title, children)`. An attribute has the name of the parameter.
    fn component(&mut self, tag: Name, lo: Span, out: &mut Vec<Stmt>) -> Res<()> {
        let mut handlers = Vec::new();
        let attributes = self.attributes(&mut handlers)?;
        let keyed = self.key(&attributes, out);
        let mut args = Vec::new();
        for Attribute { name, span, value } in attributes {
            if name.text() != "key" {
                let value = value.unwrap_or(Expr { kind: ExprKind::Bool(true), span });
                let named = self.named(name.text(), value);
                args.push(Expr { span, ..named });
            }
        }
        for handler in &handlers {
            let end = self.pos;
            self.pos = handler.from;
            let value = if self.at_arrow() || matches!(self.peek(), Tok::Ident(_)) && self.at(1).tok == Tok::HoleClose {
                self.expr()?
            } else {
                self.apart(handler.span, Self::statements)?
            };
            self.pos = end;
            args.push(self.named(handler.name.text(), value));
        }
        let children = self.apart(lo, |p| {
            let pieces = p.pieces(tag)?;
            let mut code = Vec::new();
            p.show(pieces, false, &mut code);
            Ok(code)
        })?;
        if let ExprKind::Arrow(arrow) = children.kind && !self.ast.stmts[self.ast.arrows[arrow].body].is_empty() {
            args.push(self.named("children", children));
        }
        let callee = self.name_expr(tag, Span { lo: lo.lo + 1, hi: lo.hi });
        let args = self.ast.exprs.add_list(args);
        let call = self.do_expr(Expr { kind: ExprKind::Call(callee, args), span: lo });
        // Two of them in the same place are not the same.
        out.extend([self.do_call("within", Vec::new(), lo), call, self.do_call("out", Vec::new(), lo)]);
        if keyed {
            self.open -= 1;
            out.push(self.do_call("out", Vec::new(), lo));
        }
        Ok(())
    }

    /// Statements as a function of their own.
    fn apart(&mut self, span: Span, code: impl FnOnce(&mut Self) -> Res<Vec<Stmt>>) -> Res<Expr> {
        self.arrow_of(span, Vec::new(), None, false, |p| {
            let code = code(p)?;
            Ok(p.ast.stmts.add_list(code))
        })
    }

    /// An element as a value: `header={<h2>Sound</h2>}`.
    pub(crate) fn element_value(&mut self) -> Res<Expr> {
        self.apart(self.span(), |p| {
            let mut code = Vec::new();
            p.element(&mut code)?;
            Ok(code)
        })
    }

    /// `<html>` opens a window. Its `<title>` can be anywhere in there.
    fn html(&mut self, lo: Span, out: &mut Vec<Stmt>) -> Res<()> {
        if self.open > 0 {
            self.mistake(lo, "`<html>` opens a window, so it cannot be in another element")?;
        }
        let attributes = self.attributes(&mut Vec::new())?;
        let title = self.title()?.unwrap_or(Self::string("Amy", lo));
        let mut options = Vec::new();
        for Attribute { name, span, value } in attributes {
            if name.text() != "lang" {
                let value = value.unwrap_or(Expr { kind: ExprKind::Bool(true), span });
                options.push((name, self.ast.exprs.add(value)));
            }
        }
        let body = self.apart(lo, |p| {
            let pieces = p.pieces(Name::new("html"))?;
            let mut code = Vec::new();
            p.show(pieces, false, &mut code);
            Ok(code)
        })?;
        let mut args = vec![title, body];
        if !options.is_empty() {
            let kind = ExprKind::Object(self.ast.fields.add_list(options));
            args.push(Expr { kind, span: lo });
        }
        let call = self.call("window", args, lo);
        let call = self.ast.exprs.add(call);
        self.fails = true;
        out.push(self.do_expr(Expr { kind: ExprKind::Try(call, None), span: lo }));
        Ok(())
    }

    /// The text of the `<title>` in the element that is open here.
    fn title(&mut self) -> Res<Option<Expr>> {
        let start = self.pos;
        let mut open = 0;
        loop {
            match self.peek() {
                Tok::TagOpen(tag) if tag.text() == "title" => break,
                Tok::TagOpen(_) => open += 1,
                Tok::TagClose(_) if open > 0 => open -= 1,
                Tok::TagClose(_) | Tok::Eof => {
                    self.pos = start;
                    return Ok(None);
                }
                _ => {}
            }
            self.bump();
        }
        let lo = self.span();
        self.bump();
        self.attributes(&mut Vec::new())?;
        let pieces = self.pieces(Name::new("title"))?;
        self.pos = start;
        let mut parts = Vec::new();
        for piece in pieces {
            match piece {
                Piece::Text(part) => parts.push(part),
                _ => self.mistake(lo, "a title is only text")?,
            }
        }
        let text = self.joined_text(parts, lo);
        Ok(Some(self.trimmed(text, true, true)))
    }

    /// `<head>` and `<body>` are the window itself.
    fn part_of_window(&mut self, name: &str, lo: Span, out: &mut Vec<Stmt>) -> Res<()> {
        let attributes = self.attributes(&mut Vec::new())?;
        let rest = self.rest_of(attributes, lo)?;
        if !rest.common.is_empty() || !rest.after.is_empty() {
            out.push(self.do_call("body", rest.common, lo));
        }
        let pieces = self.pieces(Name::new(name.to_string().leak()))?;
        self.show(pieces, false, out);
        Ok(())
    }

    // ---- motion ----

    /// A style that is written as an object, as in Motion: `{{ opacity: 0, x: 20 }}`. It becomes the text that CSS has for it.
    fn style_of(&mut self, value: Expr) -> Res<Expr> {
        let ExprKind::Object(fields) = value.kind else { return Ok(value) };
        let fields = self.ast.fields[fields].to_vec();
        let mut parts = Vec::new();
        let find = |name: &str| fields.iter().find(|(field, _)| field.text() == name).map(|(_, value)| *value);
        // CSS has both directions in one.
        for (to, [x, y], unit, none) in [("translate", ["x", "y"], "px", "0px"), ("scale", ["scaleX", "scaleY"], "", "1")] {
            let (x, y) = (find(x), find(y));
            if x.is_none() && y.is_none() {
                continue;
            }
            parts.push(Self::string(&format!("{to}: "), value.span));
            for (i, one) in [x, y].into_iter().enumerate() {
                if i > 0 {
                    parts.push(Self::string(" ", value.span));
                }
                let one = match one {
                    Some(one) => self.with_unit(one, unit)?,
                    None => Self::string(none, value.span),
                };
                parts.push(one);
            }
            parts.push(Self::string("; ", value.span));
        }
        for (name, field) in fields {
            let unit = match name.text() {
                "x" | "y" | "scaleX" | "scaleY" => continue,
                "opacity" | "scale" | "zIndex" | "fontWeight" | "lineHeight" | "flex" | "flexGrow" | "flexShrink" | "order" | "aspectRatio" => "",
                "rotate" => "deg",
                _ => "px",
            };
            parts.push(Self::string(&format!("{}: ", kebab(name.text())), value.span));
            let one = self.with_unit(field, unit)?;
            parts.extend([one, Self::string("; ", value.span)]);
        }
        Ok(self.joined_text(parts, value.span))
    }

    /// A number with its unit, and a text as it is. Of a choice, each side.
    fn with_unit(&mut self, value: Id<Expr>, unit: &str) -> Res<Expr> {
        let e = self.ast.exprs[value];
        Ok(match e.kind {
            ExprKind::Str(_) | ExprKind::Template(_) => e,
            ExprKind::Cond(cond, a, b) => {
                let (a, b) = (self.with_unit(a, unit)?, self.with_unit(b, unit)?);
                let kind = ExprKind::Cond(cond, self.ast.exprs.add(a), self.ast.exprs.add(b));
                let choice = Expr { kind, span: e.span };
                Expr { kind: ExprKind::Template(self.ast.exprs.add_list(vec![choice])), span: e.span }
            }
            ExprKind::Array(_) => {
                self.mistake(e.span, "several steps need `@keyframes` in a `<style>`, and `animation` in the style")?;
                e
            }
            _ => {
                let end = Self::string(unit, e.span);
                Expr { kind: ExprKind::Template(self.ast.exprs.add_list(if unit.is_empty() { vec![e] } else { vec![e, end] })), span: e.span }
            }
        })
    }

    /// `{{ type: "spring", stiffness: 300 }}` or `{{ duration: 0.3, ease: "easeOut" }}` as CSS says it.
    fn transition(&mut self, value: Expr) -> Res<Expr> {
        let ExprKind::Object(fields) = value.kind else { return Ok(value) };
        let fields = self.ast.fields[fields].to_vec();
        let (mut spring, mut time) = (false, None);
        let (mut physics, mut delay, mut ease) = (Vec::new(), None, None);
        for (name, field) in fields {
            let e = self.ast.exprs[field];
            match name.text() {
                "type" => spring = matches!(e.kind, ExprKind::Str(text) if text.text() == "spring"),
                "stiffness" | "damping" | "mass" | "bounce" => {
                    spring = true;
                    physics.push((name, field));
                }
                "duration" => time = Some(field),
                "delay" => delay = Some(field),
                "ease" => ease = Some(match e.kind {
                    ExprKind::Str(text) => Self::string(&kebab(text.text()), e.span),
                    _ => e,
                }),
                other => self.mistake(e.span, format!("there is no `{other}` here; there are `type`, `stiffness`, `damping`, `mass`, `bounce`, `duration`, `delay` and `ease`"))?,
            }
        }
        let at = value.span;
        let mut parts = vec![Self::string("all ", at)];
        if spring {
            parts.push(Self::string("spring(", at));
            for (name, field) in physics {
                let number = self.with_unit(field, "")?;
                parts.extend([Self::string(&format!("{name} "), at), number, Self::string(" ", at)]);
            }
            if let Some(time) = time {
                let number = self.with_unit(time, "")?;
                parts.extend([Self::string("duration ", at), number]);
            }
            parts.push(Self::string(")", at));
        } else {
            let time = match time {
                Some(time) => self.with_unit(time, "s")?,
                None => Self::string("0.3s", at),
            };
            parts.extend([time, Self::string(" ", at), ease.unwrap_or(Self::string("ease-out", at))]);
        }
        if let Some(delay) = delay {
            let delay = self.with_unit(delay, "s")?;
            // The first time in a transition is how long it takes.
            parts.extend([Self::string(if spring { " 0s " } else { " " }, at), delay]);
        }
        Ok(self.joined_text(parts, at))
    }
}

struct Rest {
    common: Vec<Expr>,
    /// Calls that need the element to be there.
    after: Vec<Stmt>,
}

fn plain_text(value: &Option<Expr>) -> &'static str {
    if let Some(Expr { kind: ExprKind::Str(text), .. }) = value { text.text() } else { "" }
}
fn plain_number(value: &Option<Expr>) -> Option<f64> {
    match value.as_ref()?.kind {
        ExprKind::Float(n) => Some(n),
        ExprKind::Int(n) => Some(n as f64),
        ExprKind::Str(text) => text.text().parse().ok(),
        _ => None,
    }
}
