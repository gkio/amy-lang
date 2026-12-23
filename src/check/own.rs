//! Ownership. A value that needs dropping has exactly one owner, and is dropped when that owner
//! goes away. This pass decides where that is.
//!
//! It walks a checked function in the order it will run, tracking which locals still hold their
//! value, and rewrites the code until every drop is explicit. The code generator is left with
//! nothing to decide.
//!
//! A local moved on only some paths is dropped at the end of the others, so nothing has to
//! remember at run time whether it was. A borrow lasts for one call, so conflicts can only be
//! between the arguments of that call.
use super::{node, Checker, Shapes};
use crate::hir::{Intrinsic, Local, E, K, L};
use crate::intern::Name;
use crate::source::{err, Diag, Res, Span};
use crate::types::{BOOL, NEVER, T, VOID};

impl Checker<'_> {
    /// Makes the drops in a function body explicit. Returns the locals, with those it added.
    pub(super) fn own(&self, params: &[L], locals: Vec<Local>, code: &mut E) -> Res<Vec<Local>> {
        let mut pass = Pass { c: self, locals, owned: Vec::new(), flow: Flow::default(), loops: Vec::new(), loans: Vec::new() };
        for l in params {
            pass.declare(*l);
        }
        pass.scope(code, Pass::value)?;
        pass.close(code, 0)?;
        Ok(pass.locals)
    }
}

struct Pass<'c, 'a> {
    c: &'c Checker<'a>,
    locals: Vec<Local>,
    /// Locals in scope whose values need dropping, innermost last.
    owned: Vec<L>,
    flow: Flow,
    loops: Vec<Loop>,
    /// Places borrowed by the calls whose arguments are being evaluated.
    loans: Vec<Loan>,
}

/// What is known at one point of the function.
#[derive(Clone, Default)]
struct Flow {
    /// Locals whose value is gone, and where it went.
    moved: Moved,
    /// Whether this point cannot be reached.
    dead: bool,
}

type Moved = Vec<(L, Span)>;

struct Loop {
    /// How many owned locals were in scope outside the loop.
    outer: usize,
    /// The locals already moved when the loop starts.
    entry: Moved,
    /// For each `break` so far, the outer locals moved by then.
    breaks: Vec<Moved>,
}

struct Loan {
    path: Path,
    exclusive: bool,
    span: Span,
}

#[derive(PartialEq)]
struct Path {
    root: L,
    steps: Vec<Step>,
}

#[derive(PartialEq)]
enum Step {
    Field(usize),
    /// Some element. Which one is not tracked.
    Element,
    Inside,
}

impl Path {
    /// The memory a place names; `None` for temporaries and memory behind raw pointers.
    fn of(e: &E, c: &Checker) -> Option<Path> {
        let (base, step) = match &e.k {
            K::Local(l) => return Some(Path { root: *l, steps: Vec::new() }),
            K::Index(base, _) if matches!(c.types.kind(base.ty), T::Ptr(_)) => return None,
            K::Index(base, _) => (base, Step::Element),
            K::Field(base, i) => (base, Step::Field(*i)),
            K::Unwrap(base) | K::Deref(base) => (base, Step::Inside),
            _ => return None,
        };
        let mut path = Path::of(base, c)?;
        path.steps.push(step);
        Some(path)
    }

    /// Whether one contains the other.
    fn overlaps(&self, other: &Path) -> bool {
        self.root == other.root && self.steps.iter().zip(&other.steps).all(|(a, b)| a == b)
    }
}

impl Pass<'_, '_> {
    fn shapes(&self) -> &Shapes {
        &self.c.shapes
    }

    fn declare(&mut self, l: L) {
        if self.shapes().needs_drop(self.locals[l].ty) {
            self.owned.push(l);
        }
    }

    // ---- values and places ----

