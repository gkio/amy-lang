//! Machine instructions of 64-bit Arm processors, and which registers are for what.
use super::read::{Binary, FloatBinary, Symbol, Test};
use super::{Kind, Relocation};

pub type R = u8;

/// The register that is always zero, and in other instructions the stack pointer.
const ZERO: R = 31;
const STACK: R = 31;
/// For what an instruction here needs besides its operands.
const EXTRA: R = 17;

/// Registers for values. No function keeps them for its callers.
pub const POOL: [R; 15] = [0, 1, 2, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13, 14, 15];
/// For the translator, within one instruction.
pub const TEMPORARY: R = 16;
/// Where the address of a called function goes, if it is a value.
pub const CALLEE: R = 8;
/// Slots are found from here.
pub const FRAME: R = STACK;
/// Arguments beyond those in registers are here, eight bytes each.
pub const OUTGOING: R = STACK;
pub const ARGUMENTS: [R; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
/// Where a function that is called finds the first of the other arguments.
pub const INCOMING: (R, i32) = (29, 16);
/// C uses only the first two.
pub const RESULTS: [R; 4] = [0, 1, 2, 3];
/// Where a C function finds the address for a result that is too large for them.
pub const RESULT_ADDRESS: Option<R> = Some(8);
/// Whether further arguments of a C function that takes any number of them go where the others do.
pub const VARIADIC_IN_REGISTERS: bool = cfg!(not(target_os = "macos"));
/// Whether arguments of a C function that are on the stack only take as many bytes there as they have.
pub const PACKED: bool = cfg!(target_os = "macos");

/// The code of a unit.
#[derive(Default)]
pub struct Machine {
    pub code: Vec<u8>,
    pub relocations: Vec<Relocation>,
    /// Where the size of the frame goes.
    frame: usize,
}

/// The number of a condition in jumps and the like.
fn condition(test: Test) -> u32 {
    match test {
        Test::Equal => 0,
        Test::NotEqual => 1,
        Test::AboveEqual => 2,
        Test::Below => 3,
        Test::Above => 8,
        Test::BelowEqual => 9,
        Test::GreaterEqual => 10,
        Test::Less => 11,
        Test::Greater => 12,
        Test::LessEqual => 13,
    }
}

impl Machine {
    fn word(&mut self, instruction: u32) {
        self.code.extend_from_slice(&instruction.to_le_bytes());
    }

    /// An instruction with up to three registers. The highest bit says that it is for 64 bits.
    fn registers(&mut self, wide: bool, opcode: u32, to: R, a: R, b: R) {
        self.word(opcode | u32::from(wide) << 31 | u32::from(b) << 16 | u32::from(a) << 5 | u32::from(to));
    }

    // ---- functions and jumps ----

    pub fn enter(&mut self) {
        // stp x29, x30, [sp, #-16]!, then mov x29, sp, and the size of the frame in two steps.
        [0xa9bf_7bfd, 0x9100_03fd, 0, 0].into_iter().for_each(|word| self.word(word));
        self.frame = self.code.len() - 8;
    }

    /// Touches the frame this many pages below its start.
    pub fn touch(&mut self, page: u32) {
        // sub x16, x29, #page, lsl #12, then ldr xzr, [x16]
        [0xd140_03b0 | page << 10, 0xf940_021f].into_iter().for_each(|word| self.word(word));
    }

    /// Room in the frame: from where it is used up to now, to where the room is and what is used then.
    pub fn room(used: u32, size: u32, align: u32) -> (i32, u32) {
        let at = used.next_multiple_of(align.max(1));
        (at as i32, at + size)
    }

    /// How much of the frame is used before there is anything in it.
    pub fn start(outgoing: u32) -> u32 {
        outgoing
    }

    /// Fills in the size of the frame of the function that ends here.
    pub fn end(&mut self, used: u32, _outgoing: u32) {
        let size = used.next_multiple_of(16);
        assert!(size < 1 << 24, "the frame of a function is too large");
        let steps = [0xd140_03ff | (size >> 12) << 10, 0xd100_03ff | (size & 0xfff) << 10];
        for (at, step) in steps.into_iter().enumerate() {
            self.code[self.frame + 4 * at..][..4].copy_from_slice(&step.to_le_bytes());
        }
    }

    pub fn leave(&mut self) {
        // mov sp, x29, then ldp x29, x30, [sp], #16, and ret.
        [0x9100_03bf, 0xa8c1_7bfd, 0xd65f_03c0].into_iter().for_each(|word| self.word(word));
    }

    /// Goes on with another function, which returns to the caller of this one.
    pub fn leave_to(&mut self, symbol: Symbol) {
        [0x9100_03bf, 0xa8c1_7bfd].into_iter().for_each(|word| self.word(word));
        self.relocate(Kind::Relative, symbol, 0);
        self.word(0x1400_0000);
    }

    pub fn jump(&mut self) -> usize {
        self.word(0x1400_0000);
        self.code.len()
    }

    pub fn jump_if(&mut self, test: Test) -> usize {
        // Over a jump that reaches any place in a function.
        self.word(0x5400_0040 | condition(test) ^ 1);
        self.jump()
    }

    /// Lets the jump that ended at `from` go to `to`.
    pub fn aim(&mut self, from: usize, to: usize) {
        let distance = (to as i64 - (from as i64 - 4)) / 4;
        let jump = 0x1400_0000 | distance as u32 & 0x03ff_ffff;
        self.code[from - 4..from].copy_from_slice(&jump.to_le_bytes());
    }

    pub fn call(&mut self, symbol: Symbol) {
        if let Symbol::External(_) = symbol {
            // The usual register for this can have the address for the result.
            self.address(EXTRA, symbol, 0);
            return self.call_address(EXTRA);
        }
        self.relocate(Kind::Relative, symbol, 0);
        self.word(0x9400_0000);
    }

    pub fn call_register(&mut self) {
        self.call_address(CALLEE);
    }

    fn call_address(&mut self, register: R) {
        self.word(0xd63f_0000 | u32::from(register) << 5);
    }

    /// Ends the program, which never happens.
    pub fn trap(&mut self) {
        self.word(0xd420_0020);
    }

    pub fn fence(&mut self) {
        self.word(0xd503_3bbf);
    }

    fn relocate(&mut self, kind: Kind, symbol: Symbol, plus: i32) {
        self.relocations.push(Relocation { at: self.code.len() as u32, kind, symbol, plus });
    }

    // ---- moving ----

    pub fn copy(&mut self, to: R, from: R) {
        if to != from {
            self.registers(true, 0x2a00_03e0, to, 0, from);
        }
    }

    /// Leaves alone what the last comparison found.
    pub fn constant(&mut self, to: R, n: u64) {
        // Starts from all ones if that leaves less to do.
        let inverted = n.leading_ones() >= 32;
        let empty = if inverted { 0xffff } else { 0 };
        let mut first = true;
        for part in 0..4 {
            let bits = (n >> (16 * part)) as u32 & 0xffff;
            if bits == empty {
                continue;
            }
            let (opcode, bits) = match (first, inverted) {
                (true, true) => (0x9280_0000, bits ^ 0xffff),
                (true, false) => (0xd280_0000, bits),
                _ => (0xf280_0000, bits),
            };
            self.word(opcode | part << 21 | bits << 5 | u32::from(to));
            first = false;
        }
        if first {
            self.word(if inverted { 0x9280_0000 } else { 0xd280_0000 } | u32::from(to));
        }
    }

    pub fn address(&mut self, to: R, symbol: Symbol, plus: i32) {
        let external = matches!(symbol, Symbol::External(_));
        self.relocate(if external { Kind::Absolute } else { Kind::Page }, symbol, plus);
        if external {
            for part in 0..4 {
                self.word(if part == 0 { 0xd280_0000 } else { 0xf280_0000 } | part << 21 | u32::from(to));
            }
        } else {
            self.word(0x9000_0000 | u32::from(to));
            self.word(0x9100_0000 | u32::from(to) << 5 | u32::from(to));
        }
    }

    /// `to` = `from` + `plus`, for an address. `from` can be the stack pointer.
    pub fn add(&mut self, to: R, from: R, plus: i32) {
        let size = plus.unsigned_abs();
        let opcode = if plus < 0 { 0xd100_0000 } else { 0x9100_0000 };
        let registers = u32::from(from) << 5 | u32::from(to);
        if size < 1 << 12 {
            if size > 0 || to != from {
                self.word(opcode | size << 10 | registers);
            }
        } else if size < 1 << 24 {
            self.word(opcode | 1 << 22 | (size >> 12) << 10 | registers);
            self.word(opcode | (size & 0xfff) << 10 | u32::from(to) << 5 | u32::from(to));
        } else {
            self.constant(EXTRA, plus as i64 as u64);
            // add to, from, extra, which also works with the stack pointer in this form.
            self.word(0x8b20_6000 | u32::from(EXTRA) << 16 | registers);
        }
    }

    /// `to` = `base` + `plus` + `index` * `size`. `to` is neither register.
    pub fn index(&mut self, to: R, base: R, plus: i32, index: R, size: u32) {
        let (mut index, mut by) = (index, size.trailing_zeros());
        if !size.is_power_of_two() || by > 4 {
            self.constant(EXTRA, u64::from(size));
            self.binary(Binary::Mul, true, to, index, EXTRA);
            (index, by) = (to, 0);
        }
        // add to, base, index, uxtx #by, where the base can be the stack pointer.
        self.word(0x8b20_6000 | u32::from(index) << 16 | by << 10 | u32::from(base) << 5 | u32::from(to));
        self.add(to, to, plus);
    }

    pub fn load(&mut self, to: R, base: R, at: i32, size: u32) {
        self.memory(0x3940_0000, to, base, at, size);
    }

    pub fn store(&mut self, from: R, base: R, at: i32, size: u32) {
        self.memory(0x3900_0000, from, base, at, size);
    }

    fn memory(&mut self, opcode: u32, r: R, base: R, at: i32, size: u32) {
        let opcode = opcode | size.ilog2() << 30;
        let registers = u32::from(base) << 5 | u32::from(r);
        if at >= 0 && (at as u32).is_multiple_of(size) && (at as u32 / size) < 1 << 12 {
            self.word(opcode | (at as u32 / size) << 10 | registers);
        } else if (-256..256).contains(&at) {
            self.word(opcode & !0x0100_0000 | (at as u32 & 0x1ff) << 12 | registers);
        } else {
            self.add(EXTRA, base, at);
            self.word(opcode | u32::from(EXTRA) << 5 | u32::from(r));
        }
    }

    // ---- numbers ----

    /// `to` is none of the operands. `wide` is for 64 bits; with 32, the others become zero.
    pub fn binary(&mut self, op: Binary, wide: bool, to: R, a: R, b: R) {
        let opcode = match op {
            Binary::Add => 0x0b00_0000,
            Binary::Sub => 0x4b00_0000,
            Binary::And => 0x0a00_0000,
            Binary::Or => 0x2a00_0000,
            Binary::Xor => 0x4a00_0000,
            Binary::Mul => 0x1b00_7c00,
            Binary::Shl => 0x1ac0_2000,
            Binary::ShrUnsigned => 0x1ac0_2400,
            Binary::ShrSigned => 0x1ac0_2800,
            Binary::DivUnsigned => 0x1ac0_0800,
            Binary::DivSigned => 0x1ac0_0c00,
            Binary::RemUnsigned | Binary::RemSigned => {
                let divide = if op == Binary::RemSigned { Binary::DivSigned } else { Binary::DivUnsigned };
                self.binary(divide, wide, to, a, b);
                // msub to, to, b, a
                return self.word(0x1b00_8000 | u32::from(wide) << 31 | u32::from(b) << 16 | u32::from(a) << 10 | u32::from(to) << 5 | u32::from(to));
            }
        };
        self.registers(wide, opcode, to, a, b);
    }

    /// The same with a constant. Returns false if there is no such instruction.
    pub fn binary_constant(&mut self, op: Binary, wide: bool, to: R, a: R, b: i32) -> bool {
        let bits = if wide { 64 } else { 32 };
        let registers = u32::from(a) << 5 | u32::from(to);
        match op {
            Binary::Add | Binary::Sub if b.unsigned_abs() < 1 << 12 => {
                let subtracts = (op == Binary::Sub) != (b < 0);
                let opcode = if subtracts { 0x5100_0000 } else { 0x1100_0000 };
                self.word(opcode | u32::from(wide) << 31 | b.unsigned_abs() << 10 | registers);
            }
            Binary::Shl | Binary::ShrUnsigned | Binary::ShrSigned => {
                let by = b as u32 % bits;
                let (opcode, from, last) = match op {
                    Binary::Shl => (0x5300_0000, (bits - by) % bits, bits - 1 - by),
                    Binary::ShrUnsigned => (0x5300_0000, by, bits - 1),
                    _ => (0x1300_0000, by, bits - 1),
                };
                self.word(opcode | u32::from(wide) << 31 | u32::from(wide) << 22 | from << 16 | last << 10 | registers);
            }
            _ => return false,
        }
        true
    }

    /// The upper half of the product.
    pub fn high(&mut self, to: R, a: R, b: R) {
        self.registers(true, 0x1bc0_7c00, to, a, b);
    }

    /// Spreads the sign of a number of `size` bytes over all 64 bits.
    pub fn extend(&mut self, to: R, from: R, size: u32) {
        self.word(0x9340_0000 | (8 * size - 1) << 10 | u32::from(from) << 5 | u32::from(to));
    }

    /// Keeps only the lowest `bits`.
    pub fn cut(&mut self, to: R, from: R, bits: u32) {
        match bits {
            32 => self.registers(false, 0x2a00_03e0, to, 0, from),
            64 => self.copy(to, from),
            _ => self.word(0x5300_0000 | (bits - 1) << 10 | u32::from(from) << 5 | u32::from(to)),
        }
    }

    pub fn compare(&mut self, wide: bool, a: R, b: R) {
        self.registers(wide, 0x6b00_0000, ZERO, a, b);
    }

    pub fn compare_constant(&mut self, wide: bool, a: R, b: i32) -> bool {
        if b.unsigned_abs() >= 1 << 12 {
            return false;
        }
        let opcode = if b < 0 { 0x3100_001f } else { 0x7100_001f };
        self.word(opcode | u32::from(wide) << 31 | b.unsigned_abs() << 10 | u32::from(a) << 5);
        true
    }

    /// 1 if the last comparison came out like that, and otherwise 0.
    pub fn set(&mut self, to: R, test: Test) {
        self.set_condition(to, condition(test));
    }

    fn set_condition(&mut self, to: R, condition: u32) {
        self.word(0x1a9f_07e0 | (condition ^ 1) << 12 | u32::from(to));
    }

    /// `a` if the last comparison came out like that, and otherwise `b`. `to` is neither.
    pub fn select(&mut self, to: R, test: Test, a: R, b: R) {
        self.registers(true, 0x1a80_0000 | condition(test) << 12, to, a, b);
    }

    // ---- floats, which are in the same registers as numbers between instructions ----

    /// Moves bits from a register to a float register.
    pub fn bits_to_float(&mut self, float: R, from: R, wide: bool) {
        self.word(if wide { 0x9e67_0000 } else { 0x1e27_0000 } | u32::from(from) << 5 | u32::from(float));
    }

    pub fn float_to_bits(&mut self, to: R, float: R, wide: bool) {
        self.word(if wide { 0x9e66_0000 } else { 0x1e26_0000 } | u32::from(float) << 5 | u32::from(to));
    }

    pub fn float_binary(&mut self, op: FloatBinary, wide: bool, to: R, a: R, b: R) {
        let opcode = match op {
            FloatBinary::Add => 0x1e20_2800,
            FloatBinary::Sub => 0x1e20_3800,
            FloatBinary::Mul => 0x1e20_0800,
            FloatBinary::Div => 0x1e20_1800,
        };
        self.bits_to_float(16, a, wide);
        self.bits_to_float(17, b, wide);
        self.word(opcode | u32::from(wide) << 22 | 17 << 16 | 16 << 5 | 16);
        self.float_to_bits(to, 16, wide);
    }

    pub fn float_compare(&mut self, test: Test, wide: bool, to: R, a: R, b: R) {
        self.bits_to_float(16, a, wide);
        self.bits_to_float(17, b, wide);
        self.word(0x1e20_2000 | u32::from(wide) << 22 | 17 << 16 | 16 << 5);
        // These are wrong if one of them is no number, unlike the usual ones for "less".
        self.set_condition(to, match test {
            Test::Less => 4,
            Test::LessEqual => 9,
            _ => condition(test),
        });
    }

    pub fn negate(&mut self, to: R, a: R, wide: bool) {
        self.bits_to_float(16, a, wide);
        self.word(0x1e21_4000 | u32::from(wide) << 22 | 16 << 5 | 16);
        self.float_to_bits(to, 16, wide);
    }

    /// To the other kind of float.
    pub fn convert(&mut self, to: R, a: R, from_wide: bool) {
        self.bits_to_float(16, a, from_wide);
        self.word(if from_wide { 0x1e62_4000 } else { 0x1e22_c000 } | 16 << 5 | 16);
        self.float_to_bits(to, 16, !from_wide);
    }

    /// From a number of 64 bits with a sign.
    pub fn widen_signed(&mut self, to: R, a: R, into_wide: bool) {
        self.word(0x9e22_0000 | u32::from(into_wide) << 22 | u32::from(a) << 5 | 16);
        self.float_to_bits(to, 16, into_wide);
    }

    // ---- memory that threads share ----

    pub fn load_ordered(&mut self, to: R, base: R) {
        self.word(0xc8df_fc00 | u32::from(base) << 5 | u32::from(to));
    }

    pub fn store_ordered(&mut self, from: R, base: R) {
        self.word(0xc89f_fc00 | u32::from(base) << 5 | u32::from(from));
    }

    /// Adds or puts `value` there, and `to` becomes what was there. `to` is neither of the others.
    pub fn atomic(&mut self, add: bool, to: R, base: R, value: R) {
        let again = self.code.len();
        self.word(0xc85f_fc00 | u32::from(base) << 5 | u32::from(to));
        if add {
            self.binary(Binary::Add, true, TEMPORARY, to, value);
        } else {
            self.copy(TEMPORARY, value);
        }
        self.store_exclusive(TEMPORARY, base, again);
    }

    /// Stores what is loaded with exclusive access, or goes back if another thread was there first.
    fn store_exclusive(&mut self, from: R, base: R, again: usize) {
        self.word(0xc800_fc00 | u32::from(EXTRA) << 16 | u32::from(base) << 5 | u32::from(from));
        let distance = (again as i64 - self.code.len() as i64) / 4;
        self.word(0x3500_0000 | (distance as u32 & 0x7_ffff) << 5 | u32::from(EXTRA));
    }

    /// Puts `new` there if there is `old`. `to` becomes what was there, and the test `Equal` whether it was replaced.
    pub fn atomic_replace(&mut self, to: R, base: R, old: R, new: R) {
        let again = self.code.len();
        self.word(0xc85f_fc00 | u32::from(base) << 5 | u32::from(to));
        self.compare(true, to, old);
        // Over the next two.
        self.word(0x5400_0061);
        self.store_exclusive(new, base, again);
    }
}

/// Puts the address of something into the code. Fails if it is too far away.
pub fn link(code: &mut [u8], base: u64, relocation: &Relocation, target: u64) -> Option<()> {
    let at = relocation.at as usize;
    let here = base + u64::from(relocation.at);
    let target = target.wrapping_add_signed(i64::from(relocation.plus));
    let mut change = |at: usize, bits: u32| {
        let word: &mut [u8; 4] = (&mut code[at..at + 4]).try_into().expect("four bytes");
        *word = (u32::from_le_bytes(*word) | bits).to_le_bytes();
    };
    match relocation.kind {
        Kind::Absolute => {
            for part in 0..4 {
                change(at + 4 * part, ((target >> (16 * part)) as u32 & 0xffff) << 5);
            }
        }
        Kind::Relative => {
            let distance = target.wrapping_sub(here) as i64 / 4;
            (-(1 << 25)..1 << 25).contains(&distance).then_some(())?;
            change(at, distance as u32 & 0x03ff_ffff);
        }
        Kind::Page => {
            let pages = ((target >> 12) as i64) - ((here >> 12) as i64);
            (-(1 << 20)..1 << 20).contains(&pages).then_some(())?;
            change(at, (pages as u32 & 3) << 29 | (pages as u32 >> 2 & 0x7_ffff) << 5);
            change(at + 4, (target as u32 & 0xfff) << 10);
        }
    }
    Some(())
}
