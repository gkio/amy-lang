//! `m.set(k, (m.get(k) ?? 0) + x)` is how people who know JavaScript count and collect. It becomes what they could have written
//! by hand, `m.getOrInsert(k, 0) += x`, which looks for the key once and extends a text where it is. Go does the same with
//! `m[k] = append(m[k], x)`.
//!
//! `x` gets its value first, so that nothing is added to the map if it fails. The map is borrowed until then: if `x` changes it,
//! the ownership checker notes that, and the next attempt leaves the call as it is written. So the same programs are refused, with
//! the same messages.
use super::{node, Checker, Implied};
use amy_ast::intern::Name;
use amy_ast::{BinOp, Expr, ExprKind, Logic};
use amy_common::pool::{Id, List};
use amy_common::source::{Res, Span};
use amy_hir::types::{Ty, ARRAY, MAP, STR, T, VOID};
use amy_hir::{Binding, E, K};

/// The name of the borrows that keep the map, and a key that is no text, as they are while `x` gets its value.
pub(super) const UNCHANGED: &str = "(unchanged)";

impl Checker<'_> {
    /// Checks `map.set(key, value)` if it is such a line. `written` is the map as it is in the program.
    pub(super) fn update(&mut self, map: &E, written: Id<Expr>, args: List<Expr>, at: Span, span: Span) -> Res<Option<E>> {
        let T::Struct(MAP, types) = self.types.kind(map.ty) else { return Ok(None) };
        let (key_ty, value_ty) = (types[0], self.types.head(types[1]));
        // A question can be about what is written twice.
        if self.question.is_some() || self.implied.contains(&Implied::Copied(span)) || !self.is_checked(map) || self.types.has_vars(map.ty) {
            return Ok(None);
        }
        let [key, value] = args.ids().collect::<Vec<_>>()[..] else { return Ok(None) };
        if value_ty == STR && !matches!(self.types.kind(key_ty), T::Struct(ARRAY, _)) {
            let Some((start, parts)) = self.first_part(value) else { return Ok(None) };
            let Some(missing) = self.looked_up(start, written, key).filter(|id| matches!(self.ast().exprs[*id].kind, ExprKind::Str(_))) else { return Ok(None) };
            let key = self.value(key, key_ty)?;
            if !self.can_be_kept(&key, value_ty)? {
                return Ok(None);
            }
            let (mut code, before, entry) = self.entry_of(map, key, missing, span)?;
            code.push(self.append_parts(entry, parts, Some(before), span)?);
            return Ok(Some(node(K::Seq(code, node(K::Void, VOID, span).into()), VOID, span)));
        }
        // Division is left out, as it can fail once `x` has its value.
        let ExprKind::Binary(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::And | BinOp::Or | BinOp::Xor, start, _) = self.ast().exprs[value].kind else { return Ok(None) };
        let Some(missing) = self.looked_up(start, written, key).filter(|id| matches!(self.ast().exprs[*id].kind, ExprKind::Int(_) | ExprKind::Float(_))) else { return Ok(None) };
        // Checked as it is written, so that all mistakes are the usual ones.
        let target = self.method(map.clone(), Name::new("set"), at)?;
        let call = self.apply(target, List::default(), super::call::written(args), None, span)?;
        let K::Call(_, args) = &call.k else { return Ok(Some(call)) };
        let [_, key, E { k: K::Bin(op, old, more), .. }] = &args[..] else { return Ok(Some(call)) };
        let key = if let K::Borrow(place, false) = &key.k { &**place } else { key };
        if !self.can_be_kept(key, value_ty)? || self.types.head(old.ty) != value_ty {
            return Ok(Some(call));
        }
        let (op, key, more) = (*op, key.clone(), (**more).clone());
        let (mut code, before, entry) = self.entry_of(map, key, missing, span)?;
        let more = if is_literal(&more) { more } else { self.keep(more, Binding::Const, &mut code) };
        code.extend([before, node(K::OpAssign(op, entry.into(), more.into()), VOID, span)]);
        Ok(Some(node(K::Seq(code, node(K::Void, VOID, span).into()), VOID, span)))
    }

    /// Whether it makes no difference that `key` is only worked out once: no function is called for it. If its type has parts like
    /// the value, `getOrInsert` could return one of them as far as anybody knows, and then only a new key can be changed.
    fn can_be_kept(&mut self, key: &E, value_ty: Ty) -> Res<bool> {
        Ok(!calls(key) && !(key.is_place() && self.lends_from(key.ty, value_ty)?))
    }

    /// Whether it is a place that the ownership checker knows, and not behind a raw pointer.
    fn is_checked(&self, place: &E) -> bool {
        match &place.k {
            K::Local(_) => true,
            K::Index(whole, _) if matches!(self.types.kind(whole.ty), T::Ptr(_)) => false,
            K::Index(whole, _) | K::Field(whole, _) | K::Member(whole, _) | K::Deref(whole) => self.is_checked(whole),
            _ => false,
        }
    }

    /// The statements that come before `x`, the use of the map that has to follow it, and then the value in the map.
    fn entry_of(&mut self, map: &E, key: E, missing: Id<Expr>, span: Span) -> Res<(Vec<E>, E, E)> {
        let (mut map, mut code) = (map.clone(), Vec::new());
        self.settle(&mut map, &mut code);
        let key = if is_literal(&key) {
            key
        } else if key.is_place() && key.ty != STR && matches!(self.types.kind(key.ty), T::Struct(..)) {
            // A copy would hide the mistake if `x` changes it.
            let borrow = self.borrow(key, false);
            let l = self.declare(Name::new(UNCHANGED), borrow.ty, Binding::Fixed, span);
            code.push(node(K::Let(l, Some(borrow.into())), VOID, span));
            self.place_of(l, span)
        } else {
            let binding = if key.is_place() { Binding::Const } else { Binding::Let };
            self.keep(key, binding, &mut code)
        };
        let l = self.declare(Name::new(UNCHANGED), map.ty, Binding::Const, span);
        code.push(node(K::Let(l, Some(map.clone().into())), VOID, span));
        let before = node(K::Local(l), map.ty, span);
        let T::Struct(MAP, types) = self.types.kind(map.ty) else { unreachable!("seen by `update`") };
        let missing = self.value(missing, types[1])?;
        let mut entry = self.call_method(map, "getOrInsert", vec![key, missing], span)?;
        self.require_mutable(&mut entry, false)?;
        Ok((code, before, entry))
    }

    /// What the text `value` starts with, and what comes after that: `a`, `b` and `c` in `a + b + c` or `\`${a}${b}${c}\``.
    fn first_part(&self, value: Id<Expr>) -> Option<(Id<Expr>, Vec<Id<Expr>>)> {
        let (first, more) = match self.ast().exprs[value].kind {
            ExprKind::Binary(BinOp::Add, a, b) => (a, self.text_parts(b).unwrap_or(vec![b])),
            ExprKind::Template(parts) => {
                let mut parts = parts.ids();
                (parts.next()?, parts.collect())
            }
            _ => return None,
        };
        let (first, mut parts) = self.first_part(first).unwrap_or((first, Vec::new()));
        parts.extend(more);
        Some((first, parts))
    }

    /// The `b` of `map.get(key) ?? b`.
    fn looked_up(&self, e: Id<Expr>, map: Id<Expr>, key: Id<Expr>) -> Option<Id<Expr>> {
        let kind = |id: Id<Expr>| self.ast().exprs[id].kind;
        let ExprKind::Logic(Logic::Coalesce, get, missing) = kind(e) else { return None };
        let ExprKind::Call(callee, args) = kind(get) else { return None };
        let ExprKind::Member(same_map, name) = kind(callee) else { return None };
        let [same_key] = args.ids().collect::<Vec<_>>()[..] else { return None };
        (name.text() == "get" && self.same_path(map, same_map) && self.same_key(key, same_key)).then_some(missing)
    }

    /// Whether both are the same key, if nothing changes in between and no function is called.
    fn same_key(&self, a: Id<Expr>, b: Id<Expr>) -> bool {
        match (self.ast().exprs[a].kind, self.ast().exprs[b].kind) {
            (ExprKind::Str(a), ExprKind::Str(b)) => a == b,
            (ExprKind::Array(a), ExprKind::Array(b)) => a.ids().len() == b.ids().len() && a.ids().zip(b.ids()).all(|(a, b)| self.same_key(a, b)),
            _ => self.same_path(a, b),
        }
    }
}

fn is_literal(e: &E) -> bool {
    matches!(e.k, K::Int(_) | K::Float(_) | K::Str(_))
}

/// Whether a function is called in it, as for a text that is put together.
fn calls(e: &E) -> bool {
    let mut found = matches!(e.k, K::Call(..));
    e.each(&mut |child| found |= calls(child));
    found
}