    /// Walks `e` as a value that passes to whoever uses it.
    fn value(&mut self, e: &mut E) -> Res<()> {
        if e.is_place() {
            self.place(e)?;
            return if self.shapes().needs_drop(e.ty) { self.take(e) } else { Ok(()) };
        }
        match &mut e.k {
            K::Borrow(..) => self.borrow(e)?,
            K::Call(_, args) => self.call(args)?,
            K::Intrinsic(..) => self.intrinsic(e)?,
            K::Assign(..) | K::OpAssign(..) => self.assign(e)?,
            K::If(..) => self.branch(e)?,
            K::Loop { .. } => self.repeat(e)?,
            K::Block(code) => {
                let outer = self.owned.len();
                for stmt in code {
                    self.statement(stmt)?;
                }
                self.close(e, outer)?;
            }
            K::Return(..) => self.return_(e)?,
            K::Break | K::Continue => self.jump(e)?,
            K::IsNull(place) => self.base(place)?,
            K::Let(..) => unreachable!("declarations are statements"),
            _ => {
                let mut result = Ok(());
                e.each_mut(&mut |child| {
                    if result.is_ok() {
                        result = self.value(child);
                    }
                });
                result?;
            }
        }
        self.flow.dead |= e.ty == NEVER;
        Ok(())
    }

    /// Walks a place without using up what it holds.
    fn place(&mut self, e: &mut E) -> Res<()> {
        match &mut e.k {
            K::Local(l) => match self.flow.moved.iter().find(|(m, _)| m == l) {
                Some((_, at)) => {
                    let msg = format!("`{}` no longer has a value here", self.locals[*l].name);
                    Err(Diag { span: e.span, msg, note: Some((*at, "it was moved here")) })
                }
                None => Ok(()),
            },
            K::Field(base, _) | K::Unwrap(base) | K::Deref(base) => self.base(base),
            K::Index(base, i) => {
                self.base(base)?;
                self.value(i)
            }
            _ => unreachable!("not a place"),
        }
    }

    /// Walks something that is only looked at: a place, or a temporary kept until the end of the
    /// scope.
    fn base(&mut self, e: &mut E) -> Res<()> {
        if e.is_place() {
            return self.place(e);
        }
        self.value(e)?;
        if self.shapes().needs_drop(e.ty) {
            let (save, local) = self.save(e);
            let K::Local(l) = local.k else { unreachable!() };
            self.owned.push(l);
            *e = node(K::Seq(vec![save], local.into()), e.ty, e.span);
        }
        Ok(())
    }

    /// Moves the value out of a place.
    fn take(&mut self, e: &E) -> Res<()> {
        match &e.k {
            K::Local(l) => {
                self.writable(e, "move")?;
                self.flow.moved.push((*l, e.span));
                Ok(())
            }
            K::Deref(b) => {
                let K::Local(l) = b.k else { unreachable!("references are only held by locals") };
                let name = self.locals[l].name;
                if name.text() == "this" {
                    return err(e.span, "this method only borrows `this`; declare it `own` to take the value");
                }
                err(e.span, format!("`{name}` is borrowed; declare the parameter `own` to take its value"))
            }
            _ => err(e.span, "this value is part of a larger one and cannot be moved out of it"),
        }
    }

    /// Checks that no borrow is in the way of changing or moving `e`.
    fn writable(&self, e: &E, action: &str) -> Res<()> {
        let Some(path) = Path::of(e, self.c) else { return Ok(()) };
        match self.loans.iter().find(|loan| loan.path.overlaps(&path)) {
            Some(loan) => {
                let msg = format!("cannot {action} `{}` here", self.locals[path.root].name);
                Err(Diag { span: e.span, msg, note: Some((loan.span, "this argument still borrows it")) })
            }
            None => Ok(()),
        }
    }

    fn borrow(&mut self, e: &mut E) -> Res<()> {
        let K::Borrow(place, exclusive) = &mut e.k else { unreachable!() };
        let (exclusive, ty) = (*exclusive, e.ty);
        if let K::If(..) = place.k {
            // Borrow whichever side is chosen, rather than move it out to borrow the copy.
            let K::If(cond, a, b) = std::mem::replace(&mut place.k, K::Void) else { unreachable!() };
            let [a, b] = [a, b].map(|side| {
                let span = side.span;
                node(K::Borrow(side, exclusive), ty, span).into()
            });
            e.k = K::If(cond, a, b);
            return self.branch(e);
        }
        self.base(place)?;
        if exclusive { self.writable(place, "change") } else { Ok(()) }
    }

