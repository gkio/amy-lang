//! Tokens to syntax tree: recursive descent, with precedence climbing for binary operators.
use amy_ast::*;
use amy_ast::intern::Name;
use amy_ast::symbol::CALLER;
use amy_ast::symbol::Sym::{self, *};
use amy_common::pool::{Id, List};
use amy_common::source::{err, Res, Span};
use crate::lex::{is_number_type, Tok, Token, Tokens};

/// Bounds recursion so hostile input is a diagnostic, not a stack overflow.
const MAX_DEPTH: u32 = 200;

/// How many `else if` can follow each other. Everything after the parser calls itself for each of them.
const MAX_LINKS: u32 = 10_000;

/// How many tokens after a mistake may belong to the same statement.
const MAX_REST: usize = 1000;

const ARM: &str = "`case`, `default` or `}`";

pub fn parse(tokens: &Tokens) -> Res<Module> {
    module(tokens, false)
}

/// As much as there is of a file that someone is still writing. A statement ends where it goes wrong, and what it
/// lacks counts as written. So all that comes before the mistake is there, and all other statements.
pub fn parse_partly(tokens: &Tokens) -> Module {
    module(tokens, true).unwrap_or_else(|_| unreachable!("no mistake stops it"))
}

fn module(tokens: &Tokens, partly: bool) -> Res<Module> {
    let mut p = Parser { tokens, partly, cut: false, pos: 0, depth: 0, links: 0, returns_value: false, fails: false, generator: false, case: None, tagged: None, in_function: false, has_result: false, open: 0, loops: Vec::new(), shows: Vec::new(), ast: Ast::default() };
    let mut m = Module::default();
    while p.peek() != Tok::Eof {
        p.part(|p| p.item(&mut m))?;
    }
    p.library_of_tags(&mut m);
    m.ast = p.ast;
    Ok(m)
}

pub(crate) struct Parser<'a> {
    pub(crate) tokens: &'a Tokens,
    /// Whether to go on after a mistake, and whether there was one in this statement. Then its tokens end here.
    partly: bool,
    pub(crate) cut: bool,
    pub(crate) pos: usize,
    depth: u32,
    /// How many `else if` this is in.
    links: u32,
    /// Set by a `return` with a value in the function being parsed.
    returns_value: bool,
    /// Whether this is in a `function*`, and not in an arrow function in there.
    pub(crate) generator: bool,
    /// Set by a `throw` or `try` in the function being parsed that no `catch` handles.
    pub(crate) fails: bool,
    /// In a `case` and not in a loop within it, how many blocks are open there.
    case: Option<usize>,
    /// Where the first tag of the file is.
    pub(crate) tagged: Option<Span>,
    /// Whether this is in any function, and whether that one says that it returns a value.
    pub(crate) in_function: bool,
    pub(crate) has_result: bool,
    /// How many elements are open in this function.
    pub(crate) open: usize,
    /// The loops around this in the same function, innermost last, with their labels and how many elements are open around each.
    pub(crate) loops: Vec<(Option<Name>, usize)>,
    /// The parameters that are functions, such as `children`.
    pub(crate) shows: Vec<Name>,
    pub(crate) ast: Ast,
}

#[derive(Clone, Copy)]
enum Infix {
    Bin(BinOp),
    Logic(Logic),
}

/// The binding strength of `<` and its like, and of `instanceof`.
const COMPARES: u8 = 8;

/// Binding strength and meaning of an infix operator.
fn infix(sym: Sym) -> Option<(u8, Infix)> {
    use Infix::Bin;
    Some(match sym {
        Coalesce => (1, Infix::Logic(Logic::Coalesce)),
        OrOr => (2, Infix::Logic(Logic::Or)),
        AndAnd => (3, Infix::Logic(Logic::And)),
        Pipe => (4, Bin(BinOp::Or)),
        Caret => (5, Bin(BinOp::Xor)),
        Amp => (6, Bin(BinOp::And)),
        EqEq => (7, Bin(BinOp::Eq)),
        NotEq => (7, Bin(BinOp::Ne)),
        Lt => (COMPARES, Bin(BinOp::Lt)),
        Le => (COMPARES, Bin(BinOp::Le)),
        Gt => (COMPARES, Bin(BinOp::Gt)),
        Ge => (COMPARES, Bin(BinOp::Ge)),
        Shl => (9, Bin(BinOp::Shl)),
        Plus => (10, Bin(BinOp::Add)),
        Minus => (10, Bin(BinOp::Sub)),
        Star => (11, Bin(BinOp::Mul)),
        Slash => (11, Bin(BinOp::Div)),
        Percent => (11, Bin(BinOp::Rem)),
        _ => return None,
    })
}

/// The operator applied by a compound assignment such as `+=`.
fn compound(sym: Sym) -> Option<BinOp> {
    Some(match sym {
        PlusEq => BinOp::Add,
        MinusEq => BinOp::Sub,
        StarEq => BinOp::Mul,
        SlashEq => BinOp::Div,
        PercentEq => BinOp::Rem,
        AmpEq => BinOp::And,
        PipeEq => BinOp::Or,
        CaretEq => BinOp::Xor,
        ShlEq => BinOp::Shl,
        _ => return None,
    })
}

fn describe(t: Tok) -> String {
    match t {
        Tok::Ident(n) => format!("`{n}`"),
        Tok::Sym(s) => format!("`{}`", s.text()),
        Tok::Int(_) | Tok::Float(_) => "a number".into(),
        Tok::Str(_) | Tok::TemplateOpen | Tok::TemplateClose => "a string".into(),
        Tok::TypeArgs => "`<`".into(),
        Tok::HoleOpen => "`${`".into(),
        Tok::HoleClose => "`}`".into(),
        Tok::TagOpen(name) => format!("`<{name}>`"),
        Tok::Attr(name) => format!("`{name}`"),
        Tok::TagEnd => "`>`".into(),
        Tok::TagClose(name) => format!("`</{name}>`"),
        Tok::Eof => "end of input".into(),
    }
}

