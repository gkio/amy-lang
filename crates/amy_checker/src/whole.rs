//! What the library asks about any value as a whole: whether two are the same, a hash, and a copy to keep.
//! `core.amy` has a method for each of these, one for arrays, one for `T | null`, and one for everything else, whose body
//! is made here from what the type consists of. Each part is asked in turn, so a type can contain itself.
use super::*;
use amy_ast::BinOp;
use amy_hir::Intrinsic;
use amy_hir::types::{BOOL, U64};

/// What a value has to be good for.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Need {
    Compare,
    /// Has to be equal to itself, and to a copy of itself.
    Key,
}

impl Checker<'_> {
    /// Expands `name(this, ...)` in a method of the library. The arguments are its parameters.
    pub(super) fn of_whole(&mut self, name: &str, args: List<Expr>, span: Span) -> Res<E> {
        let args: Vec<L> = args.ids().map(|id| self.named(id).expect("the library passes its parameters")).collect();
        let this = args[0];
        let ty = self.place_of(this, span).ty;
        let union = self.types.is_union(ty);
        let fields = if union || self.is_own_struct(ty) { self.fields(ty)? } else { Arc::new([]) };
        let part = |c: &mut Self, l: L, i: usize| {
            let whole = c.place_of(l, span);
            let part = c.types.head(fields[i].1);
            node(K::Field(whole.into(), i), part, span)
        };
        match name {
            "__same" if union => self.by_member(this, span, &mut |c, i, member| {
                let other = c.place_of(args[1], span);
                let also = node(K::IsMember(other.into(), i), BOOL, span);
                let other = c.place_of(args[1], span);
                let other = c.member(other, i)?;
                let same = c.operate(BinOp::Eq, member, other, span)?;
                Ok(node(K::If(also.into(), same.into(), node(K::Bool(false), BOOL, span).into()), BOOL, span))
            }),
            "__same" => {
                // What takes no loop comes first. It does not matter otherwise, since nothing here has an effect.
                let mut order: Vec<_> = (0..fields.len()).collect();
                order.sort_by_key(|i| self.is_whole(fields[*i].1) || fields[*i].1 == STR);
                let mut same = None;
                for i in order.into_iter().rev() {
                    let (a, b) = (part(self, this, i), part(self, args[1], i));
                    let equal = self.operate(BinOp::Eq, a, b, span)?;
                    same = Some(match same {
                        None => equal,
                        Some(rest) => node(K::If(equal.into(), Box::new(rest), node(K::Bool(false), BOOL, span).into()), BOOL, span),
                    });
                }
                Ok(same.unwrap_or(node(K::Bool(true), BOOL, span)))
            }
            "__hash" if union => self.by_member(this, span, &mut |c, i, member| {
                let hash = c.call_method(member, "_hash", Vec::new(), span)?;
                c.call_core("hashMore", vec![node(K::Int(i as i128), U64, span), hash], span)
            }),
            "__hash" if self.is_own_struct(ty) => {
                let mut all = node(K::Int(0), U64, span);
                for i in 0..fields.len() {
                    let field = part(self, this, i);
                    let hash = self.call_method(field, "_hash", Vec::new(), span)?;
                    all = if i == 0 { hash } else { self.call_core("hashMore", vec![all, hash], span)? };
                }
                Ok(all)
            }
            "__hash" => {
                let number = self.place_of(this, span);
                let number = if ty == BOOL {
                    node(K::If(number.into(), node(K::Int(1), U64, span).into(), node(K::Int(0), U64, span).into()), U64, span)
                } else {
                    node(K::Cast(number.into()), U64, span)
                };
                self.call_core("hashNumber", vec![number], span)
            }
            "__keep" if union => self.by_member(this, span, &mut |c, i, member| {
                let kept = c.call_method(member, "_keep", Vec::new(), span)?;
                Ok(node(K::Choice(i, kept.into()), ty, span))
            }),
            "__keep" if self.is_own_struct(ty) => {
                let mut kept = Vec::new();
                for i in 0..fields.len() {
                    let field = part(self, this, i);
                    kept.push((i, self.call_method(field, "_keep", Vec::new(), span)?));
                }
                Ok(node(K::Struct(kept), ty, span))
            }
            // Numbers, which can be copied bit for bit.
            "__keep" if matches!(self.types.kind(ty), T::Fixed(..)) => {
                let this = self.place_of(this, span);
                Ok(node(K::Intrinsic(Intrinsic::Read, ty, vec![this]), ty, span))
            }
            "__keep" => Ok(self.place_of(this, span)),
            _ => unreachable!("there are no others"),
        }
    }

    /// What `make` makes of the member that the union in `l` is.
    pub(super) fn by_member(&mut self, l: L, span: Span, make: &mut dyn FnMut(&mut Self, usize, E) -> Res<E>) -> Res<E> {
        let union = self.place_of(l, span).ty;
        let mut result: Option<E> = None;
        for i in (0..self.fields(union)?.len()).rev() {
            let whole = self.place_of(l, span);
            let member = self.member(whole, i)?;
            let made = make(self, i, member)?;
            result = Some(match result {
                None => made,
                Some(rest) => {
                    let whole = self.place_of(l, span);
                    let is = node(K::IsMember(whole.into(), i), BOOL, span);
                    let ty = made.ty;
                    node(K::If(is.into(), made.into(), Box::new(rest)), ty, span)
                }
            });
        }
        Ok(result.expect("a union has members"))
    }

    /// Whether `t` is a struct of the program or a tuple, whose fields say all there is to know about it.
    fn is_own_struct(&self, t: Ty) -> bool {
        matches!(self.types.kind(t), T::Struct(TUPLE, _)) || self.home(t).is_some_and(|home| !self.modules[home].standard)
    }

    /// Whether comparing takes more than one instruction, other than for text.
    pub(super) fn is_whole(&self, t: Ty) -> bool {
        t != STR && matches!(self.types.kind(t), T::Struct(..) | T::Fixed(..) | T::Option(_) | T::Union(..))
    }

    /// Whether two values, at least one of which consists of parts, are the same.
    pub(super) fn same(&mut self, a: E, b: E, span: Span) -> Res<E> {
        // One that can be null and one that cannot.
        let (a, b, in_place) = match (self.types.nullable(a.ty), self.types.nullable(b.ty)) {
            (Some(whole), None) if self.is_owner(whole, b.ty, span)? => (a, b, Some("sameOrNull")),
            (None, Some(whole)) if self.is_owner(whole, a.ty, span)? => (a, b, Some("sameAsOrNull")),
            (Some(_), None) => { let b = self.coerce(b, a.ty)?; (a, b, None) }
            (None, Some(_)) => { let a = self.coerce(a, b.ty)?; (a, b, None) }
            _ => { let (a, b) = self.join(a, b)?; (a, b, None) }
        };
        if a.ty == NEVER || b.ty == NEVER {
            return Ok(node(K::Block(vec![a, b]), NEVER, span));
        }
        if let Some(why) = self.unfit(a.ty, Need::Compare, &mut Vec::new())? {
            return err(span, format!("{} cannot be compared: {why}", self.show(a.ty)));
        }
        if let Some(function) = in_place {
            return self.call_core(function, vec![a, b], span);
        }
        let b = self.unfixed(b);
        self.within(0, Vec::new(), |c| c.call_method(a, "_same", vec![b], span))
    }

    /// Whether a value of type `t` is a `whole` with something to free. Only a copy of it could become a `T | null`.
    fn is_owner(&mut self, whole: Ty, t: Ty, span: Span) -> Res<bool> {
        // What is still open can become anything, also something that can be null.
        if self.types.has_vars(whole) || self.types.has_vars(t) || self.types.resolve(whole) != self.types.resolve(t) {
            return Ok(false);
        }
        let t = self.types.resolve(t);
        self.complete(t, span)?;
        Ok(self.shapes.needs_drop(t))
    }

    /// Why values of type `t` cannot be used like this, if so.
    pub(super) fn unfit(&mut self, t: Ty, used: Need, seen: &mut Vec<Ty>) -> Res<Option<String>> {
        let t = self.types.resolve(t);
        if seen.contains(&t) {
            return Ok(None);
        }
        seen.push(t);
        let key = used == Need::Key;
        let parts: Vec<Ty> = match self.types.kind(t).clone() {
            T::Bool | T::Int { .. } | T::Enum(_) | T::Never | T::Var(_) => return Ok(None),
            T::Struct(STRING, _) => return Ok(None),
            T::Struct(..) if self.types.is_abstract(t) => return Ok(Some(format!("{} can be a type that has something in it that cannot be compared", self.show(t)))),
            T::Float(_) if key => return Ok(Some(format!("{} has NaN, which is not even equal to itself", self.show(t)))),
            T::Float(_) => return Ok(None),
            T::Ptr(_) if !key => return Ok(None),
            T::Struct(ARRAY, args) => args,
            T::Fixed(item, _) if key && !matches!(self.types.kind(item), T::Bool | T::Int { .. } | T::Enum(_)) => {
                return Ok(Some(format!("{} has other items than numbers", self.show(t))));
            }
            T::Fixed(item, _) => vec![item],
            T::Struct(id, _) if self.is_own_struct(t) && !self.types.borrows(t) => {
                if key && self.find_method(self.structs[id].methods.clone(), Name::new("drop")).is_some() {
                    return Ok(Some(format!("{} has a `drop` method, and a map keeps a copy of its keys", self.show(t))));
                }
                self.fields(t)?.iter().map(|(_, field)| *field).collect()
            }
            T::Option(_) | T::Union(..) => self.fields(t)?.iter().map(|(_, field)| *field).collect(),
            _ => return Ok(Some(format!("nothing says when one {} is the same as another", self.show(t)))),
        };
        for part in parts {
            if let Some(why) = self.unfit(part, used, seen)? {
                return Ok(Some(why));
            }
        }
        Ok(None)
    }
}