    fn call(&mut self, args: &mut [E]) -> Res<()> {
        let outer = self.loans.len();
        for arg in args {
            self.value(arg)?;
            self.lend(arg);
        }
        // An exclusive borrow after another borrow was refused above; this is the other order.
        for (i, a) in self.loans.iter().enumerate().skip(outer) {
            let later = self.loans[i + 1..].iter().find(|b| a.exclusive && a.path.overlaps(&b.path));
            if let Some(b) = later {
                let msg = format!("`{}` is passed twice, once as `mut`", self.locals[b.path.root].name);
                return Err(Diag { span: b.span, msg, note: Some((a.span, "this argument can change it")) });
            }
        }
        self.loans.truncate(outer);
        Ok(())
    }

    /// Records what an evaluated argument borrows.
    fn lend(&mut self, arg: &E) {
        match &arg.k {
            K::Borrow(place, exclusive) => {
                if let Some(path) = Path::of(place, self.c) {
                    self.loans.push(Loan { path, exclusive: *exclusive, span: arg.span });
                }
            }
            K::If(_, a, b) => {
                self.lend(a);
                self.lend(b);
            }
            K::Seq(_, value) => self.lend(value),
            _ => {}
        }
    }

    /// Replaces the unsafe primitives by the plain operations they stand for. A place read or
    /// written by the code generator is copied bit for bit, which is what these ask for.
    fn intrinsic(&mut self, e: &mut E) -> Res<()> {
        let K::Intrinsic(kind, ty, args) = &mut e.k else { unreachable!() };
        let (kind, ty, mut args) = (*kind, *ty, std::mem::take(args));
        if let Some(place) = args.first_mut() {
            self.place(place)?;
        }
        if let Some(value) = args.get_mut(1) {
            self.value(value)?;
        }
        let mut args = args.into_iter().map(Box::new);
        let mut next = || args.next().expect("the checker counts arguments");
        e.k = match kind {
            Intrinsic::Size => return Ok(e.k = K::Intrinsic(kind, ty, Vec::new())),
            Intrinsic::NeedsDrop => K::Bool(self.shapes().needs_drop(ty)),
            Intrinsic::Read => next().k,
            Intrinsic::Write => K::Assign(next(), next()),
            Intrinsic::Drop => self.drop_(*next()).k,
            Intrinsic::Address => K::Borrow(next(), true),
        };
        Ok(())
    }

    fn assign(&mut self, e: &mut E) -> Res<()> {
        let (K::Assign(place, value) | K::OpAssign(_, place, value)) = &mut e.k else { unreachable!() };
        let outer = self.loans.len();
        // A local may be given a new value whether or not it still has one.
        if !matches!(place.k, K::Local(_)) {
            self.place(place)?;
            // Its address is already known, so nothing may move the memory it is in.
            if let Some(path) = Path::of(place, self.c).filter(|p| p.steps.contains(&Step::Element)) {
                self.loans.push(Loan { path, exclusive: true, span: place.span });
            }
        }
        self.value(value)?;
        self.loans.truncate(outer);
        self.writable(place, "change")?;
        if !self.shapes().needs_drop(place.ty) {
            return Ok(());
        }
        if let K::Local(l) = place.k {
            let moved = self.flow.moved.len();
            self.flow.moved.retain(|(m, _)| *m != l);
            if self.flow.moved.len() < moved {
                return Ok(());
            }
        }
        let K::Assign(place, value) = std::mem::replace(&mut e.k, K::Void) else { unreachable!("only numbers") };
        e.k = K::Replace(place, value);
        Ok(())
    }

    // ---- scopes ----

    fn statement(&mut self, e: &mut E) -> Res<()> {
        let outer = self.owned.len();
        if let K::Let(l, Some(init)) = &mut e.k {
            let l = *l;
            self.value(init)?;
            self.close(e, outer)?;
            self.declare(l);
            return Ok(());
        }
        self.value(e)?;
        if self.shapes().needs_drop(e.ty) {
            // Nothing uses the result, so it goes right away.
            let (save, local) = self.save(e);
            *e = node(K::Block(vec![save, self.drop_(local)]), VOID, e.span);
        }
        self.close(e, outer)
    }

