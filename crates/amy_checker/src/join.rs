//! Turns `xs.map(f).filter(g).reduce(h, 0)` into one loop, as Haskell and Futhark do. No array is made in between.
//!
//! This happens after the check, to the finished code of the library: every such method is one loop through `this`. So the
//! loop of the last one gets the work of the one before it for each item, until there is only one loop left.
//!
//! The functions then run in another order: all of them for one item, before any for the next. Nobody notices as long as
//! at most one of them does more than compute, which `facts.rs` knows. The others stay as they are written.
use crate::facts::{self, touched, Facts, Works, LOUD, THROWS, UNKNOWN};
use crate::{node, Program};
use amy_ast::intern::{Map, Name, Set};
use amy_ast::BinOp;
use amy_common::source::{Sources, Span};
use amy_hir::types::{Ty, BOOL, I64, NEVER, T, VOID};
use amy_hir::{Binding, Callee, Function, Intrinsic, Local, E, K, L};

/// The methods that make an array from another, item by item.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Maker {
    Map,
    Filter,
}

/// The parameter `this` of a method.
const THIS: L = 0;

/// Joins what can be joined, given which functions are such a `Maker`. Returns where one call follows another, and why it
/// is still an array of its own if it is.
pub(super) fn join(program: &mut Program, sources: &Sources, makers: Map<usize, Maker>) -> Vec<(Span, Option<String>)> {
    if makers.is_empty() {
        return Vec::new();
    }
    let mut joiner = Joiner { program, sources, makers, works: Works::default(), joined: Map::default(), counts: Map::default(), notes: Vec::new() };
    for i in 0..joiner.program.functions.len() {
        joiner.function(&|program| &mut program.functions[i]);
    }
    for i in 0..joiner.program.mains.len() {
        joiner.function(&|program| &mut program.mains[i]);
    }
    joiner.notes
}

struct Joiner<'p> {
    program: &'p mut Program,
    sources: &'p Sources,
    makers: Map<usize, Maker>,
    works: Works,
    /// The function that does the work of both, for a function and the maker before it, and whether that can stop before the
    /// last item.
    joined: Map<(usize, usize), Result<(usize, bool), String>>,
    /// Those that only count the items of such an array.
    counts: Map<Ty, usize>,
    notes: Vec<(Span, Option<String>)>,
}

/// The loop of a method: its counter, and what it does in each round.
struct Round<'e> {
    counter: L,
    length: &'e E,
    body: &'e E,
}

