//! What is known about a place after a check: in `if (user.city != null) print(user.city.name)`, the field is a `City`.
//!
//! Two passes share the work. While types are checked, a place counts as what the last check said, until something here is seen to
//! change it. For a field that is not enough: a call can change what it is given although it does not say `mut`, and so can another
//! name for the same value. So every place that relies on what is known of a field is noted in `followed`. The pass over ownership walks
//! the code in the order in which it runs and sees every change, so it has the last word: see `own/confirm.rs`. Where it does not agree,
//! the next attempt does without the check there: see `Implied::Unsure`.
use super::{Checker, Implied, Known};
use amy_ast::UnOp;
use amy_common::source::{Res, Span};
use amy_hir::types::Ty;
use amy_hir::{E, K, L};

/// Something that can be followed: a variable, a constant, or a field in one of them, however deep.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Spot {
    pub root: Root,
    /// An index into `Checker::paths`, or 0 for the whole.
    path: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Root {
    Local(L),
    /// The value of a constant, which nothing changes.
    Table(usize),
}

impl Spot {
    pub fn of(l: L) -> Spot {
        Spot { root: Root::Local(l), path: 0 }
    }

    pub fn is_field(self) -> bool {
        self.path != 0
    }
}

/// What a comparison with `null` compares.
fn compared(e: &E) -> Option<&E> {
    match &e.k {
        K::IsMember(place, 0) => Some(place),
        K::Un(UnOp::Not, e) => compared(e),
        _ => None,
    }
}

