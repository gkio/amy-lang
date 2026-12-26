//! What a function can do besides returning a value. Flix has it in its types; here it is worked out from the finished
//! code, and nobody has to write it down. Whoever wants to run functions in another order, or less often, asks this first.
//!
//! It errs on the safe side: what it does not know counts as `UNKNOWN`. Running out of memory is left out, as nearly
//! everything can.
use crate::{Program, MEMORY};
use amy_ast::intern::{Map, Set};
use amy_ast::BinOp;
use amy_common::source::Sources;
use amy_hir::types::{Ty, T};
use amy_hir::{Callee, Intrinsic, E, K, L, SPECIAL_NAMES};

pub(super) type Facts = u16;

/// Changes something that its caller can see: what a parameter lends it, or a variable around it.
pub(super) const CHANGES: Facts = 1;
/// Reads, writes or waits for something outside of the program, or that other threads can change.
pub(super) const OUTSIDE: Facts = 2;
pub(super) const THROWS: Facts = 4;
/// Can end the program, as with a wrong index.
pub(super) const PANICS: Facts = 8;
/// Nothing here says that it comes to an end.
pub(super) const ENDLESS: Facts = 16;
/// Runs what cannot be seen here: a function that is kept, one of C, or `unsafe` code.
pub(super) const UNKNOWN: Facts = 32;
pub(super) const ALLOCATES: Facts = 64;
/// Writes through raw pointers. The core of the library only does so to what is new, or was given to it to be changed.
const RAW: Facts = 128;

/// All that makes a difference if a function runs at another time.
pub(super) const LOUD: Facts = CHANGES | OUTSIDE | THROWS | PANICS | ENDLESS | UNKNOWN;

const WORDS: [(Facts, &str); 6] = [
    (UNKNOWN, "runs code that cannot be looked into"),
    (OUTSIDE, "prints, waits, or uses something outside of the program"),
    (CHANGES, "changes a variable"),
    (THROWS, "can fail"),
    (PANICS, "can end the program, as with an index or a division"),
    (ENDLESS, "may run forever"),
];

/// The worst of it, in words.
pub(super) fn in_words(facts: Facts) -> &'static str {
    WORDS.iter().find(|(fact, _)| facts & fact != 0).map_or("only computes", |(_, words)| words)
}

/// What the core of the library uses for numbers and memory, and nobody notices. The secrets of the hashes are made once.
pub(super) const INWARD: [&str; 32] = [
    "aligned_alloc", "amy_addOverflows", "amy_canSleep", "amy_checks", "amy_depot", "amy_escaped", "amy_giveBack", "amy_hasGrown", "amy_hasPages", "amy_highHalf", "amy_load",
    "amy_mulOverflows", "amy_mulOverflowsUnsigned", "amy_onMac", "amy_onX86", "amy_pointer", "amy_powersOfTen", "amy_replace", "amy_secrets", "amy_setShelves",
    "amy_shares", "amy_shelves", "amy_sleeping", "amy_sleepWhile", "amy_store", "amy_subOverflows", "amy_swap", "amy_wake", "getentropy",
    "mmap", "sched_yield", "strtod",
];

/// Remembers what it found out about each function.
#[derive(Default)]
pub(super) struct Works {
    known: Map<usize, Facts>,
}

struct Node {
    facts: Facts,
    /// The functions it calls, and whether it lets them change something that is not its own.
    calls: Vec<(usize, bool)>,
    written: bool,
    open: bool,
}

impl Works {
    pub(super) fn know(&mut self, id: usize, facts: Facts) {
        self.known.insert(id, facts);
    }