impl Joiner<'_> {
    fn function(&mut self, get: &dyn Fn(&mut Program) -> &mut Function) {
        let mut code = std::mem::replace(&mut get(self.program).code, node(K::Void, VOID, Span::default()));
        self.walk(&mut code, get);
        get(self.program).code = code;
    }

    fn walk(&mut self, e: &mut E, get: &dyn Fn(&mut Program) -> &mut Function) {
        if let Some((end, maker)) = self.pair(e) {
            // Only here, since most functions have nothing to join.
            let function = get(self.program);
            let (params, locals) = (function.params.clone(), function.locals.clone());
            let result = self.unnoticed(e, &params, &locals).and_then(|()| self.both(end, maker));
            self.notes.push((e.span, result.as_ref().err().cloned()));
            if let Ok((both, _)) = result {
                replace(e, both);
            }
        }
        e.each_mut(&mut |child| self.walk(child, get));
    }

    /// Whether `e` goes through an array that was just made for it: the function that does, and the one that made it.
    fn pair(&mut self, e: &E) -> Option<(usize, usize)> {
        let (array, end) = match &e.k {
            K::Call(Callee::Fn(end), args) => match &args.first()?.k {
                K::Borrow(array, false) => (array, Some(*end)),
                _ => return None,
            },
            K::Field(array, 1) => (array, None),
            _ => return None,
        };
        let K::Seq(made, _) = &array.k else { return None };
        let [E { k: K::Let(_, Some(call)), .. }] = &made[..] else { return None };
        let K::Call(Callee::Fn(maker), _) = call.k else { return None };
        self.makers.contains_key(&maker).then(|| (end.unwrap_or_else(|| self.count(array.ty)), maker))
    }

    /// Whether it makes no difference that the arguments of the last call are there before the first one runs, and that what
    /// one of them changes is changed while the others run.
    fn unnoticed(&self, e: &E, params: &[L], locals: &[Local]) -> Result<(), String> {
        let K::Call(_, args) = &e.k else { return Ok(()) };
        let (first, later) = args.split_first().expect("found by `pair`");
        if !later.iter().all(is_quiet) {
            return Err("an argument of the last call would be worked out too early".into());
        }
        let types = &self.program.types;
        let look = |args: &[E]| {
            let (mut changed, mut used) = (Set::default(), Set::default());
            args.iter().for_each(|arg| touched(types, arg, &mut changed, &mut used));
            (changed, used)
        };
        let (before, after) = (look(std::slice::from_ref(first)), look(later));
        // Two variables cannot stand for the same thing, unless one of them borrows and is not a parameter.
        let clear = |l: &L| !types.borrows(locals[*l].ty) || params.contains(l);
        let apart = |changed: &Set<L>, used: &Set<L>| changed.is_empty() || changed.iter().chain(used).all(clear) && changed.is_disjoint(used);
        let hidden = |l: &L| locals[*l].name.text().starts_with('(');
        let own: Set<L> = before.0.iter().copied().filter(|l| !hidden(l)).collect();
        if apart(&own, &after.1) && apart(&after.0, &before.1) { Ok(()) } else { Err("one of the functions changes what another one uses".into()) }
    }

    /// The function that does what `end` does with the array that `maker` makes, without the array.
    fn both(&mut self, end: usize, maker: usize) -> Result<(usize, bool), String> {
        if let Some(done) = self.joined.get(&(end, maker)) {
            return done.clone();
        }
        let result = self.make_both(end, maker);
        self.joined.insert((end, maker), result.clone());
        result
    }

    fn make_both(&mut self, end: usize, maker: usize) -> Result<(usize, bool), String> {
        let [first, last] = [maker, end].map(|id| self.works.of(self.program, self.sources, id));
        if (first | last) & (THROWS | UNKNOWN) != 0 || first & LOUD != 0 && last & LOUD != 0 {
            return Err(self.reason(maker, first, end, last));
        }
        let (function, stops) = self.weave(end, maker)?;
        if stops && first & LOUD != 0 {
            return Err(format!("what follows stops early, and what `{}` runs {}", self.program.names[maker], facts::in_words(first)));
        }
        let id = self.program.functions.len();
        self.program.functions.push(function);
        self.program.names.push(format!("{}.{}", self.program.names[maker], self.program.names[end]));
        self.works.know(id, first | last);
        Ok((id, stops))
    }

    fn reason(&self, maker: usize, first: Facts, end: usize, last: Facts) -> String {
        let names = &self.program.names;
        let says = |id: usize, facts| format!("what `{}` runs {}", names[id], facts::in_words(facts));
        match (first & LOUD != 0, last & LOUD != 0) {
            (true, true) => format!("{}, and {}", says(maker, first), says(end, last)),
            (true, false) => says(maker, first),
            _ => says(end, last),
        }
    }

    /// The code of such a function, and whether it can stop before the last item.
    fn weave(&mut self, end: usize, maker: usize) -> Result<(Function, bool), String> {
        let unlike = |c: &Self| format!("`{}` does not just go through the items once", c.program.names[end]);
        let Function { params, ret, locals, code, .. } = &self.program.functions[end];
        let (ret, mut locals, mut code) = (*ret, locals.clone(), code.clone());
        let function = locals.len();
        let mut all = vec![THIS, function];
        all.extend(&params[1..]);
        let first = &self.program.functions[maker];
        locals[THIS] = first.locals[THIS];
        locals.push(first.locals[first.params[1]]);
        let lend = |l: L| node(K::Local(l), locals[l].ty, Span::default());

        // One that only passes `this` on, as `some` does with `findIndex`.
        let mut inner = None;
        visit(&code, &mut |e| {
            if let K::Call(Callee::Fn(id), args) = &e.k && args.first().is_some_and(is_this) {
                inner = Some(*id);
            }
        });
        if let Some(inner) = inner && mentions(&code, THIS) == 1 && round(&code).is_none() {
            let (both, stops) = self.both(inner, maker)?;
            let (this, function) = (lend(THIS), lend(function));
            change(&mut code, &mut |e| {
                if let K::Call(Callee::Fn(id), args) = &mut e.k && *id == inner && args.first().is_some_and(is_this) {
                    *id = both;
                    args.splice(..1, [this.clone(), function.clone()]);
                }
            });
            return Ok((Function { params: all, ret, locals, code, fails: false, repeats: false }, stops));
        }

        let Some(Round { counter, body, .. }) = round(&code) else { return Err(unlike(self)) };
        let (mut items, mut stops, mut plain) = (0, false, true);
        visit(body, &mut |e| match &e.k {
            K::Index(array, at) if is_whole(array) && matches!(at.k, K::Local(l) if l == counter) => items += 1,
            K::Return(_) => stops = true,
            K::Loop { .. } | K::Break(_) | K::Continue(_) => plain = false,
            _ => {}
        });
        let mut lengths = 0;
        visit(&code, &mut |e| lengths += is_length(e) as usize);
        if !plain || mentions(&code, THIS) != items + lengths {
            return Err(unlike(self));
        }

        let kind = self.makers[&maker];
        let made = made(kind, first).ok_or_else(|| format!("`{}` is not written as expected", self.program.names[maker]))?;
        let span = code.span;
        let add = |l: L| node(K::OpAssign(BinOp::Add, node(K::Local(l), I64, span).into(), node(K::Int(1), I64, span).into()), VOID, span);
        // The counter of the array that is gone goes on counting. `map` keeps all items, so there it is also the place of the item.
        let (mut place, mut item) = (counter, None);
        match kind {
            Maker::Filter => {
                place = locals.len();
                locals.push(Local { name: Name::new("(place)"), ty: I64, binding: Binding::Temporary, span });
            }
            Maker::Map => {
                item = Some(locals.len());
                locals.push(Local { name: Name::new("(item)"), ty: made.value.ty, binding: Binding::Temporary, span });
            }
        }
        // The code of the first method, with the variables of the new one.
        let moved = |e: &E| {
            let mut e = e.clone();
            change(&mut e, &mut |e| {
                if let K::Local(l) = &mut e.k {
                    *l = if *l == made.counter { place } else if *l == THIS { THIS } else { function };
                }
            });
            e
        };
        let (value, length, test) = (moved(made.value), moved(made.length), made.test.map(moved));

        // `map` makes room for all items before the loop, whose number nobody knows after a `filter`. So it grows like `push`.
        let mut room = Vec::new();
        if kind == Maker::Filter {
            let count = || node(K::Local(counter), I64, span);
            change(&mut code, &mut |e| match &mut e.k {
                K::Call(_, args) if args.len() == 2 && is_length(&args[1]) && matches!(args[0].k, K::Borrow(..)) => {
                    let mut reserve = std::mem::replace(e, node(K::Void, VOID, span));
                    let K::Call(_, args) = &mut reserve.k else { unreachable!("just matched") };
                    let K::Borrow(array, _) = &args[0].k else { unreachable!("just matched") };
                    let length = node(K::Field(array.clone(), 1), I64, span);
                    args[1] = node(K::Int(1), I64, span);
                    room.push(node(K::Assign(length.into(), count().into()), VOID, span));
                    room.push(reserve);
                }
                K::Assign(_, value) if is_length(value) => **value = count(),
                _ => {}
            });
            let mut left = 0;
            visit(&code, &mut |e| left += is_length(e) as usize);
            if left != 1 {
                return Err(unlike(self));
            }
        }

        let drops = item.filter(|_| self.program.shapes.needs_drop(value.ty));
        if drops.is_some() && !self.drops_quietly(value.ty) {
            return Err(format!("the items that `{}` makes do something when they go away", self.program.names[maker]));
        }
        let clone = |c: &Self, id: usize| c.program.names[id] == "String.clone" && c.sources.is_standard(c.program.functions[id].code.span);
        let mut done = false;
        let mut whole = true;
        change(&mut code, &mut |e| {
            if is_length(e) {
                *e = length.clone();
            }
            let K::Loop { cond, body, step } = &mut e.k else { return };
            done = true;
            change(body, &mut |e| {
                if let K::Index(array, at) = &e.k && is_whole(array) && matches!(at.k, K::Local(l) if l == counter) {
                    e.k = item.map_or_else(|| value.k.clone(), K::Local);
                }
            });
            let mut rounds = std::mem::take(&mut room);
            rounds.push(std::mem::replace(body, node(K::Void, VOID, span)));
            if let Some(item) = item {
                let mut last = None;
                rounds.iter().for_each(|e| visit(e, &mut |e| if let K::Local(l) = e.k && l == item { last = Some(e as *const E) }));
                let place = || Box::new(node(K::Local(item), value.ty, span));
                rounds.iter_mut().for_each(|e| change(e, &mut |e| {
                    // A copy of what goes away right after it. The place is empty then, so there is nothing left to drop.
                    if let K::Call(Callee::Fn(id), args) = &e.k && clone(self, *id) && matches!(&args[0].k, K::Borrow(text, _) if Some(&**text as *const E) == last) {
                        let l = locals.len();
                        locals.push(Local { name: Name::new("(moved)"), ..locals[item] });
                        let none = node(K::Intrinsic(Intrinsic::Zero, e.ty, Vec::new()), e.ty, span);
                        let moves = vec![node(K::Let(l, Some(place())), VOID, span), node(K::Assign(place(), none.into()), VOID, span)];
                        e.k = K::Seq(moves, node(K::Local(l), e.ty, span).into());
                    }
                    if let K::Return(value) = &e.k && drops.is_some() {
                        whole &= value.as_ref().is_none_or(|value| mentions(value, item) == 0);
                        let leave = std::mem::replace(e, node(K::Void, VOID, span));
                        *e = node(K::Block(vec![node(K::Drop(place()), VOID, span), leave]), NEVER, span);
                    }
                }));
                rounds.insert(0, node(K::Let(item, Some(value.clone().into())), VOID, span));
                rounds.extend(drops.map(|_| node(K::Drop(place()), VOID, span)));
                *body = node(K::Block(rounds), VOID, span).into();
                return;
            }
            rounds.push(add(counter));
            let passes = node(K::If(test.clone().expect("a filter has one").into(), node(K::Block(rounds), VOID, span).into(), node(K::Block(Vec::new()), VOID, span).into()), VOID, span);
            *body = node(K::Block(vec![passes]), VOID, span).into();
            **step = add(place);
            let K::Bin(_, at, _) = &mut cond.k else { unreachable!("found by `round`") };
            at.k = K::Local(place);
            let start = node(K::Let(place, Some(node(K::Int(0), I64, span).into())), VOID, span);
            let whole = std::mem::replace(e, node(K::Void, VOID, span));
            *e = node(K::Block(vec![start, whole]), VOID, span);
        });
        debug_assert!(done, "`round` found the loop");
        if !whole {
            return Err(unlike(self));
        }
        Ok((Function { params: all, ret, locals, code, fails: false, repeats: false }, stops))
    }

    /// Whether nobody notices when values of this type go away.
    fn drops_quietly(&mut self, ty: Ty) -> bool {
        let (mut next, mut seen) = (vec![ty], Set::default());
        while let Some(ty) = next.pop() {
            if !self.program.shapes.needs_drop(ty) || !seen.insert(ty) {
                continue;
            }
            let drop = self.program.shapes.drops.get(&ty).copied();
            if matches!(self.program.types.kind(ty), T::Function(..)) || drop.is_some_and(|id| self.works.of(self.program, self.sources, id) & (LOUD & !facts::CHANGES) != 0) {
                return false;
            }
            next.extend(self.program.shapes.fields.get(&ty).into_iter().flat_map(|fields| fields.iter().map(|(_, field)| *field)));
        }
        true
    }

    /// The function that returns how many items an array has, by going through it.
    fn count(&mut self, array: Ty) -> usize {
        if let Some(id) = self.counts.get(&array) {
            return *id;
        }
        let span = Span::default();
        let this = self.program.types.add(T::Ref(array));
        let local = |name, ty, binding| Local { name: Name::new(name), ty, binding, span };
        let counter = || Box::new(node(K::Local(1), I64, span));
        let whole = node(K::Deref(node(K::Local(THIS), this, span).into()), array, span);
        let test = node(K::Bin(BinOp::Lt, counter(), node(K::Field(whole.into(), 1), I64, span).into()), BOOL, span);
        let step = node(K::OpAssign(BinOp::Add, counter(), node(K::Int(1), I64, span).into()), VOID, span);
        let code = vec![
            node(K::Let(1, Some(node(K::Int(0), I64, span).into())), VOID, span),
            node(K::Loop { cond: test.into(), step: step.into(), body: node(K::Block(Vec::new()), VOID, span).into() }, VOID, span),
            node(K::Return(Some(counter())), NEVER, span),
        ];
        let locals = vec![local("this", this, Binding::Const), local("i", I64, Binding::Let)];
        let id = self.program.functions.len();
        self.program.functions.push(Function { params: vec![THIS], ret: I64, locals, code: node(K::Block(code), NEVER, span), fails: false, repeats: false });
        self.program.names.push("length".into());
        self.works.know(id, 0);
        self.counts.insert(array, id);
        id
    }
}

