//! Errors. A function that can fail returns one next to its value, or null: there is no unwinding. So every call of
//! such a function is followed by a test, and leaving with the error is an ordinary way out of the function.
use super::{node, Checker, Item};
use amy_ast::{Block, Expr, ExprKind, StmtKind};
use amy_ast::intern::{Name, Set};
use amy_common::pool::Id;
use amy_common::source::{err, Res, Span};
use amy_hir::{Binding, Local, E, K, L};
use amy_hir::types::{Ty, ARRAY, MAP, NEVER, STRING, T, VOID};

/// Methods that run where no `try` could be written.
pub(super) const CANNOT_FAIL: [&str; 2] = ["drop", "format"];

impl Checker<'_> {
    /// The type of what is thrown.
    pub(super) fn error_ty(&mut self) -> Ty {
        let Item::Struct(id) = self.scopes[0][&Name::new("Error")].item else { unreachable!("`Error` is a struct") };
        self.types.add(T::Struct(id, Vec::new()))
    }

    /// The local for an error that arises here, and the code that leaves with it.
    pub(super) fn leave(&mut self, span: Span) -> Res<(L, E)> {
        self.require_way_out(span)?;
        // The body of a loop over a generator leaves with it as with a `return`.
        let after_loop = self.f.jump.is_some() && self.f.catches == 0;
        self.f.failing += 1;
        self.f.failed |= self.f.catches == 0 && !after_loop;
        let l = self.f.error.unwrap_or_else(|| self.error_local(span));
        self.f.error = Some(l);
        let mut code = self.fail_groups(l, span)?;
        let throw = if after_loop { self.throw_after_loop(l, span)? } else { node(K::Throw(l), NEVER, span) };
        if code.is_empty() {
            return Ok((l, throw));
        }
        code.push(throw);
        Ok((l, node(K::Block(code), NEVER, span)))
    }

    fn require_way_out(&mut self, span: Span) -> Res<()> {
        if self.f.fails || self.f.catches > 0 {
            return Ok(());
        }
        let msg = match self.f.outer {
            Some(_) if self.f.jump.is_some() => return self.outside(|c| c.require_way_out(span)),
            Some(_) => "an error cannot leave a function that is passed on; handle it in there",
            None => "this function fails only if the one it was given does; write `throws` without a type to throw errors of its own",
        };
        self.mistake(span, msg)
    }

    fn error_local(&mut self, span: Span) -> L {
        let error = self.error_ty();
        let ty = self.types.add(T::Ptr(error));
        self.f.locals.push(Local { name: Name::new("(error)"), ty, binding: Binding::Temporary, span });
        self.f.locals.len() - 1
    }

    pub(super) fn throw(&mut self, value: Id<Expr>, span: Span) -> Res<E> {
        let error = self.error_ty();
        let value = self.value(value, error)?;
        // The standard library passes on what it kept of an error like this. Without one, it does not get here.
        if !self.f.fails && self.f.catches == 0 && self.f.outer.is_none() && self.modules[self.module].standard {
            return self.call_core("impossible", vec![value], span);
        }
        let boxed = self.call_core("boxError", vec![value], span)?;
        let (l, leave) = self.leave(span)?;
        Ok(node(K::Block(vec![node(K::Let(l, Some(boxed.into())), VOID, span), leave]), NEVER, span))
    }

    /// `try a`
    pub(super) fn attempt(&mut self, value: Id<Expr>, hint: Option<Ty>, span: Span) -> Res<E> {
        let (marked, failing) = (std::mem::replace(&mut self.f.marked, true), self.f.failing);
        let e = self.expr(value, hint)?;
        self.f.marked = marked;
        // Whether something in generic code can fail may depend on the types.
        if self.f.failing == failing && self.targs.is_empty() {
            self.mistake(span, "nothing here can fail; remove `try`")?;
        }
        Ok(e)
    }

    /// Checks code whose errors something handles. Also returns the local they arrive in.
    fn guarded(&mut self, span: Span, check: impl FnOnce(&mut Self) -> Res<E>) -> Res<(E, L)> {
        let outer = (self.f.marked, self.f.catches, self.f.error.take());
        (self.f.marked, self.f.catches) = (true, self.f.catches + 1);
        let e = check(self)?;
        let error = self.f.error.take();
        (self.f.marked, self.f.catches, self.f.error) = outer;
        match error {
            Some(l) => Ok((e, l)),
            // Generic code may still need it for other types.
            None if !self.targs.is_empty() || self.question.is_some() => Ok((e, self.error_local(span))),
            None => err(span, "nothing here can fail; remove `try`"),
        }
    }

    /// `try a catch b`
    pub(super) fn attempt_or(&mut self, a: Id<Expr>, b: Id<Expr>, hint: Option<Ty>, span: Span) -> Res<E> {
        let before = self.f.known.clone();
        let (a, error) = self.guarded(span, |c| c.expr(a, hint))?;
        self.f.known = before.clone();
        self.forget_changed(a.span);
        let b = self.expr(b, hint.or(Some(a.ty)))?;
        self.f.known = before;
        self.forget_changed(span);
        let (a, b) = self.join_as(a, b, hint)?;
        let ty = if a.ty == NEVER { b.ty } else { a.ty };
        let unused = self.unbox(error, span)?;
        let handler = node(K::Seq(vec![unused], b.into()), ty, span);
        Ok(node(K::Catch(a.into(), handler.into()), ty, span))
    }

    /// `try { ... } catch (name) { ... }`
    pub(super) fn try_catch(&mut self, body: Block, name: Option<Id<Expr>>, handler: Block, span: Span) -> Res<E> {
        let stmts = &self.ast().stmts[body];
        let within = Span { lo: stmts.first().map_or(span.lo, |s| s.span.lo), hi: stmts.last().map_or(span.lo, |s| s.span.hi) };
        let before = self.f.known.clone();
        let (body, error) = self.guarded(span, |c| c.block(body, span))?;
        let after = std::mem::replace(&mut self.f.known, before);
        self.forget_changed(within);
        let handler = self.scoped(|c| {
            let value = c.unbox(error, span)?;
            let named = name.map(|name| c.declared(name));
            let l = c.declare(named.map_or(Name::new("(error)"), |(name, _)| name), value.ty, Binding::Let, span);
            if let Some((_, at)) = named {
                c.introduce(l, at);
            }
            let start = node(K::Let(l, Some(value.into())), VOID, span);
            let block = c.block(handler, span)?;
            let ty = block.ty;
            Ok(node(K::Block(vec![start, block]), ty, span))
        })?;
        self.meet(body.ty, after, handler.ty);
        let ty = if body.ty == NEVER && handler.ty == NEVER { NEVER } else { VOID };
        Ok(node(K::Catch(body.into(), handler.into()), ty, span))
    }

    /// The answer to a condition of the standard library that only depends on a type. It is known here already, so that nothing at
    /// all is made of the other way, and the two sides of a `?:` can have different types. `__hasDrop<T>()` is whether freeing a
    /// `T` runs a `drop` that does more than freeing arrays, texts and maps, and `__hasManyFields<T>()` whether it has more than 256.
    pub(super) fn known_by_type(&mut self, cond: Id<Expr>) -> Res<Option<bool>> {
        let ast = self.ast();
        if self.modules[self.module].standard
            && let ExprKind::Call(callee, _) = ast.exprs[cond].kind
            && let ExprKind::Generic(name, types) = ast.exprs[callee].kind
            && let (ExprKind::Ident(name), Some(ty)) = (ast.exprs[name].kind, types.ids().next())
            && let asked @ ("__hasDrop" | "__hasManyFields") = name.text()
        {
            let ty = self.ty(ast.types[ty])?;
            return Ok(Some(if asked == "__hasDrop" { self.has_drop(ty)? } else { self.fields(ty)?.len() > 256 }));
        }
        Ok(None)
    }

    fn has_drop(&mut self, ty: Ty) -> Res<bool> {
        let (mut seen, mut next) = (Set::default(), vec![ty]);
        while let Some(ty) = next.pop() {
            if !seen.insert(ty) {
                continue;
            }
            let mut parts = self.types.kind(ty).parts().to_vec();
            if let T::Struct(id, _) = *self.types.kind(ty)
                && ![ARRAY, STRING, MAP].contains(&id)
            {
                if self.find_method(self.structs[id].methods.clone(), Name::new("drop")).is_some() {
                    return Ok(true);
                }
                parts = self.fields(ty)?.iter().map(|(_, field)| *field).collect();
            } else if self.types.is_union(ty) {
                parts = self.fields(ty)?.iter().map(|(_, member)| *member).collect();
            }
            next.extend(parts);
        }
        Ok(false)
    }

    /// Whether a `catch` of the standard library only throws what it caught, apart from what is for types with a `drop`. The
    /// errors can leave without it then.
    pub(super) fn only_passes_on(&mut self, name: Option<Id<Expr>>, handler: Block) -> Res<bool> {
        let ast = self.ast();
        let stmts: Vec<_> = handler.ids().map(|stmt| ast.stmts[stmt].kind).collect();
        let (Some(name), [StmtKind::If(cond, _, other), StmtKind::Throw(thrown)]) = (name, &stmts[..]) else { return Ok(false) };
        let (ExprKind::Ident(name), ExprKind::Ident(thrown)) = (ast.exprs[name].kind, ast.exprs[*thrown].kind) else { return Ok(false) };
        Ok(name == thrown && other.ids().next().is_none() && self.known_by_type(*cond)? == Some(false))
    }

    /// Takes the error out of the local it arrived in.
    fn unbox(&mut self, l: L, span: Span) -> Res<E> {
        let boxed = node(K::Local(l), self.f.locals[l].ty, span);
        self.call_core("unboxError", vec![boxed], span)
    }

    /// A call of a function that can fail.
    pub(super) fn check_call(&mut self, call: E, name: Name) -> Res<E> {
        let (ty, span) = (call.ty, call.span);
        if !self.f.marked {
            self.mistake(span, format!("`{name}` can fail; write `try` before the expression"))?;
        }
        let (l, leave) = self.leave(span)?;
        Ok(node(K::Check(call.into(), l, leave.into()), ty, span))
    }
}
