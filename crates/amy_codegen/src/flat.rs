//! Loops without jumps. LLVM works on several items at once only if it may read each of them in any case, and for `xs[i]` in
//! `if (on[i]) sum += xs[i]` it cannot know that. So it takes one item at a time, with a jump that a processor cannot foresee. Once
//! it is known that all rounds stay inside of `xs`, the item can be read first, and the condition only chooses what is added.

use crate::{root, uses, Counted, Gen};
use amy_ast::BinOp;
use amy_ast::intern::{Map, Set};
use amy_checker::layout::scalar;
use amy_hir::{E, K, L};
use amy_hir::types::{BOOL, NEVER, STR, T, VOID};

/// How many bytes a round may read and work out although it needs them only sometimes: two numbers of 64 bits and one step with them. If
/// the condition never holds, a jump that the processor foresees would be faster than more of that.
const MOST_IN_VAIN: u64 = 24;

/// What the body of a loop does that can run without a jump.
#[derive(Default)]
pub struct Flat<'a> {
    /// Whether it takes long to compare or multiply several integers of 64 bits at once.
    basic: bool,
    /// The array and the index of items that a round needs only sometimes, and reads in any case.
    pub early: Vec<(&'a E, &'a E)>,
    /// See `MOST_IN_VAIN`.
    in_vain: u64,
    /// Whether it writes an item in every round.
    pub writes: bool,
    /// The arrays whose item every round reads anyway.
    always: Vec<&'a E>,
    /// The variables of a single round.
    own: Set<L>,
    /// What the loop adds up or finds the largest of, and how often it is mentioned for that.
    totals: Map<L, usize>,
}

/// `if (cond && value > most) most = value`, and the same for the smallest.
struct Extreme<'a> {
    cond: Option<&'a E>,
    value: &'a E,
    most: &'a E,
    largest: bool,
}

/// Whether two places are the same, as far as that is easy to tell.
fn is_same(a: &E, b: &E) -> bool {
    match (&a.k, &b.k) {
        (K::Local(a), K::Local(b)) => a == b,
        (K::Int(a), K::Int(b)) => a == b,
        (K::Field(a, i), K::Field(b, j)) => i == j && is_same(a, b),
        (K::Deref(a), K::Deref(b)) => is_same(a, b),
        (K::Index(a, i), K::Index(b, j)) => is_same(a, b) && is_same(i, j),
        _ => false,
    }
}

fn is_empty(e: &E) -> bool {
    match &e.k {
        K::Void => true,
        K::Block(code) => code.iter().all(is_empty),
        _ => false,
    }
}

fn extreme(e: &E) -> Option<Extreme<'_>> {
    let K::If(cond, then, other) = &e.k else { return None };
    let mut then = &**then;
    while let K::Block(code) = &then.k
        && let [only] = &code[..]
    {
        then = only;
    }
    let K::Assign(most, value) = &then.k else { return None };
    let (cond, test) = match &cond.k {
        K::If(first, last, no) if matches!(no.k, K::Bool(false)) => (Some(&**first), &**last),
        _ => (None, &**cond),
    };
    let K::Bin(op, a, b) = &test.k else { return None };
    let more = match op {
        BinOp::Gt | BinOp::Ge => true,
        BinOp::Lt | BinOp::Le => false,
        _ => return None,
    };
    if !matches!(most.k, K::Local(_)) || !is_empty(other) {
        return None;
    }
    // The one in the test is read first, so an index that is outside is reported there.
    let (value, largest) = if is_same(a, value) && is_same(b, most) { (a, more) } else if is_same(a, most) && is_same(b, value) { (b, !more) } else { return None };
    Some(Extreme { cond, value, most, largest })
}