/// Calls `both` instead of the two functions. The variable of the array stays, and is empty.
fn replace(e: &mut E, both: usize) {
    let span = e.span;
    let (array, later) = match std::mem::replace(&mut e.k, K::Void) {
        K::Call(_, mut args) => {
            let later = args.split_off(1);
            let Some(E { k: K::Borrow(array, _), .. }) = args.pop() else { unreachable!("found by `pair`") };
            (array, later)
        }
        K::Field(array, _) => (array, Vec::new()),
        _ => unreachable!("found by `pair`"),
    };
    let K::Seq(mut made, _) = array.k else { unreachable!("found by `pair`") };
    let Some(E { k: K::Let(_, Some(call)), .. }) = made.first_mut() else { unreachable!("found by `pair`") };
    let empty = node(K::Intrinsic(Intrinsic::Zero, call.ty, Vec::new()), call.ty, span);
    let K::Call(_, mut args) = std::mem::replace(&mut **call, empty).k else { unreachable!("found by `pair`") };
    args.extend(later);
    e.k = K::Seq(made, node(K::Call(Callee::Fn(both), args), e.ty, span).into());
}

/// What a maker does with each item.
struct Made<'e> {
    counter: L,
    length: &'e E,
    test: Option<&'e E>,
    value: &'e E,
}

