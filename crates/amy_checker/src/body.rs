//! Statements and expressions.
use super::{node, Checker, Decl, Implied, Item, Known, MAX_LEAVES};
use super::follow::{Root, Spot};
use super::pattern::{Plain, Shape};
use amy_ast::*;
use amy_hir::{Binding, Callee, Local, Pending, E, K, L};
use amy_ast::intern::Name;
use amy_ast::symbol::CALLER;
use amy_common::pool::{Id, List};
use amy_common::source::{err, Diag, Res, Span};
use amy_hir::types::{Ty, Types, ARRAY, BOOL, F64, I64, MAP, NEVER, NULL, STR, STRING, T, TUPLE, U8, VOID};
use std::collections::BTreeMap;

/// The name of a value that a pattern takes apart, which no program can use.
pub(super) const WHOLE: &str = "(whole)";

/// The name of the text in `for (const part of text.split(separator))`.
pub(super) const SPLIT: &str = "(split)";

/// A `switch` with so many texts compares one after the other. For more, it asks for the length first.
const FEW_TEXTS: usize = 4;

/// For a change to `map.get(key) ?? []`: if the key is not there, the new array is nobody's.
const LOST_CHANGE: &str = "this is the value of the map or the `[]` after `??`, and a change to that one would be lost; to change what the map has, write `map.getOrInsert(key, [])`";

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
            let mut code = Vec::with_capacity(block.ids().len());
            let groups = c.f.groups.len();
            let start = c.f.visible.len();
            for (i, stmt) in block.ids().enumerate() {
                let new = c.f.visible.len();
                let stmt = c.ast().stmts[stmt];
                let e = c.statement(stmt.span, |c| match stmt.kind {
                    StmtKind::Return(value) if i + 1 == block.ids().len() => c.return_(value, groups, stmt.span),
                    _ => c.stmt_node(stmt),
                })?;
                c.require_new(start, new)?;
                if e.ty == NEVER {
                    ty = NEVER;
                }
                add_statement(&mut code, stmt.kind, e);
            }
            if ty != NEVER {
                let ends = c.end_groups(groups, groups, span);
                code.extend(c.go_on(ends, Vec::new())?);
            }
            c.f.groups.truncate(groups);
            Ok(node(K::Block(code), ty, span))
        })
    }

    /// The name in a declaration, and where it is.
    pub(super) fn declared(&self, name: Id<Expr>) -> (Name, Span) {
        let Expr { kind: ExprKind::Ident(name), span } = self.ast().exprs[name] else { unreachable!("parsed as a name") };
        (name, span)
    }

    pub(super) fn stmt_node(&mut self, Stmt { kind, span }: Stmt) -> Res<E> {
        Ok(match kind {
            StmtKind::Let { bind: Bind::Const, name, ty: None, init: Some(init) } if self.makes_group(init) => self.open_group(name, init, span)?,
            StmtKind::Let { bind, name, ty, init } => {
                let declared = ty.map(|t| self.ty(self.ast().types[t])).transpose()?;
                let is_function = |t: Option<Ty>| t.is_none_or(|t| matches!(self.types.kind(t), T::Function(..)));
                if let (Bind::Const, Some(init), true) = (bind, init, is_function(declared))
                    && self.is_function(init)
                {
                    let function = self.named_function(init, declared)?;
                    return self.binding(bind, name, function.ty, function, span);
                }
                let init = match (init, declared) {
                    (Some(init), Some(ty)) => Some(self.value(init, ty)?),
                    (Some(init), None) => Some(self.expr(init, None)?),
                    (None, Some(ty)) if matches!(self.types.kind(ty), T::Fixed(..)) => Some(self.zeros(ty, span)?),
                    // Reading it before assignment must be ruled out by flow analysis first.
                    (None, _) => return err(span, "a variable needs an initial value"),
                };
                let ty = declared.or(init.as_ref().map(|e| e.ty)).unwrap();
                // Whole numbers become `i64` here and now. If a later use could decide, adding bytes
                // to a sum that starts at 0 would make the sum a byte too, and wrap.
                let ty = self.types.resolve(ty);
                if ty == NULL {
                    return err(span, format!("`{}` needs a type; `null` alone does not say which", self.declared(name).0));
                }
                self.binding(bind, name, ty, init.unwrap(), span)?
            }
            StmtKind::Unpack { bind, pattern, ty, init } => {
                let ty = ty.map(|t| self.ty(self.ast().types[t])).transpose()?;
                let init = match (ty, self.ast().exprs[pattern].kind, self.ast().exprs[init]) {
                    (Some(ty), ..) => self.value(init, ty)?,
                    // `const [a, b] = [1, "x"]` needs no array.
                    (None, ExprKind::Array(_), Expr { kind: ExprKind::Array(items), span }) => self.tuple(items, None, span)?,
                    _ => self.expr(init, None)?,
                };
                self.types.resolve(init.ty);
                let mut code = Vec::new();
                self.unpack(bind, pattern, init, &mut code)?;
                node(K::Block(code), VOID, span)
            }
            StmtKind::Expr(e) => {
                let e = self.expr(e, None)?;
                if self.is_cleanup(e.ty) && !e.is_place() {
                    return err(span, "nothing keeps this, so it would run at once; use a variable, as in `const restore = atEnd(...)`");
                }
                e
            }
            StmtKind::Block(b) => self.block(b, span)?,
            StmtKind::Unsafe(b) => {
                let outer = std::mem::replace(&mut self.f.in_unsafe, true);
                let block = self.block(b, span);
                self.f.in_unsafe = outer;
                block?
            }
            StmtKind::If(cond, then, other) if let Some(holds) = self.known_by_type(cond)? => self.block(if holds { then } else { other }, span)?,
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
            StmtKind::Switch(subject, arms) => self.scoped(|c| c.switch(subject, arms, span))?,
            StmtKind::While(cond, body) => {
                self.loop_(Some(cond), None, body, span)?
            }
            StmtKind::For { init, cond, step, body } => self.scoped(|c| {
                let mut code = Vec::new();
                if let Some(init) = init {
                    let init = c.ast().stmts[init];
                    let first = c.statement(init.span, |c| c.stmt_node(init))?;
                    add_statement(&mut code, init.kind, first);
                }
                let looped = c.loop_(cond, step, body, span)?;
                let ty = looped.ty;
                code.push(looped);
                Ok(node(K::Block(code), ty, span))
            })?,
            StmtKind::Return(value) => self.return_(value, usize::MAX, span)?,
            StmtKind::Break(further) => self.leave_loop(false, further, span)?,
            StmtKind::Continue(further) => self.leave_loop(true, further, span)?,
            StmtKind::Throw(value) => self.throw(value, span)?,
            StmtKind::Try { body, name, handler } if self.only_passes_on(name, handler)? => self.block(body, span)?,
            StmtKind::Try { body, name, handler } => self.try_catch(body, name, handler, span)?,
            StmtKind::ForOf { bind, name, iter, body } => self.scoped(|c| c.for_of(bind, name, iter, body, span))?,
            StmtKind::ForIn { name, object, body } => self.for_in(name, object, body, span)?,
        })
    }

    /// `break`, or `continue` to `go_on`, for the loop that is this much `further` out than the innermost one.
    pub(super) fn leave_loop(&mut self, go_on: bool, further: usize, span: Span) -> Res<E> {
        let around = self.f.loops.len();
        if further >= around && self.f.jump.is_some() {
            return self.jump_further(go_on, further - around, span);
        }
        let at = around.checked_sub(further + 1);
        let Some((at, Some(left))) = at.map(|at| (at, &mut self.f.loops[at])) else {
            return err(span, "not inside a loop that can be left early; `for...in` is none");
        };
        *left |= !go_on;
        let further = self.f.loops[at + 1..].iter().flatten().count();
        let outer = self.f.groups.iter().filter(|g| g.loops <= at).count();
        let mut code = self.end_groups(outer, usize::MAX, span)?;
        let jump = node(if go_on { K::Continue(further) } else { K::Break(further) }, NEVER, span);
        if code.is_empty() {
            return Ok(jump);
        }
        code.push(jump);
        Ok(node(K::Block(code), NEVER, span))
    }

    /// `return value`. The groups of tasks after the first `done` have come to the end of their blocks.
    fn return_(&mut self, value: Option<Id<Expr>>, done: usize, span: Span) -> Res<E> {
        let ret = self.f.jump.as_ref().map_or(self.f.ret, |jump| jump.ret);
        let value = match value {
            // `x => count(x)` can be passed where nothing uses what it returns.
            Some(value) if self.f.outer.is_some() && self.f.jump.is_none() && self.types.head(ret) == VOID => {
                let value = self.expr(value, None)?;
                let mut code = vec![value];
                code.extend(self.end_groups(0, done, span)?);
                code.push(node(K::Return(None), NEVER, span));
                return Ok(node(K::Block(code), NEVER, span));
            }
            Some(value) => Some(self.returned(value, ret)?),
            None if self.types.unify(ret, VOID) => None,
            None => return err(span, format!("expected a return value of type {}", self.show(ret))),
        };
        self.leave_function(value, done, span)
    }

    /// Whether `e` is one of several values that have names already, which of them only being known when it runs.
    /// (`LOST_CHANGE` below is for the one case in which one of them belongs to nobody.)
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

    /// Checks that what is visible from `new` on has names that nothing else in the block has, which starts at `block`.
    pub(super) fn require_new(&mut self, block: usize, new: usize) -> Res<()> {
        for i in new..self.f.visible.len() {
            let Local { name, span, .. } = self.f.locals[self.f.visible[i]];
            // The compiler's own names are no words.
            let is_word = name.text() != "_" && !name.text().starts_with('(');
            if is_word && self.f.visible[block..i].iter().any(|l| self.f.locals[*l].name == name) {
                self.mistake(span, format!("`{name}` is already defined"))?;
            }
        }
        Ok(())
    }

    /// Declares the names in a pattern. Each is what a declaration of its own would make of its part, so `const` borrows and
    /// `let` takes over. Nothing is looked for twice.
    fn unpack(&mut self, bind: Bind, pattern: Id<Expr>, init: E, code: &mut Vec<E>) -> Res<()> {
        let Expr { kind, span } = self.ast().exprs[pattern];
        if let ExprKind::Ident(_) = kind {
            let ty = self.types.resolve(init.ty);
            code.push(self.binding(bind, pattern, ty, init, span)?);
            return Ok(());
        }
        if init.ty == NEVER && !self.errors.is_empty() {
            self.declare_anyway(pattern);
            return Ok(());
        }
        let whole = if is_path(&init) {
            init
        } else {
            let bind = if init.is_place() { if bind == Bind::Mut { bind } else { Bind::Const } } else { Bind::Let };
            let ty = self.types.resolve(init.ty);
            let kept = self.bind_name(bind, Name::new(WHOLE), span, ty, init, span)?;
            let K::Let(l, _) = kept.k else { unreachable!("that is a declaration") };
            code.push(kept);
            self.place_of(l, span)
        };
        match kind {
            ExprKind::Object(fields) => {
                for (name, part) in &self.ast().fields[fields] {
                    let value = self.field(whole.clone(), *name, self.ast().exprs[*part].span).map(Some);
                    match self.go_on(value, None)? {
                        Some(value) => self.unpack(bind, *part, value, code)?,
                        None => self.declare_anyway(*part),
                    }
                }
            }
            ExprKind::Array(parts) => {
                let count = parts.ids().len();
                let enough = self.count_parts(whole.ty, span).and_then(|has| {
                    if count > has { err(span, format!("{} has {has} parts, not {count}", self.show(whole.ty))) } else { Ok(true) }
                });
                if !self.go_on(enough, false)? {
                    self.declare_anyway(pattern);
                    return Ok(());
                }
                for (i, part) in parts.ids().enumerate() {
                    let at = self.ast().exprs[part].span;
                    let value = self.part_of(whole.clone(), i, at)?;
                    self.unpack(bind, part, value, code)?;
                }
            }
            _ => unreachable!("parsed as a pattern"),
        }
        Ok(())
    }

    /// How many parts a pattern like `[a, b]` can name in a value of type `t`.
    pub(super) fn count_parts(&mut self, t: Ty, span: Span) -> Res<usize> {
        match *self.types.kind(t) {
            T::Struct(TUPLE, _) => Ok(self.fields(t)?.len()),
            T::Fixed(_, length) => Ok(length as usize),
            T::Struct(ARRAY, _) => err(span, "nothing says how long this array is, so its items have no names here; write `const first = xs[0]`"),
            T::Struct(..) if self.home(t).is_some_and(|home| !self.modules[home].standard) => {
                err(span, format!("{} is no tuple; name its fields, as in `const {{ x, y }}`", self.show(t)))
            }
            _ => err(span, format!("{} has no parts, as it is no tuple", self.show(t))),
        }
    }

    /// The part `i` of a tuple or of an array of a fixed length, which has that many.
    pub(super) fn part_of(&mut self, whole: E, i: usize, span: Span) -> Res<E> {
        if let T::Fixed(item, _) = *self.types.kind(whole.ty) {
            let i = node(K::Int(i as i128), I64, span);
            return Ok(node(K::Index(whole.into(), i.into()), item, span));
        }
        let ty = self.fields(whole.ty)?[i].1;
        Ok(node(K::Field(whole.into(), i), self.types.head(ty), span))
    }

    /// `[a, b]` where a tuple is wanted, of the type `wanted` or whatever its parts are.
    fn tuple(&mut self, items: List<Expr>, wanted: Option<Ty>, span: Span) -> Res<E> {
        let types = wanted.map(|ty| match self.types.kind(ty) {
            T::Struct(TUPLE, types) => types.clone(),
            _ => unreachable!("only called for tuples"),
        });
        if let Some(types) = &types
            && types.len() != items.ids().len()
        {
            return err(span, format!("expected {} parts for {}, found {}", types.len(), self.show(wanted.unwrap()), items.ids().len()));
        }
        self.require_few(items.ids().len(), span)?;
        let mut values = Vec::new();
        for (i, item) in items.ids().enumerate() {
            let value = match &types {
                Some(types) => self.value(item, types[i])?,
                None => self.expr(item, None)?,
            };
            if value.ty == NULL {
                return err(value.span, "`null` alone does not say what else this could be; write the type of the tuple");
            }
            if self.types.borrows(value.ty) {
                return err(value.span, self.only_borrows(value.ty));
            }
            values.push(value);
        }
        let ty = wanted.unwrap_or_else(|| {
            let types = values.iter().map(|value| self.types.resolve(value.ty)).collect();
            self.types.add(T::Struct(TUPLE, types))
        });
        Ok(node(K::Struct(values.into_iter().enumerate().collect()), ty, span))
    }

    /// Says why nothing in `choice` can be changed through `what`.
    fn changed_choice(&self, choice: &E, what: &str) -> String {
        // `map.get(key) ?? []`
        if matches!(&choice.k, K::Seq(_, choice) if matches!(&choice.k, K::If(_, _, other) if matches!(&other.k, K::Deref(table) if matches!(table.k, K::Table(_))))) {
            return LOST_CHANGE.into();
        }
        format!("{what} is one of several values, and later changed; change the one you mean directly")
    }

    /// Declares `name` and gives it the value `init`.
    pub(super) fn binding(&mut self, bind: Bind, name: Id<Expr>, ty: Ty, init: E, span: Span) -> Res<E> {
        let (name, at) = self.declared(name);
        self.bind_name(bind, name, at, ty, init, span)
    }

    fn bind_name(&mut self, bind: Bind, name: Name, at: Span, ty: Ty, mut init: E, span: Span) -> Res<E> {
        // `never` is also what a function has that failed to check, which is reported already.
        if ty == VOID || (ty == NEVER && self.errors.is_empty()) {
            return err(span, format!("`{name}` would hold no value"));
        }
        let changed = bind == Bind::Const && self.is_changed(span);
        let claimed = self.f.followed.contains(&init.span).then_some(init.span);
        if changed && self.chooses(&init) {
            return err(span, self.changed_choice(&init, &format!("`{name}`")));
        }
        let borrows = bind == Bind::Mut || changed && init.is_place();
        if bind == Bind::Const {
            self.link(span, &init);
        }
        if borrows {
            self.require_mutable(&mut init, changed)?;
            init = self.borrow(init, true);
        } else if changed && self.types.is_borrow(ty) {
            self.lend_out(&mut init)?;
        }
        let binding = match bind {
            Bind::Const => Binding::Const,
            Bind::Let => Binding::Let,
            Bind::Mut => Binding::Fixed,
        };
        let mut ty = if borrows || self.types.is_borrow(ty) { init.ty } else { ty };
        if let T::Closure(..) = self.types.kind(ty)
            && !matches!(init.k, K::Closure(_))
        {
            if bind != Bind::Const || !init.is_place() {
                init = self.keep_named(init, ty)?;
            } else {
                // Another name for the same function.
                init = self.pass(init, Mode::Borrow)?;
            }
            ty = init.ty;
        }
        if bind == Bind::Let && self.types.borrows(ty) {
            return err(span, format!("`{name}` would hold a borrow, so it must be `const`"));
        }
        let present = self.is_present(&init);
        let local = self.declare(name, ty, binding, span);
        self.introduce(local, at);
        self.f.claimed.extend(claimed.map(|at| (local, at)));
        if present {
            self.f.known.push((Spot::of(local), 0));
        }
        Ok(node(K::Let(local, Some(init.into())), VOID, span))
    }

    /// The names of key and value in the body of `for (const [key, value] of map)`, and what else is in it.
    fn entry(&self, body: Block) -> Option<([Id<Expr>; 2], Block)> {
        let [Stmt { kind: StmtKind::Unpack { bind: Bind::Const, pattern, .. }, .. }, Stmt { kind: StmtKind::Block(body), .. }] = self.ast().stmts[body] else { return None };
        let ExprKind::Array(parts) = self.ast().exprs[pattern].kind else { return None };
        Some((parts.ids().collect::<Vec<_>>().try_into().ok()?, body))
    }

    /// Goes through the entries. The map stays borrowed, so the body cannot change it.
    fn for_entries(&mut self, [key, value]: [Id<Expr>; 2], mut map: E, body: Block, span: Span) -> Res<E> {
        let mut code = Vec::new();
        let before = self.f.known.clone();
        if !map.is_place() {
            // The loop is the only user of this map, and keeps it until it is done.
            map = self.keep(map, Binding::Let, &mut code);
        }
        let [key_at, value_at] = [key, value].map(|part| self.ast().exprs[part].span);
        self.link(value_at, &map);
        let changes = self.is_changed(value_at);
        if self.is_changed(key_at) {
            return err(key_at, "a map finds a value by its key, so the key cannot change; delete it and set another one");
        }
        if changes {
            self.require_mutable(&mut map, true)?;
        }
        let map = self.borrow(map, changes);
        let K::Local(map) = self.keep(map, Binding::Fixed, &mut code).k else { unreachable!() };
        let int = |n| node(K::Int(n), I64, span);
        let first = self.of_map(map, "_next", int(0), span)?;
        let K::Local(at) = self.keep(first, Binding::Let, &mut code).k else { unreachable!() };
        let position = || node(K::Local(at), I64, span);

        let test = self.of_map(map, "_holds", position(), span)?;
        let after = node(K::Bin(BinOp::Add, position().into(), int(1).into()), I64, span);
        let next = self.of_map(map, "_next", after, span)?;
        let step = node(K::Assign(position().into(), next.into()), VOID, span);
        self.f.loops.push(Some(false));
        let mut round = Vec::new();
        let mut entry = self.of_map(map, "_entryAt", position(), span)?;
        if changes {
            self.require_mutable(&mut entry, true)?;
        }
        let entry = self.borrow(entry, changes);
        let K::Local(entry) = self.keep(entry, Binding::Fixed, &mut round).k else { unreachable!() };
        let outer = self.f.visible.len();
        for (i, (name, at)) in [(key, key_at), (value, value_at)].into_iter().enumerate() {
            let whole = self.place_of(entry, at);
            let ty = self.fields(whole.ty)?[i].1;
            let mut part = node(K::Field(whole.into(), i), self.types.head(ty), at);
            if i == 1 && changes {
                part = self.borrow(part, true);
            }
            if let ExprKind::Ident(_) = self.ast().exprs[name].kind {
                round.push(self.binding(Bind::Const, name, part.ty, part, at)?);
                continue;
            }
            let whole = self.bind_name(Bind::Const, Name::new(WHOLE), at, part.ty, part, at)?;
            let K::Let(l, _) = whole.k else { unreachable!("that is a declaration") };
            round.push(whole);
            self.unpack(Bind::Const, name, self.place_of(l, at), &mut round)?;
        }
        self.require_new(outer, outer)?;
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
    fn for_in(&mut self, key: Id<Expr>, object: Id<Expr>, body: Block, span: Span) -> Res<E> {
        if let Expr { kind: ExprKind::Ident(name), span } = self.ast().exprs[object]
            && self.local(name).is_none()
            && let Some(Item::Enum(_)) = self.lookup(name)
        {
            return err(span, format!("`{name}` is an enum, and `for...in` goes through the fields of a struct; an enum cannot list its members yet"));
        }
        let object = self.expr(object, None)?;
        let fields = self.fields(object.ty)?;
        let Some(home) = self.home(object.ty).filter(|_| object.is_place()) else {
            let error: Res<()> = err(object.span, format!("`for...in` needs a variable that is a struct, and this is {}", self.show(object.ty)));
            return self.loop_anyway(error, &[key], body, span);
        };
        let (key, at) = self.declared(key);
        self.f.loops.push(None);
        let mut code = Vec::new();
        for (field, _) in fields.iter() {
            let round = self.require_visible(*field, home, object.span).and_then(|()| self.scoped(|c| {
                let l = c.declare(key, STR, Binding::Const, span);
                c.introduce(l, at);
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
        self.f.loops.pop();
        let ty = if code.iter().any(|round| round.ty == NEVER) { NEVER } else { VOID };
        Ok(node(K::Block(code), ty, span))
    }

    /// The field that a `for...in` is at, if `id` is the variable of that loop.
    fn key(&mut self, id: Id<Expr>) -> Option<Name> {
        let l = self.named(id)?;
        self.f.keys.iter().find(|(key, _)| *key == l).map(|(_, field)| *field)
    }

    /// Counts through the items. The array stays borrowed, so the body cannot resize it.
    fn for_of(&mut self, bind: Bind, name: Id<Expr>, iter: Id<Expr>, body: Block, span: Span) -> Res<E> {
        if let Some(done) = self.for_each(bind, name, iter, body, span)? {
            return Ok(done);
        }
        let mut code = Vec::new();
        let array = self.expr(iter, None)?;
        let array = if bind == Bind::Const && !self.is_changed(span) && self.entry(body).is_none() {
            let at = array.span;
            match self.split_apart(array) {
                Ok(split) => return self.for_parts(split, at, name, body, span),
                Err(array) => array,
            }
        } else {
            array
        };
        let mut array = self.unfixed(array);
        self.forget_changed(span);
        let before = self.f.known.clone();
        if let (T::Struct(MAP, _), Some((names, body))) = (self.types.kind(array.ty), self.entry(body)) {
            return self.for_entries(names, array, body, span);
        }
        let T::Struct(ARRAY, args) = self.types.kind(array.ty).clone() else {
            let instead = if matches!(self.types.kind(array.ty), T::Struct(MAP, _)) { "; write `const [key, value]`" } else { "" };
            let error: Res<()> = err(array.span, format!("cannot loop over {}{instead}", self.show(array.ty)));
            return self.loop_anyway(error, &[name], body, span);
        };
        if self.entry(body).is_some() && self.count_parts(args[0], span).is_err() {
            let error: Res<()> = err(array.span, format!("{} has no keys and values to loop over; its items have no parts", self.show(array.ty)));
            return self.loop_anyway(error, &[name], body, span);
        }
        let changes = bind == Bind::Mut || bind == Bind::Const && self.is_changed(span);
        if changes && self.chooses(&array) {
            // Its parameters would count as only read, and nothing would say that the loop is not done with them.
            self.mistake(array.span, self.changed_choice(&array, "this"))?;
        }
        if !array.is_place() {
            // The loop is the only user of this array, and keeps it until it is done. One of several that have names
            // already stays whose it is, and is only borrowed: `for (const x of first ?? second)`.
            let binding = if self.chooses(&array) { Binding::Const } else { Binding::Let };
            array = self.keep(array, binding, &mut code);
        }
        if bind == Bind::Const {
            self.link(span, &array);
        }
        if changes {
            self.require_mutable(&mut array, true)?;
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
        self.f.loops.push(Some(false));
        let item = node(K::Index(self.place_of(view, span).into(), counter()), args[0], span);
        let item = if changes { self.borrow(item, true) } else { item };
        let binding = match bind {
            Bind::Const => Binding::Const,
            Bind::Let => Binding::Let,
            Bind::Mut => Binding::Fixed,
        };
        let (name, at) = self.declared(name);
        let local = self.declare(name, item.ty, binding, span);
        self.introduce(local, at);
        let item = node(K::Let(local, Some(item.into())), VOID, span);
        let body = self.block(body, span)?;
        self.f.loops.pop();
        self.f.known = before;
        let body = node(K::Block(vec![item, body]), VOID, span);
        code.push(node(K::Loop { cond: test.into(), step: step.into(), body: body.into() }, VOID, span));
        Ok(node(K::Block(code), VOID, span))
    }

    /// The text and the separator if `e` is `text.split(separator)`, of which nobody wants the array.
    fn split_apart(&self, mut e: E) -> Result<[E; 2], E> {
        let K::Call(Callee::Pending(pending), args) = &mut e.k else { return Err(e) };
        let decl = &self.decls[pending.decl];
        if decl.module != 0 || decl.func.name.text() != "split" {
            return Err(e);
        }
        let args: [E; 2] = std::mem::take(args).try_into().ok().expect("`split` takes a separator");
        Ok(args.map(|arg| {
            let span = arg.span;
            if let K::Borrow(text, _) = arg.k { *text } else { node(K::Deref(arg.into()), STR, span) }
        }))
    }

    /// `for (const part of text.split(separator))` as a loop through the text, with parts that borrow from it. If the body
    /// changes the text, or keeps a part, `own` copies that.
    fn for_parts(&mut self, split: [E; 2], at: Span, name: Id<Expr>, body: Block, span: Span) -> Res<E> {
        let mut code = Vec::new();
        let [text, separator] = split.map(|text| {
            let l = self.declare(Name::new(SPLIT), STR, Binding::Const, text.span);
            let span = text.span;
            code.push(node(K::Let(l, Some(text.into())), VOID, span));
            // Copies are known by their place, and one of the text is not one at each use.
            node(K::Local(l), STR, at)
        });
        self.forget_changed(span);
        let before = self.f.known.clone();
        let start = self.call_core("startParts", vec![separator.clone()], at)?;
        let parts = self.keep(start, Binding::Let, &mut code);
        let more = self.call_core("hasPart", vec![text.clone(), parts.clone()], span)?;
        self.f.loops.push(Some(false));
        let mut round = Vec::new();
        let from = node(K::Field(parts.clone().into(), 0), I64, span);
        let from = self.keep(from, Binding::Const, &mut round);
        let to = self.call_core("endPart", vec![text.clone(), separator, parts], span)?;
        let to = self.keep(to, Binding::Const, &mut round);
        let part = self.call_core("cutPart", vec![text, from, to], span)?;
        round.push(self.binding(Bind::Const, name, part.ty, part, span)?);
        round.push(self.block(body, span)?);
        self.f.loops.pop();
        self.f.known = before;
        let round = node(K::Block(round), VOID, span);
        code.push(node(K::Loop { cond: more.into(), step: node(K::Void, VOID, span).into(), body: round.into() }, VOID, span));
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
        self.f.loops.push(Some(false));
        let (cond, yes, no) = match cond {
            Some(cond) => self.test(cond)?,
            None => (node(K::Bool(true), BOOL, span), always.clone(), always.clone()),
        };
        let step = match step {
            Some(step) => {
                // It comes after the body, so it knows what the condition says of all that the body leaves alone.
                self.f.known = yes.clone();
                self.forget_changed(Span { lo: self.ast().exprs[step].span.hi, ..span });
                self.expr(step, None)?
            }
            None => node(K::Void, VOID, span),
        };
        self.f.known = yes;
        let body = self.block(body, span)?;
        let breaks = self.f.loops.pop().flatten().expect("it is a loop");
        self.f.known = if breaks { always } else { no };
        let ty = if matches!(cond.k, K::Bool(true)) && !breaks { NEVER } else { VOID };
        Ok(node(K::Loop { cond: cond.into(), step: step.into(), body: body.into() }, ty, span))
    }

    // ---- what is known about values that can be one of several ----

    /// Checks a condition. Also returns what is known where it holds, and where it does not.
    pub(super) fn test(&mut self, id: Id<Expr>) -> Res<(E, Known, Known)> {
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
        if let ExprKind::Is(value, ty) = kind {
            let mut code = Vec::new();
            let (whole, spot) = self.asked(value, &mut code)?;
            let whole = E { span, ..whole };
            let tag = self.type_tag(whole.ty, self.ast().types[ty]).map(Some);
            let Some(tag) = self.go_on(tag, None)? else {
                return Ok((node(K::Void, NEVER, span), self.f.known.clone(), self.f.known.clone()));
            };
            let of = whole.ty;
            let test = self.has_tag(whole, tag, span)?;
            let (yes, no) = self.split(spot, of, tag);
            let test = if code.is_empty() { test } else { node(K::Seq(code, test.into()), BOOL, span) };
            return Ok((test, yes, no));
        }
        let e = self.value(id, BOOL)?;
        let (mut yes, mut no) = (self.f.known.clone(), self.f.known.clone());
        if let ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne), a, b) = kind
            && self.against_null(a, b).is_some()
        {
            self.note_null(&e, op == BinOp::Eq, &mut yes, &mut no);
        }
        Ok((e, yes, no))
    }

    /// What an `instanceof` looks at: a place that can be followed, or a new local that holds it.
    fn asked(&mut self, id: Id<Expr>, code: &mut Vec<E>) -> Res<(E, Spot)> {
        if self.named(id).is_none() {
            let e = self.expr(id, None)?;
            let e = self.whole_field(e);
            if self.types.is_choice(e.ty) && let Some(spot) = self.spot(&e, true) {
                return Ok((e, spot));
            }
            let K::Local(l) = self.keep(e, Binding::Const, code).k else { unreachable!() };
            return Ok((self.place_of(l, Span::default()), Spot::of(l)));
        }
        let l = self.subject(id, code)?;
        Ok((self.place_of(l, Span::default()), Spot::of(l)))
    }

    /// The local that holds what a `switch` or an `instanceof` looks at. What has no name is kept in a new one.
    fn subject(&mut self, id: Id<Expr>, code: &mut Vec<E>) -> Res<L> {
        if let Some(l) = self.named(id) {
            self.look(id);
            return Ok(l);
        }
        let e = self.expr(id, None)?;
        let K::Local(l) = self.keep(e, Binding::Const, code).k else { unreachable!() };
        Ok(l)
    }

    /// The type of what is not null in a `t`, or behind it if that is a borrow.
    pub(super) fn present(&self, t: Ty) -> Ty {
        let behind = |t| if let T::Ref(target) | T::Mut(target) = *self.types.kind(t) { target } else { t };
        let value = behind(t);
        self.types.nullable(value).map_or(value, behind)
    }

    /// The numbers that `Known` has for what a value of type `t` can be.
    pub(super) fn tags(&self, t: Ty) -> std::ops::Range<usize> {
        let nullable = self.types.nullable(t).is_some();
        let members = match self.types.kind(self.present(t)) {
            T::Union(id, _) => self.unions[*id].0.members.len(),
            T::Enum(id) => self.enums[*id].members.len(),
            T::Bool => 2,
            _ => nullable as usize,
        };
        !nullable as usize..members + 1
    }

    /// The names of what has these numbers in a value of type `t`.
    pub(super) fn tag_names(&mut self, t: Ty, tags: &[usize]) -> Res<Vec<String>> {
        let value = self.present(t);
        let members = if self.types.is_union(value) { self.fields(value)? } else { [].into() };
        let name = |tag: &usize| match (tag, self.types.kind(value)) {
            (0, _) => "null".into(),
            (i, T::Union(..)) => self.show(members[i - 1].1),
            (i, T::Enum(id)) => format!("{}.{}", self.enums[*id].name, self.enums[*id].members[i - 1].0),
            (i, T::Bool) => (*i == 2).to_string(),
            _ => self.show(value),
        };
        Ok(tags.iter().map(name).collect())
    }

    /// The number that `written` has among the types of which a value of type `of` can be.
    pub(super) fn type_tag(&mut self, of: Ty, written: TyExpr) -> Res<usize> {
        let ty = self.ty(written)?;
        let value = self.present(of);
        let i = if self.types.is_union(value) {
            self.fields(value)?.iter().position(|(_, member)| *member == ty)
        } else {
            (value != of && value == ty).then_some(0)
        };
        match i {
            Some(i) => Ok(i + 1),
            None if of == ty => err(written.span, format!("this is always {}", self.show(ty))),
            None => {
                let tags: Vec<_> = self.tags(of).collect();
                let of = if self.types.is_choice(of) { self.tag_names(of, &tags)?.join(" or ") } else { self.show(of) };
                err(written.span, format!("this is never {}, but {of}", self.show(ty)))
            }
        }
    }

    /// Whether the value at `place` is what has the number `tag`.
    pub(super) fn has_tag(&mut self, place: E, tag: usize, span: Span) -> Res<E> {
        let is = |place: E, i| node(K::IsMember(place.into(), i), BOOL, span);
        let (nullable, value) = (self.types.nullable(place.ty).is_some(), self.present(place.ty));
        if !nullable {
            return Ok(is(place, tag - 1));
        }
        let present = is(place.clone(), 0);
        if tag == 0 {
            return Ok(node(K::Un(UnOp::Not, present.into()), BOOL, span));
        }
        if !self.types.is_union(value) {
            return Ok(present);
        }
        let value = self.member(place, 0)?;
        let no = node(K::Bool(false), BOOL, span);
        Ok(node(K::If(present.into(), is(value, tag - 1).into(), no.into()), BOOL, span))
    }

    /// What is known where the value of a place, whose type is `ty`, is what has the number `tag`, and where it is not.
    pub(super) fn split(&self, spot: Spot, ty: Ty, tag: usize) -> (Known, Known) {
        let (mut yes, mut no) = (self.f.known.clone(), self.f.known.clone());
        yes.retain(|(known, _)| *known != spot);
        yes.extend(self.tags(ty).filter(|other| *other != tag).map(|other| (spot, other)));
        no.push((spot, tag));
        (yes, no)
    }

    /// `switch (subject) { ... }`: runs the first `case` that fits, and only that. There has to be one for everything
    /// that a choice, an enum or a `bool` can be, or a `default`.
    fn switch(&mut self, subject: Id<Expr>, arms: List<Arm>, span: Span) -> Res<E> {
        let mut code = Vec::new();
        let arms = &self.ast().arms[arms];
        let mut cases = arms.iter().flat_map(|arm| &arm.cases);
        let l = match self.ast().exprs[subject] {
            // Several values can be looked at together without an array for them.
            Expr { kind: ExprKind::Array(items), span } if cases.clone().any(|case| self.is_tuple(&case.label)) => {
                let both = self.tuple(items, None, span)?;
                let K::Local(l) = self.keep(both, Binding::Const, &mut code).k else { unreachable!() };
                l
            }
            _ => self.subject(subject, &mut code)?,
        };
        let l = self.member_left(l, span, &mut code)?;
        let ty = self.place_of(l, span).ty;
        let (all, before) = (self.tags(ty), self.f.known.clone());
        let looks_inside = cases.any(|case| self.looks_inside(case, ty));
        let mut rows: Vec<Shape> = self.excluded(Spot::of(l)).iter().map(|tag| Shape::Tag(*tag, Shape::Any.into())).collect();
        let (mut ways, mut ends, mut default, mut values) = (Vec::new(), Vec::new(), None, Vec::new());
        let mut texts = Vec::new();
        for arm in arms {
            if arm.cases.is_empty() {
                if default.replace(arm).is_some() {
                    self.mistake(arm.span, "this `switch` already has a `default`")?;
                }
                continue;
            }
            // Whether one of the labels fits, and what is known then.
            let mut fits: Option<(E, Known)> = None;
            let (mut names, mut which) = (Vec::new(), None);
            for (i, case) in arm.cases.iter().enumerate() {
                let mut parts = Vec::new();
                let label = if looks_inside { self.case(l, case, &mut rows, &mut parts) } else { self.label(l, &case.label, &mut values) };
                if let (Ok((test, ..)), Some(Shape::Value(Some(Plain::Text(text)))), true) = (&label, values.get(texts.len()), ty == STR) {
                    texts.push((*text, ways.len(), test.clone()));
                }
                let unknown = (node(K::Void, NEVER, span), self.f.known.clone(), self.f.known.clone());
                let (mut test, yes, no) = self.go_on(label, unknown)?;
                if !parts.is_empty() && i + 1 < arm.cases.len() {
                    let last = node(K::Int(arm.cases.len() as i128 - 1), I64, span);
                    let which = which.get_or_insert_with(|| self.keep(last, Binding::Let, &mut code));
                    test = self.noted(test, which, i);
                }
                names.push(parts);
                fits = Some(match fits {
                    Some((other, known)) => {
                        let always = node(K::Bool(true), BOOL, span);
                        (node(K::If(other.into(), always.into(), test.into()), BOOL, span), both(&known, &yes))
                    }
                    None => (test, yes),
                });
                self.f.known = no;
            }
            let (test, known) = fits.expect("there is a label");
            let shared = self.shared_names(&arm.cases, &names, which.as_ref())?;
            let left = std::mem::replace(&mut self.f.known, known);
            let way = self.arm(arm, &shared, &names[1..], &mut ends)?;
            ways.push((test, way, which.is_some()));
            self.f.known = left;
        }
        let missing = if looks_inside {
            // One with a condition is no `case` for it.
            self.left_out(&rows, ty, &Shape::Any, span)?.map(|value| if value == "_" { "every value".into() } else { format!("every `{value}`") })
        } else {
            let excluded = self.excluded(Spot::of(l));
            let left: Vec<_> = all.clone().filter(|tag| !excluded.contains(tag)).collect();
            if left.is_empty() { None } else { Some(self.tag_names(ty, &left)?.join(" and ")) }
        };
        let covers_all = missing.is_none() && (looks_inside || !all.is_empty());
        // The `default` comes after all others, wherever it is written.
        let mut rest = match default {
            Some(arm) => {
                if covers_all {
                    self.mistake(arm.span, "there is a `case` for everything, so `default` never runs")?;
                }
                self.arm(arm, &[], &[], &mut ends)?
            }
            None if let Some(names) = missing => {
                self.mistake(span, format!("this `switch` has no `case` for {names}, and no `default`"))?;
                node(K::Void, VOID, span)
            }
            // One of them has to fit, so the last needs no test, except to find out which of its cases it is.
            None if covers_all && let Some((test, last, asks)) = ways.pop() => {
                let ty = last.ty;
                if asks { node(K::Block(vec![test, last]), ty, span) } else { last }
            }
            None => {
                ends.push(self.f.known.clone());
                node(K::Void, VOID, span)
            }
        };
        if texts.len() > FEW_TEXTS && texts.len() == arms.iter().map(|arm| arm.cases.len()).sum::<usize>() {
            let found = self.find_text(l, texts, &mut code, span)?;
            for (i, (test, ..)) in ways.iter_mut().enumerate() {
                *test = node(K::Bin(BinOp::Eq, found.clone().into(), node(K::Int(i as i128), I64, span).into()), BOOL, test.span);
            }
        }
        while let Some((test, way, _)) = ways.pop() {
            let ty = if way.ty == NEVER && rest.ty == NEVER { NEVER } else { VOID };
            rest = node(K::If(test.into(), way.into(), rest.into()), ty, span);
        }
        self.f.known = ends.into_iter().reduce(|a, b| both(&a, &b)).unwrap_or(before);
        let ty = rest.ty;
        code.push(rest);
        Ok(node(K::Block(code), ty, span))
    }

    /// If a local is known to be a member that is a choice as well, a `switch` in `span` is about that: it has the same name in
    /// there, unless something gives the whole another value.
    fn member_left(&mut self, l: L, span: Span, code: &mut Vec<E>) -> Res<L> {
        let (name, whole) = (self.f.locals[l].name, self.place_of(l, span).ty);
        if !self.types.is_union(self.present(whole)) || self.changed(span).iter().any(|(_, other)| *other == name) {
            return Ok(l);
        }
        let part = self.known_place(l, None, span)?;
        if part.ty == whole || part.ty == self.present(whole) || self.tags(part.ty).is_empty() {
            return Ok(l);
        }
        let inner = self.declare(name, part.ty, Binding::Const, span);
        code.push(node(K::Let(inner, Some(part.into())), VOID, span));
        Ok(inner)
    }

    /// Which of the `texts` a local is, each with its number and a test for it, or -1. Its length rules out nearly all of them at once, as in Zig's
    /// `StaticStringMap`. Comparing it with one after the other took 61 ns for a word and 57 keywords, and this takes 4.
    fn find_text(&mut self, l: L, texts: Vec<(Name, usize, E)>, code: &mut Vec<E>, span: Span) -> Res<E> {
        let number = |n: i128| node(K::Int(n), I64, span);
        let mut lengths = BTreeMap::<usize, E>::new();
        for (text, way, test) in texts.into_iter().rev() {
            let others = lengths.remove(&text.text().len()).unwrap_or(number(-1));
            lengths.insert(text.text().len(), node(K::If(test.into(), number(way as i128).into(), others.into()), I64, span));
        }
        let length = self.field(self.place_of(l, span), Name::new("length"), span)?;
        let length = self.keep(length, Binding::Const, code);
        let found = lengths.into_iter().rev().fold(number(-1), |others, (long, found)| {
            let fits = node(K::Bin(BinOp::Eq, length.clone().into(), number(long as i128).into()), BOOL, span);
            node(K::If(fits.into(), found.into(), others.into()), I64, span)
        });
        Ok(self.keep(found, Binding::Const, code))
    }

    /// Checks what a `case` runs. If it gets to its end, what is known there is one of the `ends`. The `others` are what the names are
    /// called in the other cases that share this code.
    fn arm(&mut self, arm: &Arm, names: &[(Id<Expr>, E)], others: &[Vec<(Id<Expr>, E)>], ends: &mut Vec<Known>) -> Res<E> {
        let body = if names.is_empty() {
            self.block(arm.body, arm.span)?
        } else {
            self.scoped(|c| {
                let mut code = c.name_parts(names)?;
                others.iter().flatten().for_each(|(name, _)| c.look(*name));
                let body = c.block(arm.body, arm.span)?;
                let ty = body.ty;
                code.push(body);
                Ok(node(K::Block(code), ty, arm.span))
            })?
        };
        if body.ty != NEVER {
            ends.push(self.f.known.clone());
        }
        Ok(body)
    }

    /// Whether the value of a local fits a label, and what is known where it does and where it does not. `values` are the
    /// numbers and texts that have a `case` already.
    fn label(&mut self, l: L, label: &Label, values: &mut Vec<Shape>) -> Res<(E, Known, Known)> {
        let at = match label {
            Label::Value(id) => self.ast().exprs[*id].span,
            Label::Type(written) => written.span,
            _ => unreachable!("only a pattern"),
        };
        let place = self.known_place(l, None, at)?;
        let (shape, test, span) = self.simple(self.place_of(l, at), place, label)?;
        let Shape::Tag(tag, _) = shape else {
            if values.contains(&shape) {
                self.mistake(span, "there is already a `case` for this, so this one never runs")?;
            }
            values.extend(matches!(shape, Shape::Value(Some(_))).then_some(shape));
            return Ok((test, self.f.known.clone(), self.f.known.clone()));
        };
        if self.excluded(Spot::of(l)).contains(&tag) {
            self.mistake(span, "this cannot be the case any more, so it never runs")?;
        }
        let (yes, no) = self.split(Spot::of(l), self.place_of(l, at).ty, tag);
        Ok((test, yes, no))
    }

    /// Whether the value at `whole` fits a label that does not look into it, and what that asks of it. `place` is the part of it that it is known to be.
    pub(super) fn simple(&mut self, whole: E, place: E, label: &Label) -> Res<(Shape, E, Span)> {
        let tagged = |tag| Shape::Tag(tag, Shape::Any.into());
        Ok(match (self.label_type(label), *label) {
            (Some(written), _) | (None, Label::Type(written)) => {
                let tag = self.type_tag(whole.ty, written)?;
                (tagged(tag), self.has_tag(E { span: written.span, ..whole }, tag, written.span)?, written.span)
            }
            (None, Label::Value(id)) => {
                let Expr { kind, span } = self.ast().exprs[id];
                match kind {
                    ExprKind::Null if self.types.nullable(whole.ty).is_none() => {
                        return err(span, format!("{} is never null", self.show(whole.ty)));
                    }
                    ExprKind::Null => (tagged(0), self.has_tag(whole, 0, span)?, span),
                    // In many languages this says "one of these". Here it is one number, as in JavaScript.
                    ExprKind::Binary(BinOp::Or, a, b) if self.is_alternatives(a) && self.is_literal(b) => {
                        let mut labels = Vec::new();
                        self.alternatives(id, &mut labels);
                        return err(span, format!("`|` puts the bits of these numbers together, so this is one number; for any of them, write `{}`", labels.join(" ")));
                    }
                    _ => {
                        let value = self.expr(id, Some(place.ty))?;
                        (self.shape_of(&value), self.operate(BinOp::Eq, place, value, span)?, span)
                    }
                }
            }
            _ => unreachable!("only a pattern"),
        })
    }

    /// What a `case` with this value asks for.
    pub(super) fn shape_of(&self, value: &E) -> Shape {
        let tagged = |tag| Shape::Tag(tag, Shape::Any.into());
        match value.k {
            K::Int(i) if matches!(self.types.kind(value.ty), T::Enum(_)) => tagged(i as usize + 1),
            K::Bool(b) => tagged(b as usize + 1),
            K::Int(n) => Shape::Value(Some(Plain::Int(n))),
            K::Float(n) => Shape::Value(Some(Plain::Float(n))),
            K::Str(text) => Shape::Value(Some(Plain::Text(text))),
            _ => Shape::Value(None),
        }
    }

    /// Whether a label is a list of what to ask of the parts of a tuple.
    pub(super) fn is_tuple(&self, label: &Label) -> bool {
        matches!(label, Label::Tuple(..)) || matches!(label, Label::Value(id) if matches!(self.ast().exprs[*id].kind, ExprKind::Array(_)))
    }

    /// The type that a label names, if it does.
    pub(super) fn label_type(&mut self, label: &Label) -> Option<TyExpr> {
        let Label::Value(id) = *label else { return None };
        let Expr { kind: ExprKind::Ident(name), span } = self.ast().exprs[id] else { return None };
        let declared = matches!(self.lookup(name), Some(Item::Struct(_) | Item::Union(_) | Item::Enum(_)));
        let is_type = declared || self.named.contains_key(&name) || self.targs.iter().any(|(param, _)| *param == name);
        (is_type && self.local(name).is_none()).then_some(TyExpr { kind: TyKind::Name(name, List::default()), span })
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
    fn changed(&self, span: Span) -> &[(u32, Name)] {
        let changed = &self.ast().changed;
        let from = changed.partition_point(|(end, _)| *end <= span.lo);
        let to = changed.partition_point(|(end, _)| *end <= span.hi);
        &changed[from..to]
    }

    /// Whether a local is still not what has the number `tag` after what is in `span` ran, however often.
    pub(super) fn lasts(&self, local: Local, tag: usize, span: Span) -> bool {
        // The call of a method does not show that it replaces its `this`. Only the methods of a union cannot do that.
        let shown = tag == 0 || self.types.is_union(self.present(local.ty));
        shown && self.changed(span).iter().all(|(_, name)| *name != local.name)
    }

    /// Forgets what is known about locals that something within `span` changes. For a field, that is the local it is in.
    pub(super) fn forget_changed(&mut self, span: Span) {
        let mut known = std::mem::take(&mut self.f.known);
        known.retain(|(spot, tag)| match spot.root {
            Root::Local(l) if spot.is_field() => self.lasts(self.f.locals[l], 0, span),
            Root::Local(l) => self.lasts(self.f.locals[l], *tag, span),
            Root::Table(_) => true,
        });
        self.f.known = known;
    }

    /// Leaves what is known where two ways meet: one of type `a`, at the end of which `known` held, and one of
    /// type `b`, which was just checked.
    pub(super) fn meet(&mut self, a: Ty, known: Known, b: Ty) {
        if b == NEVER {
            self.f.known = known;
        } else if a != NEVER {
            self.f.known.retain(|fact| known.contains(fact));
        }
    }

    /// Whether `e` was just made a `T | null` from a value that is not null.
    fn is_present(&self, e: &E) -> bool {
        matches!(e.k, K::Choice(..)) && self.types.nullable(e.ty).is_some()
    }

    /// The value in a choice that is known to be its member `i`.
    pub(super) fn member(&mut self, choice: E, i: usize) -> Res<E> {
        let (ty, span) = (self.fields(choice.ty)?[i].1, choice.span);
        let ty = self.types.head(ty);
        let value = node(K::Member(choice.into(), i), ty, span);
        Ok(match *self.types.kind(ty) {
            T::Ref(target) | T::Mut(target) => node(K::Deref(value.into()), target, span),
            _ => value,
        })
    }

    /// The place a local names, or the part of it that its value is known to be, unless the context wants the whole.
    pub(super) fn known_place(&mut self, l: L, hint: Option<Ty>, span: Span) -> Res<E> {
        self.part_known(self.place_of(l, span), &self.excluded(Spot::of(l)), hint)
    }

    // ---- expressions ----

    /// A returned value. For a function that returns a borrow, borrows the place given.
    fn returned(&mut self, id: Id<Expr>, ret: Ty) -> Res<E> {
        self.lent_value(id, ret, self.f.lends.is_some())
    }

    /// A value of type `want`. If that is a borrow, borrows the place given, for changing it if `changes`.
    fn lent_value(&mut self, id: Id<Expr>, ret: Ty, changes: bool) -> Res<E> {
        let borrowed = |c: &Self, t| if let T::Ref(inner) | T::Mut(inner) = *c.types.kind(t) { Some(inner) } else { None };
        if let Some(inner) = borrowed(self, ret) {
            let e = self.value(id, inner)?;
            return self.lend_place(e, changes);
        }
        if let Some(inner) = self.types.nullable(ret).and_then(|t| borrowed(self, t)) {
            let mut e = self.expr(id, Some(inner))?;
            if self.types.is_borrow(e.ty) && changes {
                self.lend_out(&mut e)?;
            }
            if e.ty == NULL || e.ty == NEVER || self.types.is_borrow(e.ty) {
                return self.coerce(e, ret);
            }
            let e = self.coerce(e, inner)?;
            let e = self.lend_place(e, changes)?;
            return self.coerce(e, ret);
        }
        self.value(id, ret)
    }

    fn lend_place(&mut self, mut e: E, changes: bool) -> Res<E> {
        if changes {
            self.require_each_mutable(&mut e)?;
        }
        Ok(self.borrow(e, changes))
    }

    /// Like `require_mutable`, for every value that `e` chooses from.
    fn require_each_mutable(&mut self, e: &mut E) -> Res<()> {
        match &mut e.k {
            K::If(_, a, b) => {
                self.require_each_mutable(a)?;
                self.require_each_mutable(b)
            }
            K::Seq(_, result) if !result.is_place() => self.require_each_mutable(result),
            _ if e.ty == NEVER => Ok(()),
            _ => self.require_mutable(e, true),
        }
    }

    // ---- changing what a function returned ----

    /// Turns `e`, a borrow that a function returned or `null`, into one through which the value can be changed.
    ///
    /// `const player = players.get("Ann")` only looks at a value. If the program changes something in it, the call becomes
    /// one of another version of `get`. That is checked as if it said `mut` for `this`, and so is what is passed to it. So
    /// a constant cannot be changed this way, and the map counts as changed as long as the variable is used.
    fn lend_out(&mut self, e: &mut E) -> Res<()> {
        match &mut e.k {
            K::Call(Callee::Pending(pending), args) => {
                let Pending { decl, targs } = &mut **pending;
                for targ in targs.iter_mut() {
                    *targ = self.types.resolve(*targ);
                }
                let ret = self.types.resolve(e.ty);
                let (ret, part) = self.lent(ret);
                if self.types.has_vars(part) {
                    return err(e.span, "cannot tell what this is yet, so it cannot be changed here");
                }
                for (arg, param) in args.iter_mut().zip(&self.decls[*decl].func.params) {
                    let T::Ref(of) = *self.types.kind(arg.ty) else { continue };
                    let of = self.types.resolve(of);
                    if param.mode != Mode::Borrow || !self.lends_from(of, part)? {
                        continue;
                    }
                    let K::Borrow(place, _) = std::mem::replace(&mut arg.k, K::Void) else { unreachable!("arguments are borrowed where they are passed") };
                    let mut place = *place;
                    // What was made for this call is nobody else's.
                    if place.is_place() || self.chooses(&place) {
                        self.require_mutable(&mut place, true)?;
                    }
                    *arg = self.borrow(place, true);
                }
                *decl = self.lending(*decl);
                e.ty = ret;
            }
            K::Check(value, ..) | K::Choice(_, value) | K::Seq(_, value) => {
                self.lend_out(value)?;
                e.ty = self.lent(e.ty).0;
            }
            K::If(_, a, b) => {
                self.lend_out(a)?;
                self.lend_out(b)?;
                e.ty = self.lent(e.ty).0;
            }
            // The value of an entry in a loop over a map.
            K::Borrow(_, true) => {}
            // `null`, or something that never has a value.
            K::Null => e.ty = self.lent(e.ty).0,
            _ if e.ty == NEVER => {}
            K::Local(l) if self.may_imply(*l) => {}
            _ => return err(e.span, "cannot change a borrowed value"),
        }
        Ok(())
    }

    /// The version of a function for callers that change what it returns.
    fn lending(&mut self, decl: usize) -> usize {
        if let Some(id) = self.lending.get(&decl) {
            return *id;
        }
        self.decls.push(Decl { lends: true, ..self.decls[decl] });
        self.lending.insert(decl, self.decls.len() - 1);
        self.decls.len() - 1
    }

    /// The type that a function returns if its caller changes what it returns a borrow of, instead of `ret`. Also returns
    /// what is borrowed.
    pub(super) fn lent(&mut self, ret: Ty) -> (Ty, Ty) {
        match *self.types.kind(ret) {
            T::Ref(part) | T::Mut(part) => (self.types.add(T::Mut(part)), part),
            T::Option(inner) => {
                let (inner, part) = self.lent(inner);
                (self.types.option(inner), part)
            }
            _ => (ret, ret),
        }
    }

    /// Whether what a function returns can be a part of a parameter that it only borrows. That only depends on their types:
    /// `map.get(key)` returns no part of `key`.
    pub(super) fn lends_from(&mut self, param: Ty, part: Ty) -> Res<bool> {
        if !self.may_change(param) || matches!(self.types.kind(param), T::Closure(..)) {
            return Ok(false);
        }
        let (mut found, mut next) = (vec![param], 0);
        while let Some(&t) = found.get(next) {
            if t == part {
                return Ok(true);
            }
            next += 1;
            let fields = self.fields(t)?;
            for inner in fields.iter().map(|(_, field)| field).chain(self.types.kind(t).parts()) {
                if !found.contains(inner) {
                    found.push(*inner);
                }
            }
            if found.len() > MAX_LEAVES {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn value(&mut self, id: Id<Expr>, want: Ty) -> Res<E> {
        let e = self.expr(id, Some(want))?;
        self.coerce(e, want)
    }

    /// A `case` of its own for each of the numbers with `|` between them. From what was read and not from the file,
    /// which an editor may have changed since.
    fn alternatives(&self, id: Id<Expr>, labels: &mut Vec<String>) {
        match self.ast().exprs[id].kind {
            ExprKind::Binary(BinOp::Or, a, b) => {
                self.alternatives(a, labels);
                self.alternatives(b, labels);
            }
            _ => labels.push(format!("case {}:", self.as_written(id))),
        }
    }

    fn as_written(&self, id: Id<Expr>) -> String {
        match self.ast().exprs[id].kind {
            ExprKind::Int(n) => n.to_string(),
            ExprKind::Float(n) => format!("{n:?}"),
            ExprKind::Unary(op, a) => format!("{}{}", match op { UnOp::Neg => "-", UnOp::Not => "!", UnOp::BitNot => "~" }, self.as_written(a)),
            _ => unreachable!("only literals are asked for"),
        }
    }

    /// Whether this is a number, or numbers with `|` between them.
    fn is_alternatives(&self, id: Id<Expr>) -> bool {
        match self.ast().exprs[id].kind {
            ExprKind::Binary(BinOp::Or, a, b) => self.is_alternatives(a) && self.is_literal(b),
            _ => self.is_literal(id),
        }
    }

    fn is_literal(&self, id: Id<Expr>) -> bool {
        match self.ast().exprs[id].kind {
            ExprKind::Int(_) | ExprKind::Float(_) => true,
            ExprKind::Unary(_, a) => self.is_literal(a),
            _ => false,
        }
    }

    /// Checks two expressions, letting a literal on either side take the type of the other. If a union is wanted, they can
    /// be different members of it. `known` is what is known in `b`, if that is not simply what is known after `a`.
    fn pair(&mut self, a: Id<Expr>, b: Id<Expr>, hint: Option<Ty>, known: Option<Known>) -> Res<(E, E)> {
        // What a text of one byte becomes cannot be seen from another one.
        let decides = hint.is_some_and(|t| self.types.is_union(self.types.payload(t)) || self.types.head(t) == U8);
        let like = |other| if decides || other == NULL { hint } else { Some(other) };
        if self.is_literal(a) && !self.is_literal(b) {
            self.f.known = known.unwrap_or_else(|| self.f.known.clone());
            let b = self.expr(b, hint)?;
            return Ok((self.expr(a, like(b.ty))?, b));
        }
        let a = self.expr(a, hint)?;
        self.f.known = known.unwrap_or_else(|| self.f.known.clone());
        let b = self.expr(b, like(a.ty))?;
        Ok((a, b))
    }

    /// `a ?? b`: the value of `a`, or `b` where that is null.
    fn coalesce(&mut self, a: Id<Expr>, b: Id<Expr>, hint: Option<Ty>, span: Span) -> Res<E> {
        let a = self.expr(a, None)?;
        // It can be known already, but asking again is no mistake.
        let mut a = if self.types.nullable(a.ty).is_none() { self.whole_field(a) } else { a };
        if self.is_changed(a.span) && self.types.is_borrow(a.ty) {
            self.lend_out(&mut a)?;
        }
        if self.types.nullable(a.ty).is_none() {
            return err(a.span, format!("{} is never null", self.show(a.ty)));
        }
        let mut code = Vec::new();
        let K::Local(l) = self.keep(a, Binding::Const, &mut code).k else { unreachable!() };
        let present = node(K::IsMember(self.place_of(l, span).into(), 0), BOOL, span);
        let value = self.member(self.place_of(l, span), 0)?;
        let before = self.f.known.clone();
        let empty = matches!(self.ast().exprs[b].kind, ExprKind::Array(items) if items.ids().next().is_none());
        let b = self.expr(b, hint.or(Some(value.ty)))?;
        self.f.known = before;
        self.forget_changed(span);

        let (value, mut b) = self.join_as(value, b, hint)?;
        let ty = value.ty;
        // The left side is borrowed, so the result is. An empty array needs no memory: the program has one for good, as
        // it has its texts, and that can be borrowed like the other side.
        if empty && self.types.borrows(self.f.locals[l].ty) && !self.types.has_vars(ty) {
            b = self.in_table(node(K::Items(Vec::new()), ty, span));
        }
        Ok(node(K::Seq(code, node(K::If(present.into(), value.into(), b.into()), ty, span).into()), ty, span))
    }

    /// Puts a value that is always the same in a table without a name.
    pub(super) fn in_table(&mut self, value: E) -> E {
        let (ty, span) = (value.ty, value.span);
        self.tables.push(value);
        let borrow = self.types.add(T::Ref(ty));
        node(K::Deref(node(K::Table(self.tables.len() - 1), borrow, span).into()), ty, span)
    }

    /// Appends `b` to the text of `a`. A longer chain keeps appending to the same string.
    pub(super) fn concat(&mut self, a: E, b: E, span: Span) -> Res<E> {
        if let (K::Str(a), K::Str(b)) = (&a.k, &b.k) {
            return Ok(node(K::Str(Name::new((a.text().to_string() + b.text()).leak())), STR, span));
        }
        let (mut code, text) = match a.k {
            // Anything else that ends in a variable, such as `[1, 2]`, is a value to append.
            K::Seq(code, text) if a.ty == STR && matches!(text.k, K::Local(_)) => (code, *text),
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

    /// The values of some expressions, one after the other.
    pub(super) fn exprs(&mut self, ids: impl IntoIterator<Item = Id<Expr>>) -> Res<Vec<E>> { ids.into_iter().map(|id| self.expr(id, None)).collect() }

    /// Makes a text of the parts of a template.
    fn template(&mut self, parts: Vec<E>, span: Span) -> Res<E> {
        let mut text = node(K::Str(Name::new("")), STR, span);
        let mut parts = parts.into_iter();
        while let Some(part) = parts.next() {
            // Constants become one text while compiling, so memory is only needed from the first other part on.
            if let (K::Str(_), false) = (&text.k, matches!(part.k, K::Str(_))) {
                text = self.with_room(text, parts.as_slice(), span)?;
            }
            text = self.concat(text, part, span)?;
        }
        Ok(text)
    }

    /// Whether the library writes a part of a template itself. That can neither fail nor do anything else.
    pub(super) fn is_plain_part(&mut self, part: &E) -> bool {
        matches!(self.types.kind(part.ty), T::Bool | T::Int { .. } | T::Float(_)) || part.ty == STR || self.types.is_int_var(part.ty)
    }

    /// What `value` is put together from, if it certainly is a text: the parts of a template, or of `"a" + b`.
    pub(super) fn text_parts(&self, value: Id<Expr>) -> Option<Vec<Id<Expr>>> {
        match self.ast().exprs[value].kind {
            ExprKind::Str(_) => Some(vec![value]),
            ExprKind::Template(parts) => Some(parts.ids().collect()),
            ExprKind::Binary(BinOp::Add, a, b) => {
                let mut parts = self.text_parts(a)?;
                parts.extend(self.text_parts(b).unwrap_or(vec![b]));
                Some(parts)
            }
            _ => None,
        }
    }

    /// What `value` adds behind `place`, if it is `place + a + b` or `\`${place}${a}${b}\``. With `(place ?? "") + a`, also the
    /// text to start with where there is none.
    #[allow(clippy::type_complexity)]
    fn added_parts(&self, place: Id<Expr>, value: Id<Expr>) -> Option<(Vec<Id<Expr>>, Option<Id<Expr>>)> {
        let (first, more) = match self.ast().exprs[value].kind {
            ExprKind::Binary(BinOp::Add, a, b) => (a, self.text_parts(b).unwrap_or(vec![b])),
            ExprKind::Template(parts) => {
                let mut parts = parts.ids();
                (parts.next()?, parts.collect())
            }
            _ => return None,
        };
        let (mut parts, start) = match self.ast().exprs[first].kind {
            _ if self.same_path(place, first) => (Vec::new(), None),
            ExprKind::Logic(Logic::Coalesce, first, start) if self.same_path(place, first) && matches!(self.ast().exprs[start].kind, ExprKind::Str(_)) => (Vec::new(), Some(start)),
            _ => self.added_parts(place, first)?,
        };
        parts.extend(more);
        Some((parts, start))
    }

    /// Whether both are the same variable, or the same field or item of one, if nothing changes in between.
    pub(super) fn same_path(&self, a: Id<Expr>, b: Id<Expr>) -> bool {
        match (self.ast().exprs[a].kind, self.ast().exprs[b].kind) {
            (ExprKind::Ident(a), ExprKind::Ident(b)) => a == b,
            (ExprKind::Int(a), ExprKind::Int(b)) => a == b,
            (ExprKind::This, ExprKind::This) => true,
            (ExprKind::Member(a, name), ExprKind::Member(b, other)) => name == other && self.same_path(a, b),
            (ExprKind::Index(a, i), ExprKind::Index(b, j)) => self.same_path(a, b) && self.same_path(i, j),
            // As in `lines[lines.length - 1]`.
            (ExprKind::Binary(op, a, b), ExprKind::Binary(other, c, d)) => op == other && self.same_path(a, c) && self.same_path(b, d),
            _ => false,
        }
    }

    /// `text = text + a`. Copying all of `text` each time would take the square of the time in a loop.
    ///
    /// The text is borrowed until the parts have their values. If one of them changes it, the borrow has to become a copy, and
    /// with that known, the next attempt makes a new text after all. If the text can be `null`, it is `start` then.
    fn append_to_itself(&mut self, mut text: E, parts: Vec<Id<Expr>>, start: Option<Id<Expr>>, span: Span) -> Res<E> {
        self.require_mutable(&mut text, false)?;
        let mut code = Vec::new();
        self.settle(&mut text, &mut code);
        let mut before = vec![self.keep(text.clone(), Binding::Const, &mut code)];
        let whole = text.clone();
        if let Some(start) = start {
            let start = self.value(start, text.ty)?;
            let present = node(K::IsMember(text.clone().into(), 0), BOOL, span);
            let begin = node(K::Assign(text.clone().into(), start.into()), VOID, span);
            before.push(node(K::If(present.into(), node(K::Void, VOID, span).into(), begin.into()), VOID, span));
            text = self.member(text, 0)?;
        }
        code.push(self.append_parts(text, parts, before, span)?);
        if start.is_some() {
            self.forget(&whole);
            let spot = self.spot(&whole, true);
            self.f.known.extend(spot.map(|spot| (spot, 0)));
        }
        Ok(node(K::Seq(code, node(K::Void, VOID, span).into()), VOID, span))
    }

    /// Looks up now which items `place` goes through, so that it stays the same place.
    pub(super) fn settle(&mut self, place: &mut E, code: &mut Vec<E>) {
        match &mut place.k {
            K::Index(array, at) => {
                self.settle(array, code);
                if !matches!(at.k, K::Int(_)) {
                    let span = at.span;
                    let number = std::mem::replace(&mut **at, node(K::Void, VOID, span));
                    **at = self.keep(number, Binding::Const, code);
                }
            }
            K::Field(whole, _) | K::Member(whole, _) | K::Deref(whole) => self.settle(whole, code),
            _ => {}
        }
    }

    /// `text += \`...\`` or `text.push(\`...\`)`. Once all parts have their values, they can go right behind the text, and nobody
    /// can tell that from making another text of them first. A part that is borrowed from `text` becomes a copy. `before` runs
    /// then, before anything is added.
    pub(super) fn append_parts(&mut self, text: E, parts: Vec<Id<Expr>>, before: Vec<E>, span: Span) -> Res<E> {
        let mut parts = self.exprs(parts)?;
        if !parts.iter().all(|part| self.is_plain_part(part)) {
            parts = vec![self.template(parts, span)?];
        }
        let mut joined: Vec<E> = Vec::new();
        for part in parts {
            match (joined.last_mut().map(|last| &mut last.k), &part.k) {
                (Some(K::Str(a)), K::Str(b)) => *a = Name::new((a.text().to_string() + b.text()).leak()),
                _ => joined.push(part),
            }
        }
        let (mut code, mut writes) = (Vec::new(), before);
        let text = if is_path(&text) {
            text
        } else {
            let borrow = self.borrow(text, true);
            let K::Local(l) = self.keep(borrow, Binding::Fixed, &mut writes).k else { unreachable!() };
            self.place_of(l, span)
        };
        // Otherwise a new text would grow with nearly every part.
        if joined.len() > 1 && let Some(room) = room_for(0, 0, &joined) {
            writes.push(self.call_core("expectMore", vec![text.clone(), node(K::Int(room), I64, span)], span)?);
        }
        for part in joined {
            let part = if let K::Str(_) = part.k { part } else { self.keep(part, Binding::Const, &mut code) };
            writes.push(self.call_method(part, "format", vec![text.clone()], span)?);
        }
        code.extend(writes);
        Ok(node(K::Seq(code, node(K::Void, VOID, span).into()), VOID, span))
    }

    /// What a template starts with, before a part that is no constant and the `rest`. If its fixed parts alone are too long to
    /// be stored in place, it gets memory for all of it at once. It would otherwise get as much as the first part needs, and
    /// then twice that.
    fn with_room(&mut self, start: E, rest: &[E], span: Span) -> Res<E> {
        let K::Str(first) = start.k else { unreachable!("only a constant has no memory yet") };
        let Some(room) = room_for(first.text().len(), 1, rest) else { return Ok(start) };
        let mut code = Vec::new();
        let room = node(K::Int(room), I64, span);
        let made = self.call_core("textWithRoom", vec![room], span)?;
        let text = self.keep(made, Binding::Let, &mut code);
        if !first.text().is_empty() {
            self.append(&text, start, &mut code)?;
        }
        Ok(node(K::Seq(code, text.into()), STR, span))
    }

    fn append(&mut self, text: &E, part: E, code: &mut Vec<E>) -> Res<()> {
        let K::Local(l) = text.k else { unreachable!("text is built in a local") };
        let span = part.span;
        code.push(self.call_method(part, "format", vec![node(K::Local(l), STR, span)], span)?);
        Ok(())
    }

    /// What an array of a fixed length contains if nothing else is given.
    fn zeros(&mut self, ty: Ty, span: Span) -> Res<E> {
        let mut item = ty;
        while let T::Fixed(inner, _) = *self.types.kind(item) {
            item = inner;
        }
        if !matches!(self.types.kind(item), T::Bool | T::Int { .. } | T::Float(_)) {
            return err(span, format!("only numbers and `bool` start as 0 and `false`; give the items of this {}", self.show(ty)));
        }
        Ok(node(K::Items(Vec::new()), ty, span))
    }

    /// A borrow of an array of a fixed length stands in for one of an array, so that has all the methods.
    pub(super) fn unfixed(&mut self, e: E) -> E {
        let T::Fixed(item, length) = *self.types.kind(e.ty) else { return e };
        let (ty, span) = (self.types.array(item), e.span);
        let view = K::View(self.borrow(e, false).into(), node(K::Int(length as i128), I64, span).into());
        node(K::Deref(node(view, self.types.add(T::Ref(ty)), span).into()), ty, span)
    }

    /// `[a, b]`: an array with just enough room, filled one by one, or one of a fixed length, written in place.
    fn array(&mut self, items: List<Expr>, hint: Option<Ty>, span: Span) -> Res<E> {
        if let Some(ty) = hint
            && let T::Struct(TUPLE, _) = self.types.kind(ty)
        {
            return self.tuple(items, hint, span);
        }
        if let Some(ty) = hint
            && let T::Fixed(item, length) = *self.types.kind(ty)
        {
            let values = items.ids().map(|id| self.value(id, item)).collect::<Res<Vec<_>>>()?;
            if values.len() as u64 != length {
                return err(span, format!("expected {length} items for {}, found {}", self.show(ty), values.len()));
            }
            return Ok(node(K::Items(values), ty, span));
        }
        let mut item = match hint.map(|t| self.types.kind(t).clone()) {
            Some(T::Struct(ARRAY, args)) => args[0],
            _ => self.types.var(false),
        };
        let mut values = Vec::new();
        for id in items.ids() {
            let value = self.expr(id, Some(item))?;
            let settles = value.ty != NULL && !self.types.is_int_var(value.ty) && !self.types.borrows(value.ty);
            if values.is_empty() && self.types.has_vars(item) && settles {
                item = value.ty;
            }
            values.push(self.coerce(value, item).map_err(|mut e| {
                if hint.is_none() && values.len() == 1 {
                    e.msg += "; an array has items of one type, and a tuple needs its type, as in `[1, \"a\"] as [i64, string]`";
                }
                e
            })?);
        }
        let ty = self.types.array(item);
        if self.f.constant || values.is_empty() {
            return Ok(node(K::Items(values), ty, span));
        }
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
        let mut e = if self.question.is_some() { self.expr_anyway(id, hint) } else { self.expr_kind(id, hint)? };
        // Look through solved variables here, so that types can simply be compared elsewhere.
        e.ty = self.types.head(e.ty);
        Ok(e)
    }

    pub(super) fn expr_kind(&mut self, id: Id<Expr>, hint: Option<Ty>) -> Res<E> {
        let Expr { kind, span } = self.ast().exprs[id];
        // Where `T | null` is wanted, a new value is a `T`.
        let part = hint.map(|t| self.types.payload(t));
        let number = |c: &mut Self| {
            let wanted = c.only(part, |types, t| types.is_int(t) || types.is_float(t))?;
            // One that is not known yet is not that of the operands: `f(1 + "x")` passes a text.
            (!matches!(c.types.kind(wanted), T::Var(_)) || c.types.is_int_var(wanted)).then_some(wanted)
        };
        Ok(match kind {
            ExprKind::Int(n) => match number(self) {
                Some(t) if self.types.is_float(t) => node(K::Float(n as f64), t, span),
                _ => {
                    let ty = self.types.var(true);
                    node(K::Int(n as i128), ty, span)
                }
            },
            ExprKind::Float(n) => {
                let ty = number(self).filter(|t| self.types.is_float(*t)).unwrap_or(F64);
                node(K::Float(n), ty, span)
            }
            ExprKind::Bool(b) => node(K::Bool(b), BOOL, span),
            ExprKind::Null => node(K::Null, NULL, span),
            ExprKind::Str(text) => node(K::Str(text), STR, span),
            ExprKind::Bytes(bytes) => {
                let ty = self.types.array(U8);
                let value = node(K::Bytes(bytes), ty, span);
                if self.f.constant { value } else { self.in_table(value) }
            }
            ExprKind::Template(parts) => {
                let parts = self.exprs(parts.ids())?;
                self.template(parts, span)?
            }
            ExprKind::Array(items) => {
                let part = self.only(part, |types, t| matches!(types.kind(t), T::Struct(ARRAY | TUPLE, _)));
                self.array(items, part, span)?
            }
            ExprKind::Ident(_) if let Some(field) = self.key(id) => node(K::Str(field), STR, span),
            ExprKind::Ident(_) | ExprKind::This => match (self.named(id), kind) {
                (Some(l), _) => {
                    self.require_no_group(l, span)?;
                    let place = self.known_place(l, hint, span)?;
                    match self.only(part, |types, t| matches!(types.kind(t), T::Function(..))) {
                        Some(want) if let (T::Closure(..), T::Function(..)) = (self.types.kind(place.ty), self.types.kind(want)) => self.keep_named(place, want)?,
                        _ => place,
                    }
                }
                (None, ExprKind::Ident(name)) if let Some(Item::Const(constant)) = self.lookup(name) => {
                    self.use_constant(constant, span)?
                }
                // Checked for its own sake. A call gives its place instead.
                (None, ExprKind::Ident(name)) if name.text() == CALLER => node(K::Str(Name::new("")), STR, span),
                (None, ExprKind::Ident(_)) if self.is_function(id) => self.kept_function(id, part)?,
                (None, ExprKind::Ident(name)) => self.use_undeclared(name, span)?,
                _ => return err(span, "`this` exists only inside methods"),
            },
            ExprKind::Missing => return err(span, "expected an expression"),
            ExprKind::Member(base, name) if let Some(id) = self.enum_name(base) => {
                let declared = self.enums[id];
                let Some(i) = declared.members.iter().position(|(member, _)| *member == name) else {
                    return err(span, format!("{} has no member `{name}`", declared.name));
                };
                let ty = self.types.add(T::Enum(id));
                node(K::Int(i as _), ty, span)
            }
            ExprKind::Member(base, name) => {
                let mut base = self.expr(base, None)?;
                if name.text() == "length" {
                    base = match self.split_apart(base) {
                        Ok(split) => return self.call_core("countParts", split.into(), span),
                        Err(base) => base,
                    };
                }
                let field = self.field(base, name, span)?;
                self.known_field(field, hint)?
            }
            ExprKind::Index(base, i) if let Some(field) = self.key(i) => {
                self.look(i);
                let base = self.expr(base, None)?;
                let field = self.field(base, field, span)?;
                self.known_field(field, hint)?
            }
            ExprKind::Index(base, i) => {
                let (base, i) = (self.expr(base, None)?, self.value(i, I64)?);
                let base = match self.split_apart(base) {
                    Ok([text, separator]) => {
                        self.parts.push(span);
                        return self.call_core("partAt", vec![text, separator, i], span);
                    }
                    Err(base) => base,
                };
                self.require_one(&base)?;
                let item = match self.types.kind(base.ty) {
                    T::Struct(ARRAY, args) => args[0],
                    T::Struct(TUPLE, parts) => match i.k {
                        K::Int(at) if (0..parts.len() as i128).contains(&at) => {
                            let part = self.part_of(base, at as usize, span)?;
                            return self.known_field(part, hint);
                        }
                        K::Int(at) => return err(i.span, format!("there is no part {at} in {}, which starts with part 0", self.show(base.ty))),
                        _ => return err(i.span, "which part of a tuple this is has to be written as a number, since each has its own type; for others, use an array"),
                    },
                    T::Fixed(_, length) if let K::Int(at) = i.k && !(0..*length as i128).contains(&at) => {
                        return err(i.span, format!("there is no item {at} in {}, which starts with item 0", self.show(base.ty)));
                    }
                    T::Fixed(item, _) => *item,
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
            ExprKind::Unary(UnOp::Not, _) | ExprKind::Logic(..) | ExprKind::Is(..) => {
                let (e, yes, no) = self.test(id)?;
                self.f.known = both(&yes, &no);
                e
            }
            ExprKind::Unary(op, a) => {
                let number = number(self);
                self.unary(op, a, number, span)?
            }
            ExprKind::Binary(op, a, b) => {
                let number = number(self);
                let e = self.binary(op, a, b, number, span)?;
                if let (NEVER, Some(wanted)) = (e.ty, part) {
                    self.types.unify(wanted, NEVER);
                }
                e
            }
            ExprKind::Cond(cond, a, b) if let Some(holds) = self.known_by_type(cond)? => self.expr(if holds { a } else { b }, hint)?,
            ExprKind::Cond(cond, a, b) => {
                let before = self.f.known.clone();
                let (cond, yes, no) = self.test(cond)?;
                // A literal is checked last, but nothing in one depends on what is known.
                self.f.known = yes;
                let (a, b) = self.pair(a, b, hint, Some(no))?;
                let (a, b) = self.join_as(a, b, hint)?;
                self.f.known = before;
                self.forget_changed(span);
                let ty = if a.ty == NEVER { b.ty } else { a.ty };
                node(K::If(cond.into(), a.into(), b.into()), ty, span)
            }
            ExprKind::Cast(a, ty) => {
                let ty = self.ty(self.ast().types[ty])?;
                let to_number = self.types.is_int(ty) || self.types.is_float(ty);
                let a = self.expr(a, (!to_number).then_some(ty))?;
                let pointer = |t| matches!(self.types.kind(t), T::Ptr(_));
                if pointer(a.ty) && (pointer(ty) || ty == I64) {
                    return Ok(node(K::Cast(a.into()), ty, span));
                }
                if !to_number {
                    // Says what it is, or which member of a union it becomes.
                    return self.coerce(a, ty);
                }
                let has_number = |t| self.types.is_int(t) || self.types.is_float(t) || matches!(self.types.kind(t), T::Bool | T::Enum(_));
                if !has_number(a.ty) {
                    return err(span, format!("cannot convert {} to {}", self.show(a.ty), self.show(ty)));
                }
                node(K::Cast(a.into()), ty, span)
            }
            ExprKind::Assign(op, place, value) => self.assign(op, place, value, span)?,
            ExprKind::Call(callee, args) => self.call(callee, args, hint, span)?,
            ExprKind::New(..) => self.construct(id, hint)?,
            ExprKind::Try(a, None) => self.attempt(a, hint, span)?,
            ExprKind::Try(a, Some(b)) => self.attempt_or(a, b, hint, span)?,
            ExprKind::Mut(_) => return err(span, "`mut` marks an argument; it has no meaning here"),
            ExprKind::Named(name, _) => return err(span, format!("there is no parameter `{name}`; what a variable holds can only be called with `()`")),
            ExprKind::Arrow(_) => {
                let wanted = self.only(part, |types, t| matches!(types.kind(t), T::Function(..)));
                self.kept_function(id, wanted)?
            }
            ExprKind::Generic(..) => return err(span, "type arguments are only for calls"),
        })
    }

    /// The type that the context wants, or if that is a union, the only member of it that is of some sort.
    fn only(&mut self, hint: Option<Ty>, sort: impl Fn(&Types, Ty) -> bool) -> Option<Ty> {
        let wanted = hint?;
        if !self.types.is_union(wanted) {
            return Some(wanted);
        }
        let mut found = self.leaves(wanted).ok()?.into_iter().filter(|t| sort(&self.types, *t));
        found.next().filter(|_| found.next().is_none())
    }

    pub(super) fn field(&mut self, base: E, name: Name, span: Span) -> Res<E> {
        let mut base = self.unfixed(base);
        if base.ty == STR && name.text() == "length" {
            let bytes = self.types.array(U8);
            base = node(K::Field(base.into(), 0), bytes, span);
        }
        self.require_one(&base)?;
        let (ty, fields) = (base.ty, self.fields(base.ty)?);
        let Some(i) = fields.iter().position(|(n, _)| *n == name) else {
            if let Ok(method) = self.method(base, name, span) {
                // `this` is its first parameter.
                let of = match &method.receiver {
                    Some(E { k: K::Local(l), .. }) => self.f.locals[*l].name.text(),
                    Some(E { k: K::Deref(of) | K::Borrow(of, _), .. }) if let K::Local(l) = of.k => self.f.locals[l].name.text(),
                    _ => "value",
                };
                let call = if self.decls[method.decl].func.params.len() == 1 { format!("() => {of}.{name}()") } else { format!("x => {of}.{name}(x)") };
                return err(span, format!("`{name}` is a method, which can only be called; for a function that does that, write `{call}`"));
            }
            let meant = self.meant(ty, name);
            return err(span, format!("{} has no field `{name}`{meant}", self.show(ty)));
        };
        if let Some(home) = self.home(base.ty) {
            self.require_visible(name, home, span)?;
        }
        let field = node(K::Field(base.into(), i), fields[i].1, span);
        Ok(match *self.types.kind(fields[i].1) {
            // In a `ref struct`.
            T::Ref(target) => node(K::Deref(field.into()), target, span),
            _ => field,
        })
    }

    /// The place a local names. A borrowed parameter names what it borrows.
    pub(super) fn place_of(&self, l: L, span: Span) -> E {
        // As in `expr`, so that types can simply be compared elsewhere.
        let ty = self.types.head(self.f.locals[l].ty);
        let local = node(K::Local(l), ty, span);
        match *self.types.kind(ty) {
            T::Ref(inner) | T::Mut(inner) => node(K::Deref(local.into()), self.types.head(inner), span),
            _ => local,
        }
    }

    pub(super) fn borrow(&mut self, e: E, exclusive: bool) -> E {
        if exclusive {
            // Through the borrow, it can become null or another member.
            self.forget(&e);
        }
        let (ty, span) = (e.ty, e.span);
        let ty = self.types.add(if exclusive { T::Mut(ty) } else { T::Ref(ty) });
        node(K::Borrow(e.into(), exclusive), ty, span)
    }

    fn object(&mut self, fields: List<(Name, Id<Expr>)>, hint: Option<Ty>, span: Span) -> Res<E> {
        let ty = match hint {
            Some(union) if self.types.is_union(union) => self.object_member(union, fields, span)?,
            Some(ty) if matches!(self.types.kind(ty), T::Struct(id, _) if *id != TUPLE) => ty,
            _ => return err(span, "cannot tell which struct this is; add a type annotation"),
        };
        let expected = self.fields(ty)?;
        // Keep short literals on the allocation-free lookup path. Wide literals otherwise scan
        // both the declaration and the values once per field.
        let mut wide = (expected.len() >= 64).then(|| {
            let mut indices = amy_ast::intern::Map::default();
            indices.reserve(expected.len());
            for (i, (name, _)) in expected.iter().enumerate() {
                indices.entry(*name).or_insert(i);
            }
            (indices, vec![false; expected.len()])
        });
        let mut values: Vec<(usize, E)> = Vec::new();
        for (name, value) in &self.ast().fields[fields] {
            let at = self.ast().exprs[*value].span;
            let index = match &wide {
                Some((indices, _)) => indices.get(name).copied(),
                None => expected.iter().position(|(n, _)| n == name),
            };
            let Some(i) = index else {
                return err(at, format!("{} has no field `{name}`", self.show(ty)));
            };
            self.require_visible(*name, self.home(ty).expect("an object is a struct"), at)?;
            let duplicate = match &mut wide {
                Some((_, seen)) => std::mem::replace(&mut seen[i], true),
                None => values.iter().any(|(j, _)| *j == i),
            };
            if duplicate {
                return err(at, format!("`{name}` is given twice"));
            }
            values.push((i, self.lent_value(*value, expected[i].1, false)?));
        }
        let error = ty == self.error_ty();
        for (i, (name, field)) in expected.iter().enumerate() {
            let given = match &wide {
                Some((_, seen)) => seen[i],
                None => values.iter().any(|(j, _)| *j == i),
            };
            if given {
                continue;
            }
            // Those of an error are about its past, which nobody else has to know of.
            if error && name.text().starts_with('_') {
                let empty = if *field == I64 { node(K::Int(0), I64, span) } else { self.array(List::default(), Some(*field), span)? };
                values.push((i, empty));
                continue;
            }
            self.require_visible(*name, self.home(ty).expect("an object is a struct"), span)?;
            values.push((i, self.default(ty, i, span)?));
        }
        Ok(node(K::Struct(values), ty, span))
    }

    /// The struct in a union that has exactly the given fields, or else the one with defaults for all others.
    fn object_member(&mut self, union: Ty, given: List<(Name, Id<Expr>)>, span: Span) -> Res<Ty> {
        let given = &self.ast().fields[given];
        let mut fitting = Vec::new();
        for leaf in self.leaves(union)? {
            let T::Struct(id, _) = *self.types.kind(leaf) else { continue };
            let fields = &self.structs[id].decl.fields;
            let is_given = |name: Name| given.iter().any(|(other, _)| *other == name);
            let left_out = fields.iter().filter(|field| !is_given(field.name));
            if given.iter().all(|(name, _)| fields.iter().any(|field| field.name == *name)) && left_out.clone().all(|field| field.default.is_some()) {
                fitting.push((leaf, left_out.count()));
            }
        }
        if fitting.iter().any(|(_, left_out)| *left_out == 0) {
            fitting.retain(|(_, left_out)| *left_out == 0);
        }
        let fitting: Vec<Ty> = fitting.into_iter().map(|(leaf, _)| leaf).collect();
        match fitting[..] {
            [one] => Ok(one),
            // If there is just one struct, the mistake is in its fields.
            [] => match self.only(Some(union), |types, t| matches!(types.kind(t), T::Struct(id, _) if ![ARRAY, STRING, MAP].contains(id))) {
                Some(one) => Ok(one),
                None => err(span, format!("nothing in {} has exactly these fields", self.show(union))),
            },
            [a, b, ..] => {
                let [a, b] = [a, b].map(|t| self.show(t));
                err(span, format!("this could be {a} or {b}; say which, as in `{{ ... }} as {a}`"))
            }
        }
    }

    /// Checks that `e` may be replaced or, if `within`, that something in it may be changed. The second is what
    /// any name of an object allows in JavaScript, so a parameter or `const` need not announce it.
    pub(super) fn require_mutable(&mut self, e: &mut E, within: bool) -> Res<()> {
        if self.question.is_some() {
            return Ok(());
        }
        match &mut e.k {
            K::Field(base, _) => {
                let T::Struct(id, _) = *self.types.kind(base.ty) else { unreachable!("only structs have fields") };
                let home = self.structs[id].module;
                // Safe code relies on these, such as on the length of an array. A struct without anything private is only
                // some values that belong together, which anybody can change.
                let keeps_order = || self.structs[id].decl.fields.iter().any(|field| field.name.text().starts_with('_'));
                if self.modules[home].standard && !self.trusted_by(home) && id != TUPLE && keeps_order() {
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
            // What the function changes was checked where it is written.
            K::Local(_) if within && matches!(self.types.kind(e.ty), T::Closure(..)) => Ok(()),
            // Known already, it holds a value of its own; otherwise the next attempt finds out.
            K::Local(l) if within && (self.is_changed(self.f.locals[*l].span) || self.may_imply(*l)) => Ok(()),
            K::Local(l) => {
                err(e.span, format!("cannot change `{}`; declare it with `let`", self.f.locals[*l].name))
            }
            K::Deref(b) => {
                let borrow = self.types.kind(b.ty).clone();
                // The variable with the borrow, which can be one that was null.
                let holder = match &b.k {
                    K::Local(l) => Some(*l),
                    K::Member(whole, _) if let K::Local(l) = whole.k => Some(l),
                    _ => None,
                };
                match (holder, borrow) {
                    (Some(l), T::Mut(_)) if !within && self.f.locals[l].binding == Binding::Const => {
                        err(e.span, format!("cannot replace `{}`, only change what is in it", self.f.locals[l].name))
                    }
                    (_, T::Mut(_)) => Ok(()),
                    (Some(l), _) if within && self.may_imply(l) => Ok(()),
                    (Some(l), _) if self.f.locals[l].name.text() == "this" => {
                        err(e.span, "this method must be declared `mut` to change `this`")
                    }
                    (Some(l), _) => {
                        err(e.span, format!("`{}` is borrowed; declare it as `mut` to change it", self.f.locals[l].name))
                    }
                    _ if let K::Table(table) = b.k => match self.table_name(table) {
                        Some(name) => err(e.span, format!("cannot change `{name}`: it is a constant that functions share; pass them a variable instead")),
                        None => err(e.span, LOST_CHANGE),
                    },
                    _ => self.lend_out(b),
                }
            }
            _ => err(e.span, "this is a temporary value, so changing it has no effect"),
        }
    }

    /// Notes that something in the value of a local is changed, if the program could have said so.
    fn may_imply(&mut self, l: L) -> bool {
        let span = self.f.locals[l].span;
        // What a parameter is passed as is the same for both versions of a function, unless its result comes from there.
        let lent = self.f.lends.is_some_and(|params| l >= params);
        self.unsaid(l) && self.imply(if lent { Implied::Lent(span) } else { Implied::Changed(span) })
    }

    /// Whether something in the value of what is declared at `span` is changed through it.
    fn is_changed(&self, span: Span) -> bool {
        self.implied.contains(&Implied::Changed(span)) || self.f.lends.is_some() && self.implied.contains(&Implied::Lent(span))
    }

    /// Whether a local could have been declared `mut`, but was not.
    pub(super) fn unsaid(&self, l: L) -> bool {
        self.f.locals[l].binding == Binding::Const && !self.modules[self.module].standard
    }

    /// Checks that it is known what `e` is, if it can be one of several.
    pub(super) fn require_one(&mut self, e: &E) -> Res<()> {
        if !self.types.is_choice(e.ty) {
            return Ok(());
        }
        // Items are not followed: which one an index means can change, and so can the array.
        let first = if self.can_follow(e) { "" } else { "store it in a `const`, and " };
        let msg = if self.types.nullable(e.ty).is_some() {
            format!("this may be null; {first}compare it with `null` first")
        } else {
            let tags: Vec<_> = self.tags(e.ty).collect();
            let names = self.tag_names(e.ty, &tags)?.join(" or ");
            format!("this can be {names}; {first}find out which with `switch` or `instanceof` first")
        };
        Err(Diag { span: e.span, msg, note: self.changed_by(e) })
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
            // The smallest number stays what it is, as it does when the program runs.
            (UnOp::Neg, K::Int(n)) => node(K::Int(if n < 0 && !self.types.is_int_var(ty) && n == self.types.int_range(ty).0 { n } else { -n }), ty, span),
            (UnOp::Neg, K::Float(n)) => node(K::Float(-n), ty, span),
            (_, k) => node(K::Un(op, node(k, ty, a.span).into()), ty, span),
        })
    }

    fn binary(&mut self, op: BinOp, a: Id<Expr>, b: Id<Expr>, hint: Option<Ty>, span: Span) -> Res<E> {
        use BinOp::*;
        if let (Eq | Ne, Some(operand)) = (op, self.against_null(a, b)) {
            let named = self.named(operand);
            let mut operand = self.expr(operand, None)?;
            if let (Some(l), None) = (named, self.types.nullable(operand.ty)) {
                // It can be known already, but asking again is no mistake.
                operand = self.place_of(l, span);
            } else if self.types.nullable(operand.ty).is_none() {
                operand = self.whole_field(operand);
            }
            let not = |e: E| node(K::Un(UnOp::Not, e.into()), BOOL, span);
            if self.types.nullable(operand.ty).is_some() {
                let present = node(K::IsMember(operand.into(), 0), BOOL, span);
                return Ok(if op == Eq { not(present) } else { present });
            }
            if !matches!(self.types.kind(operand.ty), T::Ptr(_)) {
                if named.is_some_and(|l| self.doubt(l)) {
                    return Ok(node(K::Bool(op == Ne), BOOL, span));
                }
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
    pub(super) fn operate(&mut self, op: BinOp, a: E, b: E, span: Span) -> Res<E> {
        use BinOp::*;
        if let Eq | Ne = op
            && (self.is_whole(a.ty) || self.is_whole(b.ty))
        {
            let same = self.same(a, b, span)?;
            return Ok(if op == Eq || same.ty == NEVER { same } else { node(K::Un(UnOp::Not, same.into()), BOOL, span) });
        }
        self.require_one(&a)?;
        self.require_one(&b)?;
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
        self.look(place);
        let Some(op) = op else {
            // A question can be about the place on the right.
            if self.question.is_none() && let Some((parts, start)) = self.added_parts(place, value) {
                let mut text = self.expr(place, None)?;
                let mut wanted = Some(text.ty);
                if start.is_some() {
                    // As in `coalesce`.
                    text = self.whole_field(text);
                    wanted = self.types.nullable(text.ty);
                }
                if wanted == Some(STR) && !self.implied.contains(&Implied::Copied(text.span)) {
                    return self.append_to_itself(text, parts, start, span);
                }
            }
            let named = self.named(place);
            let mut target = match named {
                Some(l) => self.place_of(l, self.ast().exprs[place].span),
                None => {
                    let place = self.expr(place, None)?;
                    self.whole_field(place)
                }
            };
            self.require_mutable(&mut target, false)?;
            if self.types.borrows(target.ty) {
                // Whoever lent it something would not know that it now holds something else.
                return err(target.span, format!("a {} keeps what it borrows; make a new one with `const`", self.show(target.ty)));
            }
            let value = match self.value(value, target.ty) {
                Err(_) if named.is_some_and(|l| self.doubt(l)) => return Ok(node(K::Void, VOID, span)),
                value => value?,
            };
            self.forget(&target);
            if self.is_present(&value) {
                let spot = self.spot(&target, true);
                self.f.known.extend(spot.map(|spot| (spot, 0)));
            }
            return Ok(node(K::Assign(target.into(), value.into()), VOID, span));
        };
        let mut target = self.expr(place, None)?;
        self.require_mutable(&mut target, false)?;
        if op == BinOp::Add && target.ty == STR {
            if let Some(parts) = self.text_parts(value) {
                return self.append_parts(target, parts, Vec::new(), span);
            }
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

/// How many bytes a text of these parts probably needs, if it cannot be stored in place: `fixed` ones, `others` whose length is
/// not known yet, and `rest`.
fn room_for(mut fixed: usize, mut others: usize, rest: &[E]) -> Option<i128> {
    const MOST_INSIDE: usize = 23;
    /// Most numbers are not longer. More would waste memory in most texts.
    const OTHER: usize = 6;
    for part in rest {
        if let K::Str(text) = part.k { fixed += text.text().len() } else { others += 1 }
    }
    (fixed > MOST_INSIDE).then_some((fixed + others * OTHER) as i128)
}

/// What is known on two ways that meet.
pub(super) fn both(a: &Known, b: &Known) -> Known {
    a.iter().copied().filter(|fact| b.contains(fact)).collect()
}

/// Adds what became of a statement. The names in a pattern belong to the block around it.
pub(super) fn add_statement(code: &mut Vec<E>, stmt: StmtKind, e: E) {
    match (stmt, e.k) {
        (StmtKind::Unpack { .. }, K::Block(parts)) => code.extend(parts),
        (_, k) => code.push(E { k, ..e }),
    }
}

/// Whether looking for this place again costs nothing and cannot come to another one.
fn is_path(e: &E) -> bool {
    match &e.k {
        K::Local(_) => true,
        K::Field(base, _) | K::Member(base, _) | K::Deref(base) => is_path(base),
        _ => false,
    }
}
