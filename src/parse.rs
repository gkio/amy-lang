//! Tokens to syntax tree: recursive descent, with precedence climbing for binary operators.
use crate::ast::*;
use crate::intern::Name;
use crate::lex::{Sym, Sym::*, Tok, Token, Tokens};
use crate::pool::{Id, List};
use crate::source::{err, Res, Span};

/// Bounds recursion so hostile input is a diagnostic, not a stack overflow.
const MAX_DEPTH: u32 = 200;

pub fn parse(tokens: &Tokens) -> Res<Module> {
    let mut p = Parser { tokens, pos: 0, depth: 0, returns_value: false, fails: false, case: None, ast: Ast::default() };
    let mut m = Module::default();
    while p.peek() != Tok::Eof {
        p.item(&mut m)?;
    }
    m.ast = p.ast;
    Ok(m)
}

struct Parser<'a> {
    tokens: &'a Tokens,
    pos: usize,
    depth: u32,
    /// Set by a `return` with a value in the function being parsed.
    returns_value: bool,
    /// Set by a `throw` or `try` in the function being parsed that no `catch` handles.
    fails: bool,
    /// In a `case` and not in a loop within it, how many blocks are open there.
    case: Option<usize>,
    ast: Ast,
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
        Tok::Eof => "end of input".into(),
    }
}

