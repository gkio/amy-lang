//! What a function changes of what it was given to change. After `const text = this.text`, a call of `this.skip()` that only
//! moves on to the next byte leaves the text alone, so it needs no copy.
//!
//! The ownership pass cannot know that yet when it gets to the call. It notes the text as spared and goes on. Once all functions
//! are through that pass, their code says what they change, and a text that one of them does change is copied in the next attempt.
//!
//! It errs on the safe side: a function changes what it borrows for changing, moves out or takes the address of, and all of
//! what it gives to code that cannot be looked into. So what it returns can change nothing else either. Only what it passes on to
//! a known function is followed there.
use super::own::{Path, Step};
use super::{Checker, Implied, State, Why};
use amy_ast::intern::{Map, Set};
use amy_common::source::Span;
use amy_hir::types::T;
use amy_hir::{Binding, Callee, Function, E, K};
use std::collections::hash_map::Entry;

/// How a function gets something to change.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Way {
    /// As the parameter with this number.
    Passed(usize),
    /// As the variable with this number of those around an arrow function that it uses.
    Around(usize),
}

/// Texts that are only borrowed while a function gets to change something that they are in.
pub(super) struct Spared {
    /// What has to be a copy if the function changes the text, and where that is in what the function gets.
    pub texts: Vec<(Span, Vec<Step>)>,
    pub why: Why,
    /// `None` if this was only checked for mistakes and is not part of the program.
    pub to: Option<(usize, Way)>,
}

/// A part of something, as a function gets it.
type Part = ((usize, Way), Vec<Step>);

#[derive(PartialEq)]
struct Change {
    path: Path,
    /// The function that it is passed on to. Without one, it counts as changed.
    by: Option<(usize, Way)>,
}

impl Checker<'_> {
    /// Notes which of the texts that were spared have to be copied after all. Adds all of them to `spared`.
    pub(super) fn settle_spared(&mut self, spared: &mut Map<Span, Why>) {
        let (mut changes, mut known) = (Map::default(), Map::default());
        for Spared { texts, why, to } in std::mem::take(&mut self.spared) {
            let mut is_changed = |steps: &[Step]| to.is_some_and(|to| self.is_changed_by((to, steps.to_vec()), &mut changes, &mut known));
            // The others may be parts of the first one, and then of its copy. Where not every function was checked, nobody knows yet
            // what they change.
            if !self.ended_early && let Some((place, _)) = texts.iter().find(|(_, steps)| is_changed(steps)) {
                self.copy_text(*place, why);
            }
            for (place, _) in texts {
                spared.entry(place).or_insert(why);
            }
        }
    }

    /// Whether the code of `after` changes only what that of `before` does too, which is another version of the same function.
    pub(super) fn changes_no_more(&self, before: &Function, after: &Function) -> bool {
        let before = Look::at(self, before);
        Look::at(self, after).iter().all(|change| before.contains(change))
    }

    /// Has the text named at `place` copied from the next attempt on.
    pub(super) fn copy_text(&mut self, place: Span, why: Why) {
        if self.imply(Implied::Copied(place)) {
            self.copied.entry(place).or_insert(why);
        }
    }

    /// Whether a function can change this part of what it gets. `changes` is what each function does by itself, and `known`
    /// what was found out before.
    fn is_changed_by(&self, asked: Part, changes: &mut Map<usize, Vec<Change>>, known: &mut Map<Part, bool>) -> bool {
        let (mut next, mut seen) = (vec![asked.clone()], Set::default());
        while let Some(part) = next.pop() {
            let answer = known.get(&part).copied().or_else(|| if seen.insert(part.clone()) { self.passes_on(&part, changes, &mut next) } else { Some(false) });
            if answer == Some(true) {
                known.insert(asked, true);
                return true;
            }
        }
        known.extend(seen.into_iter().map(|part| (part, false)));
        false
    }

    /// Whether a function changes this part, or `None` if that is up to those that it passes it on to, which are added to `next`.
    fn passes_on(&self, ((function, way), steps): &Part, changes: &mut Map<usize, Vec<Change>>, next: &mut Vec<Part>) -> Option<bool> {
        let State::Done(code) = &self.instances[*function].state else { return Some(true) };
        // An array changes its items through an address, so its methods do not say which part that is.
        if steps.first().is_some_and(Step::is_apart) {
            return Some(true);
        }
        let l = match way {
            Way::Passed(i) => code.params[*i],
            Way::Around(i) => (0..code.locals.len()).filter(|l| code.locals[*l].binding == Binding::Captured).nth(*i).expect("it uses that many"),
        };
        match self.types.kind(code.locals[l].ty) {
            T::Ref(_) => return Some(false),
            T::Mut(_) => {}
            _ => return Some(true),
        }
        let changes = match changes.entry(*function) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => new.insert(Look::at(self, code)),
        };
        for Change { path, by } in changes.iter().filter(|change| change.path.root == l) {
            // The first step is the one through the borrow.
            let path = path.steps.get(1..).unwrap_or_default();
            if path.iter().zip(steps).any(|(a, b)| a != b) {
                continue;
            }
            match by {
                Some(by) if path.len() <= steps.len() => next.push((*by, steps[path.len()..].to_vec())),
                _ => return Some(true),
            }
        }
        None
    }
}