impl<'a> Counted<'a> {
    /// What the loop does, if each round can run without a jump, LLVM can then handle several at once, and it could not before,
    /// because of items that are only read sometimes. This has to be right: such an item is read although the program
    /// did not ask for it. So nothing in the loop may leave it early, call anything, or change where an array is.
    /// `basic` stands for x86-64 without SSE4: comparing two integers of 64 bits takes it many steps, and LLVM thinks that it is cheap.
    pub fn flat(&self, basic: bool) -> Option<Flat<'a>> {
        let mut flat = Flat { basic, ..Flat::default() };
        let is_flat = self.is_flat(self.body, &mut false, &mut flat)
            && !flat.early.is_empty()
            && flat.in_vain <= MOST_IN_VAIN
            && (flat.writes || !flat.totals.is_empty())
            // Whoever looks at a total meanwhile needs one round after the other.
            && flat.totals.iter().all(|(l, mentions)| uses(self.body, *l) == *mentions);
        is_flat.then_some(flat)
    }

    /// Whether `e` can run without a jump. `seldom` says whether it runs only in some rounds, and then whether the rest does.
    fn is_flat(&self, e: &'a E, seldom: &mut bool, flat: &mut Flat<'a>) -> bool {
        let basic = flat.basic;
        let is_whole = |e: &E| matches!(self.types.kind(e.ty), T::Int { .. });
        let is_slow = |e: &E| basic && matches!(self.types.kind(e.ty), T::Int { bits: 64, .. });
        let size = |e: &E| scalar(self.types, e.ty).map_or(0, |(size, _)| size);
        let is_plain = |e: &E| matches!(self.types.kind(e.ty), T::Int { .. } | T::Float(_) | T::Bool | T::Enum(_));
        if let Some(Extreme { cond, value, most, .. }) = extreme(e)
            && is_whole(value)
        {
            let K::Local(l) = most.k else { unreachable!("it is a variable") };
            *flat.totals.entry(l).or_default() += 2;
            return !is_slow(value) && cond.is_none_or(|cond| self.is_flat(cond, seldom, flat)) && self.is_flat(value, &mut (*seldom || cond.is_some()), flat);
        }
        match &e.k {
            K::Int(_) | K::Float(_) | K::Bool(_) | K::Void => true,
            K::Local(_) => is_plain(e),
            K::Field(..) | K::Deref(_) => is_plain(e) && self.is_near(e),
            K::Index(array, index) => {
                if !is_plain(e) || !self.stays(array) {
                    return false;
                }
                if !matches!(index.k, K::Local(l) if l == self.counter) {
                    return !*seldom && matches!(index.k, K::Int(_));
                }
                if !flat.always.iter().any(|known| is_same(known, array)) {
                    if !*seldom {
                        flat.always.push(array);
                        return true;
                    }
                    if !flat.early.iter().any(|(known, _)| is_same(known, array)) {
                        flat.in_vain += size(e);
                    }
                    flat.early.push((array, index));
                }
                true
            }
            K::Un(_, a) => {
                flat.in_vain += if *seldom { size(e) } else { 0 };
                self.is_flat(a, seldom, flat)
            }
            K::Bin(op, a, b) => {
                flat.in_vain += if *seldom { size(b) } else { 0 };
                let simple = match op {
                    // More than a shift takes several steps for each item, or a jump if the divisor can be zero.
                    BinOp::Div | BinOp::Rem => self.types.is_float(b.ty) || matches!(b.k, K::Int(n) if n > 0 && n & (n - 1) == 0),
                    BinOp::Shl | BinOp::Shr => matches!(b.k, K::Int(_)),
                    BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor => true,
                    _ => !is_slow(b),
                };
                simple && self.is_flat(a, seldom, flat) && self.is_flat(b, seldom, flat)
            }
            K::Cast(a) => {
                flat.in_vain += if *seldom { size(e) } else { 0 };
                !(self.types.is_float(a.ty) && !self.types.is_float(e.ty)) && self.is_flat(a, seldom, flat)
            }
            K::Let(l, Some(value)) => {
                flat.own.insert(*l);
                is_plain(value) && self.is_flat(value, seldom, flat)
            }
            K::Assign(place, value) | K::OpAssign(_, place, value) if let K::Local(l) = place.k => {
                // Fractions have to be added up in order, so for those there is nothing to gain.
                let adds = matches!(e.k, K::OpAssign(BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor, ..)) && is_whole(place);
                let is_own = flat.own.contains(&l) && matches!(e.k, K::Assign(..) | K::OpAssign(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::And | BinOp::Or | BinOp::Xor, ..));
                if !is_own {
                    *flat.totals.entry(l).or_default() += 1;
                }
                (is_own || adds) && is_plain(place) && self.is_flat(value, seldom, flat)
            }
            K::Assign(place, value) if let K::Index(array, index) = &place.k => {
                flat.writes = true;
                let direct = self.types.is_slice(array.ty) && self.is_near(array) && is_plain(place);
                !*seldom && direct && matches!(index.k, K::Local(l) if l == self.counter) && self.is_flat(value, seldom, flat)
            }
            K::If(cond, then, other) => {
                if !(e.ty == VOID || e.ty == NEVER || is_plain(e)) || !self.is_flat(cond, seldom, flat) {
                    return false;
                }
                let is_flat = self.is_flat(then, &mut true, flat) && self.is_flat(other, &mut true, flat);
                *seldom |= has_continue(then) || has_continue(other);
                is_flat
            }
            K::Block(code) => code.iter().all(|e| self.is_flat(e, seldom, flat)),
            K::Seq(code, value) => code.iter().all(|e| self.is_flat(e, seldom, flat)) && self.is_flat(value, seldom, flat),
            K::Continue => {
                *seldom = true;
                true
            }
            _ => false,
        }
    }

    /// Whether a place can be read in any case: it is a variable, or a part of what one borrows.
    fn is_near(&self, place: &E) -> bool {
        match &place.k {
            K::Local(_) => true,
            K::Field(base, _) => base.ty != STR && self.is_near(base),
            K::Deref(base) => matches!(self.types.kind(base.ty), T::Ref(_) | T::Mut(_)) && self.is_near(base),
            _ => false,
        }
    }

    /// Whether an array is where it was before the loop in all rounds, and none of them writes to it. Texts are left out, since
    /// it takes a jump to find out where a short one is.
    fn stays(&self, array: &E) -> bool {
        fn visit(counted: &Counted, e: &E) -> bool {
            match &e.k {
                K::Local(l) => !counted.touched.contains(l),
                K::Field(base, _) => base.ty != STR && visit(counted, base),
                K::Deref(base) => matches!(counted.types.kind(base.ty), T::Ref(_) | T::Mut(_)) && visit(counted, base),
                K::Index(array, index) => counted.types.is_slice(array.ty) && visit(counted, array) && visit(counted, index),
                K::Int(_) => true,
                _ => false,
            }
        }
        array.ty != STR && self.types.is_slice(array.ty) && self.is_steady(array) && root(array).is_some() && visit(self, array)
    }
}