    pub(super) fn of(&mut self, program: &Program, sources: &Sources, id: usize) -> Facts {
        if let Some(known) = self.known.get(&id) {
            return *known;
        }
        let (mut nodes, mut order) = (Map::default(), Vec::new());
        self.visit(program, sources, id, &mut nodes, &mut order);
        // What is called comes first, so more than one round is only needed for functions that call each other.
        let mut settled = false;
        while !settled {
            settled = true;
            for id in &order {
                let facts = nodes[id].calls.iter().fold(nodes[id].facts, |facts, (called, gives)| {
                    let theirs = nodes.get(called).map_or_else(|| self.known[called], |node: &Node| node.facts);
                    // Whether an error leaves this function as well, it says itself.
                    facts | theirs & !(THROWS | if *gives { 0 } else { CHANGES })
                });
                let changes = facts & RAW != 0 && program.functions[*id].params.iter().any(|l| matches!(program.types.kind(program.functions[*id].locals[*l].ty), T::Mut(_)));
                let facts = facts | if changes { CHANGES } else { 0 };
                settled &= facts == nodes[id].facts;
                nodes.get_mut(id).expect("in the list").facts = facts;
            }
        }
        self.known.extend(nodes.iter().map(|(id, node)| (*id, node.facts)));
        self.known[&id]
    }

    /// What happens when a value of this type goes away.
    pub(super) fn of_drop(&mut self, program: &Program, sources: &Sources, ty: Ty) -> Facts {
        let mut look = Look { program, node: Node { facts: 0, calls: Vec::new(), written: false, open: false }, trusted: false, inside: Vec::new() };
        look.drop(ty);
        // What such a function changes is the value that goes away.
        look.node.calls.iter().fold(look.node.facts, |facts, (id, _)| facts | self.of(program, sources, *id) & !CHANGES)
    }

    fn visit(&self, program: &Program, sources: &Sources, id: usize, nodes: &mut Map<usize, Node>, order: &mut Vec<usize>) {
        let node = Look::at(program, sources, id);
        let calls: Vec<usize> = node.calls.iter().map(|(called, _)| *called).collect();
        nodes.insert(id, node);
        for called in calls.into_iter().filter(|called| !self.known.contains_key(called)) {
            match nodes.get(&called) {
                None => self.visit(program, sources, called, nodes, order),
                // The library only calls itself as often as a number has digits, or a type has parts.
                Some(node) if node.open && (node.written || nodes[&id].written) => nodes.get_mut(&id).expect("just added").facts |= ENDLESS,
                Some(_) => {}
            }
        }
        nodes.get_mut(&id).expect("added above").open = false;
        order.push(id);
    }
}

/// What the code of one function says by itself.
struct Look<'p> {
    program: &'p Program,
    node: Node,
    /// Whether it is in one of the files whose raw pointers are to be trusted.
    trusted: bool,
    /// The arrays and counters of the loops around this place that go through the whole array.
    inside: Vec<(&'p E, L)>,
}

impl<'p> Look<'p> {
    fn at(program: &'p Program, sources: &Sources, id: usize) -> Node {
        let function = &program.functions[id];
        let span = function.code.span;
        let standard = sources.is_standard(span);
        let trusted = standard && ["std/core.amy", "std/json.amy"].iter().any(|path| sources.position(span).path == *path);
        let facts = if function.fails { THROWS } else { 0 };
        let mut look = Look { program, node: Node { facts, calls: Vec::new(), written: !standard, open: true }, trusted, inside: Vec::new() };
        look.look(&function.code);
        look.node
    }

    fn note(&mut self, facts: Facts) {
        self.node.facts |= facts;
    }

    fn raw(&mut self) {
        self.note(if self.trusted { RAW } else { UNKNOWN });
    }