fn made(kind: Maker, function: &Function) -> Option<Made<'_>> {
    let Round { counter, length, body } = round(&function.code)?;
    let (test, value) = match (kind, &alone(body).k) {
        (Maker::Map, K::Assign(_, value)) => (None, &**value),
        (Maker::Filter, K::If(test, push, _)) => {
            let K::Call(_, args) = &alone(push).k else { return None };
            // For texts it is a copy, of which only the text is wanted.
            let item = args.get(1)?;
            let item = if let K::Call(_, args) = &item.k && let K::Borrow(text, _) = &args.first()?.k { text } else { item };
            (Some(&**test), item)
        }
        _ => return None,
    };
    let mut known = true;
    for part in [test, Some(value)].into_iter().flatten() {
        visit(part, &mut |e| known &= !matches!(e.k, K::Let(..)) && !matches!(e.k, K::Local(l) if l != counter && !function.params.contains(&l)));
    }
    (known && function.params.len() == 2).then_some(Made { counter, length, test, value })
}

/// The only statement of a block.
fn alone(mut e: &E) -> &E {
    while let K::Block(code) = &e.k && let [only] = &code[..] {
        e = only;
    }
    e
}

/// The only loop, if that goes through `this` from the first item to the last.
fn round(code: &E) -> Option<Round<'_>> {
    let (mut found, mut loops) = (None, 0);
    visit(code, &mut |e| {
        loops += matches!(e.k, K::Loop { .. }) as usize;
        let K::Block(code) = &e.k else { return };
        for two in code.windows(2) {
            if let [E { k: K::Let(first, Some(start)), .. }, E { k: K::Loop { cond, step, body }, .. }] = two
                && let (K::Int(0), K::Bin(BinOp::Lt, at, length), K::OpAssign(BinOp::Add, counter, by)) = (&start.k, &cond.k, &step.k)
                && let (K::Local(at), K::Local(counter), K::Int(1)) = (&at.k, &counter.k, &by.k)
                && at == counter && at == first && is_length(length)
            {
                found = Some(Round { counter: *counter, length, body });
            }
        }
    });
    found.filter(|_| loops == 1)
}