fn has_continue(e: &E) -> bool {
    let mut found = matches!(e.k, K::Continue);
    e.each(&mut |child| found |= has_continue(child));
    found
}

impl Gen<'_> {
    /// Chooses between two values, or takes the first one if there is nothing to choose.
    fn choose(&mut self, cond: &str, ty: &str, a: &str, b: &str) -> String {
        if cond == "true" { a.to_string() } else { self.op(format_args!("select i1 {cond}, {ty} {a}, {ty} {b}")) }
    }

    /// Changes a variable in a loop without jumps, if `mask` holds: `op` is what it does with the old value.
    pub fn change(&mut self, op: Option<BinOp>, place: &E, value: &E, mask: &str) {
        let (ty, address, operand) = (self.ll(place.ty), self.address(place), self.value(value));
        // Adding nothing is what LLVM knows best.
        let nothing = match op {
            _ if self.p.types.is_float(place.ty) || place.ty == BOOL => None,
            Some(BinOp::Add | BinOp::Sub | BinOp::Or | BinOp::Xor) => Some("0"),
            Some(BinOp::And) => Some("-1"),
            _ => None,
        };
        let old = self.op(format_args!("load {ty}, ptr {address}"));
        let new = match (op, nothing) {
            (Some(op), Some(nothing)) => {
                let operand = self.choose(mask, ty, &operand, nothing);
                self.binary(op, &old, &operand, value, value.span)
            }
            (Some(op), None) => {
                let new = self.binary(op, &old, &operand, value, value.span);
                self.choose(mask, ty, &new, &old)
            }
            (None, _) => self.choose(mask, ty, &operand, &old),
        };
        self.store(place.ty, &new, &address, "");
    }

    /// Generates both sides of a condition in a loop without jumps, and chooses one of the values.
    pub fn flat_if(&mut self, e: &E, before: &str) -> String {
        if let Some(Extreme { cond, value, most, largest }) = extreme(e)
            && let T::Int { signed, .. } = *self.p.types.kind(value.ty)
        {
            let mask = match cond {
                Some(cond) => {
                    let cond = self.value(cond);
                    self.choose(before, "i1", &cond, "false")
                }
                None => before.to_string(),
            };
            let (ty, address, value_now) = (self.ll(value.ty), self.address(most), self.value(value));
            let (least, greatest) = self.p.types.int_range(value.ty);
            let value_now = self.choose(&mask, ty, &value_now, &(if largest { least } else { greatest }).to_string());
            let old = self.op(format_args!("load {ty}, ptr {address}"));
            let test = format!("{}{}", if signed { "s" } else { "u" }, if largest { "gt" } else { "lt" });
            let better = self.op(format_args!("icmp {test} {ty} {value_now}, {old}"));
            let new = self.choose(&better, ty, &value_now, &old);
            self.store(value.ty, &new, &address, "");
            return String::new();
        }
        let K::If(cond, then, other) = &e.k else { unreachable!("only for conditions") };
        let cond = self.value(cond);
        let yes = self.choose(before, "i1", &cond, "false");
        let not = self.op(format_args!("xor i1 {cond}, true"));
        let no = self.choose(before, "i1", &not, "false");
        let mut sides = [(then, yes), (other, no)].map(|(side, mask)| {
            self.code.mask = Some(mask);
            let value = self.value(side);
            (value, self.code.mask.take().expect("it stays until the round is over"))
        });
        let mask = if !has_continue(e) { before.to_string() } else { self.op(format_args!("or i1 {}, {}", sides[0].1, sides[1].1)) };
        self.code.mask = Some(mask);
        if e.ty == VOID || e.ty == NEVER {
            return String::new();
        }
        // A side that goes on with the next round has no value.
        let [a, b] = [0, 1].map(|i| if sides[i].0.is_empty() { "poison".to_string() } else { std::mem::take(&mut sides[i].0) });
        let ty = self.ll(e.ty);
        self.choose(&cond, ty, &a, &b)
    }
}