impl Parser<'_> {
    pub(crate) fn at(&self, ahead: usize) -> Token {
        let list = &self.tokens.list;
        let token = list[(self.pos + ahead).min(list.len() - 1)];
        if self.cut { Token { tok: Tok::Eof, ..token } } else { token }
    }

    pub(crate) fn peek(&self) -> Tok {
        self.at(0).tok
    }

    pub(crate) fn span(&self) -> Span {
        self.at(0).span
    }

    /// From `lo` to the end of the last consumed token.
    pub(crate) fn since(&self, lo: Span) -> Span {
        Span { lo: lo.lo, hi: self.tokens.list[self.pos.saturating_sub(1)].span.hi.max(lo.hi) }
    }

    pub(crate) fn bump(&mut self) {
        if !self.cut {
            self.pos = (self.pos + 1).min(self.tokens.list.len() - 1);
        }
    }

    fn is(&self, sym: Sym) -> bool {
        self.peek() == Tok::Sym(sym)
    }

    pub(crate) fn next_is(&self, sym: Sym) -> bool {
        self.at(1).tok == Tok::Sym(sym)
    }

    fn next_is_ident(&self) -> bool {
        matches!(self.at(1).tok, Tok::Ident(_))
    }

    /// Whether the cursor is on a contextual keyword such as `mut`, which is a plain name elsewhere.
    pub(crate) fn is_word(&self, word: &str) -> bool {
        matches!(self.peek(), Tok::Ident(n) if n.text() == word)
    }

    fn eat(&mut self, sym: Sym) -> bool {
        let hit = self.is(sym);
        if hit {
            self.bump();
        }
        hit
    }

    /// Eats the `<` of a type list, whether or not a `(` follows the list.
    fn eat_angle(&mut self) -> bool {
        let hit = self.is(Lt) || self.peek() == Tok::TypeArgs;
        if hit {
            self.bump();
        }
        hit
    }

    fn eat_word(&mut self, word: &str) -> bool {
        let hit = self.is_word(word);
        if hit {
            self.bump();
        }
        hit
    }

    fn expect(&mut self, sym: Sym) -> Res<()> {
        if self.eat(sym) { Ok(()) } else { self.unexpected(&format!("`{}`", sym.text())) }
    }

    pub(crate) fn unexpected(&mut self, wanted: &str) -> Res<()> {
        if !self.partly {
            return err(self.span(), format!("expected {wanted}, found {}", describe(self.peek())));
        }
        self.cut = true;
        Ok(())
    }

    /// Something that can be parsed, but not be meant.
    pub(crate) fn mistake(&self, span: Span, msg: impl Into<String>) -> Res<()> {
        if self.partly { Ok(()) } else { err(span, msg) }
    }

    /// Parses a statement, or something else that others follow. If it goes wrong, goes on with those.
    pub(crate) fn part<T>(&mut self, parse: impl FnOnce(&mut Self) -> Res<T>) -> Res<Option<T>> {
        let (start, case) = (self.pos, self.case);
        let loops = if self.partly { self.loops.clone() } else { Vec::new() };
        let part = parse(self);
        if !self.partly || (part.is_ok() && !self.cut) {
            return part.map(Some);
        }
        (self.cut, self.case, self.loops) = (false, case, loops);
        self.pos = self.rest(start).unwrap_or_else(|| {
            let ends = |t: &Token| t.nl || matches!(t.tok, Tok::Sym(Semi | LBrace | RBrace) | Tok::Eof);
            let after = self.pos.max(start + 1).min(self.tokens.list.len() - 1);
            after + self.tokens.list[after..].iter().position(ends).expect("the last token ends everything")
        });
        Ok(part.ok())
    }

    /// Where the brackets are closed that a broken statement opened. `None` if there are none, or if one is missing.
    fn rest(&self, start: usize) -> Option<usize> {
        let mut open = Vec::new();
        for (i, token) in self.tokens.list.iter().enumerate().take(self.pos + MAX_REST).skip(start) {
            if i == self.pos && open.is_empty() || i >= self.pos && self.starts_item(*token) {
                return None;
            }
            match token.tok {
                Tok::Sym(LParen) => open.push(Tok::Sym(RParen)),
                Tok::Sym(LBracket) => open.push(Tok::Sym(RBracket)),
                Tok::Sym(LBrace) => open.push(Tok::Sym(RBrace)),
                Tok::HoleOpen => open.push(Tok::HoleClose),
                Tok::TagOpen(name) => open.push(Tok::TagClose(name)),
                close @ (Tok::Sym(RParen | RBracket | RBrace) | Tok::HoleClose | Tok::TagClose(_)) if open.pop() != Some(close) => return None,
                _ => {}
            }
            if i >= self.pos && open.is_empty() {
                return Some(i + 1);
            }
        }
        None
    }

    /// Whether a block ends here even though nothing closes it.
    pub(crate) fn is_over(&self) -> bool {
        self.peek() == Tok::Eof || self.partly && self.starts_item(self.at(0))
    }

    /// Whether something starts here that cannot be inside of anything else.
    fn starts_item(&self, token: Token) -> bool {
        token.nl && matches!(token.tok, Tok::Sym(Function | Struct | Enum | Import | Export))
    }

    fn placed(&mut self) -> Res<(Name, Span)> {
        let span = self.span();
        Ok((self.ident()?, span))
    }

    pub(crate) fn name_id(&mut self) -> Res<Id<Expr>> {
        let span = self.span();
        let kind = ExprKind::Ident(self.ident()?);
        Ok(self.ast.exprs.add(Expr { kind, span }))
    }

    fn ident(&mut self) -> Res<Name> {
        let Tok::Ident(name) = self.peek() else {
            self.unexpected("a name")?;
            return Ok(Name::new(""));
        };
        self.bump();
        Ok(name)
    }

    /// A name after `.` or in an object literal, where keywords are allowed.
    fn field_name(&mut self) -> Res<Name> {
        if let Tok::Sym(sym) = self.peek()
            && sym.is_keyword()
        {
            self.bump();
            return Ok(Name::new(sym.text()));
        }
        self.ident()
    }

    /// Parses `item, item, ... close`, allowing a trailing comma.
    fn list<T>(&mut self, close: Sym, mut item: impl FnMut(&mut Self) -> Res<T>) -> Res<Vec<T>> {
        let mut out = Vec::new();
        while !self.eat(close) && !self.cut {
            out.push(item(self)?);
            if !self.eat(Comma) {
                self.expect(close)?;
                break;
            }
        }
        Ok(out)
    }

    /// Whether the statement ends here without needing a `;`.
    fn at_boundary(&self) -> bool {
        self.is(RBrace) || self.at(0).nl || matches!(self.peek(), Tok::HoleClose | Tok::TagOpen(_) | Tok::Eof)
    }

    fn end_statement(&mut self) -> Res<()> {
        if self.eat(Semi) || self.at_boundary() { Ok(()) } else { self.unexpected("`;` or a new line") }
    }

    pub(crate) fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        if self.depth == MAX_DEPTH {
            return err(self.span(), "code is nested too deeply");
        }
        self.depth += 1;
        let r = f(self);
        self.depth -= 1;
        r
    }

    /// The token after the bracket group opened at the cursor. Scanning ahead decides what a
    /// group is without parsing it twice, which would cost exponential time when nested.
    fn after_group(&self, open: Sym, close: Sym) -> Tok {
        let mut depth = 0;
        for (i, t) in self.tokens.list[self.pos..].iter().enumerate() {
            if t.tok == Tok::Sym(open) {
                depth += 1;
            } else if t.tok == Tok::Sym(close) {
                depth -= 1;
                if depth == 0 {
                    return self.at(i + 1).tok;
                }
            }
        }
        Tok::Eof
    }

    // ---- items ----

    fn item(&mut self, m: &mut Module) -> Res<()> {
        // `export { a } from "./b"` is an import that others can use as well.
        let passes_on = self.is(Export) && self.next_is(LBrace);
        if passes_on || self.is(Import) {
            m.imports.push(self.import(passes_on)?);
            return self.end_statement();
        }
        let exported = self.eat(Export);
        if self.is_word("extern") && self.next_is(Function) {
            self.bump();
            self.bump();
            let symbol = self.ident()?;
            let name = if self.eat(As) { self.ident()? } else { symbol };
            m.funcs.push(Func { symbol, ..self.func(name, None, exported, false)? });
            return self.end_statement();
        }
        if self.is_word("extern") && self.next_is(Struct) {
            self.bump();
            self.bump();
            m.structs.push(self.structure(exported, false, true)?);
            return self.end_statement();
        }
        if !exported && self.is_word("extern") && self.next_is_ident() {
            self.bump();
            m.libraries.extend(self.library()?);
            return self.end_statement();
        }
        if self.eat(Function) {
            let generator = self.eat(Star);
            let name = self.ident()?;
            m.funcs.push(self.func_or_generator(name, None, exported, true, generator)?);
        } else if self.eat(Struct) {
            m.structs.push(self.structure(exported, false, false)?);
        } else if self.is_word("ref") && self.next_is(Struct) {
            self.bump();
            self.bump();
            m.structs.push(self.structure(exported, true, false)?);
        } else if self.eat(Enum) {
            let (span, name) = (self.span(), self.ident()?);
            self.expect(LBrace)?;
            let members = self.list(RBrace, Self::placed)?;
            for (i, (member, at)) in members.iter().enumerate() {
                if members[..i].iter().any(|(other, _)| other == member) {
                    self.mistake(*at, format!("`{name}` already has a member `{member}`"))?;
                }
            }
            m.enums.push(amy_ast::Enum { name, members, exported, span });
        } else if self.is_word("interface") && self.next_is_ident() {
            self.bump();
            m.structs.push(self.interface(exported)?);
        } else if self.is_word("type") && self.next_is_ident() {
            self.bump();
            m.unions.push(self.union(exported)?);
        } else if exported && self.is(Const) {
            let stmt = self.stmt()?;
            let StmtKind::Let { name, .. } = stmt.kind else {
                return self.mistake(stmt.span, "export each part with a `const` of its own");
            };
            let ExprKind::Ident(name) = self.ast.exprs[name].kind else { unreachable!("parsed as a name") };
            m.exported.push(name);
            m.main.push(stmt);
        } else if exported {
            self.unexpected("`function`, `struct`, `interface`, `enum`, `type` or `const` after `export`")?;
        } else if self.is_word("extend") && (self.next_is_ident() || self.next_is(Lt) || self.at(1).tok == Tok::TypeArgs) {
            self.bump();
            m.extends.push(self.extend()?);
        } else {
            let stmt = self.stmt()?;
            m.main.push(stmt);
        }
        Ok(())
    }

    /// `library "z"` or `framework "AudioToolbox"`. The names become arguments of clang, so nothing else may.
    fn library(&mut self) -> Res<Option<amy_ast::Library>> {
        let lo = self.span();
        let framework = self.eat_word("framework");
        if !framework && !self.eat_word("library") {
            return self.unexpected("`function`, `library` or `framework` after `extern`").map(|()| None);
        }
        if framework && !cfg!(target_os = "macos") {
            self.mistake(lo, "only macOS has frameworks")?;
        }
        let (Tok::Str(name), span) = (self.peek(), self.span()) else { return self.unexpected("a name in quotes").map(|()| None) };
        self.bump();
        let text = name.text();
        let part_of_name = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || (!framework && matches!(b, b'.' | b'+' | b'-'));
        if !text.starts_with(|c: char| c.is_ascii_alphanumeric()) || !text.bytes().all(part_of_name) {
            self.mistake(span, "this has to be only a name, such as \"z\" for libz, without a path or options")?;
        }
        Ok(Some(amy_ast::Library { name, framework }))
    }

    fn import(&mut self, exported: bool) -> Res<amy_ast::Import> {
        let lo = self.span();
        self.bump();
        self.expect(LBrace)?;
        // `parse as parseDate`: what it is called there, and what here.
        let mut sources = Vec::new();
        let names = self.list(RBrace, |parser| {
            let (source, span) = parser.placed()?;
            sources.push(source);
            if parser.eat(As) { parser.placed() } else { Ok((source, span)) }
        })?;
        if !self.eat_word("from") {
            self.unexpected("`from`")?;
        }
        let path = if let Tok::Str(path) = self.peek() {
            path
        } else {
            self.unexpected("a module path")?;
            Name::new("")
        };
        self.bump();
        Ok(amy_ast::Import { names, sources, path, exported, span: self.since(lo) })
    }

    fn structure(&mut self, exported: bool, borrows: bool, for_c: bool) -> Res<amy_ast::Struct> {
        let span = self.span();
        let name = self.ident()?;
        let tparams = self.type_params()?;
        if for_c && !tparams.is_empty() {
            self.mistake(span, "C has no type parameters, so an `extern struct` cannot have any")?;
        }
        self.expect(LBrace)?;
        let (mut fields, mut methods) = (Vec::new(), Vec::new());
        while !self.eat(RBrace) && !self.cut {
            if !self.next_is(Colon) {
                self.add_method(&mut methods, exported)?;
                continue;
            }
            let (span, name) = (self.span(), self.field_name()?);
            if fields.iter().any(|field: &Field| field.name == name) {
                self.mistake(span, format!("this struct already has a field `{name}`"))?;
            }
            self.expect(Colon)?;
            let ty = self.ty()?;
            let default = if self.eat(Eq) { Some(self.expr_id()?) } else { None };
            fields.push(Field { name, ty, default, span });
            if !self.eat(Comma) {
                self.end_statement()?;
            }
        }
        Ok(amy_ast::Struct { name, interface: false, borrows, for_c, tparams, fields, methods, exported, span })
    }

    fn interface(&mut self, exported: bool) -> Res<amy_ast::Struct> {
        let (span, name) = (self.span(), self.ident()?);
        if self.is(Lt) || self.peek() == Tok::TypeArgs {
            self.mistake(self.span(), "an interface cannot have type parameters")?;
            self.type_params()?;
        }
        self.expect(LBrace)?;
        let mut methods = Vec::<Func>::new();
        while !self.eat(RBrace) && !self.cut {
            let at = self.span();
            if self.next_is(Colon) {
                self.mistake(at, "an interface only has methods, as in `area(): f64`")?;
            }
            let this = if self.next_is_ident() && self.eat_word("mut") {
                Mode::Mut
            } else if self.next_is_ident() && self.eat_word("own") {
                Mode::Own
            } else {
                Mode::Borrow
            };
            if !self.next_is(LParen) && self.is_word("static") {
                self.mistake(at, "an interface has no `static` methods: they are called on a type, and which one it is depends on the caller")?;
                self.bump();
            }
            let name = self.field_name()?;
            if name.text() == "drop" {
                self.mistake(at, "`drop` runs by itself, so no interface needs it")?;
            }
            let mut method = self.func(name, Some(this), false, false)?;
            if self.eat_word("throws") {
                method.fails = true;
            }
            if self.is(LBrace) {
                self.mistake(self.span(), "an interface only says what a method takes and returns; its body is in each type that has it")?;
                self.block()?;
            }
            if methods.iter().any(|m| m.name == name) {
                self.mistake(at, format!("`{name}` is already in this interface"))?;
            }
            methods.push(method);
            if !self.eat(Comma) {
                self.end_statement()?;
            }
        }
        let text = TyExpr { kind: TyKind::Name(Name::new("string"), List::default()), span };
        let fields = vec![Field { name: Name::new("(hidden)"), ty: text, default: None, span }];
        Ok(amy_ast::Struct { name, interface: true, borrows: false, for_c: false, tparams: Vec::new(), fields, methods, exported, span })
    }

    fn union(&mut self, exported: bool) -> Res<Union> {
        let (span, name) = (self.span(), self.ident()?);
        let tparams = self.type_params()?;
        self.expect(Eq)?;
        self.eat(Pipe);
        let mut members = Vec::new();
        loop {
            if self.is(Null) {
                self.mistake(self.span(), format!("`null` cannot be part of a `type`; write `{name} | null` where there may be none"))?;
            }
            let (lo, is_group) = (self.span(), members.is_empty() && self.is(LParen));
            let ty = self.ty_postfix()?;
            // One type alone is another name for it, and in brackets it can be one that may be null: `type Found = (User) | null`.
            if is_group && self.is(Pipe) && self.next_is(Null) {
                self.bump();
                self.bump();
                members.push(self.wrap_ty(lo, ty, TyKind::Null));
                break;
            }
            members.push(ty);
            if !self.eat(Pipe) {
                break;
            }
        }
        self.end_statement()?;
        Ok(Union { name, tparams, members, exported, span })
    }

    fn extend(&mut self) -> Res<Extend> {
        let tparams = self.type_params()?;
        let target = self.ty()?;
        self.expect(LBrace)?;
        let mut methods = Vec::new();
        while !self.eat(RBrace) && !self.cut {
            self.add_method(&mut methods, true)?;
        }
        Ok(Extend { tparams, target, methods })
    }

    fn add_method(&mut self, methods: &mut Vec<Func>, exported: bool) -> Res<()> {
        let method = self.method(exported)?;
        if methods.iter().any(|other| other.name == method.name) {
            self.mistake(method.span, format!("there is already a method `{}` here", method.name))?;
        }
        methods.push(method);
        Ok(())
    }

    fn type_params(&mut self) -> Res<Vec<TypeParam>> {
        if !self.eat_angle() {
            return Ok(Vec::new());
        }
        let mut names = Vec::new();
        self.list(Gt, |p| {
            let (name, at) = p.placed()?;
            if names.contains(&name) {
                p.mistake(at, format!("there is already a type parameter `{name}`"))?;
            }
            names.push(name);
            let limit = if p.eat_word("extends") { Some((p.span(), p.ident()?)) } else { None };
            Ok(TypeParam { name, limit: limit.map(|(at, name)| (name, at)) })
        })
    }

    /// `name()`, `mut name()`, `own name()` or `static name()`, in a type that is `exported` or not.
    fn method(&mut self, exported: bool) -> Res<Func> {
        if self.is(Star) || !self.next_is_ident() && !self.next_is(New) && !self.next_is(Star) {
            let generator = self.eat(Star);
            let name = self.field_name()?;
            return self.func_or_generator(name, Some(Mode::Borrow), exported && !name.text().starts_with('_'), true, generator);
        }
        let this = if self.eat_word("mut") {
            Some(Mode::Mut)
        } else if self.eat_word("own") {
            Some(Mode::Own)
        } else if self.eat_word("static") {
            None
        } else {
            self.unexpected("`mut`, `own`, `static` or a method name")?;
            None
        };
        let generator = self.eat(Star);
        let name = self.field_name()?;
        self.func_or_generator(name, this, exported && !name.text().starts_with('_'), true, generator)
    }

    fn func(&mut self, name: Name, this: Option<Mode>, exported: bool, has_body: bool) -> Res<Func> {
        self.func_or_generator(name, this, exported, has_body, false)
    }

    /// The rest of a function whose name was just read.
    fn func_or_generator(&mut self, name: Name, this: Option<Mode>, exported: bool, has_body: bool, generator: bool) -> Res<Func> {
        let span = self.tokens.list[self.pos - 1].span;
        if generator && matches!(name.text(), "drop" | "format") {
            self.mistake(span, format!("`{name}` runs where nobody asks for values, so it cannot be a generator"))?;
        }
        let tparams = self.type_params()?;
        self.expect(LParen)?;
        // The method of an interface has no body either, but C has nothing to do with it.
        let foreign = !has_body && this.is_none();
        let this = this.map(|mode| Param { name: Name::new("this"), mode, ty: None, default: None, replaced: false, span, at: span });
        let mut params: Vec<Param> = this.into_iter().collect();
        let mut dots = None;
        params.extend(self.list(RParen, |p| {
            if let Some(dots) = dots {
                p.mistake(dots, "`...` has to come last")?;
            }
            if p.is(Ellipsis) {
                dots = Some(p.span());
                p.bump();
                return Ok(None);
            }
            p.param(true).map(Some)
        })?.into_iter().flatten());
        match dots {
            Some(dots) if !foreign => self.mistake(dots, "only `extern` functions can take any number of arguments")?,
            Some(dots) if params.is_empty() => self.mistake(dots, "C needs a parameter before `...`")?,
            _ => {}
        }
        let mut ret = if self.eat(Colon) { Some(self.ty()?) } else { None };
        let for_c = foreign && (self.is(LBrace) || self.is_word("throws"));
        if for_c && let Some(dots) = dots {
            self.mistake(dots, "only a function that is written in C can take any number of arguments")?;
        }
        if foreign && !for_c {
            for ty in params.iter_mut().filter_map(|p| p.ty.as_mut()) {
                ty.kind = match ty.kind {
                    TyKind::Fn(signature) => TyKind::ForC(signature, false),
                    TyKind::Null(inner) if let TyKind::Fn(signature) = self.ast.types[inner].kind => TyKind::ForC(signature, true),
                    other => other,
                };
            }
        }
        self.require_different(&params)?;
        if let Some([_, late]) = params.array_windows().find(|[a, b]| a.default.is_some() && b.default.is_none()) {
            self.mistake(late.span, "this parameter needs a default too, because the one before it has one")?;
        }
        let has_body = has_body || for_c;
        let throws = has_body && self.eat_word("throws");
        let error = if throws && !self.is(LBrace) { Some(self.ident()?) } else { None };
        (self.returns_value, self.fails) = (false, false);
        let before = self.ast.changed.len();
        let outer = std::mem::replace(&mut self.generator, generator);
        let around = self.enter_function(ret.as_ref());
        self.shows = params.iter().filter(|p| p.takes_function()).map(|p| p.name).collect();
        let mut body = if has_body { Some(self.block()?) } else { None };
        self.leave_function(around);
        self.generator = outer;
        for p in &mut params {
            p.replaced = foreign && !for_c || self.ast.changed[before..].iter().any(|(_, name)| *name == p.name);
        }
        if for_c && (self.fails || throws) {
            self.mistake(span, format!("C cannot handle an error of `{name}`; handle it here with `catch`, and return something that says so"))?;
        } else if self.fails && exported && !throws {
            self.mistake(span, format!("`{name}` can fail, so it needs `throws` after its return type"))?;
        }
        if generator && let Some(block) = body {
            let item = match ret {
                Some(TyExpr { kind: TyKind::Name(of, args), .. }) if of.text() == "Generator" && args.ids().len() == 1 => self.ast.types[args][0],
                _ => {
                    let at = ret.map_or(span, |ret| ret.span);
                    self.mistake(at, "a `function*` says what it yields, as in `function* count(): Generator<i64>`")?;
                    TyExpr { kind: TyKind::Name(Name::new("i64"), List::default()), span: at }
                }
            };
            let bool = TyExpr { kind: TyKind::Name(Name::new("bool"), List::default()), span: item.span };
            let signature = Signature { params: self.ast.types.add_list(vec![item]), ret: self.ast.types.add(bool), error: None };
            let ty = TyExpr { kind: TyKind::Fn(self.ast.signatures.add(signature)), span: item.span };
            params.push(Param { name: Name::new(GIVE), mode: Mode::Borrow, ty: Some(ty), default: None, replaced: false, span, at: span });
            let mut stmts = self.ast.stmts[block].to_vec();
            stmts.push(self.return_bool(true, span));
            body = Some(self.ast.stmts.add_list(stmts));
            (ret, self.returns_value) = (Some(bool), true);
        }
        Ok(Func { name, symbol: name, tparams, params, shared: 0, ret, body, for_c, variadic: dots.is_some(), returns_value: self.returns_value, fails: self.fails || throws, error, generator, exported, span })
    }

    /// Elements that are open around a function are not its own. Returns what `leave_function` puts back.
    fn enter_function(&mut self, ret: Option<&TyExpr>) -> (bool, bool, usize) {
        let result = ret.is_some_and(|ret| !matches!(ret.kind, TyKind::Name(name, _) if name.text() == "void"));
        let around = (self.in_function, self.has_result, self.open);
        (self.in_function, self.has_result, self.open) = (true, result, 0);
        around
    }

    fn leave_function(&mut self, around: (bool, bool, usize)) {
        (self.in_function, self.has_result, self.open) = around;
    }

    /// `break` or `continue`, which leaves the elements that are open in its loop.
    fn leaving_loops(&mut self, kind: StmtKind) -> StmtKind {
        let (StmtKind::Break(further) | StmtKind::Continue(further)) = kind else { unreachable!("nothing else leaves a loop") };
        let around = self.loops.iter().rev().nth(further).map_or(self.open, |(_, open)| *open);
        self.leaving(self.open - around, kind, self.tokens.list[self.pos - 1].span)
    }

    fn return_bool(&mut self, value: bool, span: Span) -> Stmt {
        let value = self.ast.exprs.add(Expr { kind: ExprKind::Bool(value), span });
        Stmt { kind: StmtKind::Return(Some(value)), span }
    }

    /// `yield x` leaves the generator if nobody wants more. `yield* xs` does that for each of several.
    fn yield_(&mut self) -> Res<StmtKind> {
        let lo = self.span();
        self.bump();
        let all = self.eat(Star);
        let value = self.expr_id()?;
        let span = self.since(lo);
        let give = self.ast.exprs.add(Expr { kind: ExprKind::Ident(Name::new(GIVE)), span });
        if all {
            return Ok(StmtKind::ForOf { bind: Bind::Const, name: give, iter: value, body: List::default() });
        }
        let args = self.ast.exprs.add_list(vec![self.ast.exprs[value]]);
        let call = self.ast.exprs.add(Expr { kind: ExprKind::Call(give, args), span });
        let stop = self.ast.exprs.add(Expr { kind: ExprKind::Unary(UnOp::Not, call), span });
        let then = self.return_bool(false, span);
        Ok(StmtKind::If(stop, self.ast.stmts.add_list(vec![then]), List::default()))
    }

    fn param(&mut self, typed: bool) -> Res<Param> {
        let span = self.span();
        let mode = if self.next_is_ident() && self.eat_word("mut") {
            Mode::Mut
        } else if self.next_is_ident() && self.eat_word("own") {
            Mode::Own
        } else {
            Mode::Borrow
        };
        if self.is_pattern() {
            self.unexpected("a name; take the value apart in the body, as in `const { x, y } = point`")?;
        }
        let (name, at) = self.placed()?;
        let ty = if self.eat(Colon) {
            Some(self.ty()?)
        } else if typed {
            self.unexpected("`:` and a parameter type")?;
            Some(self.ty()?)
        } else {
            None
        };
        let default = if self.eat(Eq) { Some(self.default(mode)?) } else { None };
        Ok(Param { name, mode, ty, default, replaced: false, span, at })
    }

    fn require_different(&self, params: &[Param]) -> Res<()> {
        for (i, p) in params.iter().enumerate() {
            if params[..i].iter().any(|other| other.name == p.name) {
                self.mistake(p.at, format!("there is already a parameter `{}`", p.name))?;
            }
        }
        Ok(())
    }

    /// Only what costs nothing that a call does not show: a call that leaves an argument out should not run hidden code.
    /// So a literal, a constant by its name, or an empty `{}` or `[]`, which takes what the type says for each field.
    /// Functions run where they are called. The standard library can also ask for the place of the call.
    fn default(&mut self, mode: Mode) -> Res<Id<Expr>> {
        let id = self.expr_id()?;
        let value = &self.ast.exprs[id];
        let inner = if let ExprKind::Unary(UnOp::Neg, a) = value.kind { &self.ast.exprs[a] } else { value };
        let place = matches!(inner.kind, ExprKind::Ident(name) if name.text() == CALLER);
        let empty = match value.kind {
            ExprKind::Object(fields) => self.ast.fields[fields].is_empty(),
            ExprKind::Array(items) => items.ids().next().is_none(),
            _ => false,
        };
        let plain = matches!(inner.kind, ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Null | ExprKind::Arrow(_));
        if !place && !plain && !empty && !matches!(value.kind, ExprKind::Ident(_)) {
            self.mistake(value.span, "a default has to be a number, a string, `true`, `false`, `null`, a constant, `{}`, `[]` or an arrow function")?;
        }
        if mode == Mode::Mut {
            self.mistake(self.ast.exprs[id].span, "a `mut` parameter cannot have a default")?;
        }
        Ok(id)
    }

    // ---- types ----

    fn ty_id(&mut self) -> Res<Id<TyExpr>> {
        let ty = self.ty()?;
        Ok(self.ast.types.add(ty))
    }

    fn ty(&mut self) -> Res<TyExpr> {
        self.nested(|p| {
            let lo = p.span();
            let borrowed = p.is_word("ref") && (p.next_is_ident() || p.next_is(LParen));
            if borrowed {
                p.bump();
            }
            let mut ty = p.ty_postfix()?;
            if borrowed {
                ty = p.wrap_ty(lo, ty, TyKind::Ref);
            }
            if p.eat(Pipe) {
                if !p.eat(Null) {
                    p.unexpected("`null`; other choices need a name, as in `type Shape = Circle | Square`")?;
                }
                ty = p.wrap_ty(lo, ty, TyKind::Null);
            }
            Ok(ty)
        })
    }

    fn wrap_ty(&mut self, lo: Span, inner: TyExpr, wrap: fn(Id<TyExpr>) -> TyKind) -> TyExpr {
        TyExpr { kind: wrap(self.ast.types.add(inner)), span: self.since(lo) }
    }

    fn ty_postfix(&mut self) -> Res<TyExpr> {
        let lo = self.span();
        let mut ty = if self.is(LParen) {
            // `(x: T) => U` is a function type; anything else is grouping.
            if self.after_group(LParen, RParen) == Tok::Sym(Arrow) {
                return self.fn_ty();
            }
            self.bump();
            let ty = self.ty()?;
            self.expect(RParen)?;
            ty
        } else if self.eat(LBracket) {
            let parts = self.list(RBracket, Self::ty)?;
            if parts.len() < 2 {
                self.mistake(self.since(lo), "a tuple has two or more parts; for an array, write the `[]` after the type")?;
            }
            TyExpr { kind: TyKind::Tuple(self.ast.types.add_list(parts)), span: self.since(lo) }
        } else {
            let name = self.ident()?;
            // No number has type arguments, so in `a as i64 < b` this compares.
            let compares = self.is(Lt) && is_number_type(name.text());
            let args = if !compares && self.eat_angle() { self.ty_list()? } else { List::default() };
            TyExpr { kind: TyKind::Name(name, args), span: self.since(lo) }
        };
        while self.is(LBracket) && !self.at(0).nl {
            self.bump();
            let length = if let Tok::Int(i) = self.peek() { Some(self.tokens.numbers[i as usize]) } else { None };
            if length.is_some() {
                self.bump();
            }
            self.expect(RBracket)?;
            let item = self.ast.types.add(ty);
            let kind = length.map_or(TyKind::Array(item), |length| TyKind::Fixed(item, length));
            ty = TyExpr { kind, span: self.since(lo) };
        }
        Ok(ty)
    }

    fn fn_ty(&mut self) -> Res<TyExpr> {
        let lo = self.span();
        self.expect(LParen)?;
        let params = self.list(RParen, |p| {
            let lo = p.span();
            let named = p.next_is_ident() || p.next_is(LParen);
            let how: Option<fn(Id<TyExpr>) -> TyKind> = if named && p.eat_word("own") {
                Some(TyKind::Own)
            } else if named && p.eat_word("mut") {
                Some(TyKind::Mut)
            } else {
                None
            };
            if p.next_is(Colon) {
                p.ident()?;
                p.expect(Colon)?;
            }
            let ty = p.ty()?;
            Ok(if let Some(how) = how { p.wrap_ty(lo, ty, how) } else { ty })
        })?;
        self.expect(Arrow)?;
        let params = self.ast.types.add_list(params);
        let ret = self.ty_id()?;
        let error = if self.eat_word("throws") { Some(self.ident()?) } else { None };
        let signature = self.ast.signatures.add(amy_ast::Signature { params, ret, error });
        Ok(TyExpr { kind: TyKind::Fn(signature), span: self.since(lo) })
    }

    /// Type arguments, after the opening `<`.
    fn ty_list(&mut self) -> Res<List<TyExpr>> {
        let types = self.list(Gt, Self::ty)?;
        Ok(self.ast.types.add_list(types))
    }

    // ---- statements ----

    fn block(&mut self) -> Res<Block> {
        self.expect(LBrace)?;
        self.case = self.case.map(|open| open + 1);
        let stmts = self.nested(|p| {
            let mut out = Vec::new();
            while !p.eat(RBrace) {
                if p.is_over() {
                    p.unexpected("`}`")?;
                    break;
                }
                out.extend(p.part(Self::stmt)?);
            }
            Ok(out)
        })?;
        self.case = self.case.map(|open| open - 1);
        Ok(self.ast.stmts.add_list(stmts))
    }

    /// The body of `while` or `for`, where `break` leaves the loop and not a `case` around it.
    fn loop_body(&mut self) -> Res<Block> {
        let outer = self.case.take();
        let body = self.body()?;
        self.case = outer;
        Ok(body)
    }

    /// The body of `if`, `while` or `for`: a block or a single statement.
    fn body(&mut self) -> Res<Block> {
        if self.is(LBrace) {
            return self.block();
        }
        let stmt = self.nested(Self::stmt)?;
        Ok(self.ast.stmts.add_list(vec![stmt]))
    }

    /// An `if` right after `else`. Nobody sees that as nested, so it has a limit of its own.
    fn else_if(&mut self) -> Res<Block> {
        if self.links == MAX_LINKS {
            return err(self.span(), format!("there are more than {MAX_LINKS} `else if` in a row"));
        }
        self.links += 1;
        let stmt = self.stmt();
        self.links -= 1;
        Ok(self.ast.stmts.add_list(vec![stmt?]))
    }

    fn condition(&mut self) -> Res<Id<Expr>> {
        self.expect(LParen)?;
        let e = self.expr_id()?;
        self.expect(RParen)?;
        Ok(e)
    }

    /// `const`, `let` or `mut` when a binding starts here.
    fn bind(&mut self) -> Option<Bind> {
        if self.eat(Const) {
            Some(Bind::Const)
        } else if self.eat(Let) {
            Some(Bind::Let)
        } else if (self.next_is_ident() || self.next_is(LBrace)) && self.eat_word("mut") {
            Some(Bind::Mut)
        } else {
            None
        }
    }

    pub(crate) fn stmt(&mut self) -> Res<Stmt> {
        let lo = self.span();
        let kind = self.stmt_kind()?;
        Ok(Stmt { kind, span: self.since(lo) })
    }

    fn stmt_kind(&mut self) -> Res<StmtKind> {
        if let Tok::TagOpen(_) = self.peek() {
            return self.element_stmt();
        }
        if let Tok::Ident(label) = self.peek()
            && self.next_is(Colon)
            && let Tok::Sym(While | For) = self.at(2).tok
        {
            if self.loops.iter().any(|(other, _)| *other == Some(label)) {
                self.mistake(self.span(), format!("a loop around this one has the label `{label}` already"))?;
            }
            self.bump();
            self.bump();
            return self.loop_(Some(label));
        }
        let Tok::Sym(sym) = self.peek() else { return self.simple_stmt() };
        match sym {
            Semi => {
                self.bump();
                Ok(StmtKind::Block(List::default()))
            }
            LBrace => Ok(StmtKind::Block(self.block()?)),
            If => {
                self.bump();
                let cond = self.condition()?;
                let then = self.body()?;
                let other = if self.eat(Else) { if self.is(If) { self.else_if()? } else { self.body()? } } else { List::default() };
                Ok(StmtKind::If(cond, then, other))
            }
            While | For => self.loop_(None),
            Switch => {
                self.bump();
                let subject = self.condition()?;
                self.expect(LBrace)?;
                let arms = self.nested(|p| {
                    let mut out = Vec::new();
                    while !p.eat(RBrace) {
                        if p.is_over() {
                            p.unexpected(ARM)?;
                            break;
                        }
                        out.extend(p.part(Self::arm)?);
                    }
                    Ok(out)
                })?;
                Ok(StmtKind::Switch(subject, self.ast.arms.add_list(arms)))
            }
            Unsafe => {
                self.bump();
                Ok(StmtKind::Unsafe(self.block()?))
            }
            Try if self.next_is(LBrace) => {
                self.bump();
                let outer = self.fails;
                let body = self.block()?;
                self.expect(Catch)?;
                self.fails = outer;
                let mut name = None;
                if self.eat(LParen) {
                    name = Some(self.name_id()?);
                    self.expect(RParen)?;
                }
                Ok(StmtKind::Try { body, name, handler: self.block()? })
            }
            _ => self.simple_stmt(),
        }
    }

    fn loop_(&mut self, label: Option<Name>) -> Res<StmtKind> {
        self.loops.push((label, self.open));
        let kind = if self.eat(While) {
            let cond = self.condition()?;
            StmtKind::While(cond, self.loop_body()?)
        } else {
            self.expect(For)?;
            self.for_loop()?
        };
        self.loops.pop();
        Ok(kind)
    }

    /// The label after a `break` or `continue`, if there is one: how many loops further out that loop is.
    fn target(&mut self) -> Res<Option<usize>> {
        let Tok::Ident(label) = self.peek() else { return Ok(None) };
        if self.at(0).nl {
            return Ok(None);
        }
        let span = self.span();
        self.bump();
        let further = self.loops.iter().rev().position(|(other, _)| *other == Some(label));
        if further.is_none() {
            self.mistake(span, format!("no loop around this in the same function has the label `{label}`"))?;
        }
        Ok(Some(further.unwrap_or(0)))
    }

    /// One or more `case ...:` or `default:`, and the statements up to the next one.
    fn arm(&mut self) -> Res<Arm> {
        let lo = self.span();
        let mut cases = Vec::new();
        while self.eat(Case) {
            let at = self.span();
            let label = self.label()?;
            let guard = if self.eat(If) { Some(self.condition()?) } else { None };
            cases.push(amy_ast::Case { label, guard, span: self.since(at) });
            self.expect(Colon)?;
        }
        if self.is(Default) && !cases.is_empty() {
            self.mistake(self.span(), "`default` stands for everything without a `case`, so it cannot follow one directly")?;
        }
        if cases.is_empty() {
            if !self.eat(Default) {
                self.unexpected(ARM)?;
            }
            self.expect(Colon)?;
        }
        let span = self.since(lo);
        let outer = self.case.replace(0);
        let mut body = Vec::new();
        while !matches!(self.peek(), Tok::Sym(Case | Default | RBrace)) && !self.is_over() {
            body.extend(self.part(Self::stmt)?);
        }
        self.case = outer;
        Ok(Arm { cases, body: self.ast.stmts.add_list(body), span })
    }

    /// Whether what follows is a pattern between these brackets, and not a value that starts like one.
    fn is_group(&self, open: Sym, close: Sym) -> bool {
        self.is(open) && matches!(self.after_group(open, close), Tok::Sym(Colon | Comma | RBracket | RBrace | If))
    }

    fn label(&mut self) -> Res<Label> {
        let lo = self.span();
        if self.is_group(LBrace, RBrace) {
            let parts = self.parts()?;
            return Ok(Label::Object(parts, self.since(lo)));
        }
        if self.is_group(LBracket, RBracket) {
            self.bump();
            let parts = self.nested(|p| p.list(RBracket, |p| {
                p.no_rest()?;
                let span = p.span();
                Ok(Part { name: Name::new(""), label: p.label()?, span })
            }))?;
            let value = |part: &Part| if let Label::Value(id) = part.label { Some(self.ast.exprs[id]) } else { None };
            let Some(items) = parts.iter().map(value).collect() else {
                return Ok(Label::Tuple(self.ast.parts.add_list(parts), self.since(lo)));
            };
            let list = ExprKind::Array(self.ast.exprs.add_list(items));
            let list = self.node(lo, list);
            return Ok(Label::Value(self.ast.exprs.add(list)));
        }
        let brackets = self.next_is(LBracket) && self.at(2).tok == Tok::Sym(RBracket);
        if matches!(self.peek(), Tok::Ident(_)) && (brackets || self.next_is(Lt) || self.next_is(LBrace) || self.at(1).tok == Tok::TypeArgs) {
            let ty = self.ty_postfix()?;
            if !self.is(LBrace) {
                return Ok(Label::Type(ty));
            }
            let (ty, parts) = (self.ast.types.add(ty), self.parts()?);
            return Ok(Label::Of(ty, parts, self.since(lo)));
        }
        Ok(Label::Value(self.expr_id()?))
    }

    /// `{ x: 1, y }` in a label.
    fn parts(&mut self) -> Res<List<Part>> {
        self.expect(LBrace)?;
        let parts = self.nested(|p| p.list(RBrace, |p| {
            p.no_rest()?;
            let (name, span) = (p.field_name()?, p.tokens.list[p.pos - 1].span);
            let label = if p.eat(Colon) { p.label()? } else { Label::Name(p.ast.exprs.add(Expr { kind: ExprKind::Ident(name), span })) };
            p.no_default()?;
            Ok(Part { name, label, span })
        }))?;
        Ok(self.ast.parts.add_list(parts))
    }

    /// What `break` means as the last statement of a `case`, which is nothing: it ends there anyway.
    fn break_case(&mut self, open: usize) -> Res<StmtKind> {
        let span = self.tokens.list[self.pos - 1].span;
        self.end_statement()?;
        let closed = (0..open).all(|i| self.at(i).tok == Tok::Sym(RBrace));
        if !closed || !matches!(self.at(open).tok, Tok::Sym(Case | Default | RBrace)) {
            self.mistake(span, "`break` can only be the last statement of a `case`; put what follows into an `else`")?;
        }
        Ok(StmtKind::Block(List::default()))
    }

    /// Statements that end with `;` or a new line.
    fn simple_stmt(&mut self) -> Res<StmtKind> {
        let kind = if let Some(bind) = self.bind() {
            self.binding(bind)?
        } else if self.eat(Return) {
            // `return <p>...</p>` shows it, and then there is nothing more to do.
            if !self.at(0).nl && let Some(shown) = self.elements()? {
                let end = self.leaving(self.open, StmtKind::Return(None), shown.span);
                let stmts = self.ast.stmts.add_list(vec![shown, Stmt { kind: end, span: shown.span }]);
                return Ok(StmtKind::Block(stmts));
            }
            if self.is(Semi) || self.at_boundary() {
                let at = self.tokens.list[self.pos - 1].span;
                let kind = if self.generator { self.return_bool(true, at).kind } else { StmtKind::Return(None) };
                self.leaving(self.open, kind, at)
            } else {
                let value = self.expr_id()?;
                if self.generator {
                    self.mistake(self.ast.exprs[value].span, "a `function*` hands out its values with `yield`; `return` only ends it")?;
                }
                self.returns_value = true;
                self.leaving(self.open, StmtKind::Return(Some(value)), self.ast.exprs[value].span)
            }
        } else if self.generator && self.is_word("yield") {
            self.yield_()?
        } else if self.is_word("yield") && !self.at(1).nl && matches!(self.at(1).tok, Tok::Ident(_) | Tok::Str(_) | Tok::Int(_) | Tok::Float(_) | Tok::TemplateOpen) {
            let (span, kind) = (self.span(), self.yield_()?);
            self.mistake(span, "`yield` can only be in a `function*` itself, and not in a function in there")?;
            kind
        } else if self.eat(Break) {
            let kind = match (self.target()?, self.case) {
                (Some(further), _) => StmtKind::Break(further),
                (None, Some(open)) => return self.break_case(open),
                (None, None) => StmtKind::Break(0),
            };
            self.leaving_loops(kind)
        } else if self.eat(Continue) {
            let kind = StmtKind::Continue(self.target()?.unwrap_or(0));
            self.leaving_loops(kind)
        } else if self.eat(Throw) {
            self.fails = true;
            StmtKind::Throw(self.expr_id()?)
        } else {
            let lo = self.span();
            let value = if self.eat(Try) {
                self.attempt(lo, true)?
            } else {
                let value = self.expr()?;
                self.with_block(value)?
            };
            let value = self.add(value);
            // Like any other statement that ends with a block, it needs nothing after that.
            if self.ends_with_block(value) {
                self.eat(Semi);
                return Ok(StmtKind::Expr(value));
            }
            StmtKind::Expr(value)
        };
        self.end_statement()?;
        Ok(kind)
    }

    /// `{ x, y: [a, b] }`: what stands in place of a name in a declaration.
    fn pattern(&mut self) -> Res<Id<Expr>> {
        let lo = self.span();
        let kind = if self.eat(LBrace) {
            let fields = self.nested(|p| p.list(RBrace, |p| {
                p.no_rest()?;
                let (name, at) = (p.field_name()?, p.tokens.list[p.pos - 1].span);
                let part = if p.eat(Colon) { p.pattern()? } else { p.ast.exprs.add(Expr { kind: ExprKind::Ident(name), span: at }) };
                p.no_default()?;
                Ok((name, part))
            }))?;
            ExprKind::Object(self.ast.fields.add_list(fields))
        } else if self.eat(LBracket) {
            let parts = self.nested(|p| p.list(RBracket, |p| {
                p.no_rest()?;
                let part = p.pattern()?;
                p.no_default()?;
                Ok(p.ast.exprs[part])
            }))?;
            ExprKind::Array(self.ast.exprs.add_list(parts))
        } else {
            return self.name_id();
        };
        let pattern = self.node(lo, kind);
        Ok(self.ast.exprs.add(pattern))
    }

    fn no_rest(&mut self) -> Res<()> {
        if self.is(Comma) {
            return self.unexpected("a name; for what is not needed, write `_`");
        }
        if self.is(Ellipsis) { self.unexpected("a name; there is no `...` here, so name each part") } else { Ok(()) }
    }

    fn no_default(&mut self) -> Res<()> {
        if self.is(Eq) { self.unexpected("`,` or the end; nothing is `undefined`, so there are no defaults here. For `null`, write `??` where it is used") } else { Ok(()) }
    }

    fn is_pattern(&self) -> bool {
        self.is(LBrace) || self.is(LBracket)
    }

    fn unpack(&mut self, bind: Bind) -> Res<StmtKind> {
        let pattern = self.pattern()?;
        let ty = if self.eat(Colon) { Some(self.ty_id()?) } else { None };
        if !self.eat(Eq) {
            self.unexpected("`=` and a value")?;
        }
        let init = self.expr_id()?;
        if bind == Bind::Mut {
            self.changes(init);
        }
        Ok(StmtKind::Unpack { bind, pattern, ty, init })
    }

    fn binding(&mut self, bind: Bind) -> Res<StmtKind> {
        if self.is_pattern() {
            return self.unpack(bind);
        }
        let name = self.name_id()?;
        let ty = if self.eat(Colon) { Some(self.ty_id()?) } else { None };
        let mut init = if self.eat(Eq) { Some(self.expr_id()?) } else { None };
        if init.is_none() && (bind != Bind::Let || ty.is_none()) {
            self.unexpected("`=` and an initial value")?;
            init = Some(self.expr_id()?);
        }
        if let (Bind::Mut, Some(place)) = (bind, init) {
            self.changes(place);
        }
        Ok(StmtKind::Let { bind, name, ty, init })
    }

    fn for_loop(&mut self) -> Res<StmtKind> {
        self.expect(LParen)?;
        let lo = self.span();
        let bind = self.bind();
        if let (Some(bind), Tok::Ident(word)) = (bind, self.at(1).tok)
            && matches!(word.text(), "of" | "in")
        {
            let name = self.name_id()?;
            self.bump();
            let subject = self.expr_id()?;
            self.expect(RParen)?;
            let body = self.loop_body()?;
            return Ok(match word.text() {
                "of" => StmtKind::ForOf { bind, name, iter: subject, body },
                _ => StmtKind::ForIn { name, object: subject, body },
            });
        }
        if let Some(bind) = bind
            && self.is_pattern()
            && let close = if self.is(LBrace) { (LBrace, RBrace) } else { (LBracket, RBracket) }
            && matches!(self.after_group(close.0, close.1), Tok::Ident(word) if word.text() == "of")
        {
            let at = self.span();
            let pattern = self.pattern()?;
            let span = self.since(at);
            self.bump();
            let iter = self.expr_id()?;
            self.expect(RParen)?;
            let inner = self.loop_body()?;
            let [name, init] = [(); 2].map(|()| self.ast.exprs.add(Expr { kind: ExprKind::Ident(Name::new(EACH)), span }));
            // The item has no name of its own, so whether it can be moved or changed is a question for its parts.
            let whole = if bind == Bind::Mut { Bind::Mut } else { Bind::Const };
            let unpack = Stmt { kind: StmtKind::Unpack { bind, pattern, ty: None, init }, span };
            let body = self.ast.stmts.add_list(vec![unpack, Stmt { kind: StmtKind::Block(inner), span: self.since(lo) }]);
            return Ok(StmtKind::ForOf { bind: whole, name, iter, body });
        }
        let init = match bind {
            Some(bind) => Some(self.binding(bind)?),
            None if self.is(Semi) => None,
            None => Some(StmtKind::Expr(self.expr_id()?)),
        };
        let init = init.map(|kind| {
            let span = self.since(lo);
            self.ast.stmts.add(Stmt { kind, span })
        });
        self.expect(Semi)?;
        let cond = if self.is(Semi) { None } else { Some(self.expr_id()?) };
        self.expect(Semi)?;
        let step = if self.is(RParen) { None } else { Some(self.expr_id()?) };
        self.expect(RParen)?;
        Ok(StmtKind::For { init, cond, step, body: self.loop_body()? })
    }

    // ---- expressions ----

    fn changes(&mut self, place: Id<Expr>) {
        let name = match self.ast.exprs[place].kind {
            ExprKind::Ident(name) => name,
            ExprKind::This => Name::new("this"),
            _ => return,
        };
        let end = self.ast.exprs[place].span.hi;
        self.ast.changed.push((end, name));
    }

    pub(crate) fn node(&self, lo: Span, kind: ExprKind) -> Expr {
        Expr { kind, span: self.since(lo) }
    }

    fn add(&mut self, e: Expr) -> Id<Expr> {
        self.ast.exprs.add(e)
    }

    fn expr_id(&mut self) -> Res<Id<Expr>> {
        let e = self.expr()?;
        Ok(self.add(e))
    }

    fn exprs(&mut self, close: Sym) -> Res<List<Expr>> {
        let items = self.list(close, Self::expr)?;
        Ok(self.ast.exprs.add_list(items))
    }

    pub(crate) fn expr(&mut self) -> Res<Expr> {
        self.nested(Self::assignment)
    }

    fn assignment(&mut self) -> Res<Expr> {
        let lo = self.span();
        if self.at_arrow() {
            return self.arrow();
        }
        if self.eat(Try) {
            return self.attempt(lo, false);
        }
        let left = self.ternary()?;
        let op = match self.peek() {
            Tok::Sym(Eq) => None,
            Tok::Sym(Gt) if self.joined(Ge) => {
                self.bump();
                Some(BinOp::Shr)
            }
            Tok::Sym(sym) => match compound(sym) {
                Some(op) => Some(op),
                None => return Ok(left),
            },
            _ => return Ok(left),
        };
        self.bump();
        let left = self.add(left);
        if op.is_none() {
            self.changes(left);
        }
        let right = self.expr_id()?;
        Ok(self.node(lo, ExprKind::Assign(op, left, right)))
    }

    /// What comes after `try`. If it stands `alone`, as a statement, a block can follow a call.
    fn attempt(&mut self, lo: Span, alone: bool) -> Res<Expr> {
        let outer = self.fails;
        let mut value = self.expr()?;
        if alone {
            value = self.with_block(value)?;
        }
        let value = self.add(value);
        let caught = self.eat(Catch);
        self.fails = outer || !caught;
        let other = if caught { Some(self.expr_id()?) } else { None };
        Ok(self.node(lo, ExprKind::Try(value, other)))
    }

    /// `f(a) { ... }` and `f { ... }` at the start of a statement: the block is one more argument. It has to begin in the
    /// same line, since a block on its own is a statement as well.
    fn with_block(&mut self, e: Expr) -> Res<Expr> {
        if !self.is(LBrace) || self.at(0).nl {
            return Ok(e);
        }
        let (callee, args) = match e.kind {
            ExprKind::Call(callee, args) => (callee, args),
            ExprKind::Ident(_) | ExprKind::Member(..) => (self.add(e), List::default()),
            _ => return Ok(e),
        };
        let mut args = self.ast.exprs[args].to_vec();
        args.push(self.arrow_body(self.span(), Vec::new(), None, true)?);
        let args = self.ast.exprs.add_list(args);
        Ok(self.node(e.span, ExprKind::Call(callee, args)))
    }

    fn ends_with_block(&self, e: Id<Expr>) -> bool {
        match self.ast.exprs[e].kind {
            ExprKind::Call(_, args) => matches!(self.ast.exprs[args].last(), Some(Expr { kind: ExprKind::Arrow(arrow), .. }) if self.ast.arrows[*arrow].follows),
            ExprKind::Try(value, None) => self.ends_with_block(value),
            _ => false,
        }
    }

    /// `x => ...`, `(a, b) => ...` or `(a): T => ...`.
    pub(crate) fn at_arrow(&self) -> bool {
        match self.peek() {
            Tok::Ident(_) => self.next_is(Arrow),
            Tok::Sym(LParen) => match self.after_group(LParen, RParen) {
                Tok::Sym(Arrow) => true,
                // Only a parameter list can start `()`, `(x:` or `(mut x:`, so this is a return type and
                // not the second half of a ternary.
                Tok::Sym(Colon) => {
                    let mode = matches!(self.at(1).tok, Tok::Ident(word) if matches!(word.text(), "mut" | "own")) && matches!(self.at(2).tok, Tok::Ident(_));
                    let name = if mode { 2 } else { 1 };
                    self.next_is(RParen) || matches!(self.at(name).tok, Tok::Ident(_)) && self.at(name + 1).tok == Tok::Sym(Colon)
                }
                _ => false,
            },
            _ => false,
        }
    }

    fn arrow(&mut self) -> Res<Expr> {
        let lo = self.span();
        let (params, ret) = if self.eat(LParen) {
            let params = self.list(RParen, |p| p.param(false))?;
            self.require_different(&params)?;
            (params, if self.eat(Colon) { Some(self.ty()?) } else { None })
        } else {
            (vec![self.param(false)?], None)
        };
        self.expect(Arrow)?;
        self.arrow_body(lo, params, ret, false)
    }

    fn arrow_body(&mut self, lo: Span, params: Vec<Param>, ret: Option<TyExpr>, follows: bool) -> Res<Expr> {
        self.arrow_of(lo, params, ret, follows, |p| {
            if p.is(LBrace) {
                return p.block();
            }
            if let Some(shown) = p.elements()? {
                return Ok(p.ast.stmts.add_list(vec![shown]));
            }
            let value = p.expr()?;
            p.returns_value = true;
            let kind = StmtKind::Return(Some(p.add(value)));
            Ok(p.ast.stmts.add_list(vec![Stmt { kind, span: value.span }]))
        })
    }

    /// An element in place of a value, also in parentheses.
    fn elements(&mut self) -> Res<Option<Stmt>> {
        let wrapped = self.is(LParen) && matches!(self.at(1).tok, Tok::TagOpen(_));
        if wrapped {
            self.bump();
        } else if !matches!(self.peek(), Tok::TagOpen(_)) {
            return Ok(None);
        }
        let shown = self.stmt()?;
        if wrapped {
            self.expect(RParen)?;
        }
        Ok(Some(shown))
    }

    pub(crate) fn arrow_of(&mut self, lo: Span, params: Vec<Param>, ret: Option<TyExpr>, follows: bool, body: impl FnOnce(&mut Self) -> Res<Block>) -> Res<Expr> {
        // What happens in here belongs to the arrow, not to the function around it.
        let outer = (std::mem::take(&mut self.returns_value), self.fails, self.case.take(), std::mem::take(&mut self.loops));
        let generator = std::mem::take(&mut self.generator);
        let around = self.enter_function(ret.as_ref());
        let body = body(self)?;
        self.leave_function(around);
        let returns_value = self.returns_value;
        (self.returns_value, self.fails, self.case, self.loops) = outer;
        self.generator = generator;
        let arrow = self.ast.arrows.add(amy_ast::Arrow { params, ret, body, returns_value, follows });
        Ok(self.node(lo, ExprKind::Arrow(arrow)))
    }

    fn ternary(&mut self) -> Res<Expr> {
        let lo = self.span();
        let cond = self.binary(1)?;
        if !self.eat(Question) {
            return Ok(cond);
        }
        let cond = self.add(cond);
        let then = self.expr_id()?;
        self.expect(Colon)?;
        let other = self.expr_id()?;
        Ok(self.node(lo, ExprKind::Cond(cond, then, other)))
    }

    /// Whether `next` directly follows the current token, as in the two halves of `>>`.
    fn joined(&self, next: Sym) -> bool {
        self.next_is(next) && self.at(0).span.hi == self.at(1).span.lo
    }

    /// Whether a line starts here with `*all(): Generator<i64>`, and not with a multiplication that belongs to the line before,
    /// which is the default of a field. In JavaScript that needs a `;` in between.
    fn starts_generator(&self) -> bool {
        let is = |i, tok| self.at(i).tok == tok;
        self.is(Star) && self.at(0).nl && (2..100).take_while(|i| ![LBrace, Semi].iter().any(|end| is(*i, Tok::Sym(*end)))).any(|i| {
            is(i, Tok::Sym(RParen)) && is(i + 1, Tok::Sym(Colon)) && matches!(self.at(i + 2).tok, Tok::Ident(name) if name.text() == "Generator")
        })
    }

    fn binary(&mut self, min: u8) -> Res<Expr> {
        let lo = self.span();
        let mut left = self.cast()?;
        while let Tok::Sym(sym) = self.peek() {
            if sym == Gt && self.joined(Ge) {
                break; // `>>=`
            }
            if sym == Instanceof && min <= COMPARES {
                self.bump();
                let ty = self.ty_postfix()?;
                let (value, ty) = (self.add(left), self.ast.types.add(ty));
                left = self.node(lo, ExprKind::Is(value, ty));
                continue;
            }
            let shift = sym == Gt && self.joined(Gt);
            let op = if shift { Some((9, Infix::Bin(BinOp::Shr))) } else { infix(sym) };
            let Some((strength, op)) = op else { break };
            if strength < min || self.starts_generator() {
                break;
            }
            self.pos += 1 + shift as usize;
            let a = self.add(left);
            let right = self.nested(|p| p.binary(strength + 1))?;
            let b = self.add(right);
            left = self.node(lo, match op {
                Infix::Bin(op) => ExprKind::Binary(op, a, b),
                Infix::Logic(op) => ExprKind::Logic(op, a, b),
            });
        }
        Ok(left)
    }

    /// `as` binds tighter than `*` and looser than `-`: it converts one signed operand, not a
    /// whole product.
    fn cast(&mut self) -> Res<Expr> {
        let lo = self.span();
        let mut e = self.unary()?;
        while self.eat(As) {
            let ty = self.ty_postfix()?;
            let (value, ty) = (self.add(e), self.ast.types.add(ty));
            e = self.node(lo, ExprKind::Cast(value, ty));
        }
        Ok(e)
    }

    fn unary(&mut self) -> Res<Expr> {
        let lo = self.span();
        let op = match self.peek() {
            Tok::Sym(Minus) => UnOp::Neg,
            Tok::Sym(Bang) => UnOp::Not,
            Tok::Sym(Tilde) => UnOp::BitNot,
            _ => return self.postfix(),
        };
        self.bump();
        let e = self.nested(Self::unary)?;
        let e = self.add(e);
        Ok(self.node(lo, ExprKind::Unary(op, e)))
    }

    /// Call arguments, after the opening parenthesis.
    fn args(&mut self) -> Res<List<Expr>> {
        let args = self.list(RParen, Self::argument)?;
        Ok(self.ast.exprs.add_list(args))
    }

    pub(crate) fn argument(&mut self) -> Res<Expr> {
        let lo = self.span();
        if let Tok::TagOpen(_) = self.peek() {
            return self.element_value();
        }
        if !((self.next_is_ident() || self.next_is(This)) && self.eat_word("mut")) {
            return self.expr();
        }
        let place = self.expr_id()?;
        self.changes(place);
        Ok(self.node(lo, ExprKind::Mut(place)))
    }

    fn postfix(&mut self) -> Res<Expr> {
        let lo = self.span();
        let mut e = self.primary()?;
        loop {
            if self.peek() == Tok::TypeArgs {
                self.bump();
                let callee = self.add(e);
                let types = self.ty_list()?;
                e = self.node(lo, ExprKind::Generic(callee, types));
                continue;
            }
            let Tok::Sym(sym) = self.peek() else { break };
            // A new line never continues into a call or an index.
            let same_line = !self.at(0).nl;
            match sym {
                Dot => {
                    self.bump();
                    let name = self.field_name()?;
                    let base = self.add(e);
                    e = self.node(lo, ExprKind::Member(base, name));
                }
                LParen if same_line => {
                    self.bump();
                    let callee = self.add(e);
                    let args = self.args()?;
                    e = self.node(lo, ExprKind::Call(callee, args));
                }
                LBracket if same_line => {
                    self.bump();
                    let base = self.add(e);
                    let index = self.expr_id()?;
                    self.expect(RBracket)?;
                    e = self.node(lo, ExprKind::Index(base, index));
                }
                PlusPlus | MinusMinus if same_line => {
                    self.bump();
                    let op = if sym == PlusPlus { BinOp::Add } else { BinOp::Sub };
                    let one = self.node(lo, ExprKind::Int(1));
                    let (place, one) = (self.add(e), self.add(one));
                    e = self.node(lo, ExprKind::Assign(Some(op), place, one));
                }
                _ => break,
            }
        }
        Ok(e)
    }

    fn primary(&mut self) -> Res<Expr> {
        let lo = self.span();
        let (tok, before) = (self.peek(), self.pos);
        self.bump();
        let kind = match tok {
            Tok::Int(i) => ExprKind::Int(self.tokens.numbers[i as usize]),
            Tok::Float(i) => ExprKind::Float(f64::from_bits(self.tokens.numbers[i as usize])),
            Tok::Str(s) => ExprKind::Str(s),
            Tok::Ident(n) => ExprKind::Ident(n),
            Tok::Sym(This) => ExprKind::This,
            Tok::Sym(True) => ExprKind::Bool(true),
            Tok::Sym(False) => ExprKind::Bool(false),
            Tok::Sym(Null) => ExprKind::Null,
            Tok::TemplateOpen => self.template()?,
            Tok::Sym(LParen) => {
                let e = self.expr()?;
                self.expect(RParen)?;
                return Ok(e);
            }
            Tok::Sym(LBracket) => ExprKind::Array(self.exprs(RBracket)?),
            Tok::Sym(LBrace) => {
                let fields = self.list(RBrace, Self::object_field)?;
                ExprKind::Object(self.ast.fields.add_list(fields))
            }
            Tok::Sym(New) => {
                let ty = self.ty_postfix()?;
                let ty = self.ast.types.add(ty);
                self.expect(LParen)?;
                ExprKind::New(ty, self.args()?)
            }
            Tok::Sym(Try) => {
                self.mistake(lo, "`try` goes before the whole expression")?;
                return self.primary();
            }
            _ => {
                self.pos = before;
                if let Tok::TagOpen(name) = self.peek() {
                    return err(self.span(), format!("an element is no value; write `{{if (...) <{name}>...</{name}>}}`, or `{{for (const x of xs) <{name}>...</{name}>}}` for several"));
                }
                self.unexpected("an expression")?;
                ExprKind::Missing
            }
        };
        Ok(self.node(lo, kind))
    }

    /// `name: value`, or `name` alone for `name: name`.
    fn object_field(&mut self) -> Res<(Name, Id<Expr>)> {
        let lo = self.span();
        let name = self.field_name()?;
        let value = if self.eat(Colon) { self.expr()? } else { self.node(lo, ExprKind::Ident(name)) };
        Ok((name, self.add(value)))
    }

    pub(crate) fn template(&mut self) -> Res<ExprKind> {
        let mut parts = Vec::new();
        loop {
            let lo = self.span();
            let tok = self.peek();
            self.bump();
            match tok {
                Tok::Str(s) => parts.push(self.node(lo, ExprKind::Str(s))),
                Tok::HoleOpen => {
                    parts.push(self.expr()?);
                    if self.peek() != Tok::HoleClose {
                        self.unexpected("`}`")?;
                    }
                    self.bump();
                }
                _ => {
                    // Without `${...}` it is an ordinary text.
                    return Ok(match parts[..] {
                        [] => ExprKind::Str(Name::new("")),
                        [Expr { kind: text @ ExprKind::Str(_), .. }] => text,
                        _ => ExprKind::Template(self.ast.exprs.add_list(parts)),
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lex::lex;
    use amy_common::source::Source;

    /// Fully parenthesized form, so tests check structure rather than tree internals.
    fn show(ast: &Ast, e: &Expr) -> String {
        let s = |id: Id<Expr>| show(ast, &ast.exprs[id]);
        let list = |l: List<Expr>| ast.exprs[l].iter().map(|e| show(ast, e)).collect::<Vec<_>>().join(",");
        match e.kind {
            ExprKind::Int(n) => n.to_string(),
            ExprKind::Str(t) => format!("{t:?}"),
            ExprKind::Ident(n) => n.to_string(),
            ExprKind::Binary(op, a, b) => format!("({} {op:?} {})", s(a), s(b)),
            ExprKind::Logic(op, a, b) => format!("({} {op:?} {})", s(a), s(b)),
            ExprKind::Unary(op, a) => format!("({op:?} {})", s(a)),
            ExprKind::Cast(a, _) => format!("({} as)", s(a)),
            ExprKind::Is(a, _) => format!("({} is)", s(a)),
            ExprKind::Cond(a, b, c) => format!("({} ? {} : {})", s(a), s(b), s(c)),
            ExprKind::Assign(None, a, b) => format!("({} = {})", s(a), s(b)),
            ExprKind::Assign(Some(op), a, b) => format!("({} {op:?}= {})", s(a), s(b)),
            ExprKind::Member(a, n) => format!("{}.{n}", s(a)),
            ExprKind::Index(a, b) => format!("{}[{}]", s(a), s(b)),
            ExprKind::Arrow(a) => format!("arrow/{}", ast.arrows[a].params.len()),
            ExprKind::Generic(f, types) => format!("{}<{}>", s(f), ast.types[types].len()),
            ExprKind::Call(f, args) => format!("{}({})", s(f), list(args)),
            ExprKind::Mut(a) => format!("mut {}", s(a)),
            ExprKind::Try(a, None) => format!("try {}", s(a)),
            ExprKind::Try(a, Some(b)) => format!("(try {} catch {})", s(a), s(b)),
            ExprKind::Template(parts) => format!("`{}`", list(parts)),
            _ => "?".into(),
        }
    }

    fn module(src: &str) -> Res<Module> {
        parse(&lex(Source { text: src.to_string().leak(), base: 0, standard: false })?)
    }

    #[track_caller]
    fn check(src: &str, expected: &[&str]) {
        let m = module(src).unwrap_or_else(|d| panic!("{src}: {}", d.msg));
        let shown = m.main.iter().map(|s| match s.kind {
            StmtKind::Expr(e) => show(&m.ast, &m.ast.exprs[e]),
            _ => "stmt".into(),
        });
        assert_eq!(shown.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn precedence() {
        check("a + b * c - d", &["((a Add (b Mul c)) Sub d)"]);
        check("a < b && c == d || e", &["(((a Lt b) And (c Eq d)) Or e)"]);
        check("s / n as f64", &["(s Div (n as))"]);
        check("-a.b[1]", &["(Neg a.b[1])"]);
        check("x = y = 1", &["(x = (y = 1))"]);
        check("a == b instanceof C<i64>[] && d", &["((a Eq (b is)) And d)"]);
        check("a + b instanceof C", &["((a Add b) is)"]);
    }

    #[test]
    fn break_ends_a_case_or_a_loop() {
        let ok = |src: &str| module(src).is_ok();
        assert!(ok("switch (a) { case 1: b(); break; case C<i64>: case D[]: { b(); break } default: if (c) { break } }"));
        assert!(ok("switch (a) { case 1: while (b) { if (c) break; d() } e() }"));
        assert!(ok("while (a) { switch (b) { case 1: { break } } break; c() }"));
        assert!(!ok("switch (a) { case 1: if (b) { break } c() }"));
        assert!(!ok("switch (a) { case 1: if (b) { break } else { c() } }"));
        assert!(!ok("switch (a) { b() }"));
        assert!(!ok("switch (a) { case 1: default: b() }"));
    }

    #[test]
    fn angle_brackets() {
        check("a >> 2 > b", &["((a Shr 2) Gt b)"]);
        check("a >>= 2; b <<= 1", &["(a Shr= 2)", "(b Shl= 1)"]);
        check("a >= 2", &["(a Ge 2)"]);
        check("f<i32>(x)", &["f<1>(x)"]);
        check("f<Map<string, i32[]>>(x)", &["f<1>(x)"]);
        check("a < b; c > (d)", &["(a Lt b)", "(c Gt d)"]);
        check("i < n && n > (m)", &["((i Lt n) And (n Gt m))"]);
        check("x < f<T>(y)", &["(x Lt f<1>(y))"]);
        check(&format!("f({})", "a < b, ".repeat(100_000)), &[&format!("f({})", ["(a Lt b)"; 100_000].join(","))]);
    }

    #[test]
    fn arrows_and_ternaries() {
        check("f(x => x, (a, b) => { return a }, (): i32 => 1)", &["f(arrow/1,arrow/2,arrow/0)"]);
        check("f((mut a: T): i32 => 1, (own a: T): i32 => 1)", &["f(arrow/1,arrow/1)"]);
        check("a ? (b) : c", &["(a ? b : c)"]);
        check("(a)", &["a"]);
    }

    #[test]
    fn templates() {
        check("`a${b + `${c}`}d`", &["`\"a\",(b Add `c`),\"d\"`"]);
        check("`a`", &["\"a\""]);
        check("``", &["\"\""]);
    }

    #[test]
    fn try_covers_the_whole_expression() {
        check("x = try a() + b()", &["(x = try (a() Add b()))"]);
        check("f(try a(), b)", &["f(try a(),b)"]);
        check("x = try a() + 1 catch b", &["(x = (try (a() Add 1) catch b))"]);
        let fails = |src| module(src).map(|m| m.funcs.iter().map(|f| f.fails).collect::<Vec<_>>());
        let functions = "function a() { throw e } function b() { try a() } function c() throws {} function d() { f(() => { throw e }) }
            function e() { try { throw e } catch { a() } return try a() catch 1 } function f() { try { a() } catch (e) { throw e } }";
        assert_eq!(fails(functions).unwrap(), [true, true, true, false, false, true]);
        assert!(fails("export function a() { throw e }").is_err());
    }

    #[test]
    fn blocks_after_calls() {
        check("f(a) { b() }", &["f(a,arrow/0)"]);
        check("a.f { b() }; f<T>(a) { }", &["a.f(arrow/0)", "f<1>(a,arrow/0)"]);
        check("try f(a) { b() } catch c", &["(try f(a,arrow/0) catch c)"]);
        let ok = |src: &str| module(src).is_ok();
        assert!(ok("if (a) f { b() } else f(c) { }; while (a) f { }; for (const x of f()) { }; switch (f()) { case 1: f { } }"));
        assert!(!ok("x = f() { }") && !ok("const x = f() { }") && !ok("a + f() { }") && !ok("f(a { })"));
    }

    #[test]
    fn mutable_arguments() {
        check("f(mut a.b, mut)", &["f(mut a.b,mut)"]);
    }

    #[test]
    fn newline_ends_a_statement_before_a_paren() {
        check("a\n(b)", &["a", "b"]);
        check("a\n  .b\n  + c", &["(a.b Add c)"]);
    }

    #[test]
    fn items() {
        let m = module(
            "import { a } from \"fs\"\nexport function f<T>(mut x: T[], g: (v: T) => bool): ref T | null { return null }
             struct P { x: f64, y: f64\n len(): f64 { return 1.0 } mut reset() {} static zero(): P { return { x: 0, y: 0 } } }
             extend<T> T[] { first(): ref T { return this[0] } }
             extern function getpid(): i32;
             for (const k in p) {} for (mut q of ps) q.x += 1; for (let i = 0; i < 3; i++) {} for (;;) {}",
        )
        .unwrap_or_else(|d| panic!("{}", d.msg));
        assert_eq!((m.imports.len(), m.funcs.len(), m.structs.len(), m.extends.len(), m.main.len()), (1, 2, 1, 1, 4));
        assert_eq!(m.structs[0].methods.iter().map(|f| f.params.len()).collect::<Vec<_>>(), [1, 1, 0]);
    }

    #[test]
    fn malformed_input_is_an_error_not_a_crash() {
        let types = format!("let x: {}T", "(".repeat(100_000));
        let (parens, braces, generics) = ("(".repeat(100_000), "{".repeat(100_000), "a<".repeat(100_000));
        let long = [&types, &parens, &braces, &generics].map(|s| s.as_str());
        let short = ["a b", "f(", "let x;", "const x: i32;", "struct {", "`${a b}`", "`${}`", "if a {}", "x as", "export 1", "for (const x of", "enum { A }"];
        amy_common::stack::on_big_stack(|| {
            for src in long.into_iter().chain(short) {
                assert!(module(src).is_err(), "{:?} should be rejected", &src[..src.len().min(20)]);
            }
        });
    }
}
