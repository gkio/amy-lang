//! What goes to C: functions that it can call, and arguments after the `...` of a declaration. And functions for `atEnd`,
//! which has to do without the variables around them as well.
//!
//! C gets the address of a function and nothing else, so it cannot be one that uses variables around it. What it needs
//! goes through a pointer that C hands back, as C programs do it.
use super::closure::{FnType, Use};
use super::{node, Checker, Decl, Item};
use amy_ast::{Expr, ExprKind, Mode, Signature, TyExpr, TyKind};
use amy_ast::intern::Name;
use amy_common::pool::Id;
use amy_common::source::{err, Res, Span};
use amy_hir::{E, K};
use amy_hir::types::{Ty, NULL, T, U8, VOID};

impl Checker<'_> {
    /// Whether C passes values of this type the way that Amy does.
    fn fits_c(&self, ty: Ty) -> bool {
        matches!(self.types.kind(ty), T::Bool | T::Int { .. } | T::Float(_) | T::Ptr(_) | T::Enum(_))
    }

    /// The type of a parameter of an `extern` function that takes a function.
    pub(super) fn function_for_c(&mut self, signature: Id<Signature>, null: bool) -> Res<Ty> {
        let Signature { params, ret, error } = self.ast().signatures[signature];
        let written: Vec<TyExpr> = params.ids().chain([ret]).map(|t| self.ast().types[t]).collect();
        let mut types = Vec::new();
        for (i, t) in written.iter().enumerate() {
            let result = i + 1 == written.len();
            if matches!(t.kind, TyKind::Own(_) | TyKind::Mut(_) | TyKind::Ref(_) | TyKind::Fn(_)) || result && error.is_some() {
                return err(t.span, "a function that C calls takes and returns only numbers and pointers, and cannot fail");
            }
            let ty = self.ty(*t)?;
            if !self.fits_c(ty) && !(result && ty == VOID) {
                return err(t.span, format!("C cannot pass a value of type {} to a function or get one from it", self.show(ty)));
            }
            types.push(ty);
        }
        Ok(self.types.add(T::ForC(types, null)))
    }

    /// Checks an argument for such a parameter.
    pub(super) fn pass_to_c(&mut self, id: Id<Expr>, want: Ty, mut types: Vec<Ty>, null: bool) -> Res<E> {
        let Expr { kind, span } = self.ast().exprs[id];
        let ret = types.pop().expect("the result is always there");
        // C may call it on a thread of its own.
        if self.prepare.is_none() {
            let pool = self.scopes.iter().zip(&self.modules).find_map(|(scope, m)| scope.get(&Name::new("usePool")).filter(|_| m.standard));
            let Item::Func(use_pool) = pool.expect("loaded with every file that declares such a function").item else { unreachable!() };
            self.prepare = Some(self.instance(use_pool, Vec::new(), Span::default()));
            self.starts_threads = true;
        }
        match kind {
            ExprKind::Null if null => Ok(node(K::Null, want, span)),
            ExprKind::Null => err(span, "this function cannot be left out; if C allows that, declare the parameter as `(...) | null`"),
            ExprKind::Arrow(_) => {
                let wanted = FnType { params: types.into_iter().map(|t| (t, Mode::Borrow)).collect(), ret, error: None, how: Use::Passed };
                let closure = self.closure(id, wanted)?;
                let T::Closure(made, _) = *self.types.kind(closure.ty) else { unreachable!("an arrow function has a type of its own") };
                if let Some((name, _)) = self.closures[made].captured.first() {
                    return err(span, format!("C only gets the address of this function, so it cannot use `{name}` from around it; pass a pointer that C hands back"));
                }
                Ok(node(K::ForC(self.closures[made].function, vec![closure]), want, span))
            }
            ExprKind::Ident(name) if self.local(name).is_none() && let Some(Item::Func(decl)) = self.lookup(name) => {
                let func = self.decls[decl].func;
                if func.body.is_none() || !func.tparams.is_empty() || func.params.iter().any(|p| p.takes_function()) {
                    return err(span, format!("C cannot call `{name}` directly; call it in a new function: `() => ...`"));
                }
                if func.fails {
                    return err(span, format!("an error cannot leave a function that C calls; handle those of `{name}` in a new function"));
                }
                let signature = self.signature(decl, &[])?;
                let found = match signature.ret {
                    Some(ret) => ret,
                    None => self.inferred_return(decl, &[], span)?,
                };
                let plain = func.params.iter().all(|p| p.mode != Mode::Mut);
                if !plain || signature.types != types || found != ret {
                    let given: Vec<_> = func.params.iter().zip(&signature.types).map(|(p, t)| format!("{}{}", if p.mode == Mode::Mut { "mut " } else { "" }, self.show(*t))).collect();
                    return err(span, format!("expected {}, but `{name}` is ({}) => {}", self.show(want), given.join(", "), self.show(found)));
                }
                Ok(node(K::ForC(self.instance(decl, Vec::new(), span), Vec::new()), want, span))
            }
            _ => err(span, "C can only call a function that is written here or named here"),
        }
    }

    /// Checks an argument after the declared ones, which C knows nothing about. It gets those that are smaller than an
    /// `int` as one, and an `f32` as an `f64`, because that is what it looks for.
    pub(super) fn extra_argument(&mut self, id: Id<Expr>) -> Res<E> {
        let mut e = self.expr(id, None)?;
        e.ty = self.types.resolve(e.ty);
        let span = e.span;
        if e.ty == NULL {
            e.ty = self.types.add(T::Ptr(U8));
        }
        let wider = match *self.types.kind(e.ty) {
            T::Bool | T::Enum(_) | T::Int { bits: 8 | 16, .. } => "i32",
            T::Float(32) => "f64",
            T::Int { .. } | T::Float(_) | T::Ptr(_) => return Ok(e),
            _ => return self.not_extra(e.ty, span),
        };
        let wider = self.named[&Name::new(wider)];
        Ok(node(K::Cast(e.into()), wider, span))
    }

    fn not_extra(&self, ty: Ty, span: Span) -> Res<E> {
        err(span, format!("C cannot take a value of type {} here, only numbers and pointers", self.show(ty)))
    }

    /// Whether `t` is what `atEnd` returns, which does its work when it is dropped.
    pub(super) fn is_cleanup(&self, t: Ty) -> bool {
        matches!(*self.types.kind(t), T::Struct(id, _) if self.structs[id].decl.name.text() == "Cleanup" && self.modules[self.structs[id].module].standard)
    }

    /// Checks a call of `atEnd`, which keeps a function longer than the variables around that may exist.
    pub(super) fn check_cleanup(&self, decl: usize, targs: &[Ty], span: Span) -> Res<()> {
        let Decl { func, module, .. } = self.decls[decl];
        if func.name.text() != "atEnd" || !self.modules[module].standard {
            return Ok(());
        }
        let action = *targs.last().expect("it takes a function");
        match self.types.kind(action) {
            T::Closure(id, _) => match self.closures[*id].captured.first() {
                Some((name, _)) => err(span, format!("this function can run after `{name}` is gone; pass what it needs as the first argument")),
                None => Ok(()),
            },
            _ => err(span, "`atEnd` keeps no value but its first argument; write the function here, and call yours in it"),
        }
    }
}