    /// Walks `e` and drops the temporaries it leaves behind.
    fn scope(&mut self, e: &mut E, walk: fn(&mut Self, &mut E) -> Res<()>) -> Res<()> {
        let outer = self.owned.len();
        walk(self, e)?;
        self.close(e, outer)
    }

    /// Ends the scope of every owned local after the first `outer`, dropping them once `e` ran.
    fn close(&mut self, e: &mut E, outer: usize) -> Res<()> {
        let drops = self.drops(outer);
        if !drops.is_empty() && matches!(self.c.types.kind(e.ty), T::Ref(_) | T::Mut(_)) {
            return err(e.span, "this value would be freed before it is used; store it in a variable first");
        }
        let closed = self.owned.split_off(outer);
        self.flow.moved.retain(|(l, _)| !closed.contains(l));
        self.then(e, drops);
        Ok(())
    }

    /// Drops for the locals after the first `outer` that still have a value, latest first.
    fn drops(&self, outer: usize) -> Vec<E> {
        if self.flow.dead {
            return Vec::new();
        }
        let live = self.owned[outer..].iter().rev().filter(|l| !self.flow.moved.iter().any(|(m, _)| m == *l));
        live.map(|l| self.drop_local(*l)).collect()
    }

    fn drop_local(&self, l: L) -> E {
        let Local { ty, span, .. } = self.locals[l];
        self.drop_(node(K::Local(l), ty, span))
    }

    fn drop_(&self, place: E) -> E {
        let span = place.span;
        if !self.shapes().needs_drop(place.ty) {
            return node(K::Void, VOID, span);
        }
        node(K::Drop(place.into()), VOID, span)
    }

    /// Runs `code` after `e` without losing the value of `e`.
    fn then(&mut self, e: &mut E, mut code: Vec<E>) {
        if code.is_empty() || e.ty == NEVER {
            return;
        }
        let (ty, span) = (e.ty, e.span);
        if ty == VOID {
            code.insert(0, std::mem::replace(e, node(K::Void, VOID, span)));
            e.k = K::Block(code);
            return;
        }
        let (save, local) = self.save(e);
        code.insert(0, save);
        *e = node(K::Seq(code, local.into()), ty, span);
    }

    /// Takes `e` apart into a statement storing it in a new local, and that local.
    fn save(&mut self, e: &mut E) -> (E, E) {
        let (ty, span) = (e.ty, e.span);
        let value = std::mem::replace(e, node(K::Void, ty, span));
        self.locals.push(Local { name: Name::new("temporary"), ty, mutable: false, span, level: 0 });
        let l = self.locals.len() - 1;
        (node(K::Let(l, Some(value.into())), VOID, span), node(K::Local(l), ty, span))
    }

    // ---- control flow ----

    fn branch(&mut self, e: &mut E) -> Res<()> {
        let K::If(cond, then, other) = &mut e.k else { unreachable!() };
        self.scope(cond, Self::value)?;
        let before = self.flow.clone();
        self.scope(then, Self::value)?;
        let a = std::mem::replace(&mut self.flow, before);
        self.scope(other, Self::value)?;
        let b = std::mem::take(&mut self.flow);
        self.flow = match (a.dead, b.dead) {
            (true, _) => b,
            (_, true) => a,
            _ => {
                let all = union(&a.moved, &b.moved);
                self.then(then, self.missing(&all, &a.moved));
                self.then(other, self.missing(&all, &b.moved));
                Flow { moved: all, dead: false }
            }
        };
        Ok(())
    }

    /// Drops for the locals that are in `all` but not in `moved`.
    fn missing(&self, all: &Moved, moved: &Moved) -> Vec<E> {
        let missing = all.iter().filter(|(l, _)| !moved.iter().any(|(m, _)| m == l));
        missing.map(|(l, _)| self.drop_local(*l)).collect()
    }

