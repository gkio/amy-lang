//! Puts `const xs = [a, b, c]` next to the other variables if nobody takes the array over or changes its length, as Go and
//! HotSpot do with what never leaves a function. It becomes an array of a fixed length, `T[3]`, so it needs no memory of its
//! own, and LLVM can keep the items in registers.
//!
//! If all items are constants and stay what they are, not even that is needed: the array is a table in the program, like that of a
//! `const` outside of functions, however long it is.
//!
//! This happens after the ownership check, when the code says who takes a value over and where it is dropped. Only who generates code
//! needs it: `amy tla` is about the arrays that are written.
use crate::{layout, node, Program};
use amy_ast::intern::{Map, Name};
use amy_hir::types::{Ty, Types, ARRAY, I64, STR, T};
use amy_hir::{Callee, Function, E, K, L};
use std::sync::Arc;

/// How many bytes of such arrays one function has at most, since a stack is not endless.
const MOST: u64 = 1024;

/// What a function does with one of its variables.
#[derive(Clone, Copy, Default, PartialEq)]
struct Uses {
    /// Looks at it, or changes one of its items.
    looks: usize,
    drops: usize,
    /// How many of these looks may change an item, or a part of one.
    changes: usize,
    /// Everything else: moves it, lends it to be changed, or gives it another value.
    others: usize,
}

pub fn place(program: &mut Program) -> usize {
    let mut placed = 0;
    let changing = changing(program);
    for main in [false, true] {
        for i in 0..if main { program.mains.len() } else { program.functions.len() } {
            let functions = if main { &mut program.mains } else { &mut program.functions };
            let empty = Function { params: Vec::new(), ret: I64, locals: Vec::new(), code: node(K::Void, I64, Default::default()), fails: false, repeats: false };
            let mut function = std::mem::replace(&mut functions[i], empty);
            let uses = uses(&program.types, &function, &changing);
            placed += Placer { program, found: Map::default(), tables: Map::default(), left: MOST }.function(&mut function, &uses);
            if main { program.mains[i] = function } else { program.functions[i] = function }
        }
    }
    placed
}

struct Placer<'p> {
    program: &'p mut Program,
    /// The variables that change, the type they get and the number of items.
    found: Map<L, (Ty, usize)>,
    /// Those that are a table, how many items they have, and what stands for them.
    tables: Map<L, (usize, E)>,
    left: u64,
}

