//! Statements and expressions.
use super::{node, Checker, Implied, Item, Known};
use crate::ast::*;
use crate::hir::{Binding, Local, E, K, L};
use crate::intern::Name;
use crate::pool::{Id, List};
use crate::source::{err, Res, Span};
use crate::types::{Ty, ARRAY, BOOL, F64, I64, MAP, NEVER, NULL, STR, STRING, T, U8, VOID};

impl Checker<'_> {
    pub(super) fn declare(&mut self, name: Name, ty: Ty, binding: Binding, span: Span) -> L {
        self.f.locals.push(Local { name, ty, binding, span });
        self.f.visible.push(self.f.locals.len() - 1);
        self.f.locals.len() - 1
    }

    pub(super) fn scoped<T>(&mut self, f: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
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
                // Whole numbers become `i64` here and now. If a later use could decide, adding bytes
                // to a sum that starts at 0 would make the sum a byte too, and wrap.
                let ty = self.types.resolve(ty);
                if ty == NULL {
                    return err(span, format!("`{name}` needs a type; `null` alone does not say which"));
                }
                self.binding(bind, name, ty, init.unwrap(), span)?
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
                let (cond, yes, no) = self.test(cond)?;
                self.f.known = yes;
                let then = self.block(then, span)?;
                let after = std::mem::replace(&mut self.f.known, no);
                let other = self.block(other, span)?;
                self.meet(then.ty, after, other.ty);
                let ty = if then.ty == NEVER && other.ty == NEVER { NEVER } else { VOID };
                node(K::If(cond.into(), then.into(), other.into()), ty, span)
            }
            StmtKind::While(cond, body) => {
                self.loop_(Some(cond), None, body, span)?
            }
            StmtKind::For { init, cond, step, body } => self.scoped(|c| {
                let mut code = Vec::new();
                if let Some(init) = init {
                    code.push(c.stmt(init)?);
                }
                let looped = c.loop_(cond, step, body, span)?;
                let ty = looped.ty;
                code.push(looped);
                Ok(node(K::Block(code), ty, span))
            })?,
            StmtKind::Return(value) => {
                let ret = self.f.ret;
                if let (Some(value), true, true) = (value, self.f.outer.is_some(), self.types.head(ret) == VOID) {
                    // `x => count(x)` can be passed where nothing uses what it returns.
                    let value = self.expr(value, None)?;
                    return Ok(node(K::Block(vec![value, node(K::Return(None), NEVER, span)]), NEVER, span));
                }
                let value = match value {
                    Some(value) => Some(self.returned(value, ret)?.into()),
                    None if self.types.unify(ret, VOID) => None,
                    None => return err(span, format!("expected a return value of type {}", self.show(ret))),
                };
                node(K::Return(value), NEVER, span)
            }
            StmtKind::Break | StmtKind::Continue if self.f.loops.is_empty() => {
                return err(span, "not inside a loop that can be left early; `for...in` is none");
            }
            StmtKind::Break => {
                *self.f.loops.last_mut().unwrap() = true;
                node(K::Break, NEVER, span)
            }
            StmtKind::Continue => node(K::Continue, NEVER, span),
            StmtKind::Throw(value) => self.throw(value, span)?,
            StmtKind::Try { body, name, handler } => self.try_catch(body, name, handler, span)?,
            StmtKind::ForOf { bind, name, iter, body } => self.scoped(|c| c.for_of(bind, name, iter, body, span))?,
            StmtKind::ForEntries { key, value, map, body } => self.scoped(|c| c.for_entries(key, value, map, body, span))?,
            StmtKind::ForIn { name, object, body } => self.for_in(name, object, body, span)?,
        })
    }

    /// Whether `e` is one of several values that have names already, which of them only being known when it runs.
    pub(super) fn chooses(&self, e: &E) -> bool {
        let named = |side: &E| side.is_place() || self.chooses(side);
        let is_new = |value: &E| !named(value) && !self.types.is_borrow(value.ty);
        match &e.k {
            K::If(_, a, b) => named(a) || named(b),
            K::Seq(code, result) => match &result.k {
                // `a ?? b`, which first keeps `a`.
                K::If(_, _, b) if code.iter().all(|s| matches!(&s.k, K::Let(_, Some(a)) if is_new(a))) => named(b),
                _ => self.chooses(result),
            },
            _ => false,
        }
    }

    /// Declares `name` and gives it the value `init`.
    fn binding(&mut self, bind: Bind, name: Name, ty: Ty, mut init: E, span: Span) -> Res<E> {
        // `never` is also what a function has that failed to check, which is reported already.
        if ty == VOID || (ty == NEVER && self.errors.is_empty()) {
            return err(span, format!("`{name}` would hold no value"));
        }
        let changed = bind == Bind::Const && self.implied.contains(&Implied::Changed(span));
        if changed && self.chooses(&init) {
            return err(span, format!("`{name}` is one of several values, and later changed; change the one you mean directly"));
        }
        let borrows = bind == Bind::Mut || changed && init.is_place();
        if bind == Bind::Const {
            self.link(span, &init);
        }
        if borrows {
            self.require_mutable(&init, changed)?;
            init = self.borrow(init, true);
        }
        let binding = match bind {
            Bind::Const => Binding::Const,
            Bind::Let => Binding::Let,
            Bind::Mut => Binding::Fixed,
        };
        if matches!(self.types.kind(ty), T::Closure(..)) {
            return err(span, "a function that was passed in can only be called or passed on");
        }
        let ty = if borrows { init.ty } else { ty };
        if bind == Bind::Let && self.types.is_borrow(ty) {
            return err(span, format!("`{name}` would hold a borrow, so it must be `const`"));
        }
        let present = self.is_present(&init);
        let local = self.declare(name, ty, binding, span);
        if present {
            self.f.known.push(local);
        }
        Ok(node(K::Let(local, Some(init.into())), VOID, span))
    }

    /// Goes through the entries. The map stays borrowed, so the body cannot change it.
    fn for_entries(&mut self, key: Id<Expr>, value: Id<Expr>, map: Id<Expr>, body: Block, span: Span) -> Res<E> {
        let mut code = Vec::new();
        let mut map = self.expr(map, None)?;
        self.forget_changed(span);
        let before = self.f.known.clone();
        if !matches!(self.types.kind(map.ty), T::Struct(MAP, _)) {
            return err(map.span, format!("{} has no keys and values to loop over", self.show(map.ty)));
        }
        if !map.is_place() {
            // The loop is the only user of this map, and keeps it until it is done.
            map = self.keep(map, Binding::Let, &mut code);
        }
        let map = self.borrow(map, false);
        let K::Local(map) = self.keep(map, Binding::Fixed, &mut code).k else { unreachable!() };
        let int = |n| node(K::Int(n), I64, span);
        let first = self.of_map(map, "_next", int(0), span)?;
        let K::Local(at) = self.keep(first, Binding::Let, &mut code).k else { unreachable!() };
        let position = || node(K::Local(at), I64, span);

        let test = self.of_map(map, "_holds", position(), span)?;
        let after = node(K::Bin(BinOp::Add, position().into(), int(1).into()), I64, span);
        let next = self.of_map(map, "_next", after, span)?;
        let step = node(K::Assign(position().into(), next.into()), VOID, span);
        self.f.loops.push(false);
        let mut round = Vec::new();
        for (name, part) in [(key, "_keyAt"), (value, "_valueAt")] {
            let Expr { kind: ExprKind::Ident(name), span } = self.ast().exprs[name] else { unreachable!("parsed as a name") };
            let part = self.of_map(map, part, position(), span)?;
            round.push(self.binding(Bind::Const, name, part.ty, part, span)?);
        }
        round.push(self.block(body, span)?);
        self.f.loops.pop();
        self.f.known = before;
        let body = node(K::Block(round), VOID, span);
        code.push(node(K::Loop { cond: test.into(), step: step.into(), body: body.into() }, VOID, span));
        Ok(node(K::Block(code), VOID, span))
    }

    /// Calls a private method of the map that `map` borrows.
    fn of_map(&mut self, map: L, method: &'static str, at: E, span: Span) -> Res<E> {
        let map = self.place_of(map, span);
        self.within(0, Vec::new(), |c| c.call_method(map, method, vec![at], span))
    }

    /// Checks the body once for every field, because each can have another type. In there, `key` is the name of that
    /// field, which makes `object[key]` the field itself.
    fn for_in(&mut self, key: Name, object: Id<Expr>, body: Block, span: Span) -> Res<E> {
        let object = self.expr(object, None)?;
        let fields = self.fields(object.ty)?;
        let Some(home) = self.home(object.ty).filter(|_| object.is_place()) else {
            return err(object.span, format!("`for...in` needs a variable that is a struct, and this is {}", self.show(object.ty)));
        };
        let loops = std::mem::take(&mut self.f.loops);
        let mut code = Vec::new();
        for (field, _) in fields.iter() {
            let round = self.require_visible(*field, home, object.span).and_then(|()| self.scoped(|c| {
                let l = c.declare(key, STR, Binding::Const, span);
                c.f.keys.push((l, *field));
                let name = node(K::Let(l, Some(node(K::Str(*field), STR, span).into())), VOID, span);
                let body = c.block(body, span)?;
                let ty = body.ty;
                Ok(node(K::Block(vec![name, body]), ty, span))
            }));
            code.push(round.map_err(|mut e| {
                e.msg += &format!(" (for the field `{field}`)");
                e
            })?);
        }
        self.f.loops = loops;
        let ty = if code.iter().any(|round| round.ty == NEVER) { NEVER } else { VOID };
        Ok(node(K::Block(code), ty, span))
    }

    /// The field that a `for...in` is at, if `id` is the variable of that loop.
    fn key(&mut self, id: Id<Expr>) -> Option<Name> {
        let l = self.named(id)?;
        self.f.keys.iter().find(|(key, _)| *key == l).map(|(_, field)| *field)
    }

    /// Counts through the items. The array stays borrowed, so the body cannot resize it.
    fn for_of(&mut self, bind: Bind, name: Name, iter: Id<Expr>, body: Block, span: Span) -> Res<E> {
        let mut code = Vec::new();
        let mut array = self.expr(iter, None)?;
        self.forget_changed(span);
        let before = self.f.known.clone();
        let T::Struct(ARRAY, args) = self.types.kind(array.ty).clone() else {
            let instead = if matches!(self.types.kind(array.ty), T::Struct(MAP, _)) { "; write `const [key, value]`" } else { "" };
            return err(array.span, format!("cannot loop over {}{instead}", self.show(array.ty)));
        };
        if !array.is_place() {
            // The loop is the only user of this array, and keeps it until it is done.
            array = self.keep(array, Binding::Let, &mut code);
        }
        if bind == Bind::Const {
            self.link(span, &array);
        }
        let changes = bind == Bind::Mut || bind == Bind::Const && self.implied.contains(&Implied::Changed(span));
        if changes {
            self.require_mutable(&array, true)?;
        }
        let view = self.borrow(array, changes);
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
        let item = if changes { self.borrow(item, true) } else { item };
        let binding = match bind {
            Bind::Const => Binding::Const,
            Bind::Let => Binding::Let,
            Bind::Mut => Binding::Fixed,
        };
        let local = self.declare(name, item.ty, binding, span);
        let item = node(K::Let(local, Some(item.into())), VOID, span);
        let body = self.block(body, span)?;
        self.f.loops.pop();
        self.f.known = before;
        let body = node(K::Block(vec![item, body]), VOID, span);
        code.push(node(K::Loop { cond: test.into(), step: step.into(), body: body.into() }, VOID, span));
        Ok(node(K::Block(code), VOID, span))
    }

    /// Adds a statement storing `e` in a local the program cannot name, and returns that local.
    pub(super) fn keep(&mut self, e: E, binding: Binding, code: &mut Vec<E>) -> E {
        let (ty, span) = (e.ty, e.span);
        let l = self.declare(Name::new("(hidden)"), ty, binding, span);
        code.push(node(K::Let(l, Some(e.into())), VOID, span));
        node(K::Local(l), ty, span)
    }

    fn loop_(&mut self, cond: Option<Id<Expr>>, step: Option<Id<Expr>>, body: Block, span: Span) -> Res<E> {
        // Whatever is still known now holds in every round, and also after a `break`.
        self.forget_changed(span);
        let always = self.f.known.clone();
        let (cond, yes, no) = match cond {
            Some(cond) => self.test(cond)?,
            None => (node(K::Bool(true), BOOL, span), always.clone(), always.clone()),
        };
        self.f.known = always.clone();
        let step = match step {
            Some(step) => self.expr(step, None)?,
            None => node(K::Void, VOID, span),
        };
        self.f.loops.push(false);
        self.f.known = yes;
        let body = self.block(body, span)?;
        let breaks = self.f.loops.pop().unwrap();
        self.f.known = if breaks { always } else { no };
        let ty = if matches!(cond.k, K::Bool(true)) && !breaks { NEVER } else { VOID };
        Ok(node(K::Loop { cond: cond.into(), step: step.into(), body: body.into() }, ty, span))
    }

    // ---- what is known not to be null ----

    /// Checks a condition. Also returns what is known where it holds, and where it does not.
    fn test(&mut self, id: Id<Expr>) -> Res<(E, Known, Known)> {
        let Expr { kind, span } = self.ast().exprs[id];
        match kind {
            ExprKind::Unary(UnOp::Not, a) => {
                let (a, yes, no) = self.test(a)?;
                return Ok((node(K::Un(UnOp::Not, a.into()), BOOL, span), no, yes));
            }
            ExprKind::Logic(op @ (Logic::And | Logic::Or), a, b) => {
                let (a, yes, no) = self.test(a)?;
                self.f.known = if op == Logic::And { yes.clone() } else { no.clone() };
                let (b, b_yes, b_no) = self.test(b)?;
                let constant = |b| node(K::Bool(b), BOOL, span);
                let (then, other, yes, no) = match op {
                    Logic::And => (b, constant(false), b_yes, both(&no, &b_no)),
                    _ => (constant(true), b, both(&yes, &b_yes), b_no),
                };
                return Ok((node(K::If(a.into(), then.into(), other.into()), BOOL, span), yes, no));
            }
            _ => {}
        }
        let e = self.value(id, BOOL)?;
        let (mut yes, mut no) = (self.f.known.clone(), self.f.known.clone());
        if let ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne), a, b) = kind
            && let Some(l) = self.against_null(a, b).and_then(|operand| self.named(operand))
        {
            if op == BinOp::Eq { &mut no } else { &mut yes }.push(l);
        }
        Ok((e, yes, no))
    }

    /// The local an expression consists of.
    pub(super) fn named(&mut self, id: Id<Expr>) -> Option<L> {
        match self.ast().exprs[id].kind {
            ExprKind::Ident(name) => self.local(name),
            ExprKind::This => self.local(Name::new("this")),
            _ => None,
        }
    }

    /// The names of what is changed within `span`.
    pub(super) fn changed(&self, span: Span) -> &[(u32, Name)] {
        let changed = &self.ast().changed;
        let from = changed.partition_point(|(end, _)| *end <= span.lo);
        let to = changed.partition_point(|(end, _)| *end <= span.hi);
        &changed[from..to]
    }

    /// Forgets what is known about locals that something within `span` changes.
    pub(super) fn forget_changed(&mut self, span: Span) {
        let mut known = std::mem::take(&mut self.f.known);
        known.retain(|l| self.changed(span).iter().all(|(_, name)| *name != self.f.locals[*l].name));
        self.f.known = known;
    }

    /// Leaves what is known where two ways meet: one of type `a`, at the end of which `known` held, and one of
    /// type `b`, which was just checked.
    pub(super) fn meet(&mut self, a: Ty, known: Known, b: Ty) {
        if b == NEVER {
            self.f.known = known;
        } else if a != NEVER {
            self.f.known.retain(|l| known.contains(l));
        }
    }

    /// Whether `e` was just made a `T | null` from a value that is not null.
    fn is_present(&self, e: &E) -> bool {
        matches!(e.k, K::Choice(..))
    }

    /// The value in a `T | null` known not to be null.
    fn unwrap(&self, e: E) -> E {
        let (inner, span) = (self.types.nullable(e.ty).expect("only for `T | null`"), e.span);
        let inner = self.types.head(inner);
        let value = node(K::Member(e.into(), 0), inner, span);
        match *self.types.kind(inner) {
            T::Ref(target) => node(K::Deref(value.into()), target, span),
            _ => value,
        }
    }

    // ---- expressions ----

    /// A returned value. For a function that returns a borrow, borrows the place given.
    fn returned(&mut self, id: Id<Expr>, ret: Ty) -> Res<E> {
        let borrowed = |c: &Self, t| if let T::Ref(inner) = *c.types.kind(t) { Some(inner) } else { None };
        if let Some(inner) = borrowed(self, ret) {
            let e = self.value(id, inner)?;
            return Ok(self.borrow(e, false));
        }
        if let Some(inner) = self.types.nullable(ret).and_then(|t| borrowed(self, t)) {
            let e = self.expr(id, Some(inner))?;
            if e.ty == NULL || e.ty == NEVER || self.types.is_borrow(e.ty) {
                return self.coerce(e, ret);
            }
            let e = self.coerce(e, inner)?;
            let e = self.borrow(e, false);
            return self.coerce(e, ret);
        }
        self.value(id, ret)
    }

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

    /// Checks two expressions, letting a literal on either side take the type of the other.
    /// `known` is what is known in `b`, if that is not simply what is known after `a`.
    fn pair(&mut self, a: Id<Expr>, b: Id<Expr>, hint: Option<Ty>, known: Option<Known>) -> Res<(E, E)> {
        if self.is_literal(a) && !self.is_literal(b) {
            self.f.known = known.unwrap_or_else(|| self.f.known.clone());
            let b = self.expr(b, hint)?;
            return Ok((self.expr(a, Some(b.ty))?, b));
        }
        let a = self.expr(a, hint)?;
        self.f.known = known.unwrap_or_else(|| self.f.known.clone());
        let b = self.expr(b, Some(a.ty))?;
        Ok((a, b))
    }

    /// `a ?? b`: the value of `a`, or `b` where that is null.
    fn coalesce(&mut self, a: Id<Expr>, b: Id<Expr>, hint: Option<Ty>, span: Span) -> Res<E> {
        let a = self.expr(a, None)?;
        if self.types.nullable(a.ty).is_none() {
            return err(a.span, format!("{} is never null", self.show(a.ty)));
        }
        let mut code = Vec::new();
        let K::Local(l) = self.keep(a, Binding::Const, &mut code).k else { unreachable!() };
        let present = node(K::IsMember(self.place_of(l, span).into(), 0), BOOL, span);
        let value = self.unwrap(self.place_of(l, span));
        let before = self.f.known.clone();
        let b = self.expr(b, hint.or(Some(value.ty)))?;
        self.f.known = before;
        self.forget_changed(span);
        let (value, b) = self.join(value, b)?;
        let ty = value.ty;
        Ok(node(K::Seq(code, node(K::If(present.into(), value.into(), b.into()), ty, span).into()), ty, span))
    }

    /// Appends `b` to the text of `a`. A longer chain keeps appending to the same string.
    fn concat(&mut self, a: E, b: E, span: Span) -> Res<E> {
        if let (K::Str(a), K::Str(b)) = (&a.k, &b.k) {
            return Ok(node(K::Str(Name::new((a.text().to_string() + b.text()).leak())), STR, span));
        }
        let (mut code, text) = match a.k {
            K::Seq(code, text) if matches!(text.k, K::Local(_)) => (code, *text),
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

    /// Appends the parts of a template to a text.
    pub(super) fn template(&mut self, start: E, parts: List<Expr>, span: Span) -> Res<E> {
        parts.ids().try_fold(start, |text, part| {
            let part = self.expr(part, None)?;
            self.concat(text, part, span)
        })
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
            let settles = value.ty != NULL && !self.types.is_int_var(value.ty) && !self.types.is_borrow(value.ty);
            if values.is_empty() && self.types.has_vars(item) && settles {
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
        // Where `T | null` is wanted, a new value is a `T`.
        let part = hint.map(|t| self.types.payload(t));
        Ok(match kind {
            ExprKind::Int(n) => match part {
                Some(t) if self.types.is_float(t) => node(K::Float(n as f64), t, span),
                _ => {
                    let ty = self.types.var(true);
                    node(K::Int(n as i128), ty, span)
                }
            },
            ExprKind::Float(n) => {
                let ty = part.filter(|t| self.types.is_float(*t)).unwrap_or(F64);
                node(K::Float(n), ty, span)
            }
            ExprKind::Bool(b) => node(K::Bool(b), BOOL, span),
            ExprKind::Null => node(K::Null, NULL, span),
            ExprKind::Str(text) => node(K::Str(text), STR, span),
            ExprKind::Template(parts) => {
                let start = node(K::Str(Name::new("")), STR, span);
                self.template(start, parts, span)?
            }
            ExprKind::Array(items) => self.array(items, part, span)?,
            ExprKind::Ident(_) if let Some(field) = self.key(id) => node(K::Str(field), STR, span),
            ExprKind::Ident(_) | ExprKind::This => match (self.named(id), kind) {
                (Some(l), _) => {
                    let place = self.place_of(l, span);
                    let whole = hint.is_some_and(|t| self.types.nullable(t).is_some());
                    if whole || !self.is_known(l) || self.types.nullable(place.ty).is_none() {
                        place
                    } else {
                        self.unwrap(place)
                    }
                }
                (None, ExprKind::Ident(name)) if let Some(Item::Const(constant)) = self.lookup(name) => {
                    let value = self.constant(constant)?;
                    node(value.k, value.ty, span)
                }
                (None, ExprKind::Ident(name)) => {
                    let declared = matches!(self.lookup(name), Some(Item::Func(_)));
                    let msg = if declared { "can only be called; to pass it on, call it in a new function: `x => ...`" } else { "is not defined" };
                    return err(span, format!("`{name}` {msg}"));
                }
                _ => return err(span, "`this` exists only inside methods"),
            },
            ExprKind::Member(base, name) if let Some(id) = self.enum_name(base) => {
                let declared = self.enums[id];
                let Some(i) = declared.members.iter().position(|member| *member == name) else {
                    return err(span, format!("{} has no member `{name}`", declared.name));
                };
                let ty = self.types.add(T::Enum(id));
                node(K::Int(i as _), ty, span)
            }
            ExprKind::Member(base, name) => {
                let mut base = self.expr(base, None)?;
                if base.ty == STR && name.text() == "length" {
                    let bytes = self.types.array(U8);
                    base = node(K::Field(base.into(), 0), bytes, span);
                }
                self.field(base, name, span)?
            }
            ExprKind::Index(base, i) if let Some(field) = self.key(i) => {
                let base = self.expr(base, None)?;
                self.field(base, field, span)?
            }
            ExprKind::Index(base, i) => {
                let (base, i) = (self.expr(base, None)?, self.value(i, I64)?);
                self.require_present(&base)?;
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
            ExprKind::Object(fields) => self.object(fields, part, span)?,
            ExprKind::Logic(Logic::Coalesce, a, b) => self.coalesce(a, b, hint, span)?,
            ExprKind::Unary(UnOp::Not, _) | ExprKind::Logic(..) => {
                let (e, yes, no) = self.test(id)?;
                self.f.known = both(&yes, &no);
                e
            }
            ExprKind::Unary(op, a) => self.unary(op, a, part, span)?,
            ExprKind::Binary(op, a, b) => self.binary(op, a, b, part, span)?,
            ExprKind::Cond(cond, a, b) => {
                let before = self.f.known.clone();
                let (cond, yes, no) = self.test(cond)?;
                // A literal is checked last, but nothing in one depends on what is known.
                self.f.known = yes;
                let (a, b) = self.pair(a, b, hint, Some(no))?;
                let (a, b) = self.join(a, b)?;
                self.f.known = before;
                self.forget_changed(span);
                let ty = if a.ty == NEVER { b.ty } else { a.ty };
                node(K::If(cond.into(), a.into(), b.into()), ty, span)
            }
            ExprKind::Cast(a, ty) => {
                let ty = self.ty(self.ast().types[ty])?;
                let a = self.expr(a, None)?;
                let pointer = |t| matches!(self.types.kind(t), T::Ptr(_));
                if pointer(a.ty) && (pointer(ty) || ty == I64) {
                    return Ok(node(K::Cast(a.into()), ty, span));
                }
                let numeric = |t| self.types.is_int(t) || self.types.is_float(t);
                let has_number = numeric(a.ty) || a.ty == BOOL || matches!(self.types.kind(a.ty), T::Enum(_));
                if !numeric(ty) || !has_number {
                    return err(span, format!("cannot convert {} to {}", self.show(a.ty), self.show(ty)));
                }
                node(K::Cast(a.into()), ty, span)
            }
            ExprKind::Assign(op, place, value) => self.assign(op, place, value, span)?,
            ExprKind::Call(callee, args) => self.call(callee, args, hint, span)?,
            ExprKind::New(ty, args) => self.construct(ty, args, hint, span)?,
            ExprKind::Try(a, None) => self.attempt(a, hint, span)?,
            ExprKind::Try(a, Some(b)) => self.attempt_or(a, b, hint, span)?,
            ExprKind::Mut(_) => return err(span, "`mut` marks an argument; it has no meaning here"),
            ExprKind::Arrow(_) => return err(span, "a function can only be passed to a parameter that is a function"),
            ExprKind::Generic(..) => return err(span, "type arguments are only for calls"),
        })
    }

    fn field(&mut self, base: E, name: Name, span: Span) -> Res<E> {
        self.require_present(&base)?;
        let fields = self.fields(base.ty)?;
        let Some(i) = fields.iter().position(|(n, _)| *n == name) else {
            return err(span, format!("{} has no field `{name}`", self.show(base.ty)));
        };
        if let Some(home) = self.home(base.ty) {
            self.require_visible(name, home, span)?;
        }
        Ok(node(K::Field(base.into(), i), fields[i].1, span))
    }

    /// The place a local names. A borrowed parameter names what it borrows.
    pub(super) fn place_of(&self, l: L, span: Span) -> E {
        let ty = self.f.locals[l].ty;
        let local = node(K::Local(l), ty, span);
        match *self.types.kind(ty) {
            T::Ref(inner) | T::Mut(inner) => node(K::Deref(local.into()), inner, span),
            _ => local,
        }
    }

    pub(super) fn borrow(&mut self, e: E, exclusive: bool) -> E {
        let named = if let K::Deref(borrow) = &e.k { borrow } else { &e };
        if let (true, K::Local(l)) = (exclusive, &named.k) {
            // Through the borrow, it can become null.
            self.f.known.retain(|known| known != l);
        }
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
            self.require_visible(*name, self.home(ty).expect("an object is a struct"), at)?;
            if values.iter().any(|(j, _)| *j == i) {
                return err(at, format!("`{name}` is given twice"));
            }
            values.push((i, self.value(*value, expected[i].1)?));
        }
        let given = |i| values.iter().any(|(j, _)| *j == i);
        if let Some((_, (name, _))) = expected.iter().enumerate().find(|(i, _)| !given(*i)) {
            self.require_visible(*name, self.home(ty).expect("an object is a struct"), span)?;
            return err(span, format!("`{name}` is missing"));
        }
        Ok(node(K::Struct(values), ty, span))
    }

    /// Checks that `e` may be replaced or, if `within`, that something in it may be changed. The second is what
    /// any name of an object allows in JavaScript, so a parameter or `const` need not announce it.
    pub(super) fn require_mutable(&mut self, e: &E, within: bool) -> Res<()> {
        match &e.k {
            K::Field(base, _) => {
                // Safe code relies on these, such as on the length of an array.
                let home = self.home(base.ty).expect("only structs have fields");
                if self.modules[home].standard && !self.trusted_by(home) {
                    let ty = self.show(base.ty);
                    return err(e.span, format!("only the methods of {ty} can change this"));
                }
                self.require_mutable(base, true)
            }
            K::Member(base, _) => self.require_mutable(base, within),
            K::Index(base, _) if matches!(self.types.kind(base.ty), T::Ptr(_)) => Ok(()),
            K::Index(base, _) if base.ty == STR => err(e.span, "the bytes of a string cannot be changed one by one"),
            K::Index(base, _) => self.require_mutable(base, true),
            K::Local(l) if self.f.locals[*l].binding == Binding::Let => Ok(()),
            K::Local(l) if self.f.locals[*l].binding == Binding::Captured => self.change_captured(*l, within, e.span),
            // Known already, it holds a value of its own; otherwise the next attempt finds out.
            K::Local(l) if within && (self.implied.contains(&Implied::Changed(self.f.locals[*l].span)) || self.may_imply(*l)) => Ok(()),
            K::Local(l) => {
                err(e.span, format!("cannot change `{}`; declare it with `let`", self.f.locals[*l].name))
            }
            K::Deref(b) => match (&b.k, self.types.kind(b.ty).clone()) {
                (K::Local(l), T::Mut(_)) if !within && self.f.locals[*l].binding == Binding::Const => {
                    err(e.span, format!("cannot replace `{}`, only change what is in it", self.f.locals[*l].name))
                }
                (_, T::Mut(_)) => Ok(()),
                (K::Local(l), _) if within && self.may_imply(*l) => Ok(()),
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

    /// Notes that something in the value of a local is changed, if the program could have said so.
    fn may_imply(&mut self, l: L) -> bool {
        self.unsaid(l) && self.imply(Implied::Changed(self.f.locals[l].span))
    }

    /// Whether a local could have been declared `mut`, but was not.
    pub(super) fn unsaid(&self, l: L) -> bool {
        self.f.locals[l].binding == Binding::Const && !self.modules[self.module].standard
    }

    pub(super) fn require_present(&self, e: &E) -> Res<()> {
        match self.types.nullable(e.ty) {
            Some(_) => err(e.span, "this may be null; compare it with `null` first"),
            None => Ok(()),
        }
    }

    pub(super) fn local(&mut self, name: Name) -> Option<L> {
        let here = self.f.visible.iter().rev().copied().find(|l| self.f.locals[*l].name == name);
        here.or_else(|| self.captured(name))
    }

    fn unary(&mut self, op: UnOp, a: Id<Expr>, hint: Option<Ty>, span: Span) -> Res<E> {
        let a = self.expr(a, hint)?;
        if a.ty == NEVER {
            return Ok(a);
        }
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
            let named = self.named(operand).filter(|l| self.is_known(*l));
            let mut operand = self.expr(operand, None)?;
            if let (Some(l), None) = (named, self.types.nullable(operand.ty)) {
                // Known already, but asking again is no mistake.
                operand = self.place_of(l, span);
            }
            let not = |e: E| node(K::Un(UnOp::Not, e.into()), BOOL, span);
            if self.types.nullable(operand.ty).is_some() {
                let present = node(K::IsMember(operand.into(), 0), BOOL, span);
                return Ok(if op == Eq { not(present) } else { present });
            }
            if !matches!(self.types.kind(operand.ty), T::Ptr(_)) {
                return err(span, format!("{} is never null", self.show(operand.ty)));
            }
            let null = node(K::IsNull(operand.into()), BOOL, span);
            return Ok(if op == Eq { null } else { not(null) });
        }
        let compares = matches!(op, Eq | Ne | Lt | Le | Gt | Ge);
        let (a, b) = self.pair(a, b, if compares { None } else { hint }, None)?;
        // `+` with a string on one side takes anything on the other.
        if op == Add && (a.ty == STR || b.ty == STR) {
            return self.concat(a, b, span);
        }
        self.operate(op, a, b, span)
    }

    /// Applies an operator to two values that are not null.
    fn operate(&mut self, op: BinOp, a: E, b: E, span: Span) -> Res<E> {
        use BinOp::*;
        self.require_present(&a)?;
        self.require_present(&b)?;
        if a.ty == NEVER || b.ty == NEVER {
            return Ok(node(K::Block(vec![a, b]), NEVER, span));
        }
        let (a, b) = self.join(a, b)?;
        let ty = a.ty;
        if let (Eq | Ne, STR) = (op, ty) {
            let same = self.call_core("sameText", vec![a, b], span)?;
            return Ok(if op == Eq { same } else { node(K::Un(UnOp::Not, same.into()), BOOL, span) });
        }
        if let (Lt | Le | Gt | Ge, STR) = (op, ty) {
            let order = self.call_core("compareText", vec![a, b], span)?;
            return Ok(node(K::Bin(op, order.into(), node(K::Int(0), I64, span).into()), BOOL, span));
        }
        let ok = match op {
            Eq | Ne if ty == BOOL || matches!(self.types.kind(ty), T::Ptr(_)) => true,
            Eq | Ne | Lt | Le | Gt | Ge if matches!(self.types.kind(ty), T::Enum(_)) => true,
            And | Or | Xor | Shl | Shr => self.types.is_int(ty),
            _ => self.types.is_int(ty) || self.types.is_float(ty),
        };
        if !ok {
            return err(span, format!("this operator does not apply to {}", self.show(ty)));
        }
        let ty = if matches!(op, Eq | Ne | Lt | Le | Gt | Ge) { BOOL } else { ty };
        Ok(node(K::Bin(op, a.into(), b.into()), ty, span))
    }

    /// The other operand, if one of them is the literal `null`.
    fn against_null(&self, a: Id<Expr>, b: Id<Expr>) -> Option<Id<Expr>> {
        let null = |id: Id<Expr>| matches!(self.ast().exprs[id].kind, ExprKind::Null);
        if null(b) { Some(a) } else { null(a).then_some(b) }
    }

    /// Checks that `id` does not name a constant outside of functions, which has no place to change.
    pub(super) fn require_variable(&mut self, id: Id<Expr>) -> Res<()> {
        let Expr { kind, span } = self.ast().exprs[id];
        match kind {
            ExprKind::Ident(name) if self.local(name).is_none() && matches!(self.lookup(name), Some(Item::Const(_))) => {
                err(span, format!("cannot change `{name}`; declare it with `let`"))
            }
            _ => Ok(()),
        }
    }

    fn assign(&mut self, op: Option<BinOp>, place: Id<Expr>, value: Id<Expr>, span: Span) -> Res<E> {
        self.require_variable(place)?;
        let Some(op) = op else {
            let named = self.named(place);
            let target = match named {
                Some(l) => self.place_of(l, self.ast().exprs[place].span),
                None => self.expr(place, None)?,
            };
            self.require_mutable(&target, false)?;
            let value = self.value(value, target.ty)?;
            self.f.known.retain(|l| Some(*l) != named);
            if self.is_present(&value) {
                self.f.known.extend(named);
            }
            return Ok(node(K::Assign(target.into(), value.into()), VOID, span));
        };
        let target = self.expr(place, None)?;
        self.require_mutable(&target, false)?;
        if op == BinOp::Add && target.ty == STR {
            let value = self.expr(value, None)?;
            return self.call_method(value, "format", vec![target], span);
        }
        let ty = target.ty;
        let value = self.expr(value, Some(ty))?;
        let combined = self.operate(op, target, value, span)?;
        // Otherwise the value never arrives.
        let K::Bin(_, a, b) = combined.k else { return Ok(combined) };
        if !a.is_place() {
            // The left side had to widen, so the result would not fit back into it.
            return err(span, format!("cannot store {} in {}; convert it with `as`", self.show(b.ty), self.show(ty)));
        }
        Ok(node(K::OpAssign(op, a, b), VOID, span))
    }
}

/// What is known on two ways that meet.
fn both(a: &Known, b: &Known) -> Known {
    a.iter().copied().filter(|l| b.contains(l)).collect()
}
