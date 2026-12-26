//! Makes machine code of the functions that `read.rs` reads, in one go and as fast as it can, for programs that run once.
//!
//! A value lives in a register from where it is made to its last use, unless a call or a shortage of registers sends it
//! to the frame. What another block uses is always in the frame as well, so that every block starts with empty registers.
use super::cpu::{self, ARGUMENTS, CALLEE, FRAME, Machine, OUTGOING, POOL, R, RESULTS, TEMPORARY};
use super::read::{Argument, Binary, Callee, FromC, Function, Instruction, Life, List, Operand, Role, Scalar, Symbol, Test, Type};

const NONE: u32 = u32::MAX;
/// How many numbers of registers there are.
const REGISTERS: usize = 32;

/// Where a value is. Both can be true, and then they are the same.
#[derive(Clone, Copy)]
struct Place {
    register: Option<R>,
    slot: Option<i32>,
}

/// Something that goes into a register before a call or a return.
type Move = (Source, R);

#[derive(Clone, Copy)]
enum Source {
    /// A register, and what to add to it.
    Register(R, i32),
    /// Anything that is in no register.
    Other(Operand),
}

/// Where a part of an argument or of a result is.
#[derive(Clone, Copy)]
enum Way {
    Register(R),
    /// A register for floats.
    Float(R),
    /// How far from the first argument on the stack, and how many bytes.
    Stack(u32, u32),
}

/// How much of what there is for arguments the first of them have taken.
#[derive(Default)]
struct Taken {
    numbers: u32,
    floats: u32,
    stack: u32,
    /// How many arguments these were.
    count: u32,
    /// Whether the last one is on the stack.
    on_stack: bool,
}

impl Taken {
    /// The way of the next part of what a C function gets, which has at least `fixed` arguments if it takes any number.
    fn next(&mut self, ty: Scalar, role: Role, fixed: Option<u32>) -> Way {
        const FLOATS: u32 = 8;
        let extra = !cpu::VARIADIC_IN_REGISTERS && fixed.is_some_and(|fixed| self.count >= fixed);
        // Only Apple does not give each of them eight bytes.
        let size = if cpu::PACKED && !extra || ty.is_float() { ty.size() } else { 8 };
        let (taken, all) = if ty.is_float() { (&mut self.floats, FLOATS) } else { (&mut self.numbers, ARGUMENTS.len() as u32) };
        match role {
            Role::Result(register) => return Way::Register(register),
            Role::First(parts) => {
                self.count += 1;
                self.on_stack = extra || *taken + parts > all;
                if self.on_stack && !extra {
                    // Nothing that comes later gets what is left.
                    *taken = all;
                }
                if self.on_stack && (extra || !cpu::PACKED) {
                    self.stack = self.stack.next_multiple_of(8);
                }
            }
            Role::Other => {}
        }
        if self.on_stack {
            let at = self.stack.next_multiple_of(size);
            self.stack = at + size;
            return Way::Stack(at, size);
        }
        *taken += 1;
        if ty.is_float() { Way::Float(*taken as R - 1) } else { Way::Register(ARGUMENTS[*taken as usize - 1]) }
    }
}

/// Where the parts of a result are. Only for C, floats have registers of their own.
fn returned(parts: &[Scalar], c: bool) -> impl Iterator<Item = Way> + '_ {
    let (mut numbers, mut floats) = (RESULTS.into_iter(), 0..);
    parts.iter().map(move |part| match part.is_float() && c {
        true => Way::Float(floats.next().expect("there are enough")),
        false => Way::Register(numbers.next().expect("a value has no more parts")),
    })
}

/// What is known about the function being translated. One is used for all, since most functions are short.
pub struct Translator {
    places: Vec<Place>,
    /// Which value a register has.
    holds: [u32; REGISTERS],
    /// The registers that the current instruction uses, a bit for each.
    pinned: u32,
    /// Those of them whose value is not needed afterwards.
    ending: Vec<u32>,
    /// Where the memory of the function is in the frame.
    memory: Vec<i32>,
    /// Places for values that are free again, and how much of the frame is used.
    free: Vec<i32>,
    used: u32,
    /// The number of the current instruction, and its block.
    now: u32,
    block: u32,
    /// Which of the instructions that join ways belong to a block: the first, and how many.
    joins: Vec<(u32, u32)>,
    /// The last comparison, if the next instruction asks for it.
    compared: Option<(u32, Test)>,
    /// Where blocks start, and the jumps to them.
    labels: Vec<usize>,
    jumps: Vec<(usize, u32)>,
    /// Jumps from a block to another that first need to set what joins there.
    edges: Vec<(usize, u32, u32)>,
    moves: Vec<Move>,
    /// The ways of the arguments of a call.
    ways: Vec<Way>,
    /// Where calls return to that a failure can come from, and the numbers of their places in the source.
    pub calls: Vec<(u32, u32)>,
    copies: Vec<(Operand, u32)>,
}

