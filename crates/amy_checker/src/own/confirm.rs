//! Confirms what the check of the types took fields to be after `if (user.city != null)`; see `follow.rs`.
//!
//! `Flow::facts` has what is certain about fields at one point of the function. A test adds to it on the way that it leads to. What
//! changes a place takes away all that is known about the place and what is in it, whether the program names it, borrows it to change it or calls
//! something that does. Something held by the place, such as the name of a city, says nothing about the place. While something else can still
//! change a place, nobody can look at it, and what was moved away cannot be used before it has a new value. Nothing that borrows has a `drop`,
//! so the end of a block changes nothing.
//!
//! What is known when a loop starts has to hold in every round, so a change anywhere in it counts from the start. The same goes for an arrow
//! function, which can run any number of times. It relies on what is known where it is made: from there on it borrows what it uses, so nobody
//! else can change that.
use super::{Pass, Path, Step};
use crate::{update::UNCHANGED, Implied};
use amy_ast::UnOp;
use amy_common::source::Span;
use amy_hir::types::{Ty, T};
use amy_hir::{Binding, Intrinsic, E, K, L};

/// That a place is not what has this number, as in `Known`.
pub(super) type Fact = (Path, usize);

/// What an arrow function relies on for one of the variables that it uses.
#[derive(Clone, PartialEq)]
pub(crate) struct Need {
    steps: Vec<Step>,
    tag: usize,
    at: Span,
}

impl Need {
    pub fn at(&self) -> Span {
        self.at
    }
}

impl Path {
    /// The same whether it goes through a borrow or not, since both are the same place.
    fn plain(mut self) -> Path {
        self.steps.retain(|step| *step != Step::Inside);
        self
    }
}

impl Pass<'_, '_> {
    /// Whether anything here relies on a check of a field. Most functions have no such place, and then nothing is noted.
    fn follows(&self) -> bool {
        !self.c.f.followed.is_empty()
    }

    fn plain_path(&self, place: &E) -> Option<Path> {
        Path::of(place, self.c).map(Path::plain)
    }

    /// Adds what `e` will change, wherever in it, before it was walked.
    fn changes(&self, e: &E, found: &mut Vec<(Path, Span)>) {
        match &e.k {
            K::Assign(place, _) | K::OpAssign(_, place, _) | K::Borrow(place, true) => self.changed_places(place, found),
            K::Intrinsic(Intrinsic::Write | Intrinsic::Drop | Intrinsic::Address, _, args) => args.iter().take(1).for_each(|place| self.changed_places(place, found)),
            K::Closure(captures) => {
                for (i, capture) in captures.iter().enumerate() {
                    if let K::Borrow(place, true) = &capture.k {
                        let parts = self.parts(e.ty, i, place, true).into_iter().filter(|(_, exclusive)| *exclusive);
                        found.extend(parts.map(|(path, _)| (path.plain(), capture.span)));
                    }
                }
                return;
            }
            _ => {}
        }
        e.each(&mut |child| self.changes(child, found));
    }

    fn changed_places(&self, place: &E, found: &mut Vec<(Path, Span)>) {
        match &place.k {
            K::If(_, a, b) => {
                self.changed_places(a, found);
                self.changed_places(b, found);
            }
            K::Seq(_, result) => self.changed_places(result, found),
            _ => found.extend(self.plain_path(place).map(|path| (path, place.span))),
        }
    }

    /// Finds out what a function changes of the variables around it, before it is walked.
    pub(super) fn look_ahead(&mut self, code: &E) {
        if self.follows() && self.locals.iter().any(|l| [Binding::Captured, Binding::Taken].contains(&l.binding)) {
            let mut ahead = Vec::new();
            self.changes(code, &mut ahead);
            self.ahead = ahead;
        }
    }

    /// Forgets what a loop changes anywhere, before its first round.
    pub(super) fn forget_ahead(&mut self, code: &E) {
        if self.flow.facts.is_empty() {
            return;
        }
        let mut ahead = Vec::new();
        self.changes(code, &mut ahead);
        for (path, at) in ahead {
            self.forget(&path, at);
        }
    }

    /// Forgets what is known about `path` and all in it, which something at `at` may change.
    pub(super) fn forget(&mut self, path: &Path, at: Span) {
        if self.flow.facts.is_empty() {
            return;
        }
        let path = path.clone().plain();
        let (gone, left) = std::mem::take(&mut self.flow.facts).into_iter().partition(|(known, _)| path.contains(known));
        self.flow.facts = left;
        let gone: Vec<Fact> = gone;
        self.lost.extend(gone.into_iter().map(|(known, _)| (known, at)));
    }

    pub(super) fn learn(&mut self, facts: Option<Vec<Fact>>) {
        for fact in facts.unwrap_or_default() {
            if !self.flow.facts.contains(&fact) {
                self.flow.facts.push(fact);
            }
        }
    }

    /// What a condition says where it holds and where it does not, before it was walked.
    pub(super) fn told(&self, condition: &E) -> [Option<Vec<Fact>>; 2] {
        if self.follows() { [true, false].map(|holds| self.told_if(condition, holds)) } else { [None, None] }
    }

