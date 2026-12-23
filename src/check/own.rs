//! Ownership. A value that needs dropping has exactly one owner, and is dropped when that owner
//! goes away. This pass decides where that is.
//!
//! It walks a checked function in the order it will run, tracking which locals still hold their
//! value, and rewrites the code until every drop is explicit. The code generator is left with
//! nothing to decide.
//!
//! A local moved on only some paths is dropped at the end of the others, so nothing has to
//! remember at run time whether it was.
//!
//! A borrow passed to a call lasts for that call, and one held by a local lasts until the last use
//! of that local. A returned borrow is assumed to come from every borrowed argument, so no
//! function has to spell out which.
//!
//! Text is copied where these rules would refuse the program: nobody can tell a copy of a text from the text.
//! If that only shows later, as when a moved text is used again, the next attempt copies it.
use super::{node, Checker, Implied};
use crate::hir::{Binding, Callee, Intrinsic, Local, E, K, L};
use crate::intern::{Map, Name};
use crate::source::{err, Diag, Res, Span};
use crate::types::{Ty, BOOL, NEVER, ROOM, STR, T, VOID};

impl Checker<'_> {
    /// Makes the drops in a function body explicit. Returns the locals, with those it added.
    pub(super) fn own(&mut self, params: &[L], locals: Vec<Local>, code: &mut E) -> Res<Vec<Local>> {
        let mut pass = Pass {
            c: self,
            locals,
            owned: Vec::new(),
            flow: Flow::default(),
            loops: Vec::new(),
            catches: Vec::new(),
            loans: Vec::new(),
            borrows: Map::default(),
            uses: Map::default(),
            busy: Vec::new(),
        };
        locals_in(code, &mut |l| *pass.uses.entry(l).or_default() += 1);
        for l in params {
            pass.declare(*l);
            if pass.is_borrow(pass.locals[*l].ty) {
                pass.borrows.insert(*l, Vec::new());
            }
        }
        pass.scope(code, Pass::value)?;
        pass.close(code, 0)?;
        Ok(pass.locals)
    }
}