impl Default for Translator {
    fn default() -> Translator {
        Translator {
            places: Vec::new(),
            holds: [NONE; REGISTERS],
            pinned: 0,
            ending: Vec::new(),
            memory: Vec::new(),
            free: Vec::new(),
            used: 0,
            now: 0,
            block: 0,
            joins: Vec::new(),
            compared: None,
            labels: Vec::new(),
            jumps: Vec::new(),
            edges: Vec::new(),
            moves: Vec::new(),
            ways: Vec::new(),
            copies: Vec::new(),
            calls: Vec::new(),
        }
    }
}

/// Whether numbers of this type need all of a register.
fn is_wide(scalar: Scalar) -> bool {
    scalar.size() == 8
}

/// A constant as instructions have it, if it is small enough.
fn small(operand: Operand, wide: bool) -> Option<i32> {
    match operand {
        Operand::Constant(n) if wide => i32::try_from(n as i64).ok(),
        Operand::Constant(n) => Some(n as u32 as i32),
        _ => None,
    }
}

impl Translator {
    /// Adds the code of a function. Says what it cannot translate.
    pub fn function(&mut self, f: &Function, m: &mut Machine) -> Result<(), &'static str> {
        let on_stack = f.most_arguments > ARGUMENTS.len() || f.variadic && !cpu::VARIADIC_IN_REGISTERS;
        let outgoing = if on_stack { (8 * f.most_arguments as u32).next_multiple_of(16) } else { 0 };
        self.used = Machine::start(outgoing);
        self.places.clear();
        self.places.resize(f.values.len(), Place { register: None, slot: None });
        self.labels.clear();
        self.labels.resize(f.blocks as usize, usize::MAX);
        self.joins.clear();
        self.joins.resize(f.blocks as usize, (0, 0));
        for (number, (block, _)) in f.joins.iter().enumerate() {
            let (first, count) = &mut self.joins[*block as usize];
            if *count == 0 {
                *first = number as u32;
            }
            *count += 1;
        }
        self.memory.clear();
        self.free.clear();
        self.jumps.clear();
        self.edges.clear();
        self.forget();
        for (size, align) in &f.slots {
            let at = self.room(*size, *align);
            self.memory.push(at);
        }
        m.enter();
        // As LLVM does it for `PROBES`.
        let memory: u32 = f.slots.iter().map(|(size, _)| size).sum();
        (1..=memory / 4096).for_each(|page| m.touch(page));
        if let Some(FromC { parameters, .. }) = &f.from_c {
            self.take_from_c(m, parameters);
        }
        for id in if f.from_c.is_some() { 0..0 } else { 0..f.parameters } {
            if !f.values[id as usize].is_used() {
                continue;
            }
            let at = self.room(8, 8);
            self.places[id as usize].slot = Some(at);
            match ARGUMENTS.get(id as usize) {
                Some(register) => m.store(*register, FRAME, at, 8),
                None => {
                    let (base, first) = cpu::INCOMING;
                    m.load(TEMPORARY, base, first + 8 * (id as i32 - ARGUMENTS.len() as i32), 8);
                    m.store(TEMPORARY, FRAME, at, 8);
                }
            }
        }
        for id in 0..if f.from_c.is_some() { 0 } else { f.parameters.min(ARGUMENTS.len() as u32) } {
            let register = ARGUMENTS[id as usize];
            if f.values[id as usize].is_used() && POOL.contains(&register) {
                self.holds[register as usize] = id;
                self.places[id as usize].register = Some(register);
            }
        }
        for (number, instruction) in f.instructions.iter().enumerate() {
            self.now = number as u32;
            self.instruction(f, m, instruction)?;
            self.pinned = 0;
            while let Some(id) = self.ending.pop() {
                self.end(f, id);
            }
        }
        for at in 0..self.edges.len() {
            let (jump, from, to) = self.edges[at];
            self.forget();
            m.aim(jump, m.code.len());
            self.join(f, m, from, to);
            let jump = m.jump();
            self.jumps.push((jump, to));
        }
        for (jump, block) in &self.jumps {
            m.aim(*jump, self.labels[*block as usize]);
        }
        // Two instructions make room for less than this on ARM.
        if self.used + outgoing >= 1 << 24 {
            return Err("too much memory in a function");
        }
        m.end(self.used, outgoing);
        Ok(())
    }

    /// Saves what C passed. It leaves anything in the bits that a small number does not have.
    fn take_from_c(&mut self, m: &mut Machine, parameters: &[(Scalar, Role)]) {
        let mut taken = Taken::default();
        for (id, (scalar, role)) in parameters.iter().enumerate() {
            let at = self.room(8, 8);
            self.places[id].slot = Some(at);
            match taken.next(*scalar, *role, None) {
                Way::Float(register) => m.float_to_bits(TEMPORARY, register, is_wide(*scalar)),
                Way::Register(register) => m.cut(TEMPORARY, register, scalar.bits()),
                Way::Stack(above, _) => {
                    let (base, first) = cpu::INCOMING;
                    m.load(TEMPORARY, base, first + above as i32, scalar.size());
                }
            }
            m.store(TEMPORARY, FRAME, at, 8);
        }
    }

    // ---- registers and places in the frame ----

    fn room(&mut self, size: u32, align: u32) -> i32 {
        let (at, used) = Machine::room(self.used, size, align);
        self.used = used;
        at
    }

    /// Lets no register have a value.
    fn forget(&mut self) {
        for register in POOL {
            let id = std::mem::replace(&mut self.holds[register as usize], NONE);
            if let Some(place) = self.places.get_mut(id as usize) {
                place.register = None;
            }
        }
    }

    /// Frees what a value has that nothing needs any more.
    fn end(&mut self, f: &Function, id: u32) {
        let place = &mut self.places[id as usize];
        if let Some(register) = place.register.take() {
            self.holds[register as usize] = NONE;
        }
        if !f.values[id as usize].crosses && let Some(slot) = place.slot.take() {
            self.free.push(slot);
        }
    }

    /// Notes that the current instruction uses a value, maybe for the last time.
    fn touch(&mut self, f: &Function, id: u32) {
        let Life { last, crosses, .. } = f.values[id as usize];
        if last == self.now && !crosses {
            self.ending.push(id);
        }
    }

    /// The slot of a value that other blocks use. It never belongs to another, since blocks can run in any order.
    fn lasting_slot(&mut self, id: u32) -> i32 {
        if let Some(slot) = self.places[id as usize].slot {
            return slot;
        }
        let slot = self.room(8, 8);
        self.places[id as usize].slot = Some(slot);
        slot
    }

    /// A slot that is needed only in this block.
    fn passing_slot(&mut self) -> i32 {
        self.free.pop().unwrap_or_else(|| self.room(8, 8))
    }

    /// Makes sure that a value is in the frame.
    fn save(&mut self, m: &mut Machine, id: u32) {
        if let Place { register: Some(register), slot: None } = self.places[id as usize] {
            let slot = self.passing_slot();
            self.places[id as usize].slot = Some(slot);
            m.store(register, FRAME, slot, 8);
        }
    }

    /// A register that the current instruction does not use.
    fn allocate(&mut self, m: &mut Machine) -> R {
        let usable = |register: &&R| self.pinned & 1 << **register == 0;
        let free = POOL.iter().filter(usable).find(|register| self.holds[**register as usize] == NONE);
        let register = *free.unwrap_or_else(|| {
            // One that is in the frame anyway, or else the one that was made first.
            let of = |register: &&R| self.holds[**register as usize];
            let saved = |register: &&R| self.places[of(register) as usize].slot.is_some();
            let cheapest = POOL.iter().filter(usable).min_by_key(|register| (!saved(register), of(register)));
            cheapest.expect("an instruction does not need all registers")
        });
        let id = self.holds[register as usize];
        if id != NONE {
            self.save(m, id);
            self.places[id as usize].register = None;
            self.holds[register as usize] = NONE;
        }
        self.pinned |= 1 << register;
        register
    }

    fn unpin(&mut self, register: R) {
        self.pinned &= !(1 << register);
    }

    /// A register for a new value.
    fn define(&mut self, m: &mut Machine, id: u32) -> R {
        let register = self.allocate(m);
        self.claim(register, id);
        register
    }

    fn claim(&mut self, register: R, id: u32) {
        self.holds[register as usize] = id;
        self.places[id as usize].register = Some(register);
    }

    /// Takes note of a value that was just made.
    fn finish(&mut self, f: &Function, m: &mut Machine, id: u32) {
        let life = f.values[id as usize];
        let register = self.places[id as usize].register.expect("it was just made");
        self.unpin(register);
        if life.crosses {
            let slot = self.lasting_slot(id);
            m.store(register, FRAME, slot, 8);
        } else if !life.is_used() {
            self.end(f, id);
        }
    }

    // ---- operands ----

    /// A register with the operand in it. Nothing may change it.
    fn get(&mut self, f: &Function, m: &mut Machine, operand: Operand) -> R {
        if let Operand::Value(id, 0) = operand {
            return self.value(f, m, id);
        }
        let from = if let Operand::Value(id, _) = operand { self.value(f, m, id) } else { TEMPORARY };
        let register = self.allocate(m);
        self.put(m, register, operand, from);
        register
    }

    /// The register of a value.
    fn value(&mut self, f: &Function, m: &mut Machine, id: u32) -> R {
        self.touch(f, id);
        if let Some(register) = self.places[id as usize].register {
            self.pinned |= 1 << register;
            return register;
        }
        let slot = self.places[id as usize].slot.expect("a value is in a register or in the frame");
        let register = self.define(m, id);
        m.load(register, FRAME, slot, 8);
        register
    }

    /// Writes an operand into a register. If it is a value, `from` has it.
    fn put(&mut self, m: &mut Machine, register: R, operand: Operand, from: R) {
        match operand {
            Operand::Constant(n) => m.constant(register, n),
            Operand::Value(_, plus) => m.add(register, from, plus),
            Operand::Slot(slot, plus) => m.add(register, FRAME, self.memory[slot as usize] + plus),
            Operand::Symbol(symbol, plus) => m.address(register, symbol, plus),
        }
    }

    /// The operand in its own register, or else in the temporary one.
    fn quick(&mut self, f: &Function, m: &mut Machine, operand: Operand) -> R {
        match operand {
            Operand::Value(id, plus) => {
                let from = self.value(f, m, id);
                if plus == 0 {
                    return from;
                }
                m.add(TEMPORARY, from, plus);
            }
            _ => self.put(m, TEMPORARY, operand, TEMPORARY),
        }
        TEMPORARY
    }

    /// Memory at an address: a register and what to add to it.
    fn place(&mut self, f: &Function, m: &mut Machine, operand: Operand) -> (R, i32) {
        match operand {
            Operand::Value(id, plus) => (self.value(f, m, id), plus),
            Operand::Slot(slot, plus) => (FRAME, self.memory[slot as usize] + plus),
            _ => (self.get(f, m, operand), 0),
        }
    }

    // ---- instructions ----

    fn instruction(&mut self, f: &Function, m: &mut Machine, instruction: &Instruction) -> Result<(), &'static str> {
        match *instruction {
            Instruction::Label(block) => {
                // Nothing jumps to the first one, and it has the parameters in registers.
                if block > 0 {
                    self.forget();
                }
                self.block = block;
                self.labels[block as usize] = m.code.len();
            }
            Instruction::Load { to, ty, from, ordered } => {
                let (base, at) = if ordered { (self.get(f, m, from), 0) } else { self.place(f, m, from) };
                for (part, (scalar, plus)) in (to..).zip(ty.places()) {
                    let register = self.define(m, part);
                    match ordered {
                        true if scalar.size() == 8 => m.load_ordered(register, base),
                        true => return Err("an atomic load of a small number"),
                        false => m.load(register, base, at + plus, scalar.size()),
                    }
                    self.finish(f, m, part);
                }
            }
            Instruction::Store { ty, values, to, ordered } => {
                let (base, at) = if ordered { (self.get(f, m, to), 0) } else { self.place(f, m, to) };
                for (value, (scalar, plus)) in (values.0..).zip(ty.places()) {
                    let register = self.quick(f, m, f.operands[value as usize]);
                    match ordered {
                        true if scalar.size() == 8 => m.store_ordered(register, base),
                        true => return Err("an atomic store of a small number"),
                        false => m.store(register, base, at + plus, scalar.size()),
                    }
                    if register != base {
                        self.unpin(register);
                    }
                }
            }
            Instruction::Index { to, base, size, index } => {
                let (base, plus) = self.place(f, m, base);
                let index = self.get(f, m, index);
                let register = self.define(m, to);
                m.index(register, base, plus, index, size);
                self.finish(f, m, to);
            }
            Instruction::Binary { op, ty, to, a, b } => {
                self.binary(f, m, (op, ty), to, a, b)?;
                self.finish(f, m, to);
            }
            Instruction::High { to, a, b } => {
                let (a, b) = (self.get(f, m, a), self.get(f, m, b));
                let register = self.define(m, to);
                m.high(register, a, b);
                self.finish(f, m, to);
            }
            Instruction::Compare { test, ty, to, a, b } => {
                self.compare(f, m, test, ty, a, b);
                let asks = match f.instructions[self.now as usize + 1] {
                    Instruction::Branch { condition, .. } | Instruction::Select { condition, .. } => condition,
                    _ => Operand::Constant(0),
                };
                let life = f.values[to as usize];
                if asks == Operand::Value(to, 0) && life.last == self.now + 1 && !life.crosses {
                    self.compared = Some((to, test));
                    return Ok(());
                }
                let register = self.define(m, to);
                m.set(register, test);
                self.finish(f, m, to);
            }
            Instruction::Float { op, ty, to, a, b } => {
                let (a, b) = (self.get(f, m, a), self.get(f, m, b));
                let register = self.define(m, to);
                m.float_binary(op, is_wide(ty), register, a, b);
                self.finish(f, m, to);
            }
            Instruction::CompareFloat { test, ty, to, a, b } => {
                let (a, b) = (self.get(f, m, a), self.get(f, m, b));
                let register = self.define(m, to);
                m.float_compare(test, is_wide(ty), register, a, b);
                self.finish(f, m, to);
            }
            Instruction::Negate { ty, to, a } => {
                let a = self.get(f, m, a);
                let register = self.define(m, to);
                m.negate(register, a, is_wide(ty));
                self.finish(f, m, to);
            }
            Instruction::Extend { from, into, to, a } => {
                if from == Scalar::I1 {
                    return Err("a sign in a single bit");
                }
                let a = self.get(f, m, a);
                let register = self.define(m, to);
                m.extend(register, a, from.size());
                if !is_wide(into) {
                    m.cut(register, register, into.bits());
                }
                self.finish(f, m, to);
            }
            Instruction::Narrow { into, to, a } => {
                let a = self.get(f, m, a);
                let register = self.define(m, to);
                m.cut(register, a, into.bits());
                self.finish(f, m, to);
            }
            Instruction::Convert { from, to, a } => {
                let a = self.get(f, m, a);
                let register = self.define(m, to);
                m.convert(register, a, from == Scalar::F64);
                self.finish(f, m, to);
            }
            Instruction::FromSigned { into, to, a } => {
                let a = self.get(f, m, a);
                let register = self.define(m, to);
                m.widen_signed(register, a, into == Scalar::F64);
                self.finish(f, m, to);
            }
            Instruction::Select { to, condition, yes, no } => {
                let test = self.condition(f, m, condition);
                self.pinned = 0;
                for part in 0..yes.1 {
                    let a = self.get(f, m, f.operands[(yes.0 + part) as usize]);
                    let b = self.get(f, m, f.operands[(no.0 + part) as usize]);
                    let register = self.define(m, to + part);
                    m.select(register, test, a, b);
                    self.finish(f, m, to + part);
                    self.pinned = 0;
                }
            }
            // Those who jump here did it.
            Instruction::Join { .. } => {}
            Instruction::Call { to, ty, callee, arguments, fixed, place } => {
                self.call(f, m, callee, arguments, fixed);
                self.calls.extend(place.map(|place| (m.code.len() as u32, place)));
                self.results(f, m, to, ty, matches!(callee, Callee::Symbol(Symbol::External(_))));
            }
            Instruction::GoOn { callee, arguments: (start, count) } => {
                let arguments = &f.arguments[start as usize..(start + count) as usize];
                if arguments.len() > ARGUMENTS.len() || matches!(callee, Symbol::External(_)) {
                    return Err("a last call that needs the stack");
                }
                self.moves.clear();
                for (argument, register) in arguments.iter().zip(ARGUMENTS) {
                    self.plan(f, argument.operand, register);
                }
                self.make_moves(m);
                m.leave_to(callee);
            }
            Instruction::Frame { to } => {
                let register = self.define(m, to);
                m.copy(register, cpu::INCOMING.0);
                self.finish(f, m, to);
            }
            Instruction::Copy { to, from, size } => {
                let (to, to_at) = self.place(f, m, to);
                let (from, from_at) = self.place(f, m, from);
                let mut at = 0;
                while at < size {
                    let step = [8, 4, 2, 1].into_iter().find(|step| *step <= size - at).expect("one byte is left");
                    m.load(TEMPORARY, from, from_at + at as i32, step);
                    m.store(TEMPORARY, to, to_at + at as i32, step);
                    at += step;
                }
            }
            Instruction::AtomicAdd { to, place, value } | Instruction::AtomicSwap { to, place, value } => {
                let (place, value) = (self.get(f, m, place), self.get(f, m, value));
                let register = self.define(m, to);
                m.atomic(matches!(instruction, Instruction::AtomicAdd { .. }), register, place, value);
                self.finish(f, m, to);
            }
            Instruction::AtomicReplace { to, place, old, new } => {
                let (place, old, new) = (self.get(f, m, place), self.get(f, m, old), self.get(f, m, new));
                let register = self.define(m, to);
                m.atomic_replace(register, place, old, new);
                self.unpin(place);
                self.unpin(new);
                let replaced = self.define(m, to + 1);
                m.set(replaced, Test::Equal);
                self.finish(f, m, to);
                self.finish(f, m, to + 1);
            }
            Instruction::Jump(block) => self.jump(f, m, block),
            Instruction::Branch { condition, yes, no } => {
                if let Operand::Constant(n) = condition {
                    self.jump(f, m, if n != 0 { yes } else { no });
                    return Ok(());
                }
                let test = self.condition(f, m, condition);
                // Most often the way on is the one after "yes".
                if self.is_next(f, yes) && !self.joins(yes) {
                    self.jump_if(m, test.opposite(), no);
                } else {
                    self.jump_if(m, test, yes);
                    self.jump(f, m, no);
                }
            }
            Instruction::Switch { value, cases, other } => {
                let register = self.get(f, m, value);
                for at in (cases.0..cases.0 + cases.1).step_by(2) {
                    let [Operand::Constant(case), Operand::Constant(block)] = f.operands[at as usize..][..2] else { return Err("a switch") };
                    if !i32::try_from(case as i64).is_ok_and(|case| m.compare_constant(true, register, case)) {
                        m.constant(TEMPORARY, case);
                        m.compare(true, register, TEMPORARY);
                    }
                    self.jump_if(m, Test::Equal, block as u32);
                }
                self.jump(f, m, other);
            }
            Instruction::Return((start, count)) => {
                // Without them, all go where the program expects them.
                let c = f.from_c.as_ref().map_or(&[][..], |c| c.result.parts());
                let values = &f.operands[start as usize..(start + count) as usize];
                for ((value, scalar), way) in values.iter().zip(c).zip(returned(c, true)) {
                    if let Way::Float(register) = way {
                        let value = self.quick(f, m, *value);
                        m.bits_to_float(register, value, is_wide(*scalar));
                        self.pinned = 0;
                    }
                }
                self.moves.clear();
                let numbers = values.iter().enumerate().filter(|(part, _)| !c.get(*part).is_some_and(|scalar| scalar.is_float()));
                for ((_, value), register) in numbers.zip(RESULTS) {
                    self.plan(f, *value, register);
                }
                self.make_moves(m);
                if let Some(FromC { signed: true, .. }) = f.from_c {
                    m.extend(RESULTS[0], RESULTS[0], c[0].size());
                }
                m.leave();
            }
            Instruction::Fence => m.fence(),
            Instruction::Unreachable => m.trap(),
        }
        Ok(())
    }

    fn binary(&mut self, f: &Function, m: &mut Machine, (op, ty): (Binary, Scalar), to: u32, a: Operand, b: Operand) -> Result<(), &'static str> {
        let wide = is_wide(ty);
        let either = matches!(op, Binary::Add | Binary::Mul | Binary::And | Binary::Or | Binary::Xor);
        let (a, b) = if either && matches!(a, Operand::Constant(_)) { (b, a) } else { (a, b) };
        let has_sign = matches!(op, Binary::DivSigned | Binary::RemSigned | Binary::ShrSigned) && ty.size() < 4;
        let mut first = self.get(f, m, a);
        if has_sign {
            first = self.signed(m, first, ty);
        }
        if let Some(constant) = small(b, wide).filter(|_| !has_sign || op == Binary::ShrSigned) {
            let register = self.define(m, to);
            if m.binary_constant(op, wide, register, first, constant) {
                if ty.size() < 4 {
                    m.cut(register, register, ty.bits());
                }
                return Ok(());
            }
            // Nothing is in it yet.
            m.constant(TEMPORARY, constant as i64 as u64);
            if matches!(op, Binary::DivSigned | Binary::DivUnsigned | Binary::RemSigned | Binary::RemUnsigned) {
                let second = self.allocate(m);
                m.copy(second, TEMPORARY);
                m.binary(op, wide, register, first, second);
            } else {
                m.binary(op, wide, register, first, TEMPORARY);
            }
        } else {
            let mut second = self.get(f, m, b);
            if has_sign && op != Binary::ShrSigned {
                second = self.signed(m, second, ty);
            }
            let register = self.define(m, to);
            m.binary(op, wide, register, first, second);
        }
        if ty.size() < 4 {
            let register = self.places[to as usize].register.expect("it was just made");
            m.cut(register, register, ty.bits());
        }
        Ok(())
    }

    /// A small number with its sign in all bits.
    fn signed(&mut self, m: &mut Machine, from: R, ty: Scalar) -> R {
        let register = self.allocate(m);
        m.extend(register, from, ty.size());
        register
    }

    fn compare(&mut self, f: &Function, m: &mut Machine, test: Test, ty: Scalar, a: Operand, b: Operand) {
        let has_sign = matches!(test, Test::Less | Test::LessEqual | Test::Greater | Test::GreaterEqual) && ty.size() < 4;
        let mut first = self.get(f, m, a);
        if has_sign {
            first = self.signed(m, first, ty);
        } else if small(b, is_wide(ty)).is_some_and(|b| m.compare_constant(is_wide(ty), first, b)) {
            return;
        }
        let mut second = self.get(f, m, b);
        if has_sign {
            second = self.signed(m, second, ty);
        }
        m.compare(is_wide(ty), first, second);
    }

    /// Finds out whether something is true. Returns what to ask for afterwards.
    fn condition(&mut self, f: &Function, m: &mut Machine, condition: Operand) -> Test {
        if let Some((id, test)) = self.compared.take()
            && condition == Operand::Value(id, 0)
        {
            return test;
        }
        let register = self.get(f, m, condition);
        m.compare_constant(false, register, 0);
        Test::NotEqual
    }

    // ---- calls ----

    /// Notes that something has to be in a register when `make_moves` is done.
    fn plan(&mut self, f: &Function, operand: Operand, to: R) {
        let mut source = Source::Other(operand);
        if let Operand::Value(id, plus) = operand {
            self.touch(f, id);
            if let Some(register) = self.places[id as usize].register {
                source = Source::Register(register, plus);
            }
        }
        self.moves.push((source, to));
    }

    fn make_moves(&mut self, m: &mut Machine) {
        let mut moves = std::mem::take(&mut self.moves);
        // Those from registers first, and among them those whose target is not needed any more.
        let mut left = moves.iter().filter(|(source, _)| matches!(source, Source::Register(..))).count();
        while left > 0 {
            let needed = |to: R| moves.iter().filter(|(source, other)| *other != to && matches!(source, Source::Register(from, _) if *from == to)).count() > 0;
            let next = moves.iter().position(|(source, to)| matches!(source, Source::Register(..)) && !needed(*to));
            if let Some(next) = next {
                let (Source::Register(from, plus), to) = moves.swap_remove(next) else { unreachable!("only those were looked at") };
                m.add(to, from, plus);
                left -= 1;
                continue;
            }
            // They go around in circles, so one of them has to step aside.
            let aside = moves.iter().find_map(|(source, _)| if let Source::Register(from, _) = source { Some(*from) } else { None });
            let aside = aside.expect("some are left");
            m.copy(TEMPORARY, aside);
            for (source, _) in &mut moves {
                if let Source::Register(from, _) = source && *from == aside {
                    *from = TEMPORARY;
                }
            }
        }
        for (source, to) in moves.drain(..) {
            let Source::Other(operand) = source else { unreachable!("those are done") };
            self.fetch(m, to, operand);
        }
        self.moves = moves;
    }

    /// Writes an operand that is in no register into one.
    fn fetch(&mut self, m: &mut Machine, to: R, operand: Operand) {
        if let Operand::Value(id, _) = operand {
            let slot = self.places[id as usize].slot.expect("a value is in a register or in the frame");
            m.load(to, FRAME, slot, 8);
        }
        self.put(m, to, operand, to);
    }

    fn call(&mut self, f: &Function, m: &mut Machine, callee: Callee, (start, count): List, fixed: Option<u32>) {
        let external = matches!(callee, Callee::Symbol(Symbol::External(_)));
        if let Callee::Pointer(pointer) = callee {
            let register = self.quick(f, m, pointer);
            m.copy(CALLEE, register);
            self.pinned = 0;
        }
        // No register survives the call.
        for register in POOL {
            let id = self.holds[register as usize];
            if id != NONE && (f.values[id as usize].last > self.now || f.values[id as usize].crosses) {
                self.save(m, id);
            }
        }
        let arguments = &f.arguments[start as usize..(start + count) as usize];
        let (mut ways, mut taken) = (std::mem::take(&mut self.ways), Taken::default());
        ways.clear();
        ways.extend(arguments.iter().enumerate().map(|(n, argument)| match ARGUMENTS.get(n) {
            _ if external => taken.next(argument.ty, argument.role, fixed),
            Some(register) => Way::Register(*register),
            None => Way::Stack(8 * (n - ARGUMENTS.len()) as u32, 8),
        }));
        let extended = |argument: &Argument| external && argument.signed && argument.ty.size() < 4;
        // First what needs no register for long, then the registers that arguments are in.
        for (argument, way) in arguments.iter().zip(&ways) {
            match *way {
                Way::Register(_) => continue,
                Way::Float(to) => {
                    let register = self.quick(f, m, argument.operand);
                    m.bits_to_float(to, register, is_wide(argument.ty));
                }
                Way::Stack(at, size) => {
                    let mut register = self.quick(f, m, argument.operand);
                    if extended(argument) {
                        m.extend(TEMPORARY, register, argument.ty.size());
                        register = TEMPORARY;
                    }
                    m.store(register, OUTGOING, at as i32, size);
                }
            }
            self.pinned = 0;
        }
        self.moves.clear();
        for (argument, way) in arguments.iter().zip(&ways) {
            if let Way::Register(register) = *way {
                self.plan(f, argument.operand, register);
            }
        }
        self.make_moves(m);
        for (argument, way) in arguments.iter().zip(&ways) {
            if let Way::Register(register) = *way && extended(argument) {
                m.extend(register, register, argument.ty.size());
            }
        }
        self.ways = ways;
        if external && fixed.is_some() {
            // How many registers for floats have an argument. Only some processors want to know.
            m.constant(TEMPORARY, taken.floats.into());
        }
        match callee {
            Callee::Symbol(symbol) => m.call(symbol),
            Callee::Pointer(_) => m.call_register(),
        }
        self.forget();
    }

    /// Takes over what a function returned.
    fn results(&mut self, f: &Function, m: &mut Machine, to: u32, ty: Type, external: bool) {
        // First all that stay where they are.
        for (part, way) in (to..).zip(returned(ty.parts(), external)) {
            if let Way::Register(register) = way && f.values[part as usize].is_used() {
                self.pinned |= 1 << register;
            }
        }
        for ((part, way), scalar) in (to..).zip(returned(ty.parts(), external)).zip(ty.parts()) {
            if !f.values[part as usize].is_used() {
                continue;
            }
            let register = match way {
                Way::Register(from) if POOL.contains(&from) => from,
                _ => self.allocate(m),
            };
            self.claim(register, part);
            match way {
                Way::Float(from) => m.float_to_bits(register, from, is_wide(*scalar)),
                // C leaves anything in the other bits.
                Way::Register(from) if external && !is_wide(*scalar) => m.cut(register, from, scalar.bits()),
                Way::Register(from) => m.copy(register, from),
                Way::Stack(..) => unreachable!("results are in registers"),
            }
            self.finish(f, m, part);
        }
    }

    // ---- blocks ----

    fn joins(&self, block: u32) -> bool {
        self.joins[block as usize].1 > 0
    }

    fn is_next(&self, f: &Function, block: u32) -> bool {
        matches!(f.instructions.get(self.now as usize + 1), Some(Instruction::Label(next)) if *next == block)
    }

    fn jump(&mut self, f: &Function, m: &mut Machine, to: u32) {
        if self.joins(to) {
            self.join(f, m, self.block, to);
        }
        if !self.is_next(f, to) {
            let jump = m.jump();
            self.jumps.push((jump, to));
        }
    }

    fn jump_if(&mut self, m: &mut Machine, test: Test, to: u32) {
        let jump = m.jump_if(test);
        if self.joins(to) {
            self.edges.push((jump, self.block, to));
        } else {
            self.jumps.push((jump, to));
        }
    }

    /// Sets the values that depend on which way led to a block.
    fn join(&mut self, f: &Function, m: &mut Machine, from: u32, to: u32) {
        let mut copies = std::mem::take(&mut self.copies);
        let (first, count) = self.joins[to as usize];
        for (_, number) in &f.joins[first as usize..(first + count) as usize] {
            let Instruction::Join { to, parts, ways, .. } = f.instructions[*number as usize] else { unreachable!("only those are listed") };
            let ways = &f.operands[ways.0 as usize..(ways.0 + ways.1) as usize];
            let way = ways.chunks(parts as usize + 1).find(|way| way[0] == Operand::Constant(u64::from(from)));
            for (part, operand) in (to..).zip(way.map_or(&[][..], |way| &way[1..])) {
                copies.push((*operand, part));
            }
        }
        // What is read after it was written needs to be read before.
        let targets = copies.iter().map(|(_, part)| *part).min().unwrap_or(0)..=copies.iter().map(|(_, part)| *part).max().unwrap_or(0);
        let mut aside = Vec::new();
        for (operand, part) in &copies {
            if let Operand::Value(id, _) = operand && targets.contains(id) && id != part {
                self.pinned = 0;
                let register = self.quick(f, m, *operand);
                let slot = self.passing_slot();
                m.store(register, FRAME, slot, 8);
                aside.push((slot, *part));
            }
        }
        for (operand, part) in copies.drain(..) {
            self.pinned = 0;
            let slot = self.lasting_slot(part);
            let register = match aside.iter().find(|(_, other)| *other == part) {
                Some((aside, _)) => {
                    m.load(TEMPORARY, FRAME, *aside, 8);
                    TEMPORARY
                }
                None => self.quick(f, m, operand),
            };
            m.store(register, FRAME, slot, 8);
        }
        self.pinned = 0;
        self.free.extend(aside.into_iter().map(|(slot, _)| slot));
        self.copies = copies;
    }
}