    /// What is certain once `e` came to `holds`. `None` if it cannot.
    fn told_if(&self, e: &E, holds: bool) -> Option<Vec<Fact>> {
        // What `before` says still holds after `then`, unless that changes it.
        let after = |before: Option<Vec<Fact>>, then: &E, more: Option<Vec<Fact>>| {
            let (mut facts, mut changes) = (before?, Vec::new());
            let more = more?;
            if !facts.is_empty() {
                self.changes(then, &mut changes);
                facts.retain(|(path, _)| !changes.iter().any(|(changed, _)| changed.contains(path)));
            }
            facts.extend(more);
            Some(facts)
        };
        match &e.k {
            K::Bool(b) => (*b == holds).then(Vec::new),
            K::Un(UnOp::Not, e) => self.told_if(e, !holds),
            // `a && b` is `a ? b : false`.
            K::If(condition, a, b) => {
                let a = after(self.told_if(condition, true), a, self.told_if(a, holds));
                let b = after(self.told_if(condition, false), b, self.told_if(b, holds));
                match (a, b) {
                    (Some(a), Some(b)) => Some(a.into_iter().filter(|fact| b.contains(fact)).collect()),
                    (a, b) => a.or(b),
                }
            }
            K::IsMember(place, i) => {
                let path = self.plain_path(place).filter(|path| !path.steps.is_empty() && !path.steps.contains(&Step::Apart));
                let others = |path: Path| if holds { self.other_tags(place.ty, *i).map(|tag| (path.clone(), tag)).collect() } else { vec![(path, i + 1)] };
                Some(path.map_or(Vec::new(), others))
            }
            _ => Some(Vec::new()),
        }
    }

    /// The numbers of what a choice cannot be if it is its member `i`: null, or the other members.
    fn other_tags(&self, choice: Ty, i: usize) -> impl Iterator<Item = usize> + use<> {
        let nullable = self.c.types.nullable(choice).is_some();
        let members = if nullable { 0 } else { self.c.shapes.fields[&choice].len() };
        nullable.then_some(0).into_iter().chain((1..=members).filter(move |tag| *tag != i + 1))
    }

    /// Notes what a place is known to be after it got a new value.
    pub(super) fn learn_value(&mut self, place: &E, member: Option<usize>) {
        if self.follows()
            && let (Some(i), Some(path)) = (member, self.plain_path(place))
            && !path.steps.contains(&Step::Apart)
        {
            let facts = self.other_tags(place.ty, i).map(|tag| (path.clone(), tag)).collect();
            self.learn(Some(facts));
        }
    }

    /// Confirms what the check of the types relied on for `place` and everything it is in.
    pub(super) fn confirm(&mut self, place: &E) {
        if !self.follows() {
            return;
        }
        let mut e = place;
        loop {
            e = match &e.k {
                K::Member(whole, i) => {
                    // Constants have no path. Nothing changes them.
                    if self.c.f.followed.contains(&e.span) && let Some(path) = self.plain_path(whole) {
                        for tag in self.other_tags(whole.ty, *i).collect::<Vec<_>>() {
                            self.confirm_fact(path.clone(), tag, e.span);
                        }
                    }
                    whole
                }
                K::Field(whole, _) | K::Index(whole, _) | K::Deref(whole) | K::Seq(_, whole) => whole,
                _ => return,
            };
        }
    }

    /// Confirms what the arrow function of type `ty` relies on for the variable at `place`, which it has as its number `i`.
    pub(super) fn confirm_body(&mut self, ty: Ty, i: usize, place: &E) {
        let T::Closure(id, _) = *self.c.types.kind(ty) else { unreachable!("a closure has a type of its own") };
        let needs: Vec<_> = self.c.closures[id].needs.iter().filter(|(of, _)| *of == i).map(|(_, need)| need.clone()).collect();
        for Need { steps, tag, at } in needs {
            let mut path = self.plain_path(place).expect("a variable is a place");
            path.steps.extend(steps);
            self.confirm_fact(path, tag, at);
        }
    }

    fn confirm_fact(&mut self, path: Path, tag: usize, at: Span) {
        if self.flow.facts.iter().any(|(known, other)| *other == tag && *known == path) {
            return;
        }
        let ahead = self.ahead.iter().find(|(changed, _)| changed.contains(&path)).map(|(_, by)| *by);
        let around = [Binding::Captured, Binding::Taken].contains(&self.locals[path.root].binding);
        if around && ahead.is_none() {
            // The function around this one has to know, where it makes this one.
            self.used.needs.push((path.root, Need { steps: path.steps, tag, at }));
            return;
        }
        // Another attempt follows anyway, in which a line of `update.rs` is what is written, and may need no such check.
        if self.locals.iter().any(|l| l.name.text() == UNCHANGED && self.c.found.contains(&Implied::Copied(l.span))) {
            return;
        }
        let lost = self.lost.iter().rev().find(|(known, _)| *known == path).map(|(_, by)| *by);
        self.c.imply(Implied::Unsure(at, lost.or(ahead).unwrap_or_default()));
    }
}

/// Which variable each of the `needs` is about, as the position that `at` gives it.
pub(crate) fn numbered(needs: Vec<(L, Need)>, at: impl Fn(L) -> usize) -> Vec<(usize, Need)> {
    needs.into_iter().map(|(l, need)| (at(l), need)).collect()
}
