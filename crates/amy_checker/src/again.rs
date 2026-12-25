//! Makes a loop of each function that calls itself last, so that it needs no more stack, however often it does so. LLVM does it
//! for some of them, but only when it optimizes, and never if something is left to be freed. Here it is a promise, and every
//! code generator gets the same code.
//!
//! `return f(a, b)` in `f` becomes: work out `a` and `b`, free the variables, give the parameters their new values, start again.
//! So variables are freed earlier than after a call. It is only done if nobody can notice that: neither because freeing them
//! does something else, such as a `drop` that prints, nor because an argument borrows from one of them.
//!
//! This happens after the ownership check, when the code says what is freed where. `amy tla` gets the program without this step.
use crate::facts::{Works, LOUD};
use crate::{node, Program};
use amy_ast::intern::{Map, Name, Set};
use amy_common::source::{Sources, Span};
use amy_hir::types::{NEVER, T, VOID};
use amy_hir::{Binding, Callee, Local, E, K, L};

/// Returns how many functions became loops.
pub fn repeat(program: &mut Program, sources: &Sources) -> usize {
    let (mut works, mut count) = (Works::default(), 0);
    for id in std::mem::take(&mut program.recursive) {
        let function = &program.functions[id];
        if gives_address(program, &function.code) {
            continue;
        }
        let mut values = Map::default();
        note_values(&function.code, &mut values);
        let mut repeater = Repeater { program, sources, works: &mut works, id, locals: function.locals.clone(), values, caught: false, found: false };
        let mut code = function.code.clone();
        repeater.look(&mut code);
        if function.ret == VOID && let Some(again) = repeater.end(&code, &[]) {
            code = again;
        }
        if let Repeater { locals, found: true, .. } = repeater {
            let function = &mut program.functions[id];
            (function.code, function.locals, function.repeats) = (code, locals, true);
            count += 1;
        }
    }
    count
}

/// Whether `unsafe` code took the address of a variable, so that nobody knows who has it.
fn gives_address(program: &Program, e: &E) -> bool {
    let mut found = matches!(e.k, K::Borrow(..)) && matches!(program.types.kind(e.ty), T::Ptr(_));
    e.each(&mut |child| found = found || gives_address(program, child));
    found
}

/// Collects everything that each variable is set to.
fn note_values<'p>(e: &'p E, values: &mut Map<L, Vec<&'p E>>) {
    match &e.k {
        K::Let(l, Some(value)) => values.entry(*l).or_default().push(value),
        K::Assign(place, value) | K::Replace(place, value) if let K::Local(l) = place.k => values.entry(l).or_default().push(value),
        _ => {}
    }
    e.each(&mut |child| note_values(child, values));
}

/// Whether this is what the ownership check adds to free something, and nothing else.
fn is_drop(e: &E) -> bool {
    match &e.k {
        K::Drop(_) | K::Free(_) | K::Void => true,
        K::Block(all) => all.iter().all(is_drop),
        K::If(cond, a, b) => matches!(cond.k, K::IsMember(..)) && is_drop(a) && is_drop(b),
        _ => false,
    }
}

/// Whether an error only leaves the function here.
fn passes_on(failed: &E, error: L) -> bool {
    let code = if let K::Block(code) = &failed.k { &code[..] } else { std::slice::from_ref(failed) };
    code.split_last().is_some_and(|(last, drops)| matches!(last.k, K::Throw(l) if l == error) && drops.iter().all(is_drop))
}

struct Repeater<'p, 'w> {
    program: &'p Program,
    sources: &'p Sources,
    works: &'w mut Works,
    /// The function, and its variables with those that were added.
    id: usize,
    locals: Vec<Local>,
    values: Map<L, Vec<&'p E>>,
    /// Whether an error here is caught in the same function.
    caught: bool,
    found: bool,
}

impl Repeater<'_, '_> {
    /// Looks for every `return`.
    fn look(&mut self, e: &mut E) {
        if let K::Catch(body, handler) = &mut e.k {
            let outside = std::mem::replace(&mut self.caught, true);
            self.look(body);
            self.caught = outside;
            return self.look(handler);
        }
        e.each_mut(&mut |child| self.look(child));
        let again = match &e.k {
            K::Return(Some(value)) => self.end(value, &[]),
            K::Block(code) => code.iter().enumerate().find_map(|(at, e)| if let K::Return(value) = &e.k { Some((at, value)) } else { None }).and_then(|(at, value)| self.end_of(&code[..at], value.as_deref(), &[])),
            _ => None,
        };
        if let Some(again) = again {
            *e = again;
        }
    }

    /// What runs instead of `e` if the function then only frees `drops` and returns the value of `e`. `None` if it does not call
    /// itself there.
    fn end(&mut self, e: &E, drops: &[E]) -> Option<E> {
        match &e.k {
            K::Call(Callee::Fn(id), args) if *id == self.id => self.again(args, drops, e.span),
            K::Check(call, error, failed) if !self.caught && passes_on(failed, *error) => self.end(call, drops),
            K::Seq(code, value) => self.end_of(code, Some(value), drops),
            K::Block(code) => self.end_of(code, None, drops),
            K::If(cond, yes, no) => {
                let ways = [self.end(yes, drops), self.end(no, drops)];
                if let [None, None] = ways {
                    return None;
                }
                let [new_yes, new_no] = ways;
                let yes = new_yes.unwrap_or_else(|| self.finish(yes, drops));
                let no = new_no.unwrap_or_else(|| self.finish(no, drops));
                Some(node(K::If(cond.clone(), yes.into(), no.into()), NEVER, e.span))
            }
            _ => None,
        }
    }

