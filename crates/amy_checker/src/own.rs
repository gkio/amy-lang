//! Ownership. A value that needs dropping has exactly one owner, and is dropped when that owner
//! goes away. This pass decides where that is.
//!
//! It walks a checked function in the order it will run, tracking which locals still hold their
//! value, and rewrites the code until every drop is explicit. The code generator is left with
//! nothing to decide.
//!
//! A local moved on only some paths is dropped at the end of the others, so nothing has to
//! remember at run time whether it was. The same goes for a part of one: the rest stays, and is dropped once nothing
//! uses it any more.
//!
//! A borrow passed to a call lasts for that call, and one held by a local lasts until the last use
//! of that local. A returned borrow is assumed to come from every borrowed argument, so no
//! function has to spell out which. Only the declared types can rule one out: `get(key: K): ref V | null` returns
//! no part of `key`, and its body is checked against that.
//!
//! What a task borrows, it borrows until it is joined or its group ends. Unlike a local, it goes on using that by
//! itself. So `Flow` knows at each point which tasks may be running, and only a call that waits for them ends that.
//!
//! A block waits for its tasks before its locals go. The ends of channels and connections are different: a task can wait
//! until one of them is gone. So those that nobody can use any more are dropped before the block waits.
//!
//! Text is copied where these rules would refuse the program: nobody can tell a copy of a text from the text.
//! If that only shows later, as when a moved text is used again, the next attempt copies it.
mod confirm;

use super::change::{Spared, Way};
use super::iterate::ITEM;
use super::body::{SPLIT, WHOLE};
use super::group::Work;
use super::update::UNCHANGED;
use super::{node, Checker, Implied, Why};
pub(super) use confirm::{numbered, Need};
use confirm::Fact;
use amy_ast::intern::{Map, Name, Set};
use amy_common::source::{err, Diag, Res, Span};
use amy_hir::{Binding, Callee, Intrinsic, Local, E, K, L};
use amy_hir::types::{Ty, Types, BOOL, NEVER, ROOM, STR, T, VOID};

/// Why something cannot be used or changed at `span` that a task borrows.
fn still(loan: &Loan, span: Span) -> Option<(Span, &'static str)> {
    let how = if loan.span == span {
        "a task from an earlier round may still run here; join it in its round, or return a value and combine the results"
    } else if loan.exclusive {
        "this task can still change it; join it before that, or end the block of its group"
    } else {
        "this task can still use it; join it before that, or end the block of its group"
    };
    Some((loan.span, how))
}

impl Checker<'_> {
    /// Makes the drops in a function body explicit. Returns the locals, with those it added.
    pub(super) fn own(&mut self, decl: Option<usize>, params: &[L], locals: Vec<Local>, code: &mut E) -> Res<Vec<Local>> {
        let spared = self.spared.len();
        let locals = self.owned(decl, params, locals, code);
        if locals.is_err() {
            // A text that is still borrowed can be in the way of something, such as a task that uses it. A copy is not.
            for Spared { texts, why, .. } in self.spared.split_off(spared) {
                self.copy_text(texts[0].0, why);
            }
        }
        locals
    }

    fn owned(&mut self, decl: Option<usize>, params: &[L], locals: Vec<Local>, code: &mut E) -> Res<Vec<Local>> {
        let silent = |(i, l): (usize, &L)| decl.is_some_and(|decl| self.lends_nothing(decl, i)).then_some(*l);
        let silent = params.iter().enumerate().filter_map(silent).collect();
        let shrinking = Shrinking::find(self, &locals, code);
        let mut pass = Pass {
            c: self,
            locals,
            owned: Vec::new(),
            flow: Flow::default(),
            loops: Vec::new(),
            catches: Vec::new(),
            loans: Vec::new(),
            borrows: Map::default(),
            parts: Set::default(),
            uses: Map::default(),
            elsewhere: Map::default(),
            rest: None,
            busy: Vec::new(),
            groups: Vec::new(),
            block: 0,
            changed: Vec::new(),
            used: Used::default(),
            taken: Vec::new(),
            silent,
            lost: Vec::new(),
            ahead: Vec::new(),
            shrinking,
        };
        pass.look_ahead(code);
        locals_in(code, &mut |l| *pass.uses.entry(l).or_default() += 1);
        for l in params {
            pass.declare(*l);
            if pass.is_borrow(pass.locals[*l].ty) {
                pass.borrows.insert(*l, Vec::new());
            }
        }
        if let Err(mistake) = pass.scope(code, Pass::value).and_then(|()| pass.close(code, 0)) {
            // A text of its own is in nobody's way.
            let borrowed: Vec<_> = pass.shrinking.keys().filter(|l| pass.shrinks(**l)).map(|l| pass.locals[*l].span).collect();
            for text in borrowed {
                pass.c.imply_copy(Implied::Copied(text), "it is in the way of something else here", mistake.span, false);
            }
            return Err(mistake);
        }
        // The function can run again, after what is further down in it.
        if let Some((l, at)) = pass.used.copied.iter().find(|(l, _)| pass.changed.iter().any(|(m, _)| m == l)) {
            return Err(pass.frozen(*l, pass.changed.iter().find(|(m, _)| m == l).expect("just found").1, *at));
        }
        let (locals, used) = (pass.locals, pass.used);
        self.used = used;
        Ok(locals)
    }
}

/// What a function uses of the variables around it.
#[derive(Clone, Default, PartialEq)]
pub(super) struct Used {
    pub parts: Vec<(L, Part)>,
    /// Those of which a kept function in it has a copy, and where that uses them.
    pub copied: Vec<(L, Span)>,
    /// What it relies on for them, after checks around it.
    pub needs: Vec<(L, Need)>,
}

/// A part of a variable, as seen from that variable.
#[derive(Clone, PartialEq)]
pub(super) struct Part {
    steps: Vec<Step>,
    /// Whether it is changed.
    exclusive: bool,
}

impl Part {
    /// Adds it to `parts`, of which none contains another.
    pub fn join(mut self, parts: &mut Vec<Part>) {
        parts.retain(|other| {
            let apart = self.steps.iter().zip(&other.steps).any(|(a, b)| a != b);
            if !apart {
                self.steps.truncate(other.steps.len());
                self.exclusive |= other.exclusive;
            }
            apart
        });
        parts.push(self);
    }
}

struct Pass<'c, 'a> {
    c: &'c mut Checker<'a>,
    locals: Vec<Local>,
    /// Locals in scope, innermost last.
    owned: Vec<L>,
    flow: Flow,
    loops: Vec<Loop>,
    catches: Vec<Catch>,
    /// Places borrowed by locals in scope and by calls whose arguments are being evaluated.
    loans: Vec<Loan>,
    /// For each local holding a borrow, what it borrows. Empty for parameters, whose borrows
    /// outlive the function.
    borrows: Map<L, Vec<Loan>>,
    /// Those of them that are a part of a text, as `const name = line.split(";")[0]`.
    parts: Set<L>,
    /// How many uses of each local are still ahead.
    uses: Map<L, u32>,
    /// How many of these no way from here leads to, for locals that hold a borrow: those in the other arm of an `if`, and
    /// those after an arm that leaves.
    elsewhere: Map<L, u32>,
    /// What comes after an `if`, for the one that is all there is in its `else`.
    rest: Option<Rest>,
    /// Locals whose borrow the enclosing expressions and loops still need, even if no use of the
    /// local is ahead.
    busy: Vec<L>,
    /// The groups so far, and how many locals were in scope outside of the block of each.
    groups: Vec<(L, usize)>,
    /// How many locals were in scope outside of the innermost block.
    block: usize,
    /// The locals changed so far, and where.
    changed: Vec<(L, Span)>,
    used: Used,
    /// Where functions that are kept use what moves into them.
    taken: Vec<Span>,
    /// The parameters that what the function returns is no part of, as its declared types say. See `lends_nothing`.
    silent: Vec<L>,
    /// What was known of fields and may have changed, and where. See `confirm.rs`.
    lost: Vec<(Path, Span)>,
    /// What an arrow function changes anywhere in it.
    ahead: Vec<(Path, Span)>,
    /// Texts that can borrow although they are not `const`. See `Shrinking`.
    shrinking: Map<L, Shrinks>,
}

/// What is known at one point of the function.
#[derive(Clone, Default)]
struct Flow {
    /// Locals whose value is gone, and where it went.
    moved: Moved,
    /// Parts that are gone from locals that still have the rest, and where they went.
    parts: Vec<(Path, Span)>,
    /// What tasks borrow that may not be over.
    lent: Vec<Lent>,
    /// Locals whose value a kept function has, or has a copy of, and where it uses them. In JavaScript it would see
    /// what they change to, so they no longer do.
    kept: Moved,
    /// What fields are certain not to be.
    facts: Vec<Fact>,
    /// Whether this point cannot be reached.
    dead: bool,
}

type Moved = Vec<(L, Span)>;

/// What is known of what follows an `if`.
struct Rest {
    /// How often it uses the locals that hold a borrow.
    after: Map<L, u32>,
    /// How far out the furthest loop is that a `break` or `continue` in the `else` is about, see `jumps`.
    jumps: Option<usize>,
}

impl Flow {
    /// What is known where this way and another one meet.
    fn union(&self, other: &Flow) -> Flow {
        let mut all = self.clone();
        all.moved.extend(other.moved.iter().filter(|(l, _)| !self.moved.iter().any(|(m, _)| m == l)));
        all.parts.extend(other.parts.iter().filter(|(path, _)| !self.parts.iter().any(|(gone, _)| gone.contains(path))).cloned());
        let parts = all.parts.clone();
        all.parts.retain(|(path, _)| {
            !all.moved.iter().any(|(l, _)| *l == path.root) && !parts.iter().any(|(gone, _)| gone != path && gone.contains(path))
        });
        all.lend(&other.lent);
        all.keep(&other.kept);
        all.facts.retain(|fact| other.facts.contains(fact));
        all
    }

    /// What is known where all of these meet.
    fn all<'f>(flows: impl Iterator<Item = &'f Flow>) -> Flow {
        flows.cloned().reduce(|all, flow| all.union(&flow)).unwrap_or_default()
    }

    fn keep(&mut self, more: &[(L, Span)]) {
        self.kept.extend(more.iter().filter(|(l, _)| !self.kept.iter().any(|(m, _)| m == l)).copied().collect::<Vec<_>>());
    }

    fn lend(&mut self, more: &[Lent]) {
        for lent in more {
            if !self.lent.contains(lent) {
                self.lent.push(lent.clone());
            }
        }
    }
}

/// A borrow that a task holds. The holder in the loan is the group.
#[derive(Clone, PartialEq)]
struct Lent {
    loan: Loan,
    /// The call that started the task.
    start: Span,
    /// The `const` that holds the task, if one does.
    task: Option<L>,
}

#[derive(Clone)]
struct Loop {
    /// How many locals were in scope outside the loop.
    outer: usize,
    /// How things are when the loop starts.
    entry: Flow,
    /// The same for each `break` so far, without the locals of the loop.
    breaks: Vec<Flow>,
    /// What tasks still borrow when the next round starts.
    lent: Vec<Lent>,
    /// What functions made in a round keep.
    kept: Moved,
    /// If the loop has a step: how things are at each `continue` so far, which goes on with the step.
    continues: Option<Vec<Flow>>,
    /// Whether a `break` or `continue` in it is about a loop further out.
    passed: bool,
}

/// Code whose errors are handled right after it.
#[derive(Clone)]
struct Catch {
    /// How many locals were in scope outside of it.
    outer: usize,
    /// For each place so far that an error comes from, how things are there, without the locals of this code.
    throws: Vec<Flow>,
}