struct Pass<'c, 'a> {
    c: &'c mut Checker<'a>,
    locals: Vec<Local>,
    /// Locals in scope whose values need dropping, innermost last.
    owned: Vec<L>,
    flow: Flow,
    loops: Vec<Loop>,
    catches: Vec<Catch>,
    /// Places borrowed by locals in scope and by calls whose arguments are being evaluated.
    loans: Vec<Loan>,
    /// For each local holding a borrow, what it borrows. Empty for parameters, whose borrows
    /// outlive the function.
    borrows: Map<L, Vec<Loan>>,
    /// How many uses of each local are still ahead.
    uses: Map<L, u32>,
    /// Locals whose borrow the enclosing expressions and loops still need, even if no use of the
    /// local is ahead.
    busy: Vec<L>,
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

/// Code whose errors are handled right after it.
struct Catch {
    /// How many owned locals were in scope outside of it.
    outer: usize,
    /// For each place so far that an error comes from, the outer locals moved by then.
    throws: Vec<Moved>,
}

#[derive(Clone)]
struct Loan {
    path: Path,
    exclusive: bool,
    /// The local holding it. The arguments of a call have none: they are not in use before the
    /// call starts, so until then even what is passed as `mut` may be read.
    holder: Option<L>,
    span: Span,
}

#[derive(Clone, PartialEq)]
struct Path {
    root: L,
    steps: Vec<Step>,
}

#[derive(Clone, PartialEq)]
enum Step {
    Field(usize),
    /// Something in memory of its own, which can go away before the variable does: an element, or what is in a box.
    /// Which element it is is not tracked.
    Apart,
    Inside,
}

impl Path {
    /// The memory a place names; `None` for a borrow that was just returned, and for memory
    /// behind raw pointers.
    fn of(e: &E, c: &Checker) -> Option<Path> {
        let (base, step) = match &e.k {
            K::Local(l) => return Some(Path { root: *l, steps: Vec::new() }),
            // A temporary with a name.
            K::Seq(_, place) => return Path::of(place, c),
            K::Index(base, _) if matches!(c.types.kind(base.ty), T::Ptr(_)) => return None,
            K::Index(base, _) => (base, Step::Apart),
            K::Field(base, i) => (base, Step::Field(*i)),
            K::Member(base, i) if c.shapes.is_boxed(base.ty, *i) => (base, Step::Apart),
            K::Member(base, _) | K::Deref(base) => (base, Step::Inside),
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
    fn needs_drop(&self, t: Ty) -> bool {
        self.c.shapes.needs_drop(t)
    }

    fn is_borrow(&self, t: Ty) -> bool {
        self.c.types.is_borrow(t)
    }

    /// Whether `t` is `string` or `string | null`.
    fn is_text(&self, t: Ty) -> bool {
        t == STR || self.c.types.nullable(t) == Some(STR)
    }

    /// Whether `t` is a borrow of a text.
    fn borrows_text(&self, t: Ty) -> bool {
        matches!(*self.c.types.kind(t), T::Ref(inner) if self.is_text(inner))
    }

    /// Replaces a text by a copy of it. Its place has been walked.
    fn copy(&mut self, e: &mut E) {
        let (ty, span) = (e.ty, e.span);
        let place = std::mem::replace(e, node(K::Void, VOID, span));
        let borrow = node(K::Borrow(place.into(), false), self.c.types.add(T::Ref(ty)), span);
        let copy = self.c.core(if ty == STR { "copyText" } else { "copyTextOrNull" });
        *e = node(K::Call(Callee::Fn(copy), vec![borrow]), ty, span);
    }

    /// Whether `t` is a closure as it is passed on.
    fn is_function(&self, t: Ty) -> bool {
        matches!(*self.c.types.kind(t), T::Ref(inner) | T::Mut(inner) if matches!(self.c.types.kind(inner), T::Closure(..)))
    }

    fn declare(&mut self, l: L) {
        if self.needs_drop(self.locals[l].ty) {
            self.owned.push(l);
        }
    }

    // ---- values and places ----

    /// Walks `e` as a value that passes to whoever uses it.
    fn value(&mut self, e: &mut E) -> Res<()> {
        if e.is_place() {
            self.place(e)?;
            if !self.needs_drop(e.ty) {
                return Ok(());
            }
            let text = self.is_text(e.ty);
            if text && self.c.implied.contains(&Implied::Copied(e.span)) {
                self.copy(e);
                return Ok(());
            }
            match self.take(e) {
                Ok(rest) => self.then(e, rest),
                Err(_) if text => self.copy(e),
                Err(failed) => return Err(failed),
            }
            return Ok(());
        }
        match &mut e.k {
            K::Borrow(..) => self.borrow(e)?,
            // A closure holds all its borrows at once, like a call.
            K::Call(_, args) | K::Closure(args) => self.call(args)?,
            K::Intrinsic(..) => self.intrinsic(e)?,
            K::Assign(..) | K::OpAssign(..) => self.assign(e)?,
            K::If(..) => self.branch(e)?,
            K::Loop { .. } => self.repeat(e)?,
            K::Block(code) => {
                let (outer, loans) = (self.owned.len(), self.loans.len());
                for stmt in code {
                    self.statement(stmt)?;
                }
                self.loans.truncate(loans);
                self.close(e, outer)?;
            }
            K::Return(..) => self.return_(e)?,
            K::Break | K::Continue => self.jump(e)?,
            K::Throw(_) => self.throw(e),
            K::Catch(..) => self.catch(e)?,
            K::Check(call, _, failed) => {
                self.value(call)?;
                let worked = self.flow.clone();
                self.value(failed)?;
                self.flow = worked;
            }
            K::IsNull(place) | K::IsMember(place, _) => self.base(place)?,
            K::Choice(_, value) => self.value(value)?,
            K::Seq(code, result) => {
                let taken = self.needs_drop(result.ty);
                for stmt in code {
                    // The left side of an `a ?? b` whose value is taken over, not just looked at.
                    if let (true, K::Let(l, _)) = (taken, &stmt.k) {
                        self.locals[*l].binding = Binding::Let;
                    }
                    self.statement(stmt)?;
                }
                self.value(result)?;
            }
            K::Int(_) | K::Float(_) | K::Bool(_) | K::Str(_) | K::Null | K::Void | K::Code(_) | K::ForC(..) | K::Table(_) => {}
            K::Struct(fields) => {
                let last = fields.iter().rposition(|(_, e)| e.can_fail());
                let mut saved = Vec::new();
                for (i, (_, field)) in fields.iter_mut().enumerate() {
                    self.value(field)?;
                    if last > Some(i) {
                        saved.extend(self.protect(field));
                    }
                }
                self.flow.moved.extend(saved);
            }
            K::Un(..) | K::Bin(..) | K::Cast(_) | K::View(..) => {
                let mut result = Ok(());
                e.each_mut(&mut |child| {
                    if result.is_ok() {
                        result = self.value(child);
                    }
                });
                result?;
            }
            K::Items(_) => unreachable!("only in tables, which nothing owns"),
            K::Let(..) => unreachable!("declarations are statements"),
            K::Drop(_) | K::Free(_) | K::Replace(..) => unreachable!("added after the walk"),
            K::Local(_) | K::Field(..) | K::Index(..) | K::Member(..) | K::Deref(_) => unreachable!("handled as places"),
        }
        self.flow.dead |= e.ty == NEVER;
        Ok(())
    }

    /// Walks a place without using up what it holds.
    fn place(&mut self, e: &mut E) -> Res<()> {
        self.steps(e)?;
        let Some(path) = Path::of(e, self.c) else { return Ok(()) };
        match self.conflict(&path, |loan| loan.holder.is_some() && loan.exclusive) {
            Some(loan) => {
                let msg = format!("cannot use `{}` here", self.locals[path.root].name);
                Err(Diag { span: e.span, msg, note: Some((loan.span, "this can still change it")) })
            }
            None => Ok(()),
        }
    }

    fn steps(&mut self, e: &mut E) -> Res<()> {
        if let K::Local(l) = e.k {
            let uses = self.uses.get_mut(&l).expect("counted before the walk");
            *uses = uses.checked_sub(1).expect("every use is walked once");
        }
        match &mut e.k {
            // A `const` that turned out to borrow, or an outer variable; its uses were checked as if it held the
            // value.
            K::Local(l) if self.locals[*l].ty != e.ty => {
                let borrow = node(K::Local(*l), self.locals[*l].ty, e.span);
                e.k = K::Deref(borrow.into());
                Ok(())
            }
            K::Local(l) => self.has_value(*l, e.span),
            K::Field(base, i) => {
                self.inside(base)?;
                if *i == ROOM && self.is_view(base) {
                    return err(e.span, "a borrowed array does not know its room; borrow it as `mut`");
                }
                Ok(())
            }
            K::Member(base, _) | K::Deref(base) => self.inside(base),
            K::Index(base, i) => {
                self.inside(base)?;
                let (outer, busy) = (self.loans.len(), self.busy.len());
                self.hold(base);
                self.value(i)?;
                self.loans.truncate(outer);
                self.busy.truncate(busy);
                Ok(())
            }
            _ => unreachable!("not a place"),
        }
    }

    fn has_value(&mut self, l: L, span: Span) -> Res<()> {
        match self.flow.moved.iter().find(|(m, _)| *m == l).copied() {
            Some((_, at)) if !(self.is_text(self.locals[l].ty) && self.c.imply(Implied::Copied(at))) => {
                let msg = format!("`{}` no longer has a value here", self.locals[l].name);
                Err(Diag { span, msg, note: Some((at, "it was moved here")) })
            }
            _ => Ok(()),
        }
    }

    /// Whether `e` is an array behind a borrow that consists of only an address and a length. The
    /// array inside a string starts where the string does.
    fn is_view(&self, e: &E) -> bool {
        self.c.types.is_slice(e.ty) && match &e.k {
            K::Deref(borrow) => matches!(self.c.types.kind(borrow.ty), T::Ref(_)),
            K::Field(base, _) => self.is_view(base),
            _ => false,
        }
    }

    /// Walks something that is only looked at: a place, or a temporary kept until the end of the
    /// scope.
    fn base(&mut self, e: &mut E) -> Res<()> {
        if e.is_place() { self.place(e) } else { self.inside(e) }
    }

    /// Like `base`, for the outer part of a place that is checked as a whole.
    fn inside(&mut self, e: &mut E) -> Res<()> {
        if e.is_place() {
            return self.steps(e);
        }
        self.value(e)?;
        if self.needs_drop(e.ty) && !matches!(e.k, K::Str(_)) {
            self.keep(e);
        }
        Ok(())
    }

    /// Keeps a new value in a hidden local until the end of the scope. `e` becomes that local, which is returned.
    fn keep(&mut self, e: &mut E) -> L {
        let (save, local) = self.save(e);
        let K::Local(l) = local.k else { unreachable!() };
        self.owned.push(l);
        *e = node(K::Seq(vec![save], local.into()), e.ty, e.span);
        l
    }

    /// Moves the value out of a place. Returns what drops the rest of a larger value that it was a part of.
    fn take(&mut self, e: &E) -> Res<Vec<E>> {
        match &e.k {
            K::Local(l) => {
                self.writable(e, "move")?;
                self.flow.moved.push((*l, e.span));
                Ok(Vec::new())
            }
            K::Field(whole, i) if !self.is_text(e.ty) && !self.c.shapes.drops.contains_key(&whole.ty) => {
                let outer = self.take(whole)?;
                let mut rest = Vec::new();
                for (j, (_, ty)) in self.c.shapes.fields[&whole.ty].iter().enumerate() {
                    if j != *i && self.needs_drop(*ty) {
                        rest.push(self.drop_(node(K::Field(again(whole).into(), j), *ty, e.span)));
                    }
                }
                rest.extend(outer);
                Ok(rest)
            }
            // Without the value, nothing is left of the whole but the box it was in.
            K::Member(whole, i) if !self.is_text(e.ty) || self.is_text(whole.ty) => {
                let outer = self.take(whole)?;
                let boxed = self.c.shapes.is_boxed(whole.ty, *i);
                let free = boxed.then(|| node(K::Free(again(e).into()), VOID, e.span));
                Ok(free.into_iter().chain(outer).collect())
            }
            K::Deref(b) if let K::Table(table) = b.k => {
                err(e.span, format!("`{}` is a constant that functions share, so nothing can take it over; make a copy instead", self.c.table_name(table)))
            }
            K::Deref(b) => {
                let K::Local(l) = b.k else { return err(e.span, "this value is borrowed and cannot be moved") };
                let Local { name, binding, .. } = self.locals[l];
                if binding == Binding::Captured {
                    return err(e.span, format!("`{name}` belongs to the function around this one and cannot be moved here"));
                }
                if name.text() == "this" {
                    return err(e.span, "this method only borrows `this`; declare it `own` to take the value");
                }
                let param = self.borrows.get(&l).is_some_and(|loans| loans.is_empty());
                let how = if param { "declare the parameter `own`" } else { "declare it with `let`" };
                err(e.span, format!("`{name}` only borrows its value; {how} to take it over"))
            }
            _ => err(e.span, "this value is part of a larger one and cannot be moved out of it"),
        }
    }

    /// A borrow in use that overlaps `path` and is of the given sort.
    fn conflict(&self, path: &Path, sort: fn(&Loan) -> bool) -> Option<&Loan> {
        let in_use = |l| self.uses.get(&l).is_some_and(|n| *n > 0) || self.busy.contains(&l);
        self.loans.iter().find(|loan| sort(loan) && loan.path.overlaps(path) && loan.holder.is_none_or(in_use))
    }

    /// Keeps the address of a place valid until `loans` and `busy` are truncated: the borrow it goes through stays in
    /// use, and nothing may move the memory it is in.
    fn hold(&mut self, place: &E) {
        let Some(path) = Path::of(place, self.c) else { return self.sources(place, None) };
        self.busy.push(path.root);
        if path.steps.contains(&Step::Apart) {
            self.loans.push(Loan { path, exclusive: false, holder: None, span: place.span });
        }
    }

    /// Checks that no borrow is in the way of changing or moving `e`.
    fn writable(&mut self, e: &E, action: &str) -> Res<()> {
        let Some(path) = Path::of(e, self.c) else { return Ok(()) };
        let Some(Loan { holder, span, .. }) = self.conflict(&path, |_| true).cloned() else { return Ok(()) };
        // If what borrows is a text, it can have a copy instead.
        let copied = match holder {
            Some(l) => self.borrows_text(self.locals[l].ty) && self.c.imply(Implied::Copied(self.locals[l].span)),
            None => self.c.imply(Implied::Copied(span)),
        };
        if copied {
            return Ok(());
        }
        let msg = format!("cannot {action} `{}` here", self.locals[path.root].name);
        Err(Diag { span: e.span, msg, note: Some((span, "this still borrows it")) })
    }

    fn borrow(&mut self, e: &mut E) -> Res<()> {
        let K::Borrow(place, exclusive) = &mut e.k else { unreachable!() };
        let (exclusive, ty) = (*exclusive, e.ty);
        let copied = |side: &E| self.c.implied.contains(&Implied::Copied(side.span));
        if self.is_text(place.ty) && matches!(&place.k, K::If(_, a, b) if copied(a) || copied(b)) {
            self.value(place)?;
            self.keep(place);
            return Ok(());
        }
        if matches!(place.k, K::If(..)) && !is_new(place) {
            // Borrow whichever side is chosen, rather than move it out to borrow the copy.
            let K::If(cond, a, b) = std::mem::replace(&mut place.k, K::Void) else { unreachable!() };
            let [a, b] = [a, b].map(|side| {
                let span = side.span;
                node(K::Borrow(side, exclusive), ty, span).into()
            });
            e.k = K::If(cond, a, b);
            return self.branch(e);
        }
        if matches!(&place.k, K::Seq(_, result) if !result.is_place() && lasts(result)) {
            // Likewise for `a ?? b`, which first evaluates `a`.
            let K::Seq(code, result) = std::mem::replace(&mut place.k, K::Void) else { unreachable!() };
            let span = result.span;
            e.k = K::Seq(code, node(K::Borrow(result, exclusive), ty, span).into());
            return self.value(e);
        }
        // Not to change it, since a change to a copy would be lost.
        if !exclusive && place.is_place() && self.is_text(place.ty) && self.c.implied.contains(&Implied::Copied(e.span)) {
            self.place(place)?;
            self.copy(place);
            self.keep(place);
            return Ok(());
        }
        self.base(place)?;
        if exclusive { self.writable(place, "change") } else { Ok(()) }
    }

    fn call(&mut self, args: &mut [E]) -> Res<()> {
        let (outer, busy) = (self.loans.len(), self.busy.len());
        // Looking for errors in every argument of every call takes long, and most functions have none.
        let last = if self.c.f.failing > 0 { args.iter().rposition(E::can_fail) } else { None };
        let mut saved = Vec::new();
        // In `xs.push(xs.pop())`, nothing uses the first `xs` before the call, so the second may change it.
        let mut waiting = Vec::new();
        for (i, arg) in args.iter_mut().enumerate() {
            self.value(arg)?;
            if last > Some(i) {
                saved.extend(self.protect(arg));
            }
            if self.is_borrow(arg.ty) {
                let first = self.loans.len();
                self.sources(arg, None);
                self.busy.extend(self.loans[first..].iter().map(|loan| loan.path.root));
                if matches!(&arg.k, K::Borrow(place, true) if stays(place)) {
                    waiting.extend(self.loans.drain(first..));
                }
            }
        }
        for loan in &waiting {
            // Something after it may have moved it.
            self.has_value(loan.path.root, loan.span)?;
        }
        self.loans.splice(outer..outer, waiting);
        // An exclusive borrow after another borrow was refused above; this is the other order.
        for i in outer..self.loans.len() {
            let a = &self.loans[i];
            let later = self.loans[i + 1..].iter().find(|b| a.exclusive && a.path.overlaps(&b.path));
            if let Some((a, b)) = later.map(|b| (a.span, b.clone())) {
                if !b.exclusive && self.c.imply(Implied::Copied(b.span)) {
                    continue;
                }
                let msg = format!("`{}` is passed twice, and the function changes it", self.locals[b.path.root].name);
                return Err(Diag { span: b.span, msg, note: Some((a, "this argument can change it")) });
            }
        }
        self.loans.truncate(outer);
        self.busy.truncate(busy);
        self.flow.moved.extend(saved);
        Ok(())
    }

    /// Gives an owner to a value that waits for others of which one can fail: then it has to be dropped. Returns
    /// what is moved once all of them are there.
    fn protect(&mut self, value: &mut E) -> Option<(L, Span)> {
        if !self.needs_drop(value.ty) || value.ty == NEVER {
            return None;
        }
        Some((self.keep(value), value.span))
    }

    /// Records what an evaluated borrow comes from as loans.
    fn sources(&mut self, e: &E, holder: Option<L>) {
        match &e.k {
            K::Borrow(place, exclusive) => match Path::of(place, self.c) {
                Some(path) => {
                    // What it borrows through may be used for the last time before it is.
                    let through = if holder.is_some() { self.borrows.get(&path.root) } else { None };
                    self.loans.extend(through.into_iter().flatten().map(|loan| Loan { holder, ..loan.clone() }));
                    self.loans.push(Loan { path, exclusive: *exclusive, holder, span: e.span });
                }
                None => self.sources(place, holder),
            },
            K::If(_, a, b) | K::Catch(a, b) => {
                self.sources(a, holder);
                self.sources(b, holder);
            }
            K::Call(_, args) if self.is_borrow(e.ty) => {
                // Nothing a function passed in borrows can be returned: it only gives back values of its own.
                for arg in args.iter().filter(|a| self.is_borrow(a.ty) && !self.is_function(a.ty)).collect::<Vec<_>>() {
                    self.sources(arg, holder);
                }
            }
            K::Closure(borrows) => {
                for borrow in borrows {
                    self.sources(borrow, holder);
                }
            }
            K::Local(l) => {
                let loans = self.borrows.get(l).into_iter().flatten();
                self.loans.extend(loans.map(|loan| Loan { holder, ..loan.clone() }));
            }
            K::Struct(fields) => {
                for (_, value) in fields {
                    self.sources(value, holder);
                }
            }
            // Memory behind a raw pointer is the business of the unsafe code using it.
            K::Index(base, _) if matches!(self.c.types.kind(base.ty), T::Ptr(_)) => {}
            K::Seq(_, inner) | K::Field(inner, _) | K::Index(inner, _) | K::Member(inner, _) | K::Choice(_, inner) | K::Deref(inner)
            | K::Check(inner, ..) => {
                self.sources(inner, holder);
            }
            // The same goes for a borrow made from one.
            K::View(..) | K::Intrinsic(..) => {}
            // What is in the program itself is never freed.
            K::Str(_) | K::Table(_) | K::Items(_) => {}
            K::Int(_) | K::Float(_) | K::Bool(_) | K::Null | K::Void | K::Code(_) | K::ForC(..) | K::Un(..) | K::Bin(..) | K::Cast(_) | K::IsNull(_)
            | K::IsMember(..) | K::Call(..) | K::Assign(..) | K::Replace(..) | K::Drop(_) | K::Free(_) | K::OpAssign(..) | K::Let(..) | K::Loop { .. }
            | K::Block(_) | K::Return(_) | K::Break | K::Continue | K::Throw(_) => {}
        }
    }

    /// Replaces the unsafe primitives by the plain operations they stand for. A place read or
    /// written by the code generator is copied bit for bit, which is what these ask for.
    fn intrinsic(&mut self, e: &mut E) -> Res<()> {
        let K::Intrinsic(kind, ty, args) = &mut e.k else { unreachable!() };
        let (kind, ty, mut args) = (*kind, *ty, std::mem::take(args));
        if kind == Intrinsic::Code {
            let K::Call(Callee::Fn(function), unused) = &args[0].k else { unreachable!("the checker made sure of it") };
            // Nothing evaluates these, so they are no uses.
            for arg in unused {
                locals_in(arg, &mut |l| *self.uses.get_mut(&l).expect("counted before the walk") -= 1);
            }
            e.k = K::Code(*function);
            return Ok(());
        }
        if let Some(place) = args.first_mut() {
            self.place(place)?;
        }
        if let Some(value) = args.get_mut(1) {
            self.value(value)?;
        }
        let mut args = args.into_iter().map(Box::new);
        let mut next = || args.next().expect("the checker counts arguments");
        e.k = match kind {
            Intrinsic::Size | Intrinsic::NoInline | Intrinsic::Zero | Intrinsic::Threaded => K::Intrinsic(kind, ty, Vec::new()),
            Intrinsic::Code => unreachable!("handled above"),
            Intrinsic::NeedsDrop => K::Bool(self.needs_drop(ty)),
            Intrinsic::Read => next().k,
            Intrinsic::Write => K::Assign(next(), next()),
            Intrinsic::Drop => self.drop_(*next()).k,
            Intrinsic::Address => K::Borrow(next(), true),
        };
        Ok(())
    }

    fn assign(&mut self, e: &mut E) -> Res<()> {
        let (K::Assign(place, value) | K::OpAssign(_, place, value)) = &mut e.k else { unreachable!() };
        let (outer, busy) = (self.loans.len(), self.busy.len());
        // A local may be given a new value whether or not it still has one. An outer variable has one.
        if !matches!(place.k, K::Local(l) if self.locals[l].ty == place.ty) {
            self.place(place)?;
            self.hold(place);
        }
        self.value(value)?;
        self.loans.truncate(outer);
        self.busy.truncate(busy);
        self.writable(place, "change")?;
        if !self.needs_drop(place.ty) {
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
            let Local { ty, binding, .. } = self.locals[l];
            let copied = self.is_text(ty) && self.c.implied.contains(&Implied::Copied(self.locals[l].span));
            if binding == Binding::Const && self.names_places(init) && self.needs_drop(ty) && !copied {
                let span = init.span;
                let place = std::mem::replace(&mut **init, node(K::Void, VOID, span));
                self.locals[l].ty = self.c.types.add(T::Ref(ty));
                **init = node(K::Borrow(place.into(), false), self.locals[l].ty, span);
            }
            self.value(init)?;
            if self.is_borrow(self.locals[l].ty) {
                let first = self.loans.len();
                self.sources(init, Some(l));
                let loans = self.loans[first..].to_vec();
                let Local { ty, span, .. } = self.locals[l];
                self.outlives(&loans, outer, init.span, (ty, span))?;
                self.borrows.insert(l, loans);
            }
            self.close(e, outer)?;
            self.declare(l);
            return Ok(());
        }
        if e.is_place() {
            self.place(e)?;
            return self.close(e, outer);
        }
        self.value(e)?;
        if self.needs_drop(e.ty) {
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
        if !drops.is_empty() && self.is_borrow(e.ty) {
            let loans = self.borrowed(e);
            self.outlives(&loans, outer, e.span, (e.ty, e.span))?;
        }
        let closed = self.owned.split_off(outer);
        self.flow.moved.retain(|(l, _)| !closed.contains(l));
        self.then(e, drops);
        Ok(())
    }

    fn borrowed(&mut self, e: &E) -> Vec<Loan> {
        let first = self.loans.len();
        self.sources(e, None);
        self.loans.split_off(first)
    }

    /// Checks that a borrow survives the end of the scope of every owned local after the first
    /// `outer`. If `of` is a borrowed text, a copy made at that place will.
    fn outlives(&mut self, loans: &[Loan], outer: usize, span: Span, of: (Ty, Span)) -> Res<()> {
        let ends = loans.iter().any(|loan| self.owned[outer..].contains(&loan.path.root));
        if ends && !(self.borrows_text(of.0) && self.c.imply(Implied::Copied(of.1))) {
            return err(span, "this value would be freed before it is used; store it in a variable first");
        }
        Ok(())
    }

    /// Whether `e` is a place, or a choice between places and literals, so that it can be borrowed
    /// without keeping a new value alive.
    fn names_places(&self, e: &E) -> bool {
        match &e.k {
            K::If(_, a, b) => lasts(e) && (self.names_places(a) || self.names_places(b)),
            // `a ?? b`, unless `a` is a new value.
            K::Seq(code, result) => !result.is_place() && self.names_places(result) && code.iter().all(|stmt| {
                matches!(&stmt.k, K::Let(l, Some(init)) if !self.needs_drop(self.locals[*l].ty) || self.names_places(init))
            }),
            _ => e.is_place(),
        }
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
        if !self.needs_drop(place.ty) {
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
        if self.is_borrow(ty) {
            let loans = self.borrowed(&value);
            self.borrows.insert(self.locals.len(), loans);
        }
        self.locals.push(Local { name: Name::new("(hidden)"), ty, binding: Binding::Temporary, span });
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
        self.meet(then, a, other);
        Ok(())
    }

    /// Two ways meet: `first`, which ended with the flow `a`, and `second`, which was just walked.
    fn meet(&mut self, first: &mut E, a: Flow, second: &mut E) {
        let b = std::mem::take(&mut self.flow);
        self.flow = match (a.dead, b.dead) {
            (true, _) => b,
            (_, true) => a,
            _ => {
                let all = union(&a.moved, &b.moved);
                self.then(first, self.missing(&all, &a.moved));
                self.then(second, self.missing(&all, &b.moved));
                Flow { moved: all, dead: false }
            }
        };
    }

    fn catch(&mut self, e: &mut E) -> Res<()> {
        let K::Catch(body, handler) = &mut e.k else { unreachable!() };
        let unreachable = self.flow.dead;
        self.catches.push(Catch { outer: self.owned.len(), throws: Vec::new() });
        self.scope(body, Self::value)?;
        let worked = std::mem::take(&mut self.flow);
        // Every error must leave the same locals behind. As for a `break`, what one lacks is only known now.
        let throws = self.catches.pop().unwrap().throws;
        let all = throws.iter().fold(Moved::new(), |all, moved| union(&all, moved));
        before_throws(body, &mut throws.iter().map(|moved| self.missing(&all, moved)));
        self.flow = Flow { moved: all, dead: unreachable };
        self.scope(handler, Self::value)?;
        self.meet(body, worked, handler);
        Ok(())
    }

    fn throw(&mut self, e: &mut E) {
        let outer = self.catches.last().map_or(0, |c| c.outer);
        let code = self.drops(outer);
        let mut moved = self.flow.moved.clone();
        moved.retain(|(l, _)| !self.owned[outer..].contains(l));
        if let Some(catch) = self.catches.last_mut() {
            catch.throws.push(moved);
        }
        before(e, code);
    }

    /// Drops for the locals that are in `all` but not in `moved`.
    fn missing(&self, all: &Moved, moved: &Moved) -> Vec<E> {
        let missing = all.iter().filter(|(l, _)| !moved.iter().any(|(m, _)| m == l));
        missing.map(|(l, _)| self.drop_local(*l)).collect()
    }

    fn repeat(&mut self, e: &mut E) -> Res<()> {
        let busy = self.busy.len();
        // A use anywhere in the loop comes up again in the next round.
        let (borrows, held) = (&self.borrows, &mut self.busy);
        locals_in(e, &mut |l| if borrows.contains_key(&l) { held.push(l) });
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
        self.busy.truncate(busy);
        Ok(())
    }

    /// Checks a jump back to the start of the innermost loop, where everything must be as it was
    /// the first time. Returns drops for locals that were given a value since.
    fn again(&mut self) -> Res<Vec<E>> {
        if self.flow.dead {
            return Ok(Vec::new());
        }
        let entry = &self.loops.last().unwrap().entry;
        for (l, at) in &self.flow.moved {
            if !entry.iter().any(|(m, _)| m == l) && !(self.is_text(self.locals[*l].ty) && self.c.imply(Implied::Copied(*at))) {
                let msg = format!("`{}` is moved inside a loop, so the next round would not have it", self.locals[*l].name);
                return err(*at, msg);
            }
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
        match value {
            // Nothing after this can use what still borrows the local.
            Some(value) if matches!(value.k, K::Local(l) if self.needs_drop(value.ty) && self.locals[l].ty == value.ty) => {
                let loans = std::mem::take(&mut self.loans);
                self.value(value)?;
                self.loans = loans;
            }
            Some(value) => {
                self.value(value)?;
                if self.is_borrow(value.ty) {
                    let mut loans = self.borrowed(value);
                    while let Some(Loan { path, .. }) = loans.pop() {
                        let Some(sources) = self.borrows.get(&path.root) else {
                            let name = self.locals[path.root].name;
                            // Values the compiler keeps for itself have names that no program can use.
                            let what = if name.text().starts_with('(') { "this value".into() } else { format!("`{name}`") };
                            return err(value.span, format!("{what} ends with this function, so a borrow of it cannot be returned"));
                        };
                        loans.extend_from_slice(sources);
                    }
                }
            }
            None => {}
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

/// Whether `e` makes a value on every way through it, so that one variable can own it.
fn is_new(e: &E) -> bool {
    match &e.k {
        K::If(_, a, b) => is_new(a) && is_new(b),
        K::Str(_) => false,
        _ => !e.is_place(),
    }
}

/// The same part of a variable once more.
fn again(place: &E) -> E {
    let k = match &place.k {
        K::Local(l) => K::Local(*l),
        K::Field(whole, i) => K::Field(again(whole).into(), *i),
        K::Member(whole, i) => K::Member(again(whole).into(), *i),
        _ => unreachable!("not a part of a variable"),
    };
    node(k, place.ty, place.span)
}

/// Whether the address of a place cannot change as long as its variable has a value.
fn stays(place: &E) -> bool {
    match &place.k {
        K::Local(_) => true,
        K::Field(base, _) | K::Deref(base) => stays(base),
        _ => false,
    }
}

/// Whether `e` is a place, a literal or a choice between them: nothing that would have to be kept
/// somewhere to be borrowed.
fn lasts(e: &E) -> bool {
    match &e.k {
        K::If(_, a, b) => lasts(a) && lasts(b),
        K::Str(_) => true,
        _ => e.is_place(),
    }
}

/// Calls `f` for every use of a local in `e`.
fn locals_in(e: &E, f: &mut dyn FnMut(L)) {
    if let K::Local(l) = e.k {
        f(l);
    }
    e.each(&mut |child| locals_in(child, f));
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

/// Puts the next of `drops` before each place an error leaves `e` from.
fn before_throws(e: &mut E, drops: &mut dyn Iterator<Item = Vec<E>>) {
    match &mut e.k {
        K::Throw(_) => before(e, drops.next().expect("one per error")),
        // What leaves the first part of this arrives in the second.
        K::Catch(_, handler) => before_throws(handler, drops),
        _ => e.each_mut(&mut |child| before_throws(child, drops)),
    }
}
