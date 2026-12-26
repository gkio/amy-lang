//! Loops without jumps. LLVM works on several items at once only if it may read each of them in any case, and for `xs[i]` in
//! `if (on[i]) sum += xs[i]` it cannot know that. So it takes one item at a time, with a jump that a processor cannot foresee.
//! Here each round reads such items first, and the condition only chooses what is added.
//!
//! Every such read looks right before it whether the item is there. If it is not, the ordinary version of the loop goes on from this
//! round, before the round did anything. LLVM leaves these checks out, since the limits were compared before the loop.

use crate::{root, uses, Counted, Gen};
use amy_ast::BinOp;
use amy_ast::intern::Map;
use amy_checker::layout::scalar;
use amy_hir::{E, K, L};
use amy_hir::types::{STR, T, U8, VOID};

/// How many bytes a round may read and work out although it needs them only sometimes: two numbers of 64 bits and one step with them. If
/// the condition never holds, a jump that the processor foresees would be faster than more of that.
const MOST_IN_VAIN: u64 = 24;

/// The body of a loop that only adds up whole numbers.
#[derive(Default)]
pub struct Flat<'a> {
    /// Whether it takes long to compare or multiply several integers of 64 bits at once.
    basic: bool,
    /// The items that a round asks for only sometimes, each once.
    pub early: Vec<&'a E>,
    /// The items that every round reads anyway.
    always: Vec<&'a E>,
    /// See `MOST_IN_VAIN`.
    in_vain: u64,
    /// The sums, and how often they are mentioned for that.
    totals: Map<L, usize>,
}

/// Whether two items are of the same array and at the same place, as far as that is easy to tell.
fn is_same(a: &E, b: &E) -> bool {
    match (&a.k, &b.k) {
        (K::Local(a), K::Local(b)) => a == b,
        (K::Field(a, i), K::Field(b, j)) => i == j && is_same(a, b),
        (K::Deref(a), K::Deref(b)) => is_same(a, b),
        (K::Index(a, i), K::Index(b, j)) => is_same(a, b) && is_same(i, j),
        _ => false,
    }
}

impl<'a> Counted<'a> {
    /// What the loop adds up, if each round can do so without a jump, and could not before because of an item that it only reads
    /// sometimes. `basic` stands for x86-64 without SSE4: comparing two integers of 64 bits takes it many steps, and LLVM thinks
    /// that it is cheap.
    pub fn flat(&self, basic: bool) -> Option<Flat<'a>> {
        let mut flat = Flat { basic, ..Flat::default() };
        let is_flat = self.is_flat(self.body, false, &mut flat)
            && flat.early.iter().any(|e| !flat.always.iter().any(|known| is_same(known, e)))
            && flat.in_vain <= MOST_IN_VAIN
            && !flat.totals.is_empty()
            // Whoever looks at a sum meanwhile needs one round after the other.
            && flat.totals.iter().all(|(l, mentions)| uses(self.body, *l) == *mentions);
        is_flat.then_some(flat)
    }

    /// Whether `e` can run without a jump, and changes nothing but variables. `seldom` says whether it runs only in some rounds.
    /// `Gen::without_jumps` has to know all that this lets through.
    fn is_flat(&self, e: &'a E, seldom: bool, flat: &mut Flat<'a>) -> bool {
        let is_whole = |e: &E| matches!(self.types.kind(e.ty), T::Int { .. });
        let is_plain = |e: &E| matches!(self.types.kind(e.ty), T::Int { .. } | T::Float(_) | T::Bool | T::Enum(_));
        let in_vain = |e: &E| if seldom { scalar(self.types, e.ty).map_or(0, |(size, _)| size) } else { 0 };
        match &e.k {
            K::Int(_) | K::Float(_) | K::Bool(_) | K::Void => true,
            K::Local(_) | K::Field(..) | K::Deref(_) => is_plain(e) && self.is_near(e),
            K::Index(array, index) => {
                let stays = self.is_near(array) && root(array).is_some_and(|l| !self.touched.contains(&l));
                if !is_plain(e) || !self.types.is_slice(array.ty) || array.ty == STR || !stays || !matches!(index.k, K::Local(l) if l == self.counter) {
                    return false;
                }
                if !seldom {
                    flat.always.push(e);
                } else if !flat.early.iter().any(|known| is_same(known, e)) {
                    flat.in_vain += in_vain(e);
                    flat.early.push(e);
                }
                true
            }
            K::Un(_, a) => {
                flat.in_vain += in_vain(e);
                self.is_flat(a, seldom, flat)
            }
            K::Bin(op, a, b) => {
                flat.in_vain += in_vain(b);
                let simple = match op {
                    // More than a shift takes several steps for each item, or a jump if the divisor can be zero.
                    BinOp::Div | BinOp::Rem => self.types.is_float(b.ty) || matches!(b.k, K::Int(n) if n > 0 && n & (n - 1) == 0),
                    BinOp::Shl | BinOp::Shr => matches!(b.k, K::Int(_)),
                    BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor => true,
                    _ => !(flat.basic && matches!(self.types.kind(b.ty), T::Int { bits: 64, .. })),
                };
                simple && self.is_flat(a, seldom, flat) && self.is_flat(b, seldom, flat)
            }
            K::Cast(a) => {
                flat.in_vain += in_vain(e);
                (!self.types.is_float(a.ty) || self.types.is_float(e.ty)) && self.is_flat(a, seldom, flat)
            }
            K::Let(_, Some(value)) => is_plain(value) && self.is_flat(value, seldom, flat),
            // Fractions have to be added up in order, so for those there is nothing to gain.
            K::OpAssign(BinOp::Add | BinOp::Sub, place, value) if let K::Local(l) = place.k => {
                *flat.totals.entry(l).or_default() += 1;
                is_whole(place) && self.is_flat(value, seldom, flat)
            }
            K::If(cond, then, other) => (e.ty == VOID || is_plain(e)) && self.is_flat(cond, seldom, flat) && self.is_flat(then, true, flat) && self.is_flat(other, true, flat),
            K::Block(code) => code.iter().all(|e| self.is_flat(e, seldom, flat)),
            K::Seq(code, value) => code.iter().all(|e| self.is_flat(e, seldom, flat)) && self.is_flat(value, seldom, flat),
            _ => false,
        }
    }

    /// Whether a place is a variable or a part of what one borrows, so that it is there in any case. Texts are left out, since it takes
    /// a jump to find out where a short one is.
    fn is_near(&self, place: &E) -> bool {
        match &place.k {
            K::Local(_) => true,
            K::Field(base, _) => base.ty != STR && self.is_near(base),
            K::Deref(base) => matches!(self.types.kind(base.ty), T::Ref(_) | T::Mut(_)) && self.is_near(base),
            _ => false,
        }
    }
}