impl Checker<'_> {
    /// What `place` is, if that can be followed. A field of which nothing was ever known is only one if `new`.
    pub(super) fn spot(&mut self, place: &E, new: bool) -> Option<Spot> {
        match &place.k {
            K::Local(l) => Some(Spot::of(*l)),
            K::Deref(whole) if let K::Table(table) = whole.k => Some(Spot { root: Root::Table(table), path: 0 }),
            K::Deref(whole) | K::Member(whole, _) => self.spot(whole, new),
            K::Field(whole, i) => {
                let Spot { root, path } = self.spot(whole, new)?;
                let field = (path, self.fields(whole.ty).ok()?[*i].0);
                // ponytail: looks at all of them; a map if a program ever compares thousands of different fields.
                let known = self.paths.iter().position(|other| *other == field);
                let path = known.or_else(|| new.then_some(self.paths.len()))?;
                if path == self.paths.len() {
                    self.paths.push(field);
                }
                Some(Spot { root, path })
            }
            _ => None,
        }
    }

    /// Whether the field at `path` is `whole`, or in it.
    fn is_within(&self, mut path: usize, whole: usize) -> bool {
        while path != whole && path != 0 {
            path = self.paths[path].0;
        }
        path == whole
    }

    /// What is known here about a variable or constant and its fields: of which path, and what that is not.
    pub(super) fn known_about(&self, root: Root) -> impl Iterator<Item = (usize, usize)> + '_ {
        let here = self.f.known.iter().filter(move |(spot, _)| spot.root == root).map(|(spot, tag)| (spot.path, *tag));
        here.chain(self.captures().iter().filter(move |c| Root::Local(c.local) == root).flat_map(|c| c.known.iter().copied()))
    }

    /// What a place is known not to be at this point; see `Known`.
    pub(super) fn excluded(&self, spot: Spot) -> Vec<usize> {
        self.known_about(spot.root).filter(|(path, _)| *path == spot.path).map(|(_, tag)| tag).collect()
    }

    /// What a field is known to be, unless the context wants the whole.
    pub(super) fn known_field(&mut self, field: E, hint: Option<Ty>) -> Res<E> {
        if self.paths.len() == 1 || !self.types.is_choice(field.ty) {
            return Ok(field);
        }
        let Some(spot) = self.spot(&field, false) else { return Ok(field) };
        let (excluded, span, whole) = (self.excluded(spot), field.span, field.ty);
        if excluded.is_empty() || self.unsure(span).is_some() {
            return Ok(field);
        }
        let part = self.part_known(field, &excluded, hint)?;
        if part.ty != whole {
            self.f.followed.insert(span);
        }
        Ok(part)
    }

    /// The whole place again, where `known_field` gave what it is known to be.
    pub(super) fn whole_field(&self, mut e: E) -> E {
        while self.f.followed.contains(&e.span) {
            e = match e.k {
                K::Member(whole, _) => *whole,
                K::Deref(member) if matches!(member.k, K::Member(..)) => *member,
                k => return E { k, ..e },
            };
        }
        e
    }

    /// Notes what the comparison `e` with `null` says, for where it holds and where it does not.
    pub(super) fn note_null(&mut self, e: &E, is_null: bool, yes: &mut Known, no: &mut Known) {
        let Some(spot) = compared(e).and_then(|place| self.spot(place, true)) else { return };
        let (null, present) = if is_null { (yes, no) } else { (no, yes) };
        present.push((spot, 0));
        if spot.is_field() {
            null.retain(|fact| *fact != (spot, 0));
        }
    }

    /// Forgets what may be different once something changed `place`.
    pub(super) fn forget(&mut self, place: &E) {
        if self.f.known.is_empty() {
            return;
        }
        let Some(spot) = self.spot(place, false) else { return };
        let behind = if let K::Deref(borrow) = &place.k { borrow } else { place };
        // A change to a city can change what is known about its fields, but not make `user.city` null.
        let within = matches!(behind.k, K::Member(..));
        for (known, tag) in std::mem::take(&mut self.f.known) {
            if known.root != spot.root || !self.is_within(known.path, spot.path) || within && known == spot {
                self.f.known.push((known, tag));
            } else if known.is_field() {
                self.f.forgotten.push((known, place.span));
            }
        }
    }

    /// What may have changed a place that is used at `span` after it was checked, if the pass over ownership found something.
    fn unsure(&self, span: Span) -> Option<Span> {
        // ponytail: looks at all that is implied, but only for a field that was checked.
        self.implied.iter().filter_map(|implied| if let Implied::Unsure(at, by) = *implied { (at == span).then_some(by) } else { None }).min_by_key(|by| by.lo)
    }

    /// What may have changed `place` after it was checked, for an error about that.
    pub(super) fn changed_by(&mut self, place: &E) -> Option<(Span, &'static str)> {
        let spot = self.spot(place, false).filter(|spot| spot.is_field())?;
        let forgotten = self.f.forgotten.iter().rev().find(|(other, _)| *other == spot).map(|(_, by)| *by);
        let by = self.unsure(place.span).or(forgotten).filter(|by| *by != Span::default())?;
        Some((by, "it was checked, but this may have changed it since"))
    }

    /// Whether `l` holds what a field was known to be. If the program goes on as if that were not known, the next attempt does too.
    pub(super) fn doubt(&mut self, l: L) -> bool {
        let claimed = self.f.claimed.iter().find(|(other, _)| *other == l).map(|(_, span)| *span);
        claimed.is_some_and(|span| self.imply(Implied::Unsure(span, Span::default())))
    }

    /// What is only known about fields. Which of them a function changes shows once it is finished, so that is left to the pass over
    /// ownership.
    pub(super) fn known_fields(&self) -> Known {
        self.f.known.iter().copied().filter(|(spot, _)| spot.is_field()).collect()
    }

    /// Whether `place` can be compared where it is, without a variable for it.
    pub(super) fn can_follow(&mut self, place: &E) -> bool {
        self.spot(place, true).is_some()
    }

    /// The part of `place` that is left if it is none of the `excluded`, unless the context wants the whole.
    pub(super) fn part_known(&mut self, mut place: E, excluded: &[usize], hint: Option<Ty>) -> Res<E> {
        let whole = |c: &mut Self, ty| hint.is_some_and(|t| c.types.is_choice(t) && c.types.can_unify(ty, t));
        if self.types.nullable(place.ty).is_some() {
            if !excluded.contains(&0) || whole(self, place.ty) {
                return Ok(place);
            }
            place = self.member(place, 0)?;
        }
        if self.types.is_union(place.ty) && !whole(self, place.ty) {
            let left: Vec<_> = self.tags(place.ty).filter(|tag| !excluded.contains(tag)).collect();
            if let [only] = left[..] {
                return self.member(place, only - 1);
            }
        }
        Ok(place)
    }
}