/// Collects what the code of one function changes in variables that hold a borrow.
struct Look<'c, 'a> {
    c: &'c Checker<'a>,
    code: &'c Function,
    changes: Vec<Change>,
}

impl<'c, 'a> Look<'c, 'a> {
    fn at(c: &'c Checker<'a>, code: &'c Function) -> Vec<Change> {
        let mut look = Look { c, code, changes: Vec::new() };
        look.value(&code.code);
        look.changes
    }

    fn change(&mut self, place: &E, by: Option<(usize, Way)>) {
        if let Some(path) = Path::of(place, self.c)
            && let T::Mut(_) = self.c.types.kind(self.code.locals[path.root].ty)
        {
            self.changes.push(Change { path, by });
        }
    }

    /// Somebody gets a place for changing, or its address.
    fn give(&mut self, place: &E, by: Option<(usize, Way)>) {
        if let Some(path) = Path::of(place, self.c)
            && let T::Ref(_) = self.c.types.kind(self.code.locals[path.root].ty)
        {
            // Only an address can be of what is borrowed for reading. After `const names = this.names`, that may be a part of
            // anything the function got.
            let changing = (0..self.code.locals.len()).filter(|l| matches!(self.c.types.kind(self.code.locals[*l].ty), T::Mut(_)));
            self.changes.extend(changing.map(|root| Change { path: Path { root, steps: Vec::new() }, by: None }));
        }
        self.change(place, by);
        self.base(place);
    }

    fn value(&mut self, e: &E) {
        match &e.k {
            _ if e.is_place() => {
                // Anything but a number or a borrow for reading moves out, or leads to where it can be changed.
                let harmless = matches!(self.c.types.kind(e.ty), T::Void | T::Never | T::Bool | T::Int { .. } | T::Float(_) | T::Enum(_) | T::Ref(_));
                if !harmless {
                    self.change(e, None);
                }
                self.base(e);
            }
            K::Assign(place, value) | K::Replace(place, value) | K::OpAssign(_, place, value) => {
                self.change(place, None);
                self.base(place);
                self.value(value);
            }
            K::Drop(place) | K::Free(place) => {
                self.change(place, None);
                self.base(place);
            }
            K::Borrow(place, true) => self.give(place, None),
            K::Borrow(place, false) | K::IsNull(place) | K::IsMember(place, _) => self.base(place),
            K::Call(callee, args) => {
                for (i, arg) in args.iter().enumerate() {
                    self.passed(arg, if let Callee::Fn(function) = callee { Some((*function, Way::Passed(i))) } else { None });
                }
            }
            K::Closure(captures) => {
                let T::Closure(id, _) = *self.c.types.kind(e.ty) else { unreachable!("a closure has a type of its own") };
                for (i, capture) in captures.iter().enumerate() {
                    self.passed(capture, Some((self.c.closures[id].function, Way::Around(i))));
                }
            }
            _ => e.each(&mut |child| self.value(child)),
        }
    }

    fn passed(&mut self, e: &E, by: Option<(usize, Way)>) {
        match &e.k {
            K::Borrow(place, true) => self.give(place, by),
            _ => self.value(e),
        }
    }

    /// Looks at what is evaluated on the way to a place.
    fn base(&mut self, e: &E) {
        match &e.k {
            K::Local(_) => {}
            K::Index(array, i) => {
                self.value(i);
                if let T::Ptr(_) = self.c.types.kind(array.ty) { self.value(array) } else { self.base(array) }
            }
            K::Field(whole, _) | K::Member(whole, _) | K::Deref(whole) => self.base(whole),
            _ => self.value(e),
        }
    }
}