impl Gen<'_> {
    /// Goes on at `slow` unless all items are there that the rounds from `first` to before `last` read ahead.
    pub fn check_items(&mut self, flat: &Flat, slow: &str, first: &str, last: &str) {
        self.code.slow = Some(slow.into());
        let negative = self.op(format_args!("icmp slt i64 {first}, 0"));
        self.slow_if(&negative);
        for e in &flat.early {
            let K::Index(array, _) = &e.k else { unreachable!("only items are read ahead") };
            let address = self.address(array);
            let (_, length) = self.items_at(array, &address);
            // Unsigned as in the check of each round, or LLVM would not see that this one says the same.
            let outside = self.op(format_args!("icmp ugt i64 {last}, {length}"));
            self.slow_if(&outside);
        }
        self.code.slow = None;
    }

    /// Generates the body of a loop without jumps. The loop goes on at `slow` if one of the items is not there.
    pub fn flat_body(&mut self, body: &E, flat: &Flat, slow: &str) {
        self.code.slow = Some(slow.into());
        let read: Vec<_> = flat.early.iter().map(|e| (*e, self.value(e))).collect();
        self.code.slow = None;
        self.without_jumps(body, "true", &read);
    }

    /// Generates `e` so that all of it runs, but changes something only if `mask` holds. Whatever is only read sometimes is in `read`.
    fn without_jumps(&mut self, e: &E, mask: &str, read: &[(&E, String)]) -> String {
        self.from(e.span, |g| match &e.k {
            K::Int(_) | K::Float(_) | K::Bool(_) | K::Void | K::Local(_) | K::Field(..) | K::Deref(_) => g.value(e),
            K::Index(..) => match read.iter().find(|(known, _)| is_same(known, e)) {
                Some((_, value)) => value.clone(),
                None => {
                    assert!(mask == "true", "an item behind a condition was not read ahead");
                    g.value(e)
                }
            },
            K::Un(op, a) => {
                let value = g.without_jumps(a, mask, read);
                g.unary(*op, a.ty, &value)
            }
            K::Bin(op, a, b) => {
                let (x, y) = (g.without_jumps(a, mask, read), g.without_jumps(b, mask, read));
                g.binary(*op, &x, &y, b, e.span)
            }
            K::Cast(a) => {
                let value = g.without_jumps(a, mask, read);
                g.cast(&value, a.ty, e.ty)
            }
            K::Let(l, Some(value)) => {
                let (ty, place, value) = (value.ty, g.local(*l), g.without_jumps(value, mask, read));
                g.store(ty, &value, &place, "")
            }
            K::OpAssign(BinOp::Add, place, _) if let Some(small) = g.small(place).map(str::to_string) => {
                let count = g.op(format_args!("load i8, ptr {small}"));
                let one = g.op(format_args!("zext i1 {mask} to i8"));
                let count = g.op(format_args!("add i8 {count}, {one}"));
                g.store(U8, &count, &small, "")
            }
            K::OpAssign(op @ (BinOp::Add | BinOp::Sub), place, value) => {
                let (ty, address, more) = (g.ll(place.ty), g.address(place), g.without_jumps(value, mask, read));
                let more = g.choose(mask, ty, &more, "0");
                let sum = g.op(format_args!("load {ty}, ptr {address}"));
                let sum = g.binary(*op, &sum, &more, value, e.span);
                g.store(place.ty, &sum, &address, "")
            }
            K::If(cond, then, other) => {
                let cond = g.without_jumps(cond, mask, read);
                let not = g.op(format_args!("xor i1 {cond}, true"));
                let (yes, no) = (g.choose(mask, "i1", &cond, "false"), g.choose(mask, "i1", &not, "false"));
                let (a, b) = (g.without_jumps(then, &yes, read), g.without_jumps(other, &no, read));
                if e.ty == VOID { String::new() } else { g.choose(&cond, g.ll(e.ty), &a, &b) }
            }
            K::Block(code) => {
                code.iter().for_each(|e| drop(g.without_jumps(e, mask, read)));
                String::new()
            }
            K::Seq(code, value) => {
                code.iter().for_each(|e| drop(g.without_jumps(e, mask, read)));
                g.without_jumps(value, mask, read)
            }
            _ => unreachable!("`is_flat` lets nothing else through"),
        })
    }

    fn choose(&mut self, cond: &str, ty: &str, a: &str, b: &str) -> String {
        if cond == "true" { a.to_string() } else { self.op(format_args!("select i1 {cond}, {ty} {a}, {ty} {b}")) }
    }
}