impl Parser<'_> {
    fn at(&self, ahead: usize) -> Token {
        let list = &self.tokens.list;
        list[(self.pos + ahead).min(list.len() - 1)]
    }

    fn peek(&self) -> Tok {
        self.at(0).tok
    }

    fn span(&self) -> Span {
        self.at(0).span
    }

    /// From `lo` to the end of the last consumed token.
    fn since(&self, lo: Span) -> Span {
        Span { lo: lo.lo, hi: self.tokens.list[self.pos.saturating_sub(1)].span.hi.max(lo.hi) }
    }

    fn bump(&mut self) {
        self.pos = (self.pos + 1).min(self.tokens.list.len() - 1);
    }

    fn is(&self, sym: Sym) -> bool {
        self.peek() == Tok::Sym(sym)
    }

    fn next_is(&self, sym: Sym) -> bool {
        self.at(1).tok == Tok::Sym(sym)
    }

    fn next_is_ident(&self) -> bool {
        matches!(self.at(1).tok, Tok::Ident(_))
    }

    /// Whether the cursor is on a contextual keyword such as `mut`, which is a plain name elsewhere.
    fn is_word(&self, word: &str) -> bool {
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

    fn unexpected<T>(&self, wanted: &str) -> Res<T> {
        err(self.span(), format!("expected {wanted}, found {}", describe(self.peek())))
    }

    fn name_id(&mut self) -> Res<Id<Expr>> {
        let span = self.span();
        let kind = ExprKind::Ident(self.ident()?);
        Ok(self.ast.exprs.add(Expr { kind, span }))
    }

    fn ident(&mut self) -> Res<Name> {
        let Tok::Ident(name) = self.peek() else { return self.unexpected("a name") };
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
        while !self.eat(close) {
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
        self.is(RBrace) || self.at(0).nl || self.peek() == Tok::Eof
    }

    fn end_statement(&mut self) -> Res<()> {
        if self.eat(Semi) || self.at_boundary() { Ok(()) } else { self.unexpected("`;` or a new line") }
    }

    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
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
        if self.is(Import) {
            m.imports.push(self.import()?);
            return self.end_statement();
        }
        let exported = self.eat(Export);
        if self.is_word("extern") && self.next_is(Function) {
            self.bump();
            self.bump();
            let name = self.ident()?;
            m.funcs.push(self.func(name, None, exported, false)?);
            return self.end_statement();
        }
        if self.eat(Function) {
            let name = self.ident()?;
            m.funcs.push(self.func(name, None, exported, true)?);
        } else if self.eat(Struct) {
            m.structs.push(self.structure(exported)?);
        } else if self.eat(Enum) {
            let (span, name) = (self.span(), self.ident()?);
            self.expect(LBrace)?;
            let members = self.list(RBrace, Self::ident)?;
            m.enums.push(crate::ast::Enum { name, members, exported, span });
        } else if self.is_word("type") && self.next_is_ident() {
            self.bump();
            m.unions.push(self.union(exported)?);
        } else if exported && self.is(Const) {
            let stmt = self.stmt()?;
            let StmtKind::Let { name, .. } = stmt.kind else { unreachable!("it starts with `const`") };
            m.exported.push(name);
            m.main.push(stmt);
        } else if exported {
            return self.unexpected("`function`, `struct`, `enum`, `type` or `const` after `export`");
        } else if self.is_word("extend") && (self.next_is_ident() || self.next_is(Lt) || self.at(1).tok == Tok::TypeArgs) {
            self.bump();
            m.extends.push(self.extend()?);
        } else {
            let stmt = self.stmt()?;
            m.main.push(stmt);
        }
        Ok(())
    }

    fn import(&mut self) -> Res<crate::ast::Import> {
        let lo = self.span();
        self.bump();
        self.expect(LBrace)?;
        let names = self.list(RBrace, |p| {
            let span = p.span();
            Ok((p.ident()?, span))
        })?;
        if !self.eat_word("from") {
            return self.unexpected("`from`");
        }
        let Tok::Str(path) = self.peek() else { return self.unexpected("a module path") };
        self.bump();
        Ok(crate::ast::Import { names, path, span: self.since(lo) })
    }

    fn structure(&mut self, exported: bool) -> Res<crate::ast::Struct> {
        let span = self.span();
        let name = self.ident()?;
        let tparams = self.type_params()?;
        self.expect(LBrace)?;
        let (mut fields, mut methods) = (Vec::new(), Vec::new());
        while !self.eat(RBrace) {
            if !self.next_is(Colon) {
                methods.push(self.method(exported)?);
                continue;
            }
            let name = self.field_name()?;
            self.expect(Colon)?;
            fields.push((name, self.ty()?));
            if !self.eat(Comma) {
                self.end_statement()?;
            }
        }
        Ok(crate::ast::Struct { name, tparams, fields, methods, exported, span })
    }

    fn union(&mut self, exported: bool) -> Res<Union> {
        let (span, name) = (self.span(), self.ident()?);
        let tparams = self.type_params()?;
        self.expect(Eq)?;
        self.eat(Pipe);
        let mut members = Vec::new();
        loop {
            if self.is(Null) {
                return err(self.span(), format!("`null` cannot be part of a `type`; write `{name} | null` where there may be none"));
            }
            members.push(self.ty_postfix()?);
            if !self.eat(Pipe) {
                break;
            }
        }
        if members.len() == 1 {
            return err(span, "a `type` is one of several types, as in `type Shape = Circle | Square`");
        }
        self.end_statement()?;
        Ok(Union { name, tparams, members, exported, span })
    }

    fn extend(&mut self) -> Res<Extend> {
        let tparams = self.type_params()?;
        let target = self.ty()?;
        self.expect(LBrace)?;
        let mut methods = Vec::new();
        while !self.eat(RBrace) {
            methods.push(self.method(true)?);
        }
        Ok(Extend { tparams, target, methods })
    }

    fn type_params(&mut self) -> Res<Vec<Name>> {
        if self.eat_angle() { self.list(Gt, Self::ident) } else { Ok(Vec::new()) }
    }

    /// `name()`, `mut name()`, `own name()` or `static name()`, in a type that is `exported` or not.
    fn method(&mut self, exported: bool) -> Res<Func> {
        if !self.next_is_ident() && !self.next_is(New) {
            let name = self.field_name()?;
            return self.func(name, Some(Mode::Borrow), exported && !name.text().starts_with('_'), true);
        }
        let this = if self.eat_word("mut") {
            Some(Mode::Mut)
        } else if self.eat_word("own") {
            Some(Mode::Own)
        } else if self.eat_word("static") {
            None
        } else {
            return self.unexpected("`mut`, `own`, `static` or a method name");
        };
        let name = self.field_name()?;
        self.func(name, this, exported && !name.text().starts_with('_'), true)
    }

    /// The rest of a function whose name was just read.
    fn func(&mut self, name: Name, this: Option<Mode>, exported: bool, has_body: bool) -> Res<Func> {
        let span = self.tokens.list[self.pos - 1].span;
        let tparams = self.type_params()?;
        self.expect(LParen)?;
        let this = this.map(|mode| Param { name: Name::new("this"), mode, ty: None, default: None, replaced: false, span });
        let mut params: Vec<Param> = this.into_iter().collect();
        params.extend(self.list(RParen, |p| p.param(true))?);
        if let Some([_, late]) = params.array_windows().find(|[a, b]| a.default.is_some() && b.default.is_none()) {
            return err(late.span, "this parameter needs a default too, because the one before it has one");
        }
        let ret = if self.eat(Colon) { Some(self.ty()?) } else { None };
        let throws = has_body && self.eat_word("throws");
        (self.returns_value, self.fails) = (false, false);
        let before = self.ast.changed.len();
        let body = if has_body { Some(self.block()?) } else { None };
        for p in &mut params {
            p.replaced = !has_body || self.ast.changed[before..].iter().any(|(_, name)| *name == p.name);
        }
        if self.fails && exported && !throws {
            return err(span, format!("`{name}` can fail, so it needs `throws` after its return type"));
        }
        Ok(Func { name, tparams, params, ret, body, returns_value: self.returns_value, fails: self.fails || throws, exported, span })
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
        let name = self.ident()?;
        let ty = if self.eat(Colon) {
            Some(self.ty()?)
        } else if typed {
            return self.unexpected("`:` and a parameter type");
        } else {
            None
        };
        let default = if self.eat(Eq) { Some(self.default(mode)?) } else { None };
        Ok(Param { name, mode, ty, default, replaced: false, span })
    }

    /// Only literals: a call that leaves an argument out should not run hidden code. Functions run where they are called.
    fn default(&mut self, mode: Mode) -> Res<Id<Expr>> {
        let id = self.expr_id()?;
        let value = &self.ast.exprs[id];
        let inner = if let ExprKind::Unary(UnOp::Neg, a) = value.kind { &self.ast.exprs[a] } else { value };
        if !matches!(inner.kind, ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Null | ExprKind::Arrow(_)) {
            return err(value.span, "a default has to be a number, a string, `true`, `false`, `null` or an arrow function");
        }
        if mode == Mode::Mut {
            return err(value.span, "a `mut` parameter cannot have a default");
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
                    return p.unexpected("`null`; other choices need a name, as in `type Shape = Circle | Square`");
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
        } else {
            let name = self.ident()?;
            let args = if self.eat_angle() { self.ty_list()? } else { List::default() };
            TyExpr { kind: TyKind::Name(name, args), span: self.since(lo) }
        };
        while self.is(LBracket) && !self.at(0).nl {
            self.bump();
            self.expect(RBracket)?;
            ty = self.wrap_ty(lo, ty, TyKind::Array);
        }
        Ok(ty)
    }

    fn fn_ty(&mut self) -> Res<TyExpr> {
        let lo = self.span();
        self.expect(LParen)?;
        let params = self.list(RParen, |p| {
            if p.next_is(Colon) {
                p.ident()?;
                p.expect(Colon)?;
            }
            p.ty()
        })?;
        self.expect(Arrow)?;
        let params = self.ast.types.add_list(params);
        let ret = self.ty_id()?;
        Ok(TyExpr { kind: TyKind::Fn(params, ret), span: self.since(lo) })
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
                if p.peek() == Tok::Eof {
                    return p.unexpected("`}`");
                }
                out.push(p.stmt()?);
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
        } else if self.next_is_ident() && self.eat_word("mut") {
            Some(Bind::Mut)
        } else {
            None
        }
    }

    fn stmt(&mut self) -> Res<Stmt> {
        let lo = self.span();
        let kind = self.stmt_kind()?;
        Ok(Stmt { kind, span: self.since(lo) })
    }

    fn stmt_kind(&mut self) -> Res<StmtKind> {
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
                let other = if self.eat(Else) { self.body()? } else { List::default() };
                Ok(StmtKind::If(cond, then, other))
            }
            While => {
                self.bump();
                let cond = self.condition()?;
                Ok(StmtKind::While(cond, self.loop_body()?))
            }
            For => {
                self.bump();
                self.for_loop()
            }
            Switch => {
                self.bump();
                let subject = self.condition()?;
                self.expect(LBrace)?;
                let arms = self.nested(|p| {
                    let mut out = Vec::new();
                    while !p.eat(RBrace) {
                        out.push(p.arm()?);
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
                    name = Some(self.ident()?);
                    self.expect(RParen)?;
                }
                Ok(StmtKind::Try { body, name, handler: self.block()? })
            }
            _ => self.simple_stmt(),
        }
    }

    /// One or more `case ...:` or `default:`, and the statements up to the next one.
    fn arm(&mut self) -> Res<Arm> {
        let lo = self.span();
        let mut labels = Vec::new();
        while self.eat(Case) {
            labels.push(self.label()?);
            self.expect(Colon)?;
        }
        if self.is(Default) && !labels.is_empty() {
            return err(self.span(), "`default` stands for everything without a `case`, so it cannot follow one directly");
        }
        if labels.is_empty() {
            if !self.eat(Default) {
                return self.unexpected("`case`, `default` or `}`");
            }
            self.expect(Colon)?;
        }
        let span = self.since(lo);
        let outer = self.case.replace(0);
        let mut body = Vec::new();
        while !matches!(self.peek(), Tok::Sym(Case | Default | RBrace) | Tok::Eof) {
            body.push(self.stmt()?);
        }
        self.case = outer;
        Ok(Arm { labels, body: self.ast.stmts.add_list(body), span })
    }

    fn label(&mut self) -> Res<Label> {
        let brackets = self.next_is(LBracket) && self.at(2).tok == Tok::Sym(RBracket);
        if matches!(self.peek(), Tok::Ident(_)) && (brackets || self.next_is(Lt) || self.at(1).tok == Tok::TypeArgs) {
            return Ok(Label::Type(self.ty_postfix()?));
        }
        Ok(Label::Value(self.expr_id()?))
    }

    /// What `break` means as the last statement of a `case`, which is nothing: it ends there anyway.
    fn break_case(&mut self, open: usize) -> Res<StmtKind> {
        let span = self.tokens.list[self.pos - 1].span;
        self.end_statement()?;
        let closed = (0..open).all(|i| self.at(i).tok == Tok::Sym(RBrace));
        if !closed || !matches!(self.at(open).tok, Tok::Sym(Case | Default | RBrace)) {
            return err(span, "`break` can only be the last statement of a `case`; put what follows into an `else`");
        }
        Ok(StmtKind::Block(List::default()))
    }

    /// Statements that end with `;` or a new line.
    fn simple_stmt(&mut self) -> Res<StmtKind> {
        let kind = if let Some(bind) = self.bind() {
            self.binding(bind)?
        } else if self.eat(Return) {
            if self.is(Semi) || self.at_boundary() {
                StmtKind::Return(None)
            } else {
                let value = self.expr_id()?;
                self.returns_value = true;
                StmtKind::Return(Some(value))
            }
        } else if self.eat(Break) {
            if let Some(open) = self.case {
                return self.break_case(open);
            }
            StmtKind::Break
        } else if self.eat(Continue) {
            StmtKind::Continue
        } else if self.eat(Throw) {
            self.fails = true;
            StmtKind::Throw(self.expr_id()?)
        } else {
            StmtKind::Expr(self.expr_id()?)
        };
        self.end_statement()?;
        Ok(kind)
    }

    fn binding(&mut self, bind: Bind) -> Res<StmtKind> {
        let name = self.ident()?;
        let ty = if self.eat(Colon) { Some(self.ty_id()?) } else { None };
        let init = if self.eat(Eq) { Some(self.expr_id()?) } else { None };
        if init.is_none() && (bind != Bind::Let || ty.is_none()) {
            return self.unexpected("`=` and an initial value");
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
            let name = self.ident()?;
            self.bump();
            let subject = self.expr_id()?;
            self.expect(RParen)?;
            let body = self.loop_body()?;
            return Ok(match word.text() {
                "of" => StmtKind::ForOf { bind, name, iter: subject, body },
                _ => StmtKind::ForIn { name, object: subject, body },
            });
        }
        if bind == Some(Bind::Const) && self.eat(LBracket) {
            let key = self.name_id()?;
            self.expect(Comma)?;
            let value = self.name_id()?;
            self.expect(RBracket)?;
            if !self.eat_word("of") {
                return self.unexpected("`of` and a map");
            }
            let map = self.expr_id()?;
            self.expect(RParen)?;
            let body = self.loop_body()?;
            return Ok(StmtKind::ForEntries { key, value, map, body });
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

    fn node(&self, lo: Span, kind: ExprKind) -> Expr {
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

    fn expr(&mut self) -> Res<Expr> {
        self.nested(Self::assignment)
    }

    fn assignment(&mut self) -> Res<Expr> {
        let lo = self.span();
        if self.at_arrow() {
            return self.arrow();
        }
        if self.eat(Try) {
            let outer = self.fails;
            let value = self.expr_id()?;
            let caught = self.eat(Catch);
            self.fails = outer || !caught;
            let other = if caught { Some(self.expr_id()?) } else { None };
            return Ok(self.node(lo, ExprKind::Try(value, other)));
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

    /// `x => ...`, `(a, b) => ...` or `(a): T => ...`.
    fn at_arrow(&self) -> bool {
        match self.peek() {
            Tok::Ident(_) => self.next_is(Arrow),
            Tok::Sym(LParen) => match self.after_group(LParen, RParen) {
                Tok::Sym(Arrow) => true,
                // Only a parameter list can start `()` or `(x:`, so this is a return type and
                // not the second half of a ternary.
                Tok::Sym(Colon) => {
                    self.next_is(RParen) || (self.next_is_ident() && self.at(2).tok == Tok::Sym(Colon))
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
            (params, if self.eat(Colon) { Some(self.ty()?) } else { None })
        } else {
            (vec![self.param(false)?], None)
        };
        self.expect(Arrow)?;
        // What happens in here belongs to the arrow, not to the function around it.
        let outer = (self.returns_value, self.fails, self.case.take());
        let body = if self.is(LBrace) {
            self.block()?
        } else {
            let value = self.expr()?;
            let kind = StmtKind::Return(Some(self.add(value)));
            self.ast.stmts.add_list(vec![Stmt { kind, span: value.span }])
        };
        (self.returns_value, self.fails, self.case) = outer;
        let arrow = self.ast.arrows.add(crate::ast::Arrow { params, ret, body });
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
            if strength < min {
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
        let args = self.list(RParen, |p| {
            let lo = p.span();
            if !((p.next_is_ident() || p.next_is(This)) && p.eat_word("mut")) {
                return p.expr();
            }
            let place = p.expr_id()?;
            p.changes(place);
            Ok(p.node(lo, ExprKind::Mut(place)))
        })?;
        Ok(self.ast.exprs.add_list(args))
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
        let tok = self.peek();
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
            Tok::Sym(Try) => return err(lo, "`try` goes before the whole expression"),
            _ => return err(lo, format!("expected an expression, found {}", describe(tok))),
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

    fn template(&mut self) -> Res<ExprKind> {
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
                        return self.unexpected("`}`");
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
    use crate::source::Source;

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
        crate::on_big_stack(|| {
            for src in long.into_iter().chain(short) {
                assert!(module(src).is_err(), "{:?} should be rejected", &src[..src.len().min(20)]);
            }
        });
    }
}