    fn repeat(&mut self, e: &mut E) -> Res<()> {
        let K::Loop { cond, step, body } = &mut e.k else { unreachable!() };
        let unreachable = std::mem::take(&mut self.flow.dead);
        let endless = matches!(cond.k, K::Bool(true));
        let entry = self.flow.moved.clone();
        self.loops.push(Loop { outer: self.owned.len(), entry: entry.clone(), breaks: Vec::new() });

        self.scope(cond, Self::value)?;
        let tested = self.flow.moved.clone();
        self.scope(body, Self::value)?;
        let again = self.again()?;
        self.then(body, again);
        self.flow = Flow { moved: entry, dead: false };
        self.scope(step, Self::statement)?;
        let again = self.again()?;
        self.then(step, again);

        // Every way out must leave the same locals behind. A `break` is only known to lack a
        // drop once the whole loop has been seen.
        let breaks = self.loops.pop().unwrap().breaks;
        let ends = if endless { &[][..] } else { std::slice::from_ref(&tested) };
        let all = breaks.iter().chain(ends).fold(Moved::new(), |all, moved| union(&all, moved));
        if !endless {
            let drops = self.missing(&all, &tested);
            if !drops.is_empty() {
                let span = cond.span;
                let test = std::mem::replace(&mut **cond, node(K::Void, BOOL, span));
                let yes = node(K::Bool(true), BOOL, span);
                let no = node(K::Seq(drops, node(K::Bool(false), BOOL, span).into()), BOOL, span);
                cond.k = K::If(test.into(), yes.into(), no.into());
            }
        }
        let missing: Vec<_> = breaks.iter().map(|moved| self.missing(&all, moved)).collect();
        if missing.iter().any(|drops| !drops.is_empty()) {
            before_breaks(body, &mut missing.into_iter());
        }
        self.flow = Flow { moved: all, dead: unreachable || (endless && breaks.is_empty()) };
        Ok(())
    }

    /// Checks a jump back to the start of the innermost loop, where everything must be as it was
    /// the first time. Returns drops for locals that were given a value since.
    fn again(&self) -> Res<Vec<E>> {
        if self.flow.dead {
            return Ok(Vec::new());
        }
        let Loop { entry, .. } = self.loops.last().unwrap();
        if let Some((l, at)) = self.flow.moved.iter().find(|(l, _)| !entry.iter().any(|(m, _)| m == l)) {
            let msg = format!("`{}` is moved inside a loop, so the next round would not have it", self.locals[*l].name);
            return err(*at, msg);
        }
        Ok(self.missing(entry, &self.flow.moved))
    }

    fn jump(&mut self, e: &mut E) -> Res<()> {
        let outer = self.loops.last().unwrap().outer;
        let mut code = self.drops(outer);
        let inner = self.owned[outer..].to_vec();
        self.flow.moved.retain(|(l, _)| !inner.contains(l));
        if let K::Continue = e.k {
            code.extend(self.again()?);
        } else {
            let moved = self.flow.moved.clone();
            self.loops.last_mut().unwrap().breaks.push(moved);
        }
        before(e, code);
        Ok(())
    }

    fn return_(&mut self, e: &mut E) -> Res<()> {
        let K::Return(value) = &mut e.k else { unreachable!() };
        if let Some(value) = value {
            self.value(value)?;
        }
        let mut code = self.drops(0);
        if let Some(value) = value {
            // The drops may free what the value is computed from.
            if !code.is_empty() && !matches!(value.k, K::Local(_) | K::Int(_) | K::Float(_) | K::Bool(_)) {
                let (save, local) = self.save(value);
                **value = local;
                code.insert(0, save);
            }
        }
        before(e, code);
        Ok(())
    }
}

fn union(a: &Moved, b: &Moved) -> Moved {
    let new = b.iter().filter(|(l, _)| !a.iter().any(|(m, _)| m == l));
    a.iter().chain(new).copied().collect()
}

/// Runs `code` before `e`, which produces no value.
fn before(e: &mut E, mut code: Vec<E>) {
    if !code.is_empty() {
        let (ty, span) = (e.ty, e.span);
        code.push(std::mem::replace(e, node(K::Void, VOID, span)));
        *e = node(K::Block(code), ty, span);
    }
}

/// Puts the next of `drops` before each `break` that leaves the loop `e` is the body of.
fn before_breaks(e: &mut E, drops: &mut dyn Iterator<Item = Vec<E>>) {
    match e.k {
        K::Break => before(e, drops.next().expect("one per break")),
        K::Loop { .. } => {}
        _ => e.each_mut(&mut |child| before_breaks(child, drops)),
    }
}
