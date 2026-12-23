//! Statements and expressions.
use super::{node, Checker};
use crate::ast::*;
use crate::hir::{Binding, Local, E, K, L};
use crate::intern::Name;
use crate::pool::{Id, List};
use crate::source::{err, Res, Span};
use crate::types::{Ty, ARRAY, BOOL, F64, I64, NEVER, NULL, STR, STRING, T, U8, VOID};

impl Checker<'_> {
    pub(super) fn declare(&mut self, name: Name, ty: Ty, binding: Binding, span: Span) -> L {
        self.f.locals.push(Local { name, ty, binding, span });
        self.f.visible.push(self.f.locals.len() - 1);
        self.f.locals.len() - 1
    }

    fn scoped<T>(&mut self, f: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        let outer = self.f.visible.len();
        let r = f(self);
        self.f.visible.truncate(outer);
        r
    }

    pub(super) fn block(&mut self, block: Block, span: Span) -> Res<E> {
        self.scoped(|c| {
            let mut ty = VOID;
            let mut code = Vec::new();
            for stmt in block.ids() {
                let e = c.stmt(stmt)?;
                if e.ty == NEVER {
                    ty = NEVER;
                }
                code.push(e);
            }
            Ok(node(K::Block(code), ty, span))
        })
    }

    fn condition(&mut self, id: Id<Expr>) -> Res<E> {
        self.value(id, BOOL)
    }

    fn stmt(&mut self, id: Id<Stmt>) -> Res<E> {
        self.stmt_node(self.ast().stmts[id])
    }

    pub(super) fn stmt_node(&mut self, Stmt { kind, span }: Stmt) -> Res<E> {
        Ok(match kind {
            StmtKind::Let { bind, name, ty, init } => {
                let declared = ty.map(|t| self.ty(self.ast().types[t])).transpose()?;
                let init = match (init, declared) {
                    (Some(init), Some(ty)) => Some(self.value(init, ty)?),
                    (Some(init), None) => Some(self.expr(init, None)?),
                    // Reading it before assignment must be ruled out by flow analysis first.
                    (None, _) => return err(span, "a variable needs an initial value"),
                };
                let ty = declared.or(init.as_ref().map(|e| e.ty)).unwrap();
                if ty == NULL {
                    return err(span, format!("`{name}` needs a type; `null` alone does not say which"));
                }
                if ty == VOID {
                    return err(span, format!("`{name}` would hold no value"));
                }
                let mut init = init.unwrap();
                let binding = match bind {
                    Bind::Const => Binding::Const,
                    Bind::Let => Binding::Let,
                    Bind::Mut => {
                        self.require_mutable(&init)?;
                        init = self.borrow(init, true);
                        Binding::Fixed
                    }
                };
                let ty = if bind == Bind::Mut { init.ty } else { ty };
                let local = self.declare(name, ty, binding, span);
                node(K::Let(local, Some(init.into())), VOID, span)
            }
            StmtKind::Expr(e) => self.expr(e, None)?,
            StmtKind::Block(b) => self.block(b, span)?,
            StmtKind::Unsafe(b) => {
                let outer = std::mem::replace(&mut self.f.in_unsafe, true);
                let block = self.block(b, span);
                self.f.in_unsafe = outer;
                block?
            }
            StmtKind::If(cond, then, other) => {
                let cond = self.condition(cond)?;
                let (then, other) = (self.block(then, span)?, self.block(other, span)?);
                let ty = if then.ty == NEVER && other.ty == NEVER { NEVER } else { VOID };
                node(K::If(cond.into(), then.into(), other.into()), ty, span)
            }
            StmtKind::While(cond, body) => {
                let cond = self.condition(cond)?;
                self.loop_(cond, node(K::Void, VOID, span), body, span)?
            }
            StmtKind::For { init, cond, step, body } => self.scoped(|c| {
                let mut code = Vec::new();
                if let Some(init) = init {
                    code.push(c.stmt(init)?);
                }
                let cond = match cond {
                    Some(cond) => c.condition(cond)?,
                    None => node(K::Bool(true), BOOL, span),
                };
                let step = match step {
                    Some(step) => c.expr(step, None)?,
                    None => node(K::Void, VOID, span),
                };
                let looped = c.loop_(cond, step, body, span)?;
                let ty = looped.ty;
                code.push(looped);
                Ok(node(K::Block(code), ty, span))
            })?,
            StmtKind::Return(value) => {
                let ret = self.f.ret;
                let value = match (value, self.types.kind(ret)) {
                    (Some(value), T::Ref(inner)) => {
                        let e = self.value(value, *inner)?;
                        Some(self.borrow(e, false).into())
                    }
                    (value, _) => value.map(|v| self.value(v, ret)).transpose()?.map(Box::new),
                };
                let value = match value {
                    Some(value) => Some(value),
                    None if self.types.unify(ret, VOID) => None,
                    None => return err(span, format!("expected a return value of type {}", self.show(ret))),
                };
                node(K::Return(value), NEVER, span)
            }
            StmtKind::Break | StmtKind::Continue if self.f.loops.is_empty() => {
                return err(span, "not inside a loop");
            }
            StmtKind::Break => {
                *self.f.loops.last_mut().unwrap() = true;
                node(K::Break, NEVER, span)
            }
            StmtKind::Continue => node(K::Continue, NEVER, span),
            StmtKind::ForOf { bind, name, iter, body } => self.scoped(|c| c.for_of(bind, name, iter, body, span))?,
            _ => return err(span, "this statement is not supported yet"),
        })
    }

    /// Counts through the items. The array stays borrowed, so the body cannot resize it.
    fn for_of(&mut self, bind: Bind, name: Name, iter: Id<Expr>, body: Block, span: Span) -> Res<E> {
        let mut code = Vec::new();
        let mut array = self.expr(iter, None)?;
        let T::Struct(ARRAY, args) = self.types.kind(array.ty).clone() else {
            return err(array.span, format!("cannot loop over {}", self.show(array.ty)));
        };
        if !array.is_place() {
            // The loop is the only user of this array, and keeps it until it is done.
            array = self.keep(array, Binding::Let, &mut code);
        }
        if bind == Bind::Mut {
            self.require_mutable(&array)?;
        }
        let view = self.borrow(array, bind == Bind::Mut);
        let K::Local(view) = self.keep(view, Binding::Fixed, &mut code).k else { unreachable!() };
        let start = node(K::Int(0), I64, span);
        let K::Local(at) = self.keep(start, Binding::Let, &mut code).k else { unreachable!() };
        let counter = || Box::new(node(K::Local(at), I64, span));

        let length = node(K::Field(self.place_of(view, span).into(), 1), I64, span);
        let test = node(K::Bin(BinOp::Lt, counter(), length.into()), BOOL, span);
        let one = node(K::Int(1), I64, span);
        let step = node(K::OpAssign(BinOp::Add, counter(), one.into()), VOID, span);
        self.f.loops.push(false);
        let item = node(K::Index(self.place_of(view, span).into(), counter()), args[0], span);
        let (item, binding) = match bind {
            Bind::Const => (item, Binding::Const),
            Bind::Let => (item, Binding::Let),
            Bind::Mut => (self.borrow(item, true), Binding::Fixed),
        };
        let local = self.declare(name, item.ty, binding, span);
        let item = node(K::Let(local, Some(item.into())), VOID, span);
        let body = self.block(body, span)?;
        self.f.loops.pop();
        let body = node(K::Block(vec![item, body]), VOID, span);
        code.push(node(K::Loop { cond: test.into(), step: step.into(), body: body.into() }, VOID, span));
        Ok(node(K::Block(code), VOID, span))
    }

    /// Adds a statement storing `e` in a local the program cannot name, and returns that local.
    fn keep(&mut self, e: E, binding: Binding, code: &mut Vec<E>) -> E {
        let (ty, span) = (e.ty, e.span);
        let l = self.declare(Name::new("(hidden)"), ty, binding, span);
        code.push(node(K::Let(l, Some(e.into())), VOID, span));
        node(K::Local(l), ty, span)
    }

    fn loop_(&mut self, cond: E, step: E, body: Block, span: Span) -> Res<E> {
        self.f.loops.push(false);
        let body = self.block(body, span)?;
        let breaks = self.f.loops.pop().unwrap();
        let ty = if matches!(cond.k, K::Bool(true)) && !breaks { NEVER } else { VOID };
        Ok(node(K::Loop { cond: cond.into(), step: step.into(), body: body.into() }, ty, span))
    }

    // ---- expressions ----

    pub(super) fn value(&mut self, id: Id<Expr>, want: Ty) -> Res<E> {
        let e = self.expr(id, Some(want))?;
        self.coerce(e, want)
    }

    fn is_literal(&self, id: Id<Expr>) -> bool {
        match self.ast().exprs[id].kind {
            ExprKind::Int(_) | ExprKind::Float(_) => true,
            ExprKind::Unary(_, a) => self.is_literal(a),
            _ => false,
        }
    }

    /// Checks two expressions that need one type, letting a literal on either side take the
    /// other's.
    fn arms(&mut self, a: Id<Expr>, b: Id<Expr>, hint: Option<Ty>) -> Res<(E, E)> {
        let (a, b) = self.pair(a, b, hint)?;
        self.join(a, b)
    }

    fn operands(&mut self, op: BinOp, a: Id<Expr>, b: Id<Expr>, hint: Option<Ty>) -> Res<(E, E)> {
        let (a, b) = self.pair(a, b, hint)?;
        // `+` with a string on one side takes anything on the other.
        if op == BinOp::Add && (a.ty == STR || b.ty == STR) { Ok((a, b)) } else { self.join(a, b) }
    }

    fn pair(&mut self, a: Id<Expr>, b: Id<Expr>, hint: Option<Ty>) -> Res<(E, E)> {
        if self.is_literal(a) && !self.is_literal(b) {
            let b = self.expr(b, hint)?;
            return Ok((self.expr(a, Some(b.ty))?, b));
        }
        let a = self.expr(a, hint)?;
        let b = self.expr(b, Some(a.ty))?;
        Ok((a, b))
    }

    /// Appends `b` to the text of `a`. A longer chain keeps appending to the same string.
    fn concat(&mut self, a: E, b: E, span: Span) -> Res<E> {
        let (mut code, text) = match a.k {
            K::Seq(code, text) => (code, *text),
            _ => {
                let mut code = Vec::new();
                let start = node(K::Str(Name::new("")), STR, span);
                let text = self.keep(start, Binding::Let, &mut code);
                if !matches!(a.k, K::Str(s) if s.text().is_empty()) {
                    self.append(&text, a, &mut code)?;
                }
                (code, text)
            }
        };
        if !matches!(b.k, K::Str(s) if s.text().is_empty()) {
            self.append(&text, b, &mut code)?;
        }
        Ok(node(K::Seq(code, text.into()), STR, span))
    }

    fn append(&mut self, text: &E, part: E, code: &mut Vec<E>) -> Res<()> {
        let K::Local(l) = text.k else { unreachable!("text is built in a local") };
        let span = part.span;
        code.push(self.call_method(part, "format", vec![node(K::Local(l), STR, span)], span)?);
        Ok(())
    }

    /// `[a, b]`: an array with just enough room, filled one by one.
    fn array(&mut self, items: List<Expr>, hint: Option<Ty>, span: Span) -> Res<E> {
        let mut item = match hint.map(|t| self.types.kind(t).clone()) {
            Some(T::Struct(ARRAY, args)) => args[0],
            _ => self.types.var(false),
        };
        let mut values = Vec::new();
        for id in items.ids() {
            let value = self.expr(id, Some(item))?;
            if values.is_empty() && self.types.has_vars(item) && !self.types.is_int_var(value.ty) {
                item = value.ty;
            }
            values.push(self.coerce(value, item)?);
        }
        let ty = self.types.array(item);
        let mut code = Vec::new();
        let room = node(K::Int(values.len() as i128), I64, span);
        let start = self.call_static(ARRAY, vec![item], "withRoom", vec![room], span)?;
        let K::Local(l) = self.keep(start, Binding::Let, &mut code).k else { unreachable!() };
        for value in values {
            let at = value.span;
            code.push(self.call_method(node(K::Local(l), ty, at), "push", vec![value], at)?);
        }
        Ok(node(K::Seq(code, node(K::Local(l), ty, span).into()), ty, span))
    }

    /// `hint` is the type the context would like; it guides literals and is not enforced.
    pub(super) fn expr(&mut self, id: Id<Expr>, hint: Option<Ty>) -> Res<E> {
        let mut e = self.expr_kind(id, hint)?;
        // Look through solved variables here, so that types can simply be compared elsewhere.
        e.ty = self.types.head(e.ty);
        Ok(e)
    }

    fn expr_kind(&mut self, id: Id<Expr>, hint: Option<Ty>) -> Res<E> {
        let Expr { kind, span } = self.ast().exprs[id];
        Ok(match kind {
            ExprKind::Int(n) => match hint {
                Some(t) if self.types.is_float(t) => node(K::Float(n as f64), t, span),
                _ => {
                    let ty = self.types.var(true);
                    node(K::Int(n as i128), ty, span)
                }
            },
            ExprKind::Float(n) => {
                let ty = hint.filter(|t| self.types.is_float(*t)).unwrap_or(F64);
                node(K::Float(n), ty, span)
            }
            ExprKind::Bool(b) => node(K::Bool(b), BOOL, span),
            ExprKind::Null => node(K::Null, NULL, span),
            ExprKind::Str(text) => node(K::Str(text), STR, span),
            ExprKind::Template(parts) => {
                let start = node(K::Str(Name::new("")), STR, span);
                parts.ids().try_fold(start, |text, part| {
                    let part = self.expr(part, None)?;
                    self.concat(text, part, span)
                })?
            }
            ExprKind::Array(items) => self.array(items, hint, span)?,
            ExprKind::Ident(name) => match self.local(name) {
                Some(l) => self.place_of(l, span),
                None => return err(span, format!("`{name}` is not defined")),
            },
            ExprKind::This => match self.local(Name::new("this")) {
                Some(l) => self.place_of(l, span),
                None => return err(span, "`this` exists only inside methods"),
            },
            ExprKind::Member(base, name) => {
                let mut base = self.expr(base, None)?;
                if base.ty == STR && name.text() == "length" {
                    let bytes = self.types.array(U8);
                    base = node(K::Field(base.into(), 0), bytes, span);
                }
                let fields = self.fields(base.ty)?;
                let Some(i) = fields.iter().position(|(n, _)| *n == name) else {
                    return err(span, format!("{} has no field `{name}`", self.show(base.ty)));
                };
                node(K::Field(base.into(), i), fields[i].1, span)
            }
            ExprKind::Index(base, i) => {
                let (base, i) = (self.expr(base, None)?, self.value(i, I64)?);
                let item = match self.types.kind(base.ty) {
                    T::Struct(ARRAY, args) => args[0],
                    T::Struct(STRING, _) => U8,
                    T::Ptr(_) if !self.in_unsafe() => {
                        return err(span, "reading through a pointer is unchecked; do it inside `unsafe { }`");
                    }
                    T::Ptr(item) => *item,
                    _ => return err(span, format!("{} cannot be indexed", self.show(base.ty))),
                };
                node(K::Index(base.into(), i.into()), item, span)
            }
            ExprKind::Object(fields) => self.object(fields, hint, span)?,
            ExprKind::Unary(op, a) => self.unary(op, a, hint, span)?,
            ExprKind::Binary(op, a, b) => self.binary(op, a, b, hint, span)?,
            ExprKind::Logic(op, a, b) => {
                let (a, b) = (self.condition(a)?, self.condition(b)?);
                let known = |b| node(K::Bool(b), BOOL, span);
                let (then, other) = match op {
                    Logic::And => (b, known(false)),
                    Logic::Or => (known(true), b),
                    Logic::Coalesce => return err(span, "`??` is not supported yet"),
                };
                node(K::If(a.into(), then.into(), other.into()), BOOL, span)
            }
            ExprKind::Cond(cond, a, b) => {
                let cond = self.condition(cond)?;
                let (a, b) = self.arms(a, b, hint)?;
                let ty = if a.ty == NEVER { b.ty } else { a.ty };
                node(K::If(cond.into(), a.into(), b.into()), ty, span)
            }
            ExprKind::Cast(a, ty) => {
                let ty = self.ty(self.ast().types[ty])?;
                let a = self.expr(a, None)?;
                let pointer = |t| matches!(self.types.kind(t), T::Ptr(_));
                if pointer(ty) && pointer(a.ty) {
                    return Ok(node(K::Cast(a.into()), ty, span));
                }
                let numeric = |t| self.types.is_int(t) || self.types.is_float(t);
                if !numeric(ty) || !(numeric(a.ty) || a.ty == BOOL) {
                    return err(span, format!("cannot convert {} to {}", self.show(a.ty), self.show(ty)));
                }
                node(K::Cast(a.into()), ty, span)
            }
            ExprKind::Assign(op, place, value) => self.assign(op, place, value, span)?,
            ExprKind::Call(callee, args) => self.call(callee, args, hint, span)?,
            ExprKind::New(ty, args) => self.construct(ty, args, span)?,
            ExprKind::Mut(_) => return err(span, "`mut` marks an argument; it has no meaning here"),
            _ => return err(span, "this expression is not supported yet"),
        })
    }

    /// The place a local names. A borrowed parameter names what it borrows.
    fn place_of(&self, l: L, span: Span) -> E {
        let ty = self.f.locals[l].ty;
        let local = node(K::Local(l), ty, span);
        match *self.types.kind(ty) {
            T::Ref(inner) | T::Mut(inner) => node(K::Deref(local.into()), inner, span),
            _ => local,
        }
    }

    pub(super) fn borrow(&mut self, e: E, exclusive: bool) -> E {
        let (ty, span) = (e.ty, e.span);
        let ty = self.types.add(if exclusive { T::Mut(ty) } else { T::Ref(ty) });
        node(K::Borrow(e.into(), exclusive), ty, span)
    }

    fn object(&mut self, fields: List<(Name, Id<Expr>)>, hint: Option<Ty>, span: Span) -> Res<E> {
        let Some(ty) = hint.filter(|t| matches!(self.types.kind(*t), T::Struct(..))) else {
            return err(span, "cannot tell which struct this is; add a type annotation");
        };
        let expected = self.fields(ty)?;
        let mut values: Vec<(usize, E)> = Vec::new();
        for (name, value) in &self.ast().fields[fields] {
            let at = self.ast().exprs[*value].span;
            let Some(i) = expected.iter().position(|(n, _)| n == name) else {
                return err(at, format!("{} has no field `{name}`", self.show(ty)));
            };
            if values.iter().any(|(j, _)| *j == i) {
                return err(at, format!("`{name}` is given twice"));
            }
            values.push((i, self.value(*value, expected[i].1)?));
        }
        let given = |i| values.iter().any(|(j, _)| *j == i);
        if let Some((_, (name, _))) = expected.iter().enumerate().find(|(i, _)| !given(*i)) {
            return err(span, format!("`{name}` is missing"));
        }
        Ok(node(K::Struct(values), ty, span))
    }

    pub(super) fn require_mutable(&self, e: &E) -> Res<()> {
        match &e.k {
            K::Field(base, _) => self.require_mutable(base),
            K::Index(base, _) if matches!(self.types.kind(base.ty), T::Ptr(_)) => Ok(()),
            K::Index(base, _) if base.ty == STR => err(e.span, "the bytes of a string cannot be changed one by one"),
            K::Index(base, _) => self.require_mutable(base),
            K::Local(l) if self.f.locals[*l].binding == Binding::Let => Ok(()),
            K::Local(l) => {
                err(e.span, format!("cannot change `{}`; declare it with `let`", self.f.locals[*l].name))
            }
            K::Deref(b) => match (&b.k, self.types.kind(b.ty)) {
                (_, T::Mut(_)) => Ok(()),
                (K::Local(l), _) if self.f.locals[*l].name.text() == "this" => {
                    err(e.span, "this method must be declared `mut` to change `this`")
                }
                (K::Local(l), _) => {
                    err(e.span, format!("`{}` is borrowed; declare it as `mut` to change it", self.f.locals[*l].name))
                }
                _ => err(e.span, "cannot change a borrowed value"),
            },
            _ => err(e.span, "this is a temporary value, so changing it has no effect"),
        }
    }

    pub(super) fn local(&self, name: Name) -> Option<L> {
        self.f.visible.iter().rev().copied().find(|l| self.f.locals[*l].name == name)
    }

    fn unary(&mut self, op: UnOp, a: Id<Expr>, hint: Option<Ty>, span: Span) -> Res<E> {
        let a = self.expr(a, hint)?;
        let ok = match op {
            UnOp::Not => a.ty == BOOL,
            UnOp::Neg => self.types.is_signed(a.ty),
            UnOp::BitNot => self.types.is_int(a.ty),
        };
        if !ok {
            return err(span, format!("this operator does not apply to {}", self.show(a.ty)));
        }
        let ty = a.ty;
        Ok(match (op, a.k) {
            // Folded so that `-128` is range-checked as one literal.
            (UnOp::Neg, K::Int(n)) => node(K::Int(-n), ty, span),
            (UnOp::Neg, K::Float(n)) => node(K::Float(-n), ty, span),
            (_, k) => node(K::Un(op, node(k, ty, a.span).into()), ty, span),
        })
    }

    fn binary(&mut self, op: BinOp, a: Id<Expr>, b: Id<Expr>, hint: Option<Ty>, span: Span) -> Res<E> {
        use BinOp::*;
        if let (Eq | Ne, Some(operand)) = (op, self.against_null(a, b)) {
            let operand = self.expr(operand, None)?;
            if !matches!(self.types.kind(operand.ty), T::Ptr(_)) {
                return err(span, format!("{} is never null", self.show(operand.ty)));
            }
            let test = node(K::IsNull(operand.into()), BOOL, span);
            return Ok(if op == Eq { test } else { node(K::Un(UnOp::Not, test.into()), BOOL, span) });
        }
        let compares = matches!(op, Eq | Ne | Lt | Le | Gt | Ge);
        let (a, b) = self.operands(op, a, b, if compares { None } else { hint })?;
        if op == Add && (a.ty == STR || b.ty == STR) {
            return self.concat(a, b, span);
        }
        let ty = a.ty;
        if let (Eq | Ne, STR) = (op, ty) {
            let same = self.call_core("sameText", vec![a, b], span)?;
            return Ok(if op == Eq { same } else { node(K::Un(UnOp::Not, same.into()), BOOL, span) });
        }
        let ok = match op {
            Eq | Ne => ty == BOOL || matches!(self.types.kind(ty), T::Ptr(_)) || self.types.is_int(ty) || self.types.is_float(ty),
            And | Or | Xor | Shl | Shr => self.types.is_int(ty),
            _ => self.types.is_int(ty) || self.types.is_float(ty),
        };
        if !ok {
            return err(span, format!("this operator does not apply to {}", self.show(ty)));
        }
        Ok(node(K::Bin(op, a.into(), b.into()), if compares { BOOL } else { ty }, span))
    }

    /// The other operand, if one of them is the literal `null`.
    fn against_null(&self, a: Id<Expr>, b: Id<Expr>) -> Option<Id<Expr>> {
        let null = |id: Id<Expr>| matches!(self.ast().exprs[id].kind, ExprKind::Null);
        if null(b) { Some(a) } else { null(a).then_some(b) }
    }

    fn assign(&mut self, op: Option<BinOp>, place: Id<Expr>, value: Id<Expr>, span: Span) -> Res<E> {
        let target = self.expr(place, None)?;
        self.require_mutable(&target)?;
        let Some(op) = op else {
            let value = self.value(value, target.ty)?;
            return Ok(node(K::Assign(target.into(), value.into()), VOID, span));
        };
        if op == BinOp::Add && target.ty == STR {
            let value = self.expr(value, None)?;
            return self.call_method(value, "format", vec![target], span);
        }
        let combined = self.binary(op, place, value, Some(target.ty), span)?;
        let K::Bin(_, a, b) = combined.k else { unreachable!("arithmetic lowers to Bin") };
        if !a.is_place() {
            // The left side had to widen, so the result would not fit back into it.
            return err(span, format!("cannot store {} in {}; convert it with `as`", self.show(b.ty), self.show(target.ty)));
        }
        Ok(node(K::OpAssign(op, a, b), VOID, span))
    }
}