fn is_this(e: &E) -> bool {
    matches!(e.k, K::Local(THIS)) || matches!(&e.k, K::Borrow(whole, false) if is_whole(whole))
}

fn is_whole(e: &E) -> bool {
    matches!(&e.k, K::Deref(this) if matches!(this.k, K::Local(THIS)))
}

fn is_length(e: &E) -> bool {
    matches!(&e.k, K::Field(whole, 1) if is_whole(whole))
}

/// Whether nobody could notice when this is worked out, unless a variable changes.
fn is_quiet(e: &E) -> bool {
    let mut quiet = match &e.k {
        K::Int(_) | K::Float(_) | K::Bool(_) | K::Str(_) | K::Null | K::Void | K::Local(_) | K::Table(_) | K::Closure(_) | K::Field(..) | K::Deref(_) | K::Borrow(..) | K::Cast(_) | K::Un(..) | K::Choice(..) => true,
        K::Bin(op, ..) => !matches!(op, BinOp::Div | BinOp::Rem),
        _ => false,
    };
    e.each(&mut |child| quiet &= is_quiet(child));
    quiet
}

fn visit<'e>(e: &'e E, look: &mut dyn FnMut(&'e E)) {
    look(e);
    e.each(&mut |child| visit(child, look));
}

/// Changes the parts of `e` before `e` itself.
fn change(e: &mut E, how: &mut dyn FnMut(&mut E)) {
    e.each_mut(&mut |child| change(child, how));
    how(e);
}

fn mentions(e: &E, l: L) -> usize {
    let mut count = 0;
    visit(e, &mut |e| count += matches!(e.k, K::Local(other) if other == l) as usize);
    count
}