impl Placer<'_> {
    fn function(mut self, function: &mut Function, uses: &Map<L, Uses>) -> usize {
        self.find(&function.code, uses);
        if !self.found.is_empty() || !self.tables.is_empty() {
            for (l, (ty, _)) in &self.found {
                function.locals[*l].ty = *ty;
            }
            self.rewrite(&mut function.code);
        }
        self.found.len() + self.tables.len()
    }

    fn find(&mut self, e: &E, uses: &Map<L, Uses>) {
        match &e.k {
            // A temporary value, as in `f([a, b])`.
            K::Block(code) | K::Seq(code, _) => {
                for (i, start) in code.iter().enumerate() {
                    if let K::Let(l, Some(made)) = &start.k && let Some(length) = self.filled(*l, made, &code[i + 1..]) && uses[l].others == length {
                        self.place(*l, *l, made, &code[i + 1..][..length], uses);
                    }
                }
            }
            K::Let(l, Some(value)) if uses.get(l).is_some_and(|uses| uses.others == 0) => {
                if let K::Seq(code, moved) = &value.k
                    && let K::Local(from) = moved.k
                    && let [E { k: K::Let(made, Some(start)), .. }, pushes @ ..] = &code[..]
                    && *made == from
                    && let Some(length) = self.filled(from, start, pushes)
                    && uses[&from] == (Uses { others: length + 1, ..Uses::default() })
                {
                    self.place(*l, from, start, &pushes[..length], uses);
                }
            }
            _ => {}
        }
        e.each(&mut |part| self.find(part, uses));
    }

    /// Finds a place for `l`, which begins as what is pushed to `from`.
    fn place(&mut self, l: L, from: L, start: &E, pushes: &[E], uses: &Map<L, Uses>) {
        let (array, length) = (start.ty, pushes.len());
        if uses[&l].changes == 0 && let Some(items) = self.constants(from, pushes) {
            self.program.tables.push(node(K::Items(items), array, start.span));
            let borrow = self.program.types.add(T::Ref(array));
            let table = node(K::Table(self.program.tables.len() - 1), borrow, start.span);
            self.tables.insert(l, (length, node(K::Deref(table.into()), array, start.span)));
            return;
        }
        let T::Struct(ARRAY, args) = self.program.types.kind(array) else { unreachable!("made by `withRoom`") };
        let item = args[0];
        let size = layout::size(&self.program.types, &self.program.shapes, item) * length as u64;
        if size <= self.left {
            self.left -= size;
            let ty = self.program.types.add(T::Fixed(item, length as u64));
            self.program.shapes.fields.entry(ty).or_insert_with(|| Arc::new([(Name::new("(member)"), item)]));
            self.program.shapes.settle(ty, &self.program.types);
            self.found.insert(l, (ty, length));
        }
    }

    /// What is pushed to `l`, if all of it can be in a table.
    fn constants(&self, l: L, pushes: &[E]) -> Option<Vec<E>> {
        pushes.iter().map(|push| self.constant(self.pushed(l, push)?)).collect()
    }

    /// `e` as a part of a table, if it is a constant. A struct that does something when it goes away is none, since a table stays.
    fn constant(&self, e: &E) -> Option<E> {
        let k = match &e.k {
            K::Int(_) | K::Float(_) | K::Bool(_) | K::Null => e.k.clone(),
            K::Str(_) if e.ty == STR => e.k.clone(),
            K::Choice(i, value) => K::Choice(*i, self.constant(value)?.into()),
            K::Struct(fields) if !self.program.shapes.drops.contains_key(&e.ty) => {
                K::Struct(fields.iter().map(|(i, value)| Some((*i, self.constant(value)?))).collect::<Option<_>>()?)
            }
            K::Seq(code, moved)
                if let K::Local(from) = moved.k
                    && let [E { k: K::Let(made, Some(start)), .. }, pushes @ ..] = &code[..]
                    && *made == from
                    && self.filled(from, start, pushes) == Some(pushes.len()) =>
            {
                K::Items(self.constants(from, pushes)?)
            }
            _ => return None,
        };
        Some(node(k, e.ty, e.span))
    }

    /// The number of items if `l` starts as `[a, b]`: a new array, and then one `push` after the other. If an item could leave
    /// the function, the array would be dropped there.
    fn filled(&self, l: L, start: &E, code: &[E]) -> Option<usize> {
        self.call(start, "Array.withRoom")?;
        let length = code.iter().take_while(|push| self.pushed(l, push).is_some()).count();
        let unseen = |push| {
            let mut uses = Map::default();
            count(self.pushed(l, push).expect("counted above"), &[], &mut uses);
            !uses.contains_key(&l)
        };
        (length > 0 && code[..length].iter().all(unseen)).then_some(length)
    }

    /// What this pushes to `l`, if it does nothing else.
    fn pushed<'e>(&self, l: L, e: &'e E) -> Option<&'e E> {
        let [E { k: K::Borrow(to, true), .. }, item] = self.call(e, "Array.push")? else { return None };
        matches!(to.k, K::Local(to) if to == l).then_some(item)
    }

    fn call<'e>(&self, e: &'e E, name: &str) -> Option<&'e [E]> {
        match &e.k {
            K::Call(Callee::Fn(id), args) if self.program.names[*id] == name => Some(args),
            _ => None,
        }
    }

    fn rewrite(&mut self, e: &mut E) {
        match &mut e.k {
            K::Block(code) | K::Seq(code, _) => {
                let mut i = 0;
                while i < code.len() {
                    i += 1;
                    if let K::Let(l, Some(value)) = &code[i - 1].k && !matches!(value.k, K::Seq(..)) && let Some((length, _)) = self.tables.get(l) {
                        code.drain(i - 1..i + length);
                        i -= 1;
                        continue;
                    }
                    if let K::Let(l, Some(value)) = &code[i - 1].k && !matches!(value.k, K::Seq(..)) && let Some((ty, length)) = self.found.get(l) {
                        let items = K::Items(code.drain(i..i + length).map(item).collect());
                        let K::Let(_, Some(value)) = &mut code[i - 1].k else { unreachable!("looked at above") };
                        (value.k, value.ty) = (items, *ty);
                    }
                }
            }
            K::Let(l, Some(value)) if let Some((ty, _)) = self.found.get(l) && matches!(value.k, K::Seq(..)) => {
                let K::Seq(code, _) = std::mem::replace(&mut value.k, K::Void) else { unreachable!("looked at above") };
                (value.k, value.ty) = (K::Items(code.into_iter().skip(1).map(item).collect()), *ty);
            }
            K::Let(l, Some(_)) if self.tables.contains_key(l) => {
                e.k = K::Block(Vec::new());
                return;
            }
            K::Drop(place) if let K::Local(l) = place.k && self.tables.contains_key(&l) => {
                e.k = K::Block(Vec::new());
                return;
            }
            K::Local(l) if let Some((_, table)) = self.tables.get(l) => {
                e.k = table.k.clone();
                return;
            }
            K::Drop(place) if let K::Local(l) = place.k && let Some((ty, _)) = self.found.get(&l) => {
                place.ty = *ty;
                if !self.program.shapes.needs_drop(*ty) {
                    e.k = K::Block(Vec::new());
                }
                return;
            }
            K::Local(l) if let Some((ty, length)) = self.found.get(l) => {
                // As everywhere else, a borrow of it stands in for one of an array.
                let (array, span) = (e.ty, e.span);
                let types = &mut self.program.types;
                let borrow = node(K::Borrow(node(K::Local(*l), *ty, span).into(), false), types.add(T::Ref(*ty)), span);
                let view = K::View(borrow.into(), node(K::Int(*length as i128), I64, span).into());
                e.k = K::Deref(node(view, types.add(T::Ref(array)), span).into());
                return;
            }
            _ => {}
        }
        e.each_mut(&mut |part| self.rewrite(part));
    }
}