    /// The same for statements that `value` follows, which may be a variable that keeps the last result while others are freed.
    fn end_of(&mut self, code: &[E], value: Option<&E>, drops: &[E]) -> Option<E> {
        let start = code.len() - code.iter().rev().take_while(|e| is_drop(e)).count();
        let kept = match (code[..start].last().map(|last| &last.k), value) {
            (Some(K::Let(kept, Some(last))), Some(E { k: K::Local(l), .. })) if kept == l => Some(&**last),
            (Some(_), None) => code[..start].last(),
            _ => None,
        };
        let (before, again) = match (kept, value) {
            (Some(last), _) => (&code[..start - 1], self.end(last, &[&code[start..], drops].concat())?),
            (None, Some(value)) => (code, self.end(value, drops)?),
            (None, None) => return None,
        };
        let span = again.span;
        Some(node(K::Block(before.iter().cloned().chain([again]).collect()), NEVER, span))
    }

    /// The way out for a side of an `if` that has no such call.
    fn finish(&mut self, e: &E, drops: &[E]) -> E {
        let mut code = Vec::new();
        let value = if e.ty == VOID || e.ty == NEVER {
            code.push(e.clone());
            None
        } else if drops.is_empty() {
            Some(e.clone().into())
        } else {
            Some(self.keep(&mut code, e).into())
        };
        code.extend_from_slice(drops);
        code.push(node(K::Return(value), NEVER, e.span));
        node(K::Block(code), NEVER, e.span)
    }

    /// Puts a value into a new variable, and returns that.
    fn keep(&mut self, code: &mut Vec<E>, value: &E) -> E {
        let l = self.locals.len();
        self.locals.push(Local { name: Name::new("(hidden)"), ty: value.ty, binding: Binding::Temporary, span: value.span });
        code.push(node(K::Let(l, Some(value.clone().into())), VOID, value.span));
        node(K::Local(l), value.ty, value.span)
    }

    /// Starts the function again with these arguments.
    fn again(&mut self, args: &[E], drops: &[E], span: Span) -> Option<E> {
        if !drops.iter().all(|e| self.is_quiet(e)) || !args.iter().all(|arg| self.outlives(arg, &mut Set::default())) {
            return None;
        }
        self.found = true;
        let (mut code, mut moves) = (Vec::new(), Vec::new());
        for (arg, l) in args.iter().zip(&self.program.functions[self.id].params) {
            // Mostly some are passed on as they are.
            let same = if let K::Borrow(place, _) = &arg.k && let K::Deref(borrow) = &place.k { borrow } else { arg };
            if !matches!(same.k, K::Local(passed) if passed == *l) {
                // Others may be made of what this one was, so all are worked out first.
                let value = self.keep(&mut code, arg);
                moves.push(node(K::Assign(node(K::Local(*l), self.locals[*l].ty, arg.span).into(), value.into()), VOID, arg.span));
            }
        }
        code.extend_from_slice(drops);
        code.append(&mut moves);
        code.push(node(K::Again, NEVER, span));
        Some(node(K::Block(code), NEVER, span))
    }

    /// Whether nobody notices when this is freed.
    fn is_quiet(&mut self, e: &E) -> bool {
        if let K::Drop(place) = &e.k {
            return self.works.of_drop(self.program, self.sources, place.ty) & LOUD == 0;
        }
        let mut quiet = true;
        e.each(&mut |child| quiet = quiet && self.is_quiet(child));
        quiet
    }

    /// Whether a value can still be used when all variables of the function are gone: it borrows nothing, or only what the
    /// caller lent. `seen` are the variables that are being looked at.
    fn outlives(&self, e: &E, seen: &mut Set<L>) -> bool {
        let types = &self.program.types;
        if !types.borrows(e.ty) {
            // Nobody knows where a raw pointer leads.
            return !matches!(types.kind(e.ty), T::Ptr(_));
        }
        match &e.k {
            K::Str(_) | K::Table(_) | K::Null => true,
            K::Local(l) if self.program.functions[self.id].params.contains(l) => true,
            K::Local(l) => !seen.insert(*l) || self.values.get(l).is_some_and(|values| values.iter().all(|value| self.outlives(value, seen))),
            K::Borrow(place, _) => self.is_lent(place, seen),
            K::Field(e, _) | K::Member(e, _) | K::Deref(e) | K::Choice(_, e) | K::Seq(_, e) | K::Check(e, ..) => self.outlives(e, seen),
            K::If(_, a, b) => self.outlives(a, seen) && self.outlives(b, seen),
            K::Struct(fields) => fields.iter().all(|(_, e)| self.outlives(e, seen)),
            // What a function returns can only be borrowed from what it was given.
            K::Closure(parts) | K::Call(Callee::Fn(_), parts) => parts.iter().all(|e| self.outlives(e, seen)),
            _ => false,
        }
    }

    /// Whether a place is a part of what the caller lent.
    fn is_lent(&self, place: &E, seen: &mut Set<L>) -> bool {
        match &place.k {
            K::Str(_) | K::Table(_) => true,
            K::Deref(borrow) => self.outlives(borrow, seen),
            K::Field(whole, _) | K::Member(whole, _) | K::Index(whole, _) => self.is_lent(whole, seen),
            _ => false,
        }
    }
}