#[derive(Clone, PartialEq)]
struct Loan {
    path: Path,
    exclusive: bool,
    /// Whether that is a text.
    text: bool,
    /// The local holding it. The arguments of a call have none: they are not in use before the
    /// call starts, so until then even what is passed as `mut` may be read.
    holder: Option<L>,
    span: Span,
}

/// What a function gets to change, and how.
#[derive(Clone, Copy)]
struct Given<'p> {
    path: &'p Path,
    to: (usize, Way),
}

#[derive(Clone, PartialEq)]
pub(super) struct Path {
    pub root: L,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Step {
    Field(usize),
    /// An element, which is in memory of its own that can go away before the variable does. Which element it is is not
    /// tracked.
    Apart,
    Inside,
    /// What a choice is if it is this member of its type.
    Member(usize),
    /// The same for a member that is in a box, so in memory of its own.
    Boxed(usize),
}

impl Step {
    /// Whether what it leads to can go away before the variable does.
    pub fn is_apart(&self) -> bool {
        matches!(self, Step::Apart | Step::Boxed(_))
    }

    /// The same, or what a choice is, which goes away once that is something else.
    fn can_go(&self) -> bool {
        self.is_apart() || matches!(self, Step::Member(_))
    }
}

impl Path {
    /// The memory a place names; `None` for a borrow that was just returned, and for memory
    /// behind raw pointers.
    pub fn of(e: &E, c: &Checker) -> Option<Path> {
        let (base, step) = match &e.k {
            K::Local(l) => return Some(Path { root: *l, steps: Vec::new() }),
            // A temporary with a name.
            K::Seq(_, place) => return Path::of(place, c),
            K::Index(base, _) if matches!(c.types.kind(base.ty), T::Ptr(_)) => return None,
            K::Index(base, _) => (base, Step::Apart),
            K::Field(base, i) => (base, Step::Field(*i)),
            K::Member(base, i) if c.shapes.is_boxed(base.ty, *i) => (base, Step::Boxed(*i)),
            K::Member(base, i) => (base, Step::Member(*i)),
            K::Deref(base) => (base, Step::Inside),
            _ => return None,
        };
        let mut path = Path::of(base, c)?;
        path.steps.push(step);
        Some(path)
    }

    fn whole(l: L) -> Path {
        Path { root: l, steps: Vec::new() }
    }

