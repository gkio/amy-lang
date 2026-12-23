//! Errors. A function that can fail returns one next to its value, or null: there is no unwinding. So every call of
//! such a function is followed by a test, and leaving with the error is an ordinary way out of the function.
use super::{node, Checker, Item};
use crate::ast::Expr;
use crate::hir::{Binding, Local, E, K, L};
use crate::intern::Name;
use crate::pool::Id;
use crate::source::{err, Res, Span};
use crate::types::{Ty, NEVER, T, VOID};

/// Methods that run where no `try` could be written.
pub(super) const CANNOT_FAIL: [&str; 2] = ["drop", "format"];

impl Checker<'_> {
    /// The type of what is thrown.
    fn error_ty(&mut self) -> Ty {
        let Item::Struct(id) = self.scopes[0][&Name::new("Error")].item else { unreachable!("`Error` is a struct") };
        self.types.add(T::Struct(id, Vec::new()))
    }

    /// The local for an error that arises here, and the code that leaves with it.
    fn leave(&mut self, span: Span) -> Res<(L, E)> {
        if self.f.outer.is_some() {
            return err(span, "an error cannot leave a function that is passed on");
        }
        self.f.failing += 1;
        let l = match self.f.error {
            Some(l) => l,
            None => {
                let error = self.error_ty();
                let ty = self.types.add(T::Ptr(error));
                self.f.locals.push(Local { name: Name::new("(error)"), ty, binding: Binding::Temporary, span });
                *self.f.error.insert(self.f.locals.len() - 1)
            }
        };
        Ok((l, node(K::Throw(l), NEVER, span)))
    }

    pub(super) fn throw(&mut self, value: Id<Expr>, span: Span) -> Res<E> {
        let error = self.error_ty();
        let value = self.value(value, error)?;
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
            return err(span, "nothing here can fail; remove `try`");
        }
        Ok(e)
    }

    /// A call of a function that can fail.
    pub(super) fn check_call(&mut self, call: E, name: Name) -> Res<E> {
        let (ty, span) = (call.ty, call.span);
        if CANNOT_FAIL.contains(&name.text()) {
            // Reported where it is declared.
            return Ok(call);
        }
        if !self.f.marked {
            return err(span, format!("`{name}` can fail; write `try` before the expression"));
        }
        let (l, leave) = self.leave(span)?;
        Ok(node(K::Check(call.into(), l, leave.into()), ty, span))
    }
}