    fn look(&mut self, e: &'p E) {
        let types = &self.program.types;
        match &e.k {
            K::Block(code) => {
                for (i, e) in code.iter().enumerate() {
                    match &e.k {
                        K::Loop { cond, step, body } => self.look_at_loop(i.checked_sub(1).map(|before| &code[before]), cond, step, body),
                        _ => self.look(e),
                    }
                }
                return;
            }
            K::Loop { cond, step, body } => return self.look_at_loop(None, cond, step, body),
            K::Index(array, _) if matches!(types.kind(array.ty), T::Ptr(_)) => {
                if !self.trusted {
                    self.note(UNKNOWN);
                }
            }
            K::Index(array, at) => {
                if !self.inside.iter().any(|(whole, l)| matches!(at.k, K::Local(at) if at == *l) && same(whole, array)) {
                    self.note(PANICS);
                }
            }
            K::Bin(BinOp::Div | BinOp::Rem, a, b) | K::OpAssign(BinOp::Div | BinOp::Rem, a, b) => {
                let never_zero = matches!(b.k, K::Int(n) if n != 0) || matches!(b.k, K::Intrinsic(Intrinsic::Size, ..));
                if !types.is_float(a.ty) && !never_zero {
                    self.note(PANICS);
                }
                if let K::OpAssign(..) = e.k {
                    self.write(a);
                }
            }
            K::Assign(place, _) | K::OpAssign(_, place, _) => self.write(place),
            K::Replace(place, _) => {
                self.write(place);
                self.drop(place.ty);
            }
            K::Drop(place) => self.drop(place.ty),
            K::Again if self.node.written => self.note(ENDLESS),
            K::Keep(..) => self.note(ALLOCATES),
            K::Choice(i, _) if self.program.shapes.is_boxed(e.ty, *i) => self.note(ALLOCATES),
            // Such as what is called when a thread ends.
            K::Code(..) if self.trusted => self.raw(),
            K::Code(..) | K::ForC(..) | K::Call(Callee::Kept | Callee::Pending { .. }, _) => self.note(UNKNOWN),
            K::Call(Callee::Fn(id), args) => {
                let ends = [self.program.panic, self.program.outside, self.program.report];
                if ends.contains(id) {
                    self.note(PANICS);
                } else if self.program.names[*id] != "stopNow" || !self.trusted {
                    let gives = args.iter().any(|arg| self.gives(arg));
                    self.node.calls.push((*id, gives));
                }
            }
            K::Call(Callee::Extern(id), _) => {
                let external = &self.program.externs[*id];
                let name = external.name.text();
                match name {
                    _ if external.pure || SPECIAL_NAMES.contains(&name) => {}
                    "malloc" | "calloc" | "realloc" | "aligned_alloc" => self.note(ALLOCATES),
                    _ if MEMORY.contains(&name) || external.module == 0 && INWARD.contains(&name) => self.raw(),
                    _ if self.node.written || matches!(name, "amy_call" | "amy_tell" | "amy_park") => self.note(UNKNOWN),
                    _ => self.note(OUTSIDE),
                }
            }
            _ => {}
        }
        e.each(&mut |child| self.look(child));
    }

    /// A loop ends if it counts to something that does not move. `before` is the statement in front of it.
    fn look_at_loop(&mut self, before: Option<&'p E>, cond: &'p E, step: &'p E, body: &'p E) {
        let mut test = cond;
        while let K::If(first, _, no) = &test.k && let K::Bool(false) = no.k {
            test = first;
        }
        let counted = match (&test.k, &step.k) {
            (K::Bin(BinOp::Lt, at, end), K::OpAssign(BinOp::Add, counter, by)) | (K::Bin(BinOp::Gt | BinOp::Ge, at, end), K::OpAssign(BinOp::Sub, counter, by)) => match (&at.k, &counter.k, &by.k) {
                (K::Local(at), K::Local(counter), K::Int(1..)) if at == counter => Some((*at, &**end)),
                _ => None,
            },
            _ => None,
        };
        let counted = counted.filter(|(l, end)| {
            let (mut changed, mut used) = (Set::default(), Set::default());
            touched(&self.program.types, body, &mut changed, &mut Set::default());
            let plain = only_reads(end);
            touched(&self.program.types, end, &mut Set::default(), &mut used);
            plain && !changed.contains(l) && used.is_disjoint(&changed)
        });
        if counted.is_none() && self.node.written {
            self.note(ENDLESS);
        }
        self.look(cond);
        self.look(step);
        let through = counted.and_then(|(l, end)| match (&end.k, before.map(|before| &before.k)) {
            (K::Field(array, 1), Some(K::Let(first, Some(value)))) if *first == l && matches!(value.k, K::Int(0..)) && self.program.types.is_slice(array.ty) => Some((&**array, l)),
            _ => None,
        });
        let depth = self.inside.len();
        self.inside.extend(through);
        self.look(body);
        self.inside.truncate(depth);
    }