/// What a `push` adds.
fn item(push: E) -> E {
    let K::Call(_, mut args) = push.k else { unreachable!("found by `pushed`") };
    args.pop().expect("an array and an item")
}

/// The arrow functions that change something around them, other than what they have as `mut`: only an address allows that.
fn changing(program: &Program) -> Vec<Ty> {
    let mut found = Vec::new();
    loop {
        let before = found.len();
        for function in &program.functions {
            // The last parameter is what the function uses from around it.
            let Some(own) = function.params.last().map(|l| function.locals[*l].ty) else { continue };
            if let T::Ref(own) = program.types.kind(own)
                && matches!(program.types.kind(*own), T::Closure(..))
                && !found.contains(own)
                && names(&program.types, function).iter().any(|(l, from)| {
                    matches!(&from.k, K::Field(of, _) if of.ty == *own) && uses(&program.types, function, &found).get(l).is_some_and(|uses| uses.changes > 0)
                })
            {
                found.push(*own);
            }
        }
        // One of these can be in another one.
        if found.len() == before {
            return found;
        }
    }
}

fn uses(types: &Types, function: &Function, changing: &[Ty]) -> Map<L, Uses> {
    let mut uses = Map::default();
    count(&function.code, changing, &mut uses);
    let names = names(types, function);
    // What changes through a borrow or an address changes for the variable that it comes from too.
    let mut again = true;
    while again {
        again = false;
        for (l, from) in &names {
            if uses.get(l).is_some_and(|uses| uses.changes > 0) {
                again |= change_all(from, &mut uses);
            }
        }
    }
    uses
}

/// The variables that are another name for something, and what they come from.
fn names<'f>(types: &Types, function: &'f Function) -> Vec<(L, &'f E)> {
    fn collect<'f>(e: &'f E, is_name: &dyn Fn(L) -> bool, names: &mut Vec<(L, &'f E)>) {
        match &e.k {
            K::Let(l, Some(from)) if is_name(*l) => names.push((*l, from)),
            K::Assign(place, from) if let K::Local(l) = place.k && is_name(l) => names.push((l, from)),
            _ => {}
        }
        e.each(&mut |part| collect(part, is_name, names));
    }
    let mut names = Vec::new();
    collect(&function.code, &|l| types.borrows(function.locals[l].ty) || matches!(types.kind(function.locals[l].ty), T::Ptr(_)), &mut names);
    names
}

fn count(e: &E, changing: &[Ty], uses: &mut Map<L, Uses>) {
    if let K::Local(l) = e.k {
        uses.entry(l).or_default().others += 1;
    }
    e.each(&mut |part| count(part, changing, uses));
    match &e.k {
        K::Closure(parts) if changing.contains(&e.ty) => parts.iter().for_each(|part| _ = change_all(part, uses)),
        K::Assign(place, _) | K::Replace(place, _) | K::OpAssign(_, place, _) | K::Borrow(place, true) | K::Drop(place) | K::Free(place) => change(place, uses),
        // Whoever has an address can write there.
        K::Intrinsic(_, _, places) => places.iter().for_each(|place| change(place, uses)),
        // The address of the items.
        K::Field(array, 0) if matches!(value(array).k, K::Local(_)) => change(e, uses),
        _ => {}
    }
    let (place, drops) = match &e.k {
        K::Borrow(place, false) | K::Field(place, _) | K::Index(place, _) => (place, false),
        K::Drop(place) => (place, true),
        _ => return,
    };
    if let K::Local(l) = value(place).k {
        let uses = uses.entry(l).or_default();
        uses.others -= 1;
        if drops { uses.drops += 1 } else { uses.looks += 1 }
    }
}

/// Remembers that what is in `place` may change, if that is a part of a variable.
fn change(place: &E, uses: &mut Map<L, Uses>) {
    let mut whole = value(place);
    while let K::Field(of, _) | K::Index(of, _) | K::Member(of, _) | K::Deref(of) | K::Borrow(of, _) = &whole.k {
        whole = value(of);
        if let K::Local(l) = whole.k {
            uses.entry(l).or_default().changes += 1;
        }
    }
    // Something that a function found in what it was given.
    if let K::Call(_, given) = &whole.k {
        given.iter().for_each(|part| _ = change_all(part, uses));
    }
}

/// The same for all variables in `e`. Returns whether that was unknown for one.
fn change_all(e: &E, uses: &mut Map<L, Uses>) -> bool {
    let mut new = false;
    if let K::Local(l) = e.k {
        let changes = &mut uses.entry(l).or_default().changes;
        new = *changes == 0;
        *changes += 1;
    }
    e.each(&mut |part| new |= change_all(part, uses));
    new
}

/// `e` without the statements in front of it.
fn value(mut e: &E) -> &E {
    while let K::Seq(_, value) = &e.k {
        e = value;
    }
    e
}