    fn contains(&self, other: &Path) -> bool {
        self.steps.len() <= other.steps.len() && self.overlaps(other)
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
        self.c.types.borrows(t)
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

    /// Passes on what is at a place. With `last`, nothing can use it or what it is a part of afterwards.
    fn give(&mut self, e: &mut E, last: bool) -> Res<()> {
        self.place(e)?;
        if !self.needs_drop(e.ty) {
            return Ok(());
        }
        let text = self.is_text(e.ty);
        if text && self.c.implied.contains(&Implied::Copied(e.span)) {
            self.copy(e);
            return Ok(());
        }
        match self.take(e, last) {
            Ok(rest) => self.then(e, rest),
            Err(_) if text => {
                let why = Why { reason: "it is given away here, but belongs to something that keeps it", other: None, can_borrow: true };
                self.c.copied.entry(e.span).or_insert(why);
                self.copy(e);
            }
            Err(failed) => return Err(failed),
        }
        Ok(())
    }

    fn declare(&mut self, l: L) {
        self.owned.push(l);
    }

    // ---- values and places ----

    /// Walks `e` as a value that passes to whoever uses it.
    fn value(&mut self, e: &mut E) -> Res<()> {
        if e.is_place() {
            return self.give(e, false);
        }
        match &mut e.k {
            K::Borrow(..) => self.borrow(e, None)?,
            K::Closure(_) => self.closure(e)?,
            K::Keep(_, closure) => self.take_along(closure)?,
            K::Call(..) => self.function_call(e)?,
            K::Intrinsic(..) => self.intrinsic(e)?,
            K::Assign(..) | K::OpAssign(..) => self.assign(e)?,
            K::If(..) => self.branch(e)?,
            K::Loop { .. } => self.repeat(e)?,
            K::Block(code) => {
                let (outer, loans) = (self.owned.len(), self.loans.len());
                let block = std::mem::replace(&mut self.block, outer);
                for stmt in code {
                    if let K::Let(l, _) = stmt.k
                        && self.c.is_group(self.locals[l].ty)
                    {
                        self.groups.push((l, outer));
                    }
                    let unused = self.before_join(stmt);
                    self.statement(stmt)?;
                    before(stmt, unused);
                }
                self.block = block;
                self.loans.truncate(loans);
                self.close(e, outer)?;
            }
            K::Return(..) => self.return_(e)?,
            &mut (K::Break(further) | K::Continue(further)) => self.jump(e, further)?,
            K::Throw(_) => self.throw(e)?,
            K::Again => unreachable!("`again.rs` comes later"),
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
            K::Int(_) | K::Float(_) | K::Bool(_) | K::Str(_) | K::Bytes(_) | K::Null | K::Void | K::Code(..) | K::ForC(..) | K::Table(_) | K::Constant(_) => {}
            K::Struct(_) | K::Items(_) => {
                let mut fields: Vec<&mut E> = match &mut e.k {
                    K::Struct(fields) => fields.iter_mut().map(|(_, field)| field).collect(),
                    K::Items(items) => items.iter_mut().collect(),
                    _ => unreachable!(),
                };
                let last = fields.iter().rposition(|e| e.can_fail());
                let (outer, busy) = (self.loans.len(), self.busy.len());
                let mut saved = Vec::new();
                for (i, field) in fields.iter_mut().enumerate() {
                    self.value(field)?;
                    if last > Some(i) {
                        saved.extend(self.protect(field));
                    }
                    // Nothing after it may change what a `ref struct` borrows already.
                    if self.is_borrow(field.ty) {
                        let first = self.loans.len();
                        self.sources(field, None);
                        self.busy.extend(self.loans[first..].iter().map(|loan| loan.path.root));
                    }
                }
                self.loans.truncate(outer);
                self.busy.truncate(busy);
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
        self.confirm(e);
        match Path::of(e, self.c) {
            Some(path) => self.readable(&path, e.span),
            None => Ok(()),
        }
    }

    /// Checks that nothing can still change what is read at `span`.
    fn readable(&mut self, path: &Path, span: Span) -> Res<()> {
        self.note(path, false);
        self.is_there(path, span)?;
        // Only put together if it is wrong, as this happens for everything that a program uses.
        let msg = || format!("cannot use `{}` here", self.locals[path.root].name);
        if let Some(loan) = self.lent(path, |loan| loan.exclusive) {
            return Err(Diag { span, msg: msg(), note: still(loan, span) });
        }
        match self.conflict(path, |loan| loan.holder.is_some() && loan.exclusive) {
            Some(loan) => Err(Diag { span, msg: msg(), note: Some((loan.span, self.changing(loan))) }),
            None => Ok(()),
        }
    }

    /// Lets a text that is put together where a function `returns` it take over the memory of the one that it starts with, as in
    /// `return out + word`. Copying all of that each time would take the square of the time in a loop.
    ///
    /// Only what belongs to this function can be taken over, and only if the parts behind it do not use it, no borrow of it is in
    /// use, and no error in a part leads to code that is still in this function. Then this is an ordinary move, which the rest of
    /// this pass checks like all others.
    fn take_over(&mut self, returns: &mut E) {
        let code = match &mut returns.k {
            K::Choice(_, value) => return self.take_over(value),
            K::If(_, a, b) => {
                self.take_over(a);
                return self.take_over(b);
            }
            K::Seq(code, _) => code,
            _ => return,
        };
        // `let text = ""`, or with room for all parts, and `first.format(mut text)`. See `concat` in `body.rs`.
        let [E { k: K::Let(_, Some(start)), .. }, E { k: K::Call(Callee::Fn(add), args), .. }, parts @ ..] = &mut code[..] else { return };
        let of_core = |c: &Checker, function: usize, name: &str| {
            c.instances[function].decl.is_some_and(|decl| c.decls[decl].module == 0 && c.decls[decl].func.name.text() == name)
        };
        let room = match &start.k {
            K::Str(text) if text.text().is_empty() => None,
            K::Call(Callee::Fn(made), room) if of_core(self.c, *made, "textWithRoom") => Some(room[0].clone()),
            _ => return,
        };
        let [E { k: K::Borrow(first, false), .. }, text] = &mut args[..] else { return };
        if first.ty != STR || !of_core(self.c, *add, "format") || !first.is_place() || self.is_lent(first) {
            return;
        }
        let path = Path::of(first, self.c).expect("a part of a variable");
        let mut used = self.c.implied.contains(&Implied::Copied(first.span)) || !self.catches.is_empty() && parts.iter().any(E::can_fail);
        parts.iter().for_each(|part| locals_in(part, &mut |l| used |= l == path.root));
        if used || self.conflict(&path, |_| true).is_some() || self.lent(&path, |_| true).is_some() {
            return;
        }
        **start = std::mem::replace(&mut **first, node(K::Void, VOID, start.span));
        match room {
            Some(room) => {
                *add = self.c.core("expectMore");
                args.swap(0, 1);
                args[1] = room;
            }
            None => {
                locals_in(text, &mut |l| *self.uses.get_mut(&l).expect("counted before the walk") -= 1);
                code.remove(1);
            }
        }
    }

    /// How to say that what `loan` borrows can still change.
    fn changing(&self, loan: &Loan) -> &'static str {
        let named = loan.holder.is_some_and(|l| matches!(self.c.types.kind(self.locals[l].ty), T::Closure(..)));
        if named { "this can still change it; put it in a struct with a `mut` method if several functions change it" } else { "this can still change it" }
    }

    /// Remembers which part of a variable of the function around this one is used.
    fn note(&mut self, path: &Path, exclusive: bool) {
        if self.locals[path.root].binding == Binding::Captured {
            // Its local holds a borrow, unless it is a copy.
            let steps = path.steps.iter().skip(1).cloned().collect();
            self.used.parts.push((path.root, Part { steps, exclusive }));
        }
    }

    /// Why `l` cannot change at `span`: a kept function uses its value at `at`.
    fn frozen(&self, l: L, span: Span, at: Span) -> Diag {
        let Local { name, ty, .. } = self.locals[l];
        let msg = if self.needs_drop(ty) {
            format!("cannot change `{name}`: the function here took it over; move it to another variable first if that is what you want")
        } else {
            format!("cannot change `{name}`: the function here has its own copy; copy `{name}` to a `const` first if that is what you want")
        };
        Diag { span, msg, note: Some((at, "this function is kept, so it would not see the change")) }
    }

    /// The parts of a variable at `place` that the arrow function of type `ty` uses, which borrows it as its number `i`.
    fn parts(&self, ty: Ty, i: usize, place: &E, exclusive: bool) -> Vec<(Path, bool)> {
        let T::Closure(id, _) = *self.c.types.kind(ty) else { unreachable!("a closure has a type of its own") };
        let whole = Path::of(place, self.c).expect("a variable is a place");
        let parts = &self.c.closures[id].parts[i];
        if parts.is_empty() {
            return vec![(whole, exclusive)];
        }
        let path = |part: &Part| Path { root: whole.root, steps: whole.steps.iter().chain(&part.steps).cloned().collect() };
        parts.iter().map(|part| (path(part), part.exclusive)).collect()
    }

    /// An arrow function borrows only the parts of the variables around it that it uses, all of them at once.
    fn closure(&mut self, e: &mut E) -> Res<()> {
        let (ty, K::Closure(captures)) = (e.ty, &mut e.k) else { unreachable!() };
        let T::Closure(id, _) = *self.c.types.kind(ty) else { unreachable!("a closure has a type of its own") };
        // As it holds all of them at once, one that is a borrow of another has not been used for the last time.
        let busy = self.busy.len();
        for (i, capture) in captures.iter_mut().enumerate() {
            let copied = self.c.implied.contains(&Implied::Copied(capture.span));
            match &mut capture.k {
                K::Borrow(place, exclusive) if !(copied && self.is_text(place.ty) && !*exclusive) => {
                    self.steps(place)?;
                    self.confirm_body(ty, i, place);
                    let whole = Path::of(place, self.c).expect("a variable is a place");
                    self.busy.push(whole.root);
                    let given = Given { path: &whole, to: (self.c.closures[id].function, Way::Around(i)) };
                    for (path, exclusive) in self.parts(ty, i, place, *exclusive) {
                        self.readable(&path, place.span)?;
                        if exclusive {
                            self.changeable(&path, place.span, "change", Some(given))?;
                        }
                    }
                }
                _ => self.value(capture)?,
            }
        }
        self.busy.truncate(busy);
        for (i, at) in self.c.closures[id].copied.clone() {
            if let K::Borrow(place, _) = &captures[i].k
                && let Some(Path { root, .. }) = Path::of(place, self.c)
            {
                self.keep_value(root, at);
            }
        }
        Ok(())
    }

    /// Notes that a function that is kept has the value of `l`, or a copy of it.
    fn keep_value(&mut self, l: L, at: Span) {
        self.flow.keep(&[(l, at)]);
        if self.locals[l].binding == Binding::Captured {
            self.used.copied.push((l, at));
        }
    }

    /// Hands a function that is kept the values that it uses.
    fn take_along(&mut self, closure: &mut E) -> Res<()> {
        let ty = closure.ty;
        let K::Closure(captures) = &mut closure.k else { unreachable!("made like this") };
        for (i, e) in captures.iter_mut().enumerate() {
            self.place(e)?;
            self.confirm_body(ty, i, e);
            let Path { root, .. } = Path::of(e, self.c).expect("a variable is a place");
            let text = self.is_text(e.ty);
            if text && self.c.implied.contains(&Implied::Taken(e.span)) {
                self.copy(e);
            } else if self.needs_drop(e.ty) {
                self.taken.push(e.span);
                self.take(e, false).map_err(|mut failed| {
                    if let K::Deref(_) = e.k {
                        let name = self.locals[root].name;
                        failed.msg += &if text {
                            format!(", or use a copy, as in `const copy = {name}.clone()`")
                        } else {
                            format!(", or put what the function needs of `{name}` in a `const` first")
                        };
                    }
                    failed
                })?;
            }
            self.keep_value(root, e.span);
        }
        Ok(())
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

    /// Whether the move of `l` at `at` becomes a copy, as it can if that is a text.
    fn copied_instead(&mut self, l: L, at: Span, used: Span) -> bool {
        if !self.is_text(self.locals[l].ty) {
            false
        } else if self.taken.contains(&at) {
            self.c.imply_copy(Implied::Taken(at), "a function that is kept takes it along, and it is used again", used, false)
        } else {
            self.c.imply_copy(Implied::Copied(at), "it is given away here and used again", used, true)
        }
    }

    /// The same for a part of a variable.
    fn part_copied_instead(&mut self, path: &Path, at: Span, used: Span) -> bool {
        let types = path.steps.iter().try_fold(self.locals[path.root].ty, |ty, step| match step {
            Step::Field(i) | Step::Member(i) | Step::Boxed(i) => Some(self.c.shapes.fields[&ty][*i].1),
            _ => None,
        });
        types.is_some_and(|ty| self.is_text(ty)) && self.c.imply_copy(Implied::Copied(at), "it is given away here and used again", used, true)
    }

    fn has_value(&mut self, l: L, span: Span) -> Res<()> {
        match self.flow.moved.iter().find(|(m, _)| *m == l).copied() {
            Some((_, at)) if !self.copied_instead(l, at, span) => {
                let msg = format!("`{}` no longer has a value here", self.locals[l].name);
                Err(Diag { span, msg, note: Some((at, "it was moved here")) })
            }
            _ => Ok(()),
        }
    }

    /// Checks that nothing is gone from what `path` names.
    fn is_there(&mut self, path: &Path, span: Span) -> Res<()> {
        let Some((gone, at)) = self.flow.parts.iter().find(|(gone, _)| gone.overlaps(path)).cloned() else { return Ok(()) };
        if self.part_copied_instead(&gone, at, span) {
            return Ok(());
        }
        let msg = if gone.contains(path) {
            format!("`{}` no longer has a value here", self.name_of(&gone))
        } else {
            format!("`{}` is no longer whole here, without `{}`", self.name_of(path), self.name_of(&gone))
        };
        Err(Diag { span, msg, note: Some((at, "it was moved here")) })
    }

    /// How the program names a part of a variable.
    fn name_of(&self, path: &Path) -> String {
        let Local { name, mut ty, .. } = self.locals[path.root];
        // Without the name of what only the compiler has a name for.
        let mut text = if name.text().starts_with('(') { String::new() } else { name.to_string() };
        for step in &path.steps {
            let (Step::Field(i) | Step::Member(i) | Step::Boxed(i)) = step else { break };
            let Some((field, inner)) = self.c.shapes.fields.get(&ty).and_then(|fields| fields.get(*i)) else { break };
            // A check says which member a value is, and no name does.
            if let Step::Field(_) = step {
                text += &if field.text() == i.to_string() { format!("[{i}]") } else { format!(".{field}") };
            }
            ty = *inner;
        }
        text.trim_start_matches('.').into()
    }

    /// Whether `e` is a text that is copied out of what it is in, since that keeps it.
    fn stays_text(&self, e: &E) -> bool {
        self.is_text(e.ty) && !self.is_part(e)
    }

    /// Whether `e` is a part of a variable that owns it and can do without it.
    fn is_part(&self, e: &E) -> bool {
        match &e.k {
            K::Local(_) => true,
            K::Field(whole, _) => !self.c.shapes.drops.contains_key(&whole.ty) && self.is_part(whole),
            // What a value is known to be after a check.
            K::Member(whole, _) => self.is_part(whole),
            _ => false,
        }
    }

    /// Whether nothing uses `l` from here on, so that what is left of it can go.
    fn is_over(&self, l: L) -> bool {
        let whole = Path::whole(l);
        self.uses.get(&l).is_none_or(|n| *n == 0)
            && !self.busy.contains(&l)
            && self.conflict(&whole, |_| true).is_none()
            && self.lent(&whole, |_| true).is_none()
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
        // A choice between values that have names is looked at where they are, as a `const` of it would be. Taking
        // the chosen one over to look at it would leave its variable without it.
        if self.needs_drop(e.ty) && self.names_places(e) {
            let (ty, span) = (e.ty, e.span);
            let mut chosen = std::mem::replace(e, node(K::Void, ty, span));
            self.lend_empty(&mut chosen);
            let borrow = node(K::Borrow(chosen.into(), false), self.c.types.add(T::Ref(ty)), span);
            *e = node(K::Deref(borrow.into()), ty, span);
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

    /// Moves the value out of a place. Returns what drops the rest of a larger value that it was a part of. A text leaves
    /// that only if it is the `last` that anyone wants of it, and is copied otherwise.
    fn take(&mut self, e: &E, last: bool) -> Res<Vec<E>> {
        match &e.k {
            K::Local(l) => {
                self.writable(e, "move")?;
                self.flow.moved.push((*l, e.span));
                Ok(Vec::new())
            }
            K::Field(..) if (last || !self.stays_text(e))
                && self.is_part(e)
                && let Some(path) = Path::of(e, self.c)
                // A text stays a part, so that it can become a copy if it turns out to be needed again.
                && (self.is_text(e.ty) || !self.is_over(path.root)) =>
            {
                self.writable(e, "move")?;
                self.flow.parts.push((path, e.span));
                Ok(Vec::new())
            }
            K::Field(whole, i) if (last || !self.stays_text(e)) && !self.c.shapes.drops.contains_key(&whole.ty) => {
                let outer = self.take(whole, last)?;
                let mut rest = Vec::new();
                for (j, (_, ty)) in self.c.shapes.fields[&whole.ty].iter().enumerate() {
                    if j != *i && self.needs_drop(*ty) {
                        rest.extend(self.drop_rest(node(K::Field(again(whole).into(), j), *ty, e.span), &self.flow));
                    }
                }
                rest.extend(outer);
                Ok(rest)
            }
            // Without the value, nothing is left of the whole but the box it was in.
            K::Member(whole, i) if last || !self.is_text(e.ty) || self.is_text(whole.ty) => {
                let outer = self.take(whole, last)?;
                let boxed = self.c.shapes.is_boxed(whole.ty, *i);
                let free = boxed.then(|| node(K::Free(again(e).into()), VOID, e.span));
                Ok(free.into_iter().chain(outer).collect())
            }
            K::Deref(b) if let K::Table(table) = b.k => {
                match self.c.table_name(table) {
                    Some(name) => err(e.span, format!("`{name}` is a constant that functions share, so nothing can take it over; make a copy instead")),
                    None if matches!(self.c.tables[table].k, K::Bytes(_)) => err(e.span, "the bytes of a file are a part of the program, so nothing can take them over; make a copy instead"),
                    None => err(e.span, "the `[]` after `??` is borrowed like the value before it, so nothing can take it over; declare the result with `const`"),
                }
            }
            K::Deref(b) => {
                let K::Local(l) = b.k else { return err(e.span, "this value is borrowed and cannot be moved") };
                let Local { name, binding, .. } = self.locals[l];
                if name.text() == WHOLE {
                    return err(e.span, "this value is part of a larger one and cannot be moved out of it; `const` borrows it");
                }
                if binding == Binding::Captured && self.locals.iter().any(|l| l.name.text() == ITEM) {
                    return err(e.span, format!("the body of a loop over a generator can run again, so it cannot give `{name}` away; make a copy instead"));
                }
                if binding == Binding::Captured {
                    return err(e.span, format!("`{name}` belongs to the function around this one and cannot be moved here"));
                }
                if binding == Binding::Taken {
                    return err(e.span, format!("this function is kept and can run again, so it cannot give `{name}` away; make a copy instead"));
                }
                if name.text() == "this" {
                    return err(e.span, "this method only borrows `this`; declare it `own` to take the value");
                }
                // Nobody wrote a parameter there, see `share` in the parser.
                if self.c.is_of_top_level(self.locals[l].span) {
                    return err(e.span, format!("`{name}` belongs to the whole program, so a function cannot give it away; copy it with `{name}.clone()`"));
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
        self.conflicts(path, sort).next()
    }

    fn conflicts(&self, path: &Path, sort: fn(&Loan) -> bool) -> impl Iterator<Item = &Loan> {
        self.loans.iter().filter(move |loan| sort(loan) && loan.path.overlaps(path) && self.in_use(loan))
    }

    /// Whether something can still use what this borrows.
    fn in_use(&self, loan: &Loan) -> bool {
        loan.holder.is_none_or(|l| self.uses.get(&l).is_some_and(|n| *n > self.elsewhere.get(&l).copied().unwrap_or(0)) || self.busy.contains(&l))
    }

    /// The first of these borrows that really is in the way of a change at `at`. If a function makes it, texts that it leaves
    /// alone are not. Which ones those are is found out once all functions are through this, so here every text counts as one
    /// that is in what the function was `given`.
    fn in_the_way(&mut self, loans: Vec<Loan>, given: Option<Given>, reason: &'static str, at: Span) -> Option<Loan> {
        let Some(Given { path, to }) = given else { return loans.into_iter().next() };
        let mut texts = Vec::new();
        let first = loans.into_iter().find(|loan| {
            let place = loan.holder.map_or(loan.span, |l| self.locals[l].span);
            let is_text = loan.holder.map_or(loan.text, |l| self.borrows_text(self.locals[l].ty));
            // One that is still borrowed although it was to be a copy needs another way out.
            let spared = is_text && !loan.exclusive && path.contains(&loan.path) && !self.c.implied.contains(&Implied::Copied(place));
            if spared {
                texts.push((place, loan.path.steps[path.steps.len()..].to_vec()));
            }
            !spared
        });
        if !texts.is_empty() {
            self.c.spared.push(Spared { texts, why: Why { reason, other: Some(at), can_borrow: false }, to: Some(to) });
        }
        first
    }

    /// Something that a task may still use.
    fn lent(&self, path: &Path, sort: fn(&Loan) -> bool) -> Option<&Loan> {
        self.flow.lent.iter().map(|lent| &lent.loan).find(|loan| sort(loan) && loan.path.overlaps(path))
    }

    /// Keeps the address of a place valid until `loans` and `busy` are truncated: the borrow it goes through stays in
    /// use, and nothing may move the memory it is in.
    fn hold(&mut self, place: &E) {
        let Some(path) = Path::of(place, self.c) else { return self.sources(place, None) };
        self.busy.push(path.root);
        if path.steps.iter().any(Step::can_go) {
            self.loans.push(Loan { path, exclusive: false, text: false, holder: None, span: place.span });
        }
    }

    /// Checks that no borrow is in the way of changing or moving `e`.
    fn writable(&mut self, e: &E, action: &str) -> Res<()> {
        match Path::of(e, self.c) {
            Some(path) => self.changeable(&path, e.span, action, None),
            None => Ok(()),
        }
    }

    /// The same for what `path` names. If a function is to change it, it may be `given` only for the rest of that.
    fn changeable(&mut self, path: &Path, at: Span, action: &str, given: Option<Given>) -> Res<()> {
        // The next attempt compiles that line as it is written, and only that one says what is wrong. See `update.rs`.
        let unchanged = self.conflicts(path, |_| true).filter_map(|loan| loan.holder).find(|l| self.locals[*l].name.text() == UNCHANGED);
        if let Some(l) = unchanged {
            self.c.imply(Implied::Copied(self.locals[l].span));
            return Ok(());
        }
        if action == "change" {
            self.forget(path, at);
            self.note(path, true);
            self.changed.push((path.root, at));
            if let Some((l, kept)) = self.flow.kept.iter().find(|(l, _)| *l == path.root) {
                return Err(self.frozen(*l, at, *kept));
            }
        }
        if let Some(loan) = self.lent(path, |_| true).cloned() {
            if self.copies_parts(&loan, at, "a task uses a part of it while it can change") {
                return Ok(());
            }
            let msg = format!("cannot {action} `{}` here", self.locals[path.root].name);
            return Err(Diag { span: at, msg, note: still(&loan, at) });
        }
        let why = "what it is a part of can change while it is in use";
        let loans = self.conflicts(path, |_| true).cloned().collect();
        let Some(loan) = self.in_the_way(loans, given, why, at) else { return Ok(()) };
        // If what borrows is a text, it can have a copy instead.
        let copied = match loan.holder {
            Some(l) if !self.borrows_text(self.locals[l].ty) => false,
            holder => {
                let place = holder.map_or(loan.span, |l| self.locals[l].span);
                self.c.imply_copy(Implied::Copied(place), why, at, false)
            }
        };
        if copied || self.copies_parts(&loan, at, why) {
            return Ok(());
        }
        let name = self.locals[path.root].name;
        let changes = loan.exclusive && loan.holder.is_some_and(|l| matches!(self.c.types.kind(self.locals[l].ty), T::Closure(..)));
        if changes {
            return Err(Diag { span: at, msg: format!("cannot use `{name}` here"), note: Some((loan.span, self.changing(&loan))) });
        }
        Err(Diag { span: at, msg: format!("cannot {action} `{name}` here"), note: Some((loan.span, "this still borrows it")) })
    }

    /// Whether what `loan` borrows from is a text that was split, and no longer has to be borrowed. In a loop over the parts, the
    /// text can be a copy instead, and a part that has a name can be one itself.
    fn copies_parts(&mut self, loan: &Loan, at: Span, why: &'static str) -> bool {
        let of_split = |l: L| self.locals[l].name.text() == SPLIT || self.parts.contains(&l);
        let from = self.borrows.iter().filter(|(l, loans)| of_split(**l) && loans.iter().any(|own| own.path.overlaps(&loan.path)));
        let places: Vec<_> = from.map(|(l, _)| self.locals[*l].span).collect();
        // All of them at once, since each new one takes another round.
        let new = places.into_iter().filter(|place| self.c.imply_copy(Implied::Copied(*place), why, at, false));
        new.count() > 0
    }

    /// Walks a borrow, which goes to the function in `to` if that is known.
    fn borrow(&mut self, e: &mut E, to: Option<(usize, Way)>) -> Res<()> {
        let K::Borrow(place, exclusive) = &mut e.k else { unreachable!() };
        let (exclusive, ty) = (*exclusive, e.ty);
        let copied = |side: &E| self.c.implied.contains(&Implied::Copied(side.span));
        if self.is_text(place.ty) && matches!(&place.k, K::If(_, a, b) if copied(a) || copied(b)) {
            self.value(place)?;
            self.keep(place);
            return Ok(());
        }
        let names_places = self.names_places(place);
        if names_places && !exclusive {
            self.lend_empty(place);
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
        if matches!(&place.k, K::Seq(_, result) if !result.is_place() && lasts(result) && (names_places || self.is_text(place.ty))) {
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
        let path = if exclusive { Path::of(place, self.c) } else { None };
        path.map_or(Ok(()), |path| self.changeable(&path, place.span, "change", to.map(|to| Given { path: &path, to })))
    }

    fn function_call(&mut self, e: &mut E) -> Res<()> {
        let K::Call(callee, args) = &mut e.k else { unreachable!() };
        let function = if let Callee::Fn(function) = callee { Some(*function) } else { None };
        let Some(work) = function.and_then(|function| self.c.works.get(&function).copied()) else { return self.call(function, args) };
        // A task is joined through its `const`, or right where it is started.
        let task = if let K::Local(l) = args[0].k { Some(l) } else { None };
        let start = self.started(&args[0]);
        self.call(function, args)?;
        if work == Work::Joins {
            self.flow.lent.retain(|lent| !(task.is_some() && lent.task == task || start == Some(lent.start)));
            return Ok(());
        }
        let K::Borrow(group, _) = &args[0].k else { unreachable!("a group is a struct") };
        let K::Local(group) = group.k else { unreachable!("a group is only used by its name") };
        if work == Work::Ends {
            self.flow.lent.retain(|lent| lent.loan.holder != Some(group));
            return Ok(());
        }
        let first = self.loans.len();
        self.sources(&args[1], Some(group));
        let loans = self.loans.split_off(first);
        let lent: Vec<_> = loans.into_iter().map(|loan| Lent { loan, start: e.span, task: None }).collect();
        self.flow.lend(&lent);
        Ok(())
    }

    /// The call in `e` that starts a task, if that is what `e` is.
    fn started(&self, e: &E) -> Option<Span> {
        match &e.k {
            K::Check(call, ..) => self.started(call),
            K::Call(Callee::Fn(function), _) if self.c.works.get(function) == Some(&Work::Starts) => Some(e.span),
            _ => None,
        }
    }

    /// Walks the arguments of a call of `function`, if it is known which one that is.
    fn call(&mut self, function: Option<usize>, args: &mut [E]) -> Res<()> {
        let (outer, busy) = (self.loans.len(), self.busy.len());
        // Looking for errors in every argument of every call takes long, and most functions have none.
        let last = if self.c.f.failing > 0 { args.iter().rposition(E::can_fail) } else { None };
        let mut saved = Vec::new();
        // In `xs.push(xs.pop())`, nothing uses the first `xs` before the call, so the second may change it.
        let mut waiting = Vec::new();
        // For each of these loans, the number of its argument.
        let mut given = Vec::new();
        for i in 0..args.len() {
            let to = function.map(|function| (function, Way::Passed(i)));
            let (arg, after) = args[i..].split_first_mut().expect("it is one of them");
            if let K::Borrow(place, true) = &arg.k && stays(place) {
                // The call starts once all are there, so a number that one after it reads is in nobody's way: `remove(rows, row.id)`.
                let mut done = Vec::new();
                after.iter().filter(|arg| !self.lends(arg.ty)).for_each(|arg| locals_in(arg, &mut |l| done.push(l)));
                self.count(&done, |n| n - 1);
                self.borrow(arg, to)?;
                self.count(&done, |n| n + 1);
            } else if let K::Borrow(..) = arg.k {
                self.borrow(arg, to)?;
            } else {
                self.value(arg)?;
            }
            if last > Some(i) {
                saved.extend(self.protect(arg));
            }
            if self.is_borrow(arg.ty) {
                let first = self.loans.len();
                self.sources(arg, None);
                self.busy.extend(self.loans[first..].iter().map(|loan| loan.path.root));
                if matches!(&arg.k, K::Borrow(place, true) if stays(place)) {
                    waiting.extend(self.loans.drain(first..));
                    given.resize(waiting.len(), i);
                }
            }
        }
        for loan in &waiting {
            // Something after it may have moved it.
            self.has_value(loan.path.root, loan.span)?;
            self.is_there(&loan.path, loan.span)?;
        }
        self.loans.splice(outer..outer, waiting);
        // An exclusive borrow after another borrow was refused above; this is the other order.
        for i in outer..self.loans.len() {
            let a = &self.loans[i];
            let later: Vec<Loan> = self.loans[i + 1..].iter().filter(|b| a.exclusive && a.path.overlaps(&b.path) && self.in_use(b)).cloned().collect();
            if later.is_empty() {
                continue;
            }
            let a = a.span;
            let to = function.zip(given.get(i - outer).copied());
            let path = to.and_then(|(_, i)| if let K::Borrow(place, _) = &args[i].k { Path::of(place, self.c) } else { None });
            let given = path.as_ref().zip(to).map(|(path, (function, i))| Given { path, to: (function, Way::Passed(i)) });
            let why = "the same call can change what it is a part of";
            if let Some(b) = self.in_the_way(later, given, why, a) {
                if !b.exclusive && self.c.imply_copy(Implied::Copied(b.span), why, a, false) {
                    continue;
                }
                let msg = format!("`{}` is passed twice, and the function changes it", self.locals[b.path.root].name);
                return Err(Diag { span: b.span, msg, note: Some((a, "this argument can change it")) });
            }
        }
        // Something after an argument may have asked again, but the call only starts now.
        for loan in self.loans.split_off(outer).into_iter().filter(|loan| loan.exclusive) {
            self.forget(&loan.path, loan.span);
        }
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
                    let whole = !self.c.types.is_borrow(self.locals[path.root].ty);
                    let through = if holder.is_some() || whole { self.borrows.get(&path.root) } else { None };
                    self.loans.extend(through.into_iter().flatten().map(|loan| Loan { holder, ..loan.clone() }));
                    // Its next value takes nothing away from a variable with a part of this one. A call has to know that it is in use.
                    if holder.is_some() && self.shrinks(path.root) {
                        return;
                    }
                    self.loans.push(Loan { path, exclusive: *exclusive, text: self.is_text(place.ty), holder, span: e.span });
                }
                None => self.sources(place, holder),
            },
            K::If(_, a, b) | K::Catch(a, b) => {
                self.sources(a, holder);
                self.sources(b, holder);
            }
            K::Call(callee, args) if self.is_borrow(e.ty) => {
                let function = if let Callee::Fn(function) = callee { Some(*function) } else { None };
                let (decl, first) = (function.and_then(|function| self.c.instances[function].decl), self.loans.len());
                // Nothing a function passed in borrows can be returned: it only gives back values of its own.
                let lends = |(i, a): &(usize, &E)| {
                    self.is_borrow(a.ty) && !self.c.is_passed_function(a.ty) && !decl.is_some_and(|decl| self.c.lends_nothing(decl, *i))
                };
                for (_, arg) in args.iter().enumerate().filter(lends).collect::<Vec<_>>() {
                    self.sources(arg, holder);
                }
                // If one of them is in the way, the version of the function that copies will do.
                if holder.is_none() && function.is_some_and(|function| self.c.is_lender(function)) {
                    self.loans[first..].iter_mut().for_each(|loan| loan.span = e.span);
                }
            }
            K::Closure(captures) => {
                for (i, capture) in captures.iter().enumerate().filter(|(_, c)| self.is_borrow(c.ty)).collect::<Vec<_>>() {
                    let K::Borrow(place, exclusive) = &capture.k else {
                        self.sources(capture, holder);
                        continue;
                    };
                    for (path, exclusive) in self.parts(e.ty, i, place, *exclusive) {
                        let through = if holder.is_some() { self.borrows.get(&path.root) } else { None };
                        self.loans.extend(through.into_iter().flatten().map(|loan| Loan { holder, ..loan.clone() }));
                        self.loans.push(Loan { path, exclusive, text: false, holder, span: capture.span });
                    }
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
            // An array of a fixed length, seen as any array.
            K::View(items, _) if matches!(items.k, K::Borrow(..)) => self.sources(items, holder),
            // The same goes for a borrow made from one.
            K::View(..) | K::Intrinsic(..) => {}
            // It has values of its own.
            K::Keep(..) => {}
            // What is in the program itself is never freed.
            K::Str(_) | K::Bytes(_) | K::Table(_) | K::Constant(_) | K::Items(_) => {}
            K::Int(_) | K::Float(_) | K::Bool(_) | K::Null | K::Void | K::Code(..) | K::ForC(..) | K::Un(..) | K::Bin(..) | K::Cast(_) | K::IsNull(_)
            | K::IsMember(..) | K::Call(..) | K::Assign(..) | K::Replace(..) | K::Drop(_) | K::Free(_) | K::OpAssign(..) | K::Let(..) | K::Loop { .. }
            | K::Block(_) | K::Return(_) | K::Break(_) | K::Continue(_) | K::Again | K::Throw(_) => {}
        }
    }

    /// Replaces the unsafe primitives by the plain operations they stand for. A place read or
    /// written by the code generator is copied bit for bit, which is what these ask for.
    fn intrinsic(&mut self, e: &mut E) -> Res<()> {
        let K::Intrinsic(kind, ty, args) = &mut e.k else { unreachable!() };
        let (kind, ty, mut args) = (*kind, *ty, std::mem::take(args));
        if let Intrinsic::Code | Intrinsic::CodeHere | Intrinsic::Flat = kind {
            let K::Call(Callee::Fn(function), unused) = &args[0].k else { unreachable!("the checker made sure of it") };
            // Nothing evaluates these, so they are no uses.
            for arg in unused {
                locals_in(arg, &mut |l| *self.uses.get_mut(&l).expect("counted before the walk") -= 1);
            }
            let code = K::Code(*function, kind != Intrinsic::CodeHere);
            self.c.starts_threads |= kind != Intrinsic::CodeHere;
            e.k = if kind == Intrinsic::Flat { K::Intrinsic(kind, ty, vec![E { k: code, ty, span: e.span }]) } else { code };
            return Ok(());
        }
        if kind == Intrinsic::Uninit && self.needs_drop(ty) {
            return err(e.span, format!("nothing may be unfilled in a {}, because its items are freed", self.c.show(ty)));
        }
        if let Some(place) = args.first_mut() {
            self.place(place)?;
            if let (Intrinsic::Write | Intrinsic::Drop | Intrinsic::Address, Some(path)) = (kind, Path::of(place, self.c)) {
                self.forget(&path, place.span);
            }
            if kind == Intrinsic::Forget && self.needs_drop(place.ty) {
                self.take(place, true)?;
            }
        }
        if let Some(value) = args.get_mut(1) {
            self.value(value)?;
        }
        let mut args = args.into_iter().map(Box::new);
        let mut next = || args.next().expect("the checker counts arguments");
        e.k = match kind {
            Intrinsic::Size | Intrinsic::NoInline | Intrinsic::Rare | Intrinsic::Apart | Intrinsic::Inline | Intrinsic::Zero | Intrinsic::Uninit | Intrinsic::Threaded | Intrinsic::Stack => K::Intrinsic(kind, ty, Vec::new()),
            Intrinsic::Code | Intrinsic::CodeHere | Intrinsic::Flat => unreachable!("handled above"),
            Intrinsic::NeedsDrop => K::Bool(self.needs_drop(ty)),
            Intrinsic::Read => next().k,
            Intrinsic::Write => K::Assign(next(), next()),
            Intrinsic::Drop => self.drop_(*next()).k,
            Intrinsic::Forget => K::Void,
            Intrinsic::Address => K::Borrow(next(), true),
        };
        Ok(())
    }

    /// Whether a variable is a text that borrows and gets shorter.
    fn shrinks(&self, l: L) -> bool {
        self.shrinking.contains_key(&l) && self.is_borrow(self.locals[l].ty)
    }

    /// Whether `e` is a place that its text cannot move out of.
    fn is_lent(&self, e: &E) -> bool {
        let borrowed = |path: Path| self.is_borrow(self.locals[path.root].ty);
        e.is_place() && (!self.is_part(e) || Path::of(e, self.c).is_some_and(borrowed))
    }

    /// Whether something in `e` is seen through a raw pointer, or comes from a function that only got such. Nobody can tell how
    /// long it lasts.
    fn is_raw(&self, e: &E) -> bool {
        let mut raw = match &e.k {
            K::View(items, _) => !matches!(items.k, K::Borrow(..)),
            K::Call(_, args) => self.is_borrow(e.ty) && !args.iter().any(|arg| self.is_borrow(arg.ty)),
            _ => false,
        };
        e.each(&mut |child| raw |= self.is_raw(child));
        raw
    }

    /// Lets a text that borrows be a part of what it was.
    fn shrink(&mut self, l: L, place: &mut E, value: &mut E) -> Res<()> {
        self.steps(place)?;
        place.k = K::Local(l);
        place.ty = self.locals[l].ty;
        let part = std::mem::replace(value, node(K::Void, place.ty, value.span));
        value.k = K::Borrow(part.into(), false);
        self.value(value)?;
        let first = self.loans.len();
        self.sources(value, Some(l));
        let had = &self.borrows[&l];
        // It would need a copy that lasts as long as it does.
        if self.loans.split_off(first).iter().any(|loan| !had.iter().any(|old| old.path == loan.path)) {
            self.c.imply_copy(Implied::Copied(self.locals[l].span), "it gets a value that is no part of what it was", value.span, false);
        }
        self.writable(place, "change")
    }

    fn assign(&mut self, e: &mut E) -> Res<()> {
        if let K::Assign(place, value) = &mut e.k
            && let K::Local(l) = place.k
            && self.shrinks(l)
        {
            return self.shrink(l, place, value);
        }
        let (K::Assign(place, value) | K::OpAssign(_, place, value)) = &mut e.k else { unreachable!() };
        let (outer, busy) = (self.loans.len(), self.busy.len());
        let member = if let K::Choice(i, _) = value.k { Some(i) } else { None };
        // A local may be given a new value whether or not it still has one. An outer variable has one.
        let path = Path::of(place, self.c);
        let refills = path.as_ref().is_some_and(|path| self.flow.parts.iter().any(|(gone, _)| gone == path));
        if !matches!(place.k, K::Local(l) if self.locals[l].ty == place.ty) {
            if refills {
                self.steps(place)?;
                // What it is in may have changed since it was taken out.
                self.confirm(place);
            } else {
                self.place(place)?;
            }
            self.hold(place);
        }
        self.value(value)?;
        self.loans.truncate(outer);
        self.busy.truncate(busy);
        // Its parts may have been moved into the new value.
        let mut emptied = false;
        if !matches!(place.k, K::Local(_))
            && let Some(path) = &path
        {
            self.has_value(path.root, place.span)?;
            let parts = self.flow.parts.len();
            self.flow.parts.retain(|(gone, _)| gone != path);
            emptied = self.flow.parts.len() < parts;
            self.is_there(path, place.span)?;
        }
        self.writable(place, "change")?;
        self.learn_value(place, member);
        if !self.needs_drop(place.ty) {
            return Ok(());
        }
        if let K::Local(l) = place.k {
            let moved = self.flow.moved.len();
            self.flow.moved.retain(|(m, _)| *m != l);
            emptied = self.flow.moved.len() < moved;
            if !emptied && self.flow.parts.iter().any(|(path, _)| path.root == l) {
                let rest = self.drop_local(l, &self.flow);
                self.then(value, rest);
                self.flow.parts.retain(|(path, _)| path.root != l);
                emptied = true;
            }
        }
        if emptied {
            return Ok(());
        }
        let K::Assign(place, value) = std::mem::replace(&mut e.k, K::Void) else { unreachable!("only numbers") };
        e.k = K::Replace(place, value);
        Ok(())
    }

    // ---- scopes ----

    fn statement(&mut self, e: &mut E) -> Res<()> {
        let mut outer = self.owned.len();
        if let K::Let(l, Some(init)) = &mut e.k {
            let l = *l;
            let Local { ty, binding, .. } = self.locals[l];
            let copied = self.is_text(ty) && self.c.implied.contains(&Implied::Copied(self.locals[l].span));
            let shrinks = self.shrinking.get(&l).copied();
            let mut save = None;
            if let Some(Shrinks { in_loop: true, given: false }) = shrinks && !copied && !self.names_places(init) {
                // A new text stays whole, in a variable of its own, for as long as parts of it are used.
                let (mut whole, name) = self.save(init);
                self.uses.insert(self.locals.len() - 1, 1);
                self.statement(&mut whole)?;
                outer = self.owned.len();
                (save, **init) = (Some(whole), name);
            }
            let borrows = binding == Binding::Const || shrinks.is_some_and(|shrinks| (!shrinks.given || self.is_lent(init)) && !self.is_raw(init));
            if borrows && self.names_places(init) && self.needs_drop(ty) && !copied {
                let span = init.span;
                let mut place = std::mem::replace(&mut **init, node(K::Void, VOID, span));
                self.lend_empty(&mut place);
                self.locals[l].ty = self.c.types.add(T::Ref(ty));
                **init = node(K::Borrow(place.into(), false), self.locals[l].ty, span);
            }
            let start = self.started(init);
            self.value(init)?;
            if binding == Binding::Const && self.locals[l].name.text() == UNCHANGED && let K::Borrow(map, _) = &init.k {
                // `map.set(...)` as it is written asks for this before its arguments, so the same programs are refused.
                self.writable(map, "change")?;
            }
            if binding == Binding::Const {
                for lent in self.flow.lent.iter_mut().filter(|lent| start == Some(lent.start)) {
                    lent.task = Some(l);
                }
            }
            if self.is_borrow(self.locals[l].ty) {
                let first = self.loans.len();
                self.sources(init, Some(l));
                let loans = self.loans[first..].to_vec();
                let Local { ty, span, .. } = self.locals[l];
                self.outlives(&loans, outer, init.span, (ty, span))?;
                self.borrows.insert(l, loans);
                if self.borrows_text(self.locals[l].ty) && self.c.parts.iter().any(|part| init.span.lo <= part.lo && part.hi <= init.span.hi) {
                    self.parts.insert(l);
                }
            }
            if let Some(whole) = save {
                let (ty, span) = (init.ty, init.span);
                let name = std::mem::replace(&mut **init, node(K::Void, ty, span));
                init.k = K::Seq(vec![whole], name.into());
            }
            self.close(e, outer)?;
            self.declare(l);
            return Ok(());
        }
        if e.is_place() {
            self.place(e)?;
            self.close(e, outer)?;
            // Nobody takes the value, and a borrowed text is only an address and a length.
            if e.is_place() && self.needs_drop(e.ty) {
                let (ty, span) = (self.c.types.add(T::Ref(e.ty)), e.span);
                let place = std::mem::replace(e, node(K::Void, VOID, span));
                *e = node(K::Borrow(place.into(), false), ty, span);
            }
            return Ok(());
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

    /// Ends the scope of every local after the first `outer`, dropping them once `e` ran.
    fn close(&mut self, e: &mut E, outer: usize) -> Res<()> {
        self.leave(outer)?;
        let drops = self.drops(outer);
        if !drops.is_empty() && self.is_borrow(e.ty) {
            let loans = self.borrowed(e);
            self.outlives(&loans, outer, e.span, (e.ty, e.span))?;
        }
        let closed = self.owned.split_off(outer);
        self.flow.moved.retain(|(l, _)| !closed.contains(l));
        self.flow.parts.retain(|(path, _)| !closed.contains(&path.root));
        self.then(e, drops);
        Ok(())
    }

    /// Checks that no task still uses one of the locals after the first `outer`, which are about to go away.
    fn leave(&mut self, outer: usize) -> Res<()> {
        if self.flow.dead {
            return Ok(());
        }
        let gone = &self.owned[outer..];
        for Lent { loan, task, .. } in &mut self.flow.lent {
            let Local { name, ty, span, .. } = self.locals[loan.path.root];
            // Whoever borrows through a borrow has a copy of that.
            if gone.contains(&loan.path.root) && !matches!(self.c.types.kind(ty), T::Ref(_) | T::Mut(_)) {
                if name.text().starts_with('(') {
                    return err(loan.span, "this task would use a value that ends with this statement; store it in a variable first");
                }
                let msg = format!("this task can go on after the end of `{name}`; give it the value as its input, or join it before that");
                return Err(Diag { span: loan.span, msg, note: Some((span, "it lasts until the end of the block around this")) });
            }
            // From here on, nobody can join it.
            if task.is_some_and(|task| gone.contains(&task)) {
                *task = None;
            }
        }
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
        let ends = loans.iter().any(|loan| self.owned[outer..].contains(&loan.path.root) && self.needs_drop(self.locals[loan.path.root].ty));
        if ends && !(self.borrows_text(of.0) && self.c.imply_copy(Implied::Copied(of.1), "what it is a part of ends before it does", span, false)) {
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

    /// An empty array needs no memory: the program has one for good, as it has its texts. So it can be borrowed like the other
    /// values of a choice.
    fn lend_empty(&mut self, choice: &mut E) {
        match &mut choice.k {
            K::If(_, a, b) => [a, b].into_iter().for_each(|way| self.lend_empty(way)),
            K::Seq(_, result) => self.lend_empty(result),
            K::Items(items) if items.is_empty() => {
                let empty = std::mem::replace(choice, node(K::Void, VOID, choice.span));
                *choice = self.c.in_table(empty);
            }
            _ => {}
        }
    }

    /// Drops for the ends of channels and connections that nobody can use any more, if `stmt` waits for the tasks of a
    /// group where its block ends.
    fn before_join(&mut self, stmt: &E) -> Vec<E> {
        let call = if let K::Check(call, ..) = &stmt.k { call } else { stmt };
        let K::Call(Callee::Fn(function), args) = &call.k else { return Vec::new() };
        let [E { k: K::Borrow(group, _), .. }, E { k: K::Bool(false), .. }] = &args[..] else { return Vec::new() };
        if self.flow.dead || self.c.works.get(function) != Some(&Work::Ends) {
            return Vec::new();
        }
        let (_, outer) = *self.groups.iter().find(|(l, _)| matches!(group.k, K::Local(group) if group == *l)).expect("its block has begun");
        let unused: Vec<L> = self.owned[outer..].iter().rev().copied().filter(|l| {
            let path = Path::whole(*l);
            self.c.may_have_end(self.locals[*l].ty)
                && !self.flow.moved.iter().any(|(m, _)| m == l)
                && self.uses.get(l).is_none_or(|n| *n == 0)
                && self.lent(&path, |_| true).is_none()
                && self.conflict(&path, |_| true).is_none()
        }).collect();
        self.flow.moved.extend(unused.iter().map(|l| (*l, stmt.span)));
        unused.into_iter().flat_map(|l| self.drop_local(l, &self.flow)).collect()
    }

    /// Drops for the locals after the first `outer` that still have a value, latest first.
    fn drops(&self, outer: usize) -> Vec<E> {
        if self.flow.dead {
            return Vec::new();
        }
        let owns = |l: &&L| self.needs_drop(self.locals[**l].ty) && !self.flow.moved.iter().any(|(m, _)| m == *l);
        let live = self.owned[outer..].iter().rev().filter(owns);
        live.flat_map(|l| self.drop_local(*l, &self.flow)).collect()
    }

    /// Drops what is left of a local where things are as in `flow`.
    fn drop_local(&self, l: L, flow: &Flow) -> Vec<E> {
        let Local { ty, span, .. } = self.locals[l];
        self.drop_rest(node(K::Local(l), ty, span), flow)
    }

    /// Drops what is left of a part of a variable.
    fn drop_rest(&self, place: E, flow: &Flow) -> Vec<E> {
        let path = if flow.parts.is_empty() { None } else { Path::of(&place, self.c) };
        let gone = |sort: &dyn Fn(&Path, &Path) -> bool| path.as_ref().is_some_and(|path| flow.parts.iter().any(|(gone, _)| sort(gone, path)));
        if gone(&Path::contains) {
            return Vec::new();
        }
        if !gone(&Path::overlaps) {
            return vec![self.drop_(place)];
        }
        if matches!(self.c.types.kind(place.ty), T::Option(_) | T::Union(..)) {
            return vec![self.drop_members(place, flow)];
        }
        let fields = self.c.shapes.fields[&place.ty].iter().enumerate().filter(|(_, (_, ty))| self.needs_drop(*ty));
        fields.flat_map(|(i, (_, ty))| self.drop_rest(node(K::Field(again(&place).into(), i), *ty, place.span), flow)).collect()
    }

    /// Drops what is left of a choice that something is gone from. That was taken out of one member after a check, on
    /// another way than this one perhaps. So if the value is that member, the rest of it goes, and the box it is in. If it
    /// is anything else, all of it is there.
    fn drop_members(&self, place: E, flow: &Flow) -> E {
        let span = place.span;
        let members = self.c.shapes.fields[&place.ty].iter().enumerate().rev();
        members.fold(self.drop_(again(&place)), |otherwise, (i, (_, ty))| {
            let member = node(K::Member(again(&place).into(), i), *ty, span);
            let path = Path::of(&member, self.c).expect("a part of a variable");
            if !flow.parts.iter().any(|(gone, _)| path.contains(gone)) {
                return otherwise;
            }
            let mut rest = self.drop_rest(again(&member), flow);
            if self.c.shapes.is_boxed(place.ty, i) {
                rest.push(node(K::Free(member.into()), VOID, span));
            }
            let is_it = node(K::IsMember(again(&place).into(), i), BOOL, span);
            node(K::If(is_it.into(), node(K::Block(rest), VOID, span).into(), otherwise.into()), VOID, span)
        })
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
        let rest = self.rest.take();
        let [yes, no] = self.told(cond);
        self.scope(cond, Self::value)?;
        let before = self.flow.clone();
        let holders = self.holders();
        // In most places, nothing is borrowed.
        if holders.is_empty() {
            self.learn(yes);
            self.arm(then)?;
            let a = std::mem::replace(&mut self.flow, before);
            self.learn(no);
            self.arm(other)?;
            return self.meet(then, a, other);
        }
        let outer = self.elsewhere.clone();
        // The uses in each arm and after both. An `else if` has the same after it as what it belongs to, so a long row of them
        // is counted only once.
        let own = self.uses_in(then, &holders);
        let rest = rest.filter(|rest| holders.iter().all(|l| rest.after.contains_key(l))).unwrap_or_else(|| {
            let others = self.uses_in(other, &holders);
            let after = holders.iter().map(|l| (*l, self.uses[l] - own[l] - others[l])).collect();
            Rest { after, jumps: jumps(other, 0) }
        });

        let left = self.left_by(then, || jumps(then, 0));
        for l in &holders {
            let others = self.uses[l] - own[l];
            let around = outer.get(l).copied().unwrap_or(0);
            self.elsewhere.insert(*l, if left.contains(l) { others } else { around + others - rest.after[l] });
        }
        self.learn(yes);
        self.arm(then)?;
        let a = std::mem::replace(&mut self.flow, before);

        self.elsewhere.clone_from(&outer);
        let left = self.left_by(other, || rest.jumps);
        self.elsewhere.extend(holders.iter().filter(|l| left.contains(l)).map(|l| (*l, rest.after[l])));
        self.learn(no);
        self.rest = is_else_if(other).then_some(rest);
        self.arm(other)?;
        self.elsewhere = outer;
        self.meet(then, a, other)
    }

    /// Walks one of two ways. If it always leaves the function, no loop goes on and no expression around it ends, so what these still
    /// need is in nobody's way there. An error could lead to code that uses it. The ways of an `else if` are asked one by one, so a
    /// long row of them is not searched again for each.
    fn arm(&mut self, e: &mut E) -> Res<()> {
        let stays = e.ty != NEVER || self.busy.is_empty() || !self.catches.is_empty() || is_else_if(e);
        if stays || !self.loops.is_empty() && jumps(e, 0).is_some() {
            return self.scope(e, Self::value);
        }
        let busy = std::mem::take(&mut self.busy);
        self.scope(e, Self::value)?;
        self.busy = busy;
        Ok(())
    }

    /// The locals that hold a borrow and are still used.
    fn holders(&self) -> Vec<L> {
        let mut holders: Vec<L> = self.loans.iter().filter_map(|loan| loan.holder).filter(|l| self.uses.get(l).is_some_and(|n| *n > 0)).collect();
        holders.sort_unstable();
        holders.dedup();
        holders
    }

    /// How often `e` uses each of `locals`.
    fn uses_in(&self, e: &E, locals: &[L]) -> Map<L, u32> {
        let mut uses: Map<L, u32> = locals.iter().map(|l| (*l, 0)).collect();
        locals_in(e, &mut |l| if locals.contains(&l) { *uses.get_mut(&l).expect("each has a number") += 1 });
        uses
    }

    /// The locals that nothing can use any more once `arm` is over, if it always leaves. An error goes to the code that handles
    /// it, and a jump stays around its loop. Neither can use what is declared inside.
    fn left_by(&self, arm: &E, jumps: impl Fn() -> Option<usize>) -> Vec<L> {
        if arm.ty != NEVER {
            return Vec::new();
        }
        let caught = self.catches.last().map_or(0, |c| c.outer);
        let around = if self.loops.is_empty() { None } else { jumps() };
        let around = around.map_or(0, |further| self.loops[self.loops.len() - 1 - further].outer);
        self.owned[around.max(caught)..].to_vec()
    }

    fn count(&mut self, locals: &[L], change: fn(u32) -> u32) {
        for l in locals {
            let n = self.uses.get_mut(l).expect("counted before the walk");
            *n = change(*n);
        }
    }

    /// Whether a value of this type can still use a variable that it was made from.
    fn lends(&self, t: Ty) -> bool {
        self.is_borrow(t) || matches!(self.c.types.kind(t), T::Closure(..))
    }

    /// Two ways meet: `first`, which ended with the flow `a`, and `second`, which was just walked.
    fn meet(&mut self, first: &mut E, a: Flow, second: &mut E) -> Res<()> {
        let b = std::mem::take(&mut self.flow);
        self.flow = match (a.dead, b.dead) {
            (true, _) => b,
            (_, true) => a,
            _ => {
                let all = a.union(&b);
                for (way, flow) in [(first, a), (second, b)] {
                    let drops = self.missing(&all, &flow)?;
                    if !drops.is_empty() {
                        self.survives(way, &all, &flow)?;
                    }
                    self.then(way, drops);
                }
                all
            }
        };
        Ok(())
    }

    /// Checks that a borrow which `way` results in does not come from what ends there, since only other ways move it.
    /// If it is a borrowed text, a copy will do.
    fn survives(&mut self, way: &E, all: &Flow, flow: &Flow) -> Res<()> {
        if !self.is_borrow(way.ty) {
            return Ok(());
        }
        let loans = self.origins(way);
        let ends = |path: &Path| self.needs_drop(self.locals[path.root].ty) && loans.iter().any(|loan| loan.path.overlaps(path));
        let Some((path, at)) = self.gone_only(all, flow).into_iter().find(|(path, _)| ends(path)) else {
            return Ok(());
        };
        if self.borrows_text(way.ty) && self.c.imply_copy(Implied::Copied(way.span), "another way through the code gives away what it is a part of", at, false) {
            return Ok(());
        }
        let msg = format!("this borrows `{}`, which ends here, because the other way moves it", self.name_of(&path));
        Err(Diag { span: way.span, msg, note: Some((at, "it is moved here")) })
    }

    /// Everything that the borrow `e` can come from, also through other borrows.
    fn origins(&mut self, e: &E) -> Vec<Loan> {
        let mut loans = self.borrowed(e);
        let mut next = 0;
        while let Some(loan) = loans.get(next) {
            next += 1;
            for source in self.borrows.get(&loan.path.root).into_iter().flatten() {
                if !loans.contains(source) {
                    loans.push(source.clone());
                }
            }
        }
        loans
    }

    fn catch(&mut self, e: &mut E) -> Res<()> {
        let K::Catch(body, handler) = &mut e.k else { unreachable!() };
        let unreachable = self.flow.dead;
        self.catches.push(Catch { outer: self.owned.len(), throws: Vec::new() });
        self.scope(body, Self::value)?;
        let worked = std::mem::take(&mut self.flow);
        // Every error must leave the same locals behind. As for a `break`, what one lacks is only known now.
        let throws = self.catches.pop().unwrap().throws;
        let all = Flow::all(throws.iter());
        let missing: Vec<_> = throws.iter().map(|flow| self.missing(&all, flow)).collect::<Res<_>>()?;
        before_throws(body, &mut missing.into_iter());
        self.flow = Flow { dead: unreachable, ..all };
        self.scope(handler, Self::value)?;
        self.meet(body, worked, handler)
    }

    fn throw(&mut self, e: &mut E) -> Res<()> {
        let outer = self.catches.last().map_or(0, |c| c.outer);
        self.leave(outer)?;
        let code = self.drops(outer);
        let flow = self.outside(outer);
        if let Some(catch) = self.catches.last_mut() {
            catch.throws.push(flow);
        }
        before(e, code);
        Ok(())
    }

    /// How things are here, without the locals after the first `outer`.
    fn outside(&self, outer: usize) -> Flow {
        let mut flow = Flow { dead: false, ..self.flow.clone() };
        flow.moved.retain(|(l, _)| !self.owned[outer..].contains(l));
        flow.parts.retain(|(path, _)| !self.owned[outer..].contains(&path.root));
        flow
    }

    /// What is gone in `all` but not in `flow`.
    fn gone_only(&self, all: &Flow, flow: &Flow) -> Vec<(Path, Span)> {
        let moved = all.moved.iter().map(|(l, at)| (Path::whole(*l), *at)).chain(all.parts.iter().cloned());
        moved.filter(|(path, _)| {
            !flow.moved.iter().any(|(l, _)| *l == path.root) && !flow.parts.iter().any(|(gone, _)| gone.contains(path))
        }).collect()
    }

    /// Drops for what is gone in `all` but not in `flow`, at the end of the way that `flow` is about.
    fn missing(&mut self, all: &Flow, flow: &Flow) -> Res<Vec<E>> {
        let mut drops = Vec::new();
        for (path, at) in self.gone_only(all, flow) {
            if let Some(Lent { loan, .. }) = flow.lent.iter().find(|lent| lent.loan.path.overlaps(&path)) {
                if self.part_copied_instead(&path, at, loan.span) {
                    continue;
                }
                let msg = format!("`{}` is moved here, so it has to end on the other ways as well, but a task can still use it there", self.name_of(&path));
                return Err(Diag { span: at, msg, note: still(loan, at) });
            }
            let Local { ty, span, .. } = self.locals[path.root];
            // The part was taken out of what the value is after a check. On this way, it may be something else.
            let mut checks = Vec::new();
            let place = path.steps.iter().fold(node(K::Local(path.root), ty, span), |whole, step| {
                let (Step::Field(i) | Step::Member(i) | Step::Boxed(i)) = step else { unreachable!("only these lead to a part of a variable") };
                let ty = self.c.shapes.fields[&whole.ty][*i].1;
                if let Step::Field(_) = step {
                    return node(K::Field(whole.into(), *i), ty, span);
                }
                checks.push(node(K::IsMember(again(&whole).into(), *i), BOOL, span));
                node(K::Member(whole.into(), *i), ty, span)
            });
            let rest = self.drop_rest(place, flow);
            let nothing = |span| node(K::Void, VOID, span);
            let guarded = |rest: Vec<E>, check: E| vec![node(K::If(check.into(), node(K::Block(rest), VOID, span).into(), nothing(span).into()), VOID, span)];
            drops.extend(if rest.is_empty() { rest } else { checks.into_iter().rev().fold(rest, guarded) });
        }
        Ok(drops)
    }

    fn repeat(&mut self, e: &mut E) -> Res<()> {
        // Most programs have no tasks, and then nobody has to look for them in every loop.
        if !self.c.works.is_empty() && self.starts_tasks(e) {
            // What a round leaves running, the next one meets. A first walk finds out what that is.
            // ponytail: this doubles the work for every loop around another; give up the copy if deep ones get slow.
            let mut first = Pass {
                c: &mut *self.c,
                locals: self.locals.clone(),
                owned: self.owned.clone(),
                flow: self.flow.clone(),
                loops: self.loops.clone(),
                catches: self.catches.clone(),
                loans: self.loans.clone(),
                borrows: self.borrows.clone(),
                parts: self.parts.clone(),
                uses: self.uses.clone(),
                elsewhere: self.elsewhere.clone(),
                rest: None,
                busy: self.busy.clone(),
                groups: self.groups.clone(),
                block: self.block,
                changed: self.changed.clone(),
                used: Used::default(),
                taken: self.taken.clone(),
                silent: self.silent.clone(),
                lost: self.lost.clone(),
                ahead: self.ahead.clone(),
                shrinking: self.shrinking.clone(),
            };
            let lent = first.rounds(&mut e.clone())?;
            self.flow.lend(&lent);
        }
        self.rounds(e)?;
        Ok(())
    }

    fn starts_tasks(&self, e: &E) -> bool {
        let mut found = self.started(e).is_some();
        e.each(&mut |child| found = found || self.starts_tasks(child));
        found
    }

    /// Walks a loop. Returns what tasks can still borrow when a round is over.
    fn rounds(&mut self, e: &mut E) -> Res<Vec<Lent>> {
        self.forget_ahead(e);
        let busy = self.busy.len();
        // A use anywhere in the loop comes up again in the next round.
        let (borrows, held) = (&self.borrows, &mut self.busy);
        locals_in(e, &mut |l| if borrows.contains_key(&l) { held.push(l) });
        let K::Loop { cond, step, body } = &mut e.k else { unreachable!() };
        let unreachable = std::mem::take(&mut self.flow.dead);
        let endless = matches!(cond.k, K::Bool(true));
        let entry = self.flow.clone();
        self.loops.push(Loop { outer: self.owned.len(), entry: entry.clone(), breaks: Vec::new(), lent: Vec::new(), kept: Vec::new(), continues: None, passed: false });
        let changed = self.changed.len();
        let stepped = !matches!(step.k, K::Void);
        self.loops.last_mut().unwrap().continues = stepped.then(Vec::new);

        let [yes, no] = self.told(cond);
        self.scope(cond, Self::value)?;
        let round = self.flow.clone();
        self.learn(no);
        let tested = std::mem::replace(&mut self.flow, round);
        self.learn(yes);
        self.scope(body, Self::value)?;
        if stepped {
            self.arrive(body, entry)?;
        } else {
            let again = self.again(0)?;
            self.then(body, again);
        }
        // As in JavaScript, each round has variables of its own if the loop declares them, and the step changes the next.
        let outside = if stepped { self.block } else { self.owned.len() };
        let own = self.owned[outside..].to_vec();
        self.flow.kept.retain(|(l, _)| !own.contains(l));
        self.scope(step, Self::statement)?;
        let again = self.again(0)?;
        self.then(step, again);
        let kept = std::mem::take(&mut self.loops.last_mut().unwrap().kept);
        if let Some((l, at)) = kept.iter().find(|(l, _)| self.changed[changed..].iter().any(|(m, _)| m == l)) {
            let change = self.changed[changed..].iter().find(|(m, _)| m == l).expect("just found").1;
            return Err(self.frozen(*l, change, *at));
        }

        // Every way out must leave the same locals behind. A `break` is only known to lack a
        // drop once the whole loop has been seen.
        let Loop { breaks, lent, passed, .. } = self.loops.pop().unwrap();
        if passed {
            self.keep_further(&kept);
        }
        let ends = if endless { &[][..] } else { std::slice::from_ref(&tested) };
        let all = Flow::all(breaks.iter().chain(ends));
        if !endless {
            let drops = self.missing(&all, &tested)?;
            if !drops.is_empty() {
                let span = cond.span;
                let test = std::mem::replace(&mut **cond, node(K::Void, BOOL, span));
                let yes = node(K::Bool(true), BOOL, span);
                let no = node(K::Seq(drops, node(K::Bool(false), BOOL, span).into()), BOOL, span);
                cond.k = K::If(test.into(), yes.into(), no.into());
            }
        }
        let missing: Vec<_> = breaks.iter().map(|flow| self.missing(&all, flow)).collect::<Res<_>>()?;
        if missing.iter().any(|drops| !drops.is_empty()) {
            before_breaks(body, 0, &mut missing.into_iter());
        }
        self.flow = Flow { dead: unreachable || (endless && breaks.is_empty()), ..all };
        self.flow.keep(&kept);
        self.busy.truncate(busy);
        Ok(lent)
    }

    /// The end of `body` and each `continue` in it arrive at the step of the innermost loop, which may give a new value
    /// to what a round moved. So the step starts with what is gone on any of these ways, and the others drop it.
    fn arrive(&mut self, body: &mut E, entry: Flow) -> Res<()> {
        let end = std::mem::take(&mut self.flow);
        let continues = self.loops.last_mut().unwrap().continues.take().expect("the loop has a step");
        let ways = || continues.iter().chain([&end]).filter(|flow| !flow.dead);
        let Some(first) = ways().next() else {
            self.flow = Flow { lent: Vec::new(), kept: Vec::new(), ..entry };
            return Ok(());
        };
        let all = ways().skip(1).fold(first.clone(), |all, flow| all.union(flow));
        let missing = |pass: &mut Self, flow: &Flow| if flow.dead { Ok(Vec::new()) } else { pass.missing(&all, flow) };
        let drops: Vec<_> = continues.iter().map(|flow| missing(self, flow)).collect::<Res<_>>()?;
        if drops.iter().any(|drops| !drops.is_empty()) {
            before_continues(body, 0, &mut drops.into_iter());
        }
        let drops = missing(self, &end)?;
        self.then(body, drops);
        self.flow = all;
        Ok(())
    }

    /// A jump out of the loop that just ended can come after any round of it, so what functions made there keep is kept
    /// where it goes to.
    fn keep_further(&mut self, kept: &[(L, Span)]) {
        for around in &mut self.loops {
            around.breaks.iter_mut().chain(around.continues.iter_mut().flatten()).for_each(|flow| flow.keep(kept));
            if around.continues.is_none() {
                let outside = &self.owned[..around.outer];
                around.kept.extend(kept.iter().filter(|(l, _)| outside.contains(l)));
            }
        }
    }

    /// Checks a jump back to the start of the loop that is `further` out than the innermost one, where everything must be as
    /// it was the first time. Returns drops for locals that were given a value since.
    fn again(&mut self, further: usize) -> Res<Vec<E>> {
        if self.flow.dead {
            return Ok(Vec::new());
        }
        let at = self.loops.len() - 1 - further;
        let entry = &self.loops[at].entry;
        let moved: Vec<_> = self.flow.moved.iter().filter(|(l, _)| !entry.moved.iter().any(|(m, _)| m == l)).copied().collect();
        for (l, at) in moved {
            if !self.copied_instead(l, at, at) {
                let msg = format!("`{}` is moved inside a loop, so the next round would not have it", self.locals[l].name);
                return err(at, msg);
            }
        }
        let entry = self.loops[at].entry.clone();
        for (path, at) in self.gone_only(&self.flow, &entry).into_iter().filter(|(path, _)| !path.steps.is_empty()) {
            if self.part_copied_instead(&path, at, at) {
                continue;
            }
            let msg = format!("`{}` is moved inside a loop, so the next round would not have it", self.name_of(&path));
            return err(at, msg);
        }
        let drops = self.missing(&entry, &self.flow.clone())?;
        let around = &mut self.loops[at];
        for lent in &self.flow.lent {
            if !around.lent.contains(lent) {
                around.lent.push(lent.clone());
            }
        }
        // What a round declares, the next one has anew.
        let outside = &self.owned[..around.outer];
        for (l, at) in self.flow.kept.iter().filter(|(l, _)| outside.contains(l)) {
            if !around.kept.iter().any(|(m, _)| m == l) {
                around.kept.push((*l, *at));
            }
        }
        Ok(drops)
    }

    fn jump(&mut self, e: &mut E, further: usize) -> Res<()> {
        let at = self.loops.len() - 1 - further;
        self.loops[at + 1..].iter_mut().for_each(|passed| passed.passed = true);
        let outer = self.loops[at].outer;
        self.leave(outer)?;
        let mut code = self.drops(outer);
        self.flow = Flow { dead: self.flow.dead, ..self.outside(outer) };
        if let K::Continue(_) = e.k {
            let flow = self.flow.clone();
            match &mut self.loops[at].continues {
                Some(continues) => continues.push(flow),
                None => code.extend(self.again(further)?),
            }
        } else {
            let flow = self.flow.clone();
            self.loops[at].breaks.push(flow);
        }
        before(e, code);
        Ok(())
    }

    fn return_(&mut self, e: &mut E) -> Res<()> {
        let K::Return(value) = &mut e.k else { unreachable!() };
        if let Some(value) = value {
            self.take_over(value);
        }
        match value {
            Some(nothing) if nothing.ty == VOID => {
                self.value(nothing)?;
                let run = std::mem::replace(&mut **nothing, node(K::Void, VOID, e.span));
                *value = None;
                let mut code = vec![run];
                code.extend(self.drops(0));
                before(e, code);
                return Ok(());
            }
            // Nothing after this can use what still borrows the local.
            Some(value) if matches!(value.k, K::Local(l) if self.needs_drop(value.ty) && self.locals[l].ty == value.ty) => {
                let loans = std::mem::take(&mut self.loans);
                self.value(value)?;
                self.loans = loans;
            }
            Some(value) => {
                if value.is_place() { self.give(value, true)? } else { self.value(value)? }
                if self.is_borrow(value.ty) {
                    let mut loans = self.borrowed(value);
                    while let Some(Loan { path, .. }) = loans.pop() {
                        let Some(sources) = self.borrows.get(&path.root) else {
                            let name = self.locals[path.root].name;
                            // Values the compiler keeps for itself have names that no program can use.
                            let what = if name.text().starts_with('(') { "this value".into() } else { format!("`{name}`") };
                            return err(value.span, format!("{what} ends with this function, so a borrow of it cannot be returned"));
                        };
                        if self.silent.contains(&path.root) {
                            let name = self.locals[path.root].name;
                            let msg = format!("this is a part of `{name}`, whose type names no type parameter of the result, so callers take it that `{name}` lends nothing; return a part of another parameter, or a value of its own");
                            return err(value.span, msg);
                        }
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

/// How a text gets shorter.
#[derive(Clone, Copy, Default)]
struct Shrinks {
    /// In a loop that is not around its declaration.
    in_loop: bool,
    /// Somebody gets it to keep, so a copy of what it is then, unless it has a text of its own to give away.
    given: bool,
}

/// Finds the texts that only ever become a part of what they are, as in `rest = rest.slice(at, rest.length)`, or that never
/// change. Such a `let` can borrow like a `const`: what it borrows at first has all that it will ever be, so nothing is copied
/// when it gets shorter.
/// A loop that takes a word from the start of a text in each round would copy all that is left of it each time.
struct Shrinking<'c> {
    types: &'c Types,
    /// How many loops are around what is looked at, and around the declaration of each variable.
    loops: usize,
    declared: Map<L, usize>,
    found: Map<L, Shrinks>,
    given: Set<L>,
    /// What is changed in another way, or used by an arrow function.
    others: Set<L>,
}

impl Shrinking<'_> {
    fn find(c: &Checker, locals: &[Local], code: &E) -> Map<L, Shrinks> {
        let is_text = |l: L| locals[l].binding == Binding::Let && locals[l].ty == STR;
        if !(0..locals.len()).any(is_text) {
            return Map::default();
        }
        let mut look = Shrinking { types: &c.types, loops: 0, declared: Map::default(), found: Map::default(), given: Set::default(), others: Set::default() };
        look.at(code);
        // One that is never changed is a `const` that somebody wrote as `let`. The compiler's own variables stay as they are.
        for l in look.declared.keys().filter(|l| !locals[**l].name.text().starts_with('(')) {
            look.found.entry(*l).or_default();
        }
        look.found.retain(|l, _| is_text(*l) && !look.others.contains(l));
        look.found.iter_mut().for_each(|(l, shrinks)| shrinks.given = look.given.contains(l));
        look.found
    }

    fn at(&mut self, e: &E) {
        match &e.k {
            K::Local(l) => {
                self.given.insert(*l);
            }
            K::Borrow(place, false) if matches!(place.k, K::Local(_)) => {}
            // The length of a text, or one of its bytes.
            K::Field(..) | K::Index(..) if matches!(self.types.kind(e.ty), T::Int { .. }) => self.place(e, true),
            K::Field(..) | K::Index(..) | K::Member(..) | K::Deref(_) => self.place(e, false),
            K::Borrow(place, _) | K::IsNull(place) | K::IsMember(place, _) | K::Drop(place) | K::Free(place) => self.place(place, false),
            K::Closure(parts) | K::Intrinsic(_, _, parts) => {
                for part in parts {
                    if let K::Borrow(place, _) = &part.k { self.place(place, false) } else { self.place(part, false) }
                }
            }
            K::Let(l, init) => {
                self.declared.insert(*l, self.loops);
                init.iter().for_each(|init| self.at(init));
            }
            K::Assign(place, value) if let K::Local(l) = place.k => {
                let part = self.part(value, l);
                match self.declared.get(&l) {
                    Some(loops) if part => self.found.entry(l).or_default().in_loop |= self.loops > *loops,
                    _ => {
                        self.others.insert(l);
                    }
                }
            }
            K::Assign(place, value) | K::Replace(place, value) | K::OpAssign(_, place, value) => {
                self.place(place, false);
                self.at(value);
            }
            K::Loop { .. } => {
                self.loops += 1;
                e.each(&mut |child| self.at(child));
                self.loops -= 1;
            }
            _ => e.each(&mut |child| self.at(child)),
        }
    }

    /// Looks at what is evaluated on the way to a place. If the place is not only `read`, a variable that it is in is no
    /// text that can borrow.
    fn place(&mut self, e: &E, read: bool) {
        match &e.k {
            K::Local(l) => {
                if !read {
                    self.others.insert(*l);
                }
            }
            K::Field(whole, _) | K::Member(whole, _) | K::Deref(whole) => self.place(whole, read),
            K::Index(array, i) => {
                self.place(array, read);
                self.at(i);
            }
            _ => self.at(e),
        }
    }

    /// Whether `e` is a part of the text in `l`, or a literal.
    fn part(&mut self, e: &E, l: L) -> bool {
        match &e.k {
            K::Str(_) => true,
            K::Local(whole) => {
                if *whole != l {
                    self.given.insert(*whole);
                }
                *whole == l
            }
            K::Borrow(place, false) | K::Deref(place) => self.part(place, l),
            K::If(cond, a, b) => {
                self.at(cond);
                self.part(a, l) & self.part(b, l)
            }
            // What a function returns is a part of what it borrows.
            K::Call(_, args) if self.types.borrows(e.ty) => args.iter().fold(true, |part, arg| {
                let borrows = self.types.borrows(arg.ty);
                if !borrows {
                    self.at(arg);
                }
                part & (!borrows || self.part(arg, l))
            }),
            _ => {
                self.at(e);
                false
            }
        }
    }
}

/// Whether `e` is a place, a literal or a choice between them: nothing that would have to be kept
/// somewhere to be borrowed.
fn lasts(e: &E) -> bool {
    match &e.k {
        K::If(_, a, b) => lasts(a) && lasts(b),
        K::Str(_) => true,
        // See `lend_empty`.
        K::Items(items) => items.is_empty(),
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

/// Whether what follows an `else` is only another `if`.
fn is_else_if(e: &E) -> bool {
    matches!(&e.k, K::Block(code) if matches!(&code[..], [E { k: K::If(..), .. }]))
}

/// How far out the furthest loop around `e` is that a `break` or `continue` in it is about: 0 for the innermost one. There are
/// `between` loops around this part of it.
fn jumps(e: &E, between: usize) -> Option<usize> {
    if let K::Break(further) | K::Continue(further) = e.k {
        return further.checked_sub(between);
    }
    let between = between + matches!(e.k, K::Loop { .. }) as usize;
    let mut furthest = None;
    e.each(&mut |child| furthest = furthest.max(jumps(child, between)));
    furthest
}

/// Runs `code` before `e`, which produces no value.
fn before(e: &mut E, mut code: Vec<E>) {
    if !code.is_empty() {
        let (ty, span) = (e.ty, e.span);
        code.push(std::mem::replace(e, node(K::Void, VOID, span)));
        *e = node(K::Block(code), ty, span);
    }
}

/// Puts the next of `drops` before each `break` that leaves the loop `e` is in the body of, with so many loops in between.
fn before_breaks(e: &mut E, between: usize, drops: &mut dyn Iterator<Item = Vec<E>>) {
    match e.k {
        K::Break(further) if further == between => before(e, drops.next().expect("one per break")),
        K::Loop { .. } => e.each_mut(&mut |child| before_breaks(child, between + 1, drops)),
        _ => e.each_mut(&mut |child| before_breaks(child, between, drops)),
    }
}

/// Puts the next of `drops` before each `continue` that goes on with the step of the loop `e` is in the body of, as above.
fn before_continues(e: &mut E, between: usize, drops: &mut dyn Iterator<Item = Vec<E>>) {
    match e.k {
        K::Continue(further) if further == between => before(e, drops.next().expect("one per continue")),
        K::Loop { .. } => e.each_mut(&mut |child| before_continues(child, between + 1, drops)),
        _ => e.each_mut(&mut |child| before_continues(child, between, drops)),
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