    /// Something in `place` changes. That is nobody else's business if it is in a variable of this function.
    fn write(&mut self, mut place: &E) {
        loop {
            place = match &place.k {
                K::Local(_) => return,
                K::Field(whole, _) | K::Member(whole, _) => whole,
                K::Index(array, _) if matches!(self.program.types.kind(array.ty), T::Ptr(_)) => return self.raw(),
                K::Index(array, _) => array,
                K::Deref(borrow) if let K::Borrow(place, _) = &borrow.k => place,
                _ => return self.note(CHANGES),
            }
        }
    }

    /// Whether whoever gets this argument can change something with it that is not in a variable of this function.
    fn gives(&self, arg: &E) -> bool {
        fn is_own(mut place: &E) -> bool {
            loop {
                place = match &place.k {
                    K::Local(_) => return true,
                    K::Field(whole, _) | K::Member(whole, _) => whole,
                    K::Deref(borrow) if let K::Borrow(place, _) = &borrow.k => place,
                    _ => return false,
                }
            }
        }
        match (self.program.types.kind(arg.ty), &arg.k) {
            (_, K::Closure(parts)) => parts.iter().any(|part| self.gives(part)),
            (T::Mut(_), K::Borrow(place, _)) if let K::Closure(_) = place.k => self.gives(place),
            (T::Mut(_), K::Borrow(place, _)) => !is_own(place),
            (T::Ref(_), _) => false,
            _ => self.program.types.borrows(arg.ty),
        }
    }

    /// A value of this type goes away, and all that is in it.
    fn drop(&mut self, ty: Ty) {
        let (mut next, mut seen) = (vec![ty], Set::default());
        while let Some(ty) = next.pop() {
            if !self.program.shapes.needs_drop(ty) || !seen.insert(ty) {
                continue;
            }
            // Nobody knows what a kept function took with it.
            if let T::Function(..) = self.program.types.kind(ty) {
                self.note(UNKNOWN);
            }
            self.node.calls.extend(self.program.shapes.drops.get(&ty).map(|id| (*id, false)));
            next.extend(self.program.shapes.fields.get(&ty).into_iter().flat_map(|fields| fields.iter().map(|(_, field)| *field)));
        }
    }
}

/// Whether it is made of variables and numbers, so that it stays the same as long as they do.
fn only_reads(e: &E) -> bool {
    let mut plain = matches!(e.k, K::Int(_) | K::Local(_) | K::Field(..) | K::Deref(_) | K::Cast(_) | K::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul, ..));
    e.each(&mut |child| plain &= only_reads(child));
    plain
}

/// Whether two places are the same part of the same variable.
fn same(a: &E, b: &E) -> bool {
    match (&a.k, &b.k) {
        (K::Local(a), K::Local(b)) => a == b,
        (K::Field(a, i), K::Field(b, j)) | (K::Member(a, i), K::Member(b, j)) => i == j && same(a, b),
        (K::Deref(a), K::Deref(b)) => same(a, b),
        _ => false,
    }
}

/// Adds the variables that `e` changes something in, or lets others change, and all that it uses.
pub(super) fn touched(types: &amy_hir::types::Types, e: &E, changed: &mut Set<L>, used: &mut Set<L>) {
    fn root(mut place: &E) -> Option<L> {
        loop {
            place = match &place.k {
                K::Local(l) => return Some(*l),
                K::Field(whole, _) | K::Member(whole, _) | K::Index(whole, _) | K::Deref(whole) | K::Borrow(whole, _) => whole,
                _ => return None,
            }
        }
    }
    match &e.k {
        K::Local(l) => {
            used.insert(*l);
            if let T::Mut(_) = types.kind(e.ty) {
                changed.insert(*l);
            }
        }
        K::Deref(borrow) if let K::Local(l) = borrow.k => {
            used.insert(l);
            return;
        }
        K::Assign(place, _) | K::OpAssign(_, place, _) | K::Replace(place, _) | K::Drop(place) | K::Borrow(place, true) => changed.extend(root(place)),
        K::Let(l, _) => {
            changed.insert(*l);
        }
        _ => {}
    }
    e.each(&mut |child| touched(types, child, changed, used));
}
