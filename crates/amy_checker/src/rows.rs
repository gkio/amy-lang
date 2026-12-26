//! The variable of `for (const row of rows)` is a copy of the item, unless that has an owner. For an item of a few hundred bytes
//! of which a round reads one number, the copy is nearly all of the work. So such a round borrows the item.
//!
//! The loop borrows `rows` until it is done, so nothing can change the item meanwhile. And only loops are changed whose body hands
//! the item to nobody but the functions it calls, so no rule about owners has anything to say about it. In all other loops it
//! stays a copy, also if the body
//! - goes through the item in a loop of its own: LLVM knows that no write changes the copy, but not that about the item, and reads
//!   some of it again. That can cost more than the copy.
//! - only reads the same places in each round, or passes the item on: then LLVM leaves out the copy by itself.
//! - has to do with memory behind a raw pointer. Nobody knows what that is.
use super::*;

/// A copy of less than this is a few instructions.
const LARGE: u64 = 64;

impl Checker<'_> {
    pub(super) fn borrow_items(&mut self, locals: &mut [Local], code: &mut E) {
        // After a mistake, a type can be one of which nobody may ask how large it is.
        if self.question.is_some() || !self.errors.is_empty() || self.modules[self.module].standard {
            return;
        }
        if locals.iter().any(|local| local.binding == Binding::Const && self.is_large(local.ty)) {
            self.borrow_items_in(locals, code);
        }
    }

    fn borrow_items_in(&mut self, locals: &mut [Local], e: &mut E) {
        // As `for_of` makes it.
        if let K::Block(code) = &mut e.k
            && let [.., view, _, round] = &mut code[..]
            && let (K::Let(view, Some(array)), K::Loop { body, .. }) = (&view.k, &mut round.k)
            && let K::Block(code) = &mut body.k
            && let [item, rest] = &mut code[..]
            && let K::Let(l, Some(item)) = &mut item.k
            && matches!(&item.k, K::Index(items, _) if matches!(&items.k, K::Deref(of) if matches!(of.k, K::Local(of) if of == *view)))
            && locals[*l].binding == Binding::Const
            && self.is_large(locals[*l].ty)
            && !self.has_pointers(array)
        {
            let mut varies = false;
            if self.only_looks(rest, *l, &mut varies) && varies {
                let borrow = self.types.add(T::Ref(item.ty));
                let place = std::mem::replace(&mut **item, node(K::Void, VOID, Span::default()));
                let span = place.span;
                **item = node(K::Borrow(place.into(), false), borrow, span);
                locals[*l].ty = borrow;
                follow(rest, *l, borrow);
            }
        }
        e.each_mut(&mut |child| self.borrow_items_in(locals, child));
    }

    fn is_large(&self, t: Ty) -> bool {
        let parts = matches!(self.types.kind(t), T::Struct(..) | T::Fixed(..) | T::Union(..) | T::Option(_));
        parts && !self.shapes.needs_drop(t) && layout::size(&self.types, &self.shapes, t) > LARGE
    }

    fn has_pointers(&self, e: &E) -> bool {
        let mut found = matches!(self.types.kind(e.ty), T::Ptr(_)) || matches!(e.k, K::Intrinsic(..));
        e.each(&mut |child| found = found || self.has_pointers(child));
        found
    }

    /// Whether `e` only reads places of `l`, each at most once, and lends them to functions that return no part of it. `varies` is
    /// set if one of these places is only known when the program runs.
    fn only_looks(&self, e: &E, l: L, varies: &mut bool) -> bool {
        match &e.k {
            K::Index(of, at) if root(of) == Some(l) => *varies |= !matches!(at.k, K::Int(_)),
            K::Loop { .. } | K::Closure(_) | K::Keep(..) if uses(e, l) => return false,
            K::Borrow(of, _) | K::View(of, _) if root(of) == Some(l) => return false,
            K::Assign(to, _) | K::Replace(to, _) | K::OpAssign(_, to, _) if root(to) == Some(l) => return false,
            K::Intrinsic(..) => return false,
            _ if matches!(self.types.kind(e.ty), T::Ptr(_)) => return false,
            _ => {}
        }
        let lends = matches!(e.k, K::Call(..)) && !self.types.borrows(e.ty);
        let mut fine = true;
        e.each(&mut |child| {
            let child = if lends && matches!(child.k, K::Borrow(_, false) | K::View(..)) { lent(child) } else { child };
            fine = fine && self.only_looks(child, l, varies);
        });
        fine
    }
}

/// The place that a borrow is of, also if that is an array of a fixed length, seen as any array.
fn lent(e: &E) -> &E {
    match &e.k {
        K::Borrow(of, _) | K::View(of, _) => lent(of),
        K::Deref(of) if matches!(of.k, K::View(..)) => lent(of),
        _ => e,
    }
}

/// The local that a place or a borrow of one is a part of.
fn root(e: &E) -> Option<L> {
    match &e.k {
        K::Local(l) => Some(*l),
        K::Field(of, _) | K::Index(of, _) | K::Member(of, _) | K::Deref(of) | K::Borrow(of, _) | K::View(of, _) => root(of),
        _ => None,
    }
}

fn uses(e: &E, l: L) -> bool {
    let mut found = matches!(e.k, K::Local(other) if other == l);
    e.each(&mut |child| found = found || uses(child, l));
    found
}

/// Reads `l` through the borrow that it is now.
fn follow(e: &mut E, l: L, borrow: Ty) {
    if matches!(e.k, K::Local(other) if other == l) {
        let local = E { k: K::Local(l), ty: borrow, span: e.span };
        e.k = K::Deref(local.into());
        return;
    }
    e.each_mut(&mut |child| follow(child, l, borrow));
}
