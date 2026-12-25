//! Machine instructions of 64-bit Intel and AMD processors, and which registers are for what.
use super::read::{Binary, FloatBinary, Symbol, Test};
use super::{Kind, Relocation};

pub type R = u8;

const RAX: R = 0;
const RCX: R = 1;
const RDX: R = 2;
const RSP: R = 4;
const RBP: R = 5;
const RSI: R = 6;
const RDI: R = 7;
const R8: R = 8;
const R9: R = 9;
const R10: R = 10;
const R11: R = 11;

/// Registers for values. No function keeps them for its callers.
pub const POOL: [R; 5] = [RSI, RDI, R8, R9, R10];
/// For the translator, within one instruction.
pub const TEMPORARY: R = RAX;
/// Where the address of a called function goes, if it is a value.
pub const CALLEE: R = R11;
/// Slots are found from here.
pub const FRAME: R = RBP;
/// Arguments beyond those in registers are here, eight bytes each.
pub const OUTGOING: R = RSP;
pub const ARGUMENTS: [R; 6] = [RDI, RSI, RDX, RCX, R8, R9];
/// Where a function that is called finds the first of the other arguments.
pub const INCOMING: (R, i32) = (RBP, 16);
/// C uses only the first two.
pub const RESULTS: [R; 4] = [RAX, RDX, RCX, R11];
/// The address for a larger result is an argument, and a result as well. `clang` can do that.
pub const RESULT_ADDRESS: Option<R> = None;
/// Whether further arguments of a C function that takes any number of them go where the others do.
pub const VARIADIC_IN_REGISTERS: bool = true;
/// Whether arguments of a C function that are on the stack only take as many bytes there as they have.
pub const PACKED: bool = false;

/// The code of a unit.
#[derive(Default)]
pub struct Machine {
    pub code: Vec<u8>,
    pub relocations: Vec<Relocation>,
    /// Where the size of the frame goes.
    frame: usize,
}

/// The number of a condition in jumps and the like.
fn condition(test: Test) -> u8 {
    match test {
        Test::Equal => 4,
        Test::NotEqual => 5,
        Test::Less => 0xc,
        Test::GreaterEqual => 0xd,
        Test::LessEqual => 0xe,
        Test::Greater => 0xf,
        Test::Below => 2,
        Test::AboveEqual => 3,
        Test::BelowEqual => 6,
        Test::Above => 7,
    }
}

impl Machine {
    // ---- encoding ----

    fn bytes(&mut self, bytes: &[u8]) {
        self.code.extend_from_slice(bytes);
    }

    fn word(&mut self, n: i32) {
        self.bytes(&n.to_le_bytes());
    }

    /// An instruction with two registers. `r` can also be a number that belongs to the opcode.
    fn registers(&mut self, wide: bool, opcode: &[u8], r: R, m: R) {
        self.prefix(wide, r, m, false);
        self.bytes(opcode);
        self.code.push(0xc0 | (r & 7) << 3 | m & 7);
    }

    /// `small` says that a register stands for its lowest byte, which some only do with a prefix.
    fn prefix(&mut self, wide: bool, r: R, m: R, small: bool) {
        let prefix = 0x40 | u8::from(wide) << 3 | (r >> 3) << 2 | m >> 3;
        if prefix != 0x40 || small && (4..8).contains(&r) || small && (4..8).contains(&m) {
            self.code.push(prefix);
        }
    }

    /// An instruction with a register and memory at `base` + `at`.
    fn memory(&mut self, wide: bool, opcode: &[u8], r: R, base: R, at: i32, small: bool) {
        self.prefix(wide, r, base, small && (4..8).contains(&r));
        self.bytes(opcode);
        self.place(r, base, at);
    }

    fn place(&mut self, r: R, base: R, at: i32) {
        let short = i8::try_from(at);
        let mode = if short.is_ok() { 0x40 } else { 0x80 };
        self.code.push(mode | (r & 7) << 3 | base & 7);
        if base & 7 == RSP {
            self.code.push(0x24);
        }
        match short {
            Ok(at) => self.code.push(at as u8),
            Err(_) => self.word(at),
        }
    }

    // ---- functions and jumps ----

    pub fn enter(&mut self) {
        self.bytes(&[0x55, 0x48, 0x89, 0xe5, 0x48, 0x81, 0xec]);
        self.frame = self.code.len();
        self.word(0);
    }

    /// Touches the frame this many pages below its start.
    pub fn touch(&mut self, page: u32) {
        // or qword [rbp - page * 4096], 0
        self.bytes(&[0x48, 0x83, 0x8d]);
        self.word(-(page as i32 * 4096));
        self.bytes(&[0]);
    }

    /// Room in the frame: from where it is used up to now, to where the room is and what is used then.
    pub fn room(used: u32, size: u32, align: u32) -> (i32, u32) {
        let used = (used + size).next_multiple_of(align.max(1));
        (-(used as i32), used)
    }

    /// How much of the frame is used before there is anything in it.
    pub fn start(_outgoing: u32) -> u32 {
        0
    }

    /// Fills in the size of the frame of the function that ends here.
    pub fn end(&mut self, used: u32, outgoing: u32) {
        let size = (used + outgoing).next_multiple_of(16);
        self.code[self.frame..self.frame + 4].copy_from_slice(&size.to_le_bytes());
    }

    pub fn leave(&mut self) {
        self.bytes(&[0xc9, 0xc3]);
    }

    /// Goes on with another function, which returns to the caller of this one.
    pub fn leave_to(&mut self, symbol: Symbol) {
        self.bytes(&[0xc9, 0xe9]);
        self.relocate(Kind::Relative, symbol, -4);
        self.word(0);
    }

    pub fn jump(&mut self) -> usize {
        self.code.push(0xe9);
        self.word(0);
        self.code.len()
    }

    pub fn jump_if(&mut self, test: Test) -> usize {
        self.bytes(&[0x0f, 0x80 | condition(test)]);
        self.word(0);
        self.code.len()
    }

    /// Lets the jump that ended at `from` go to `to`.
    pub fn aim(&mut self, from: usize, to: usize) {
        let distance = (to as i64 - from as i64) as i32;
        self.code[from - 4..from].copy_from_slice(&distance.to_le_bytes());
    }

    pub fn call(&mut self, symbol: Symbol) {
        if let Symbol::External(_) = symbol {
            self.address(CALLEE, symbol, 0);
            return self.call_register();
        }
        self.code.push(0xe8);
        self.relocate(Kind::Relative, symbol, -4);
        self.word(0);
    }

    pub fn call_register(&mut self) {
        self.bytes(&[0x41, 0xff, 0xd3]);
    }

    /// Ends the program, which never happens.
    pub fn trap(&mut self) {
        self.bytes(&[0x0f, 0x0b]);
    }

    pub fn fence(&mut self) {
        self.bytes(&[0x0f, 0xae, 0xf0]);
    }

    fn relocate(&mut self, kind: Kind, symbol: Symbol, plus: i32) {
        self.relocations.push(Relocation { at: self.code.len() as u32, kind, symbol, plus });
    }

    // ---- moving ----

    pub fn copy(&mut self, to: R, from: R) {
        if to != from {
            self.registers(true, &[0x89], from, to);
        }
    }

    /// Leaves alone what the last comparison found.
    pub fn constant(&mut self, to: R, n: u64) {
        if let Ok(small) = u32::try_from(n) {
            self.prefix(false, 0, to, false);
            self.code.push(0xb8 | to & 7);
            self.bytes(&small.to_le_bytes());
        } else if let Ok(small) = i32::try_from(n as i64) {
            self.registers(true, &[0xc7], 0, to);
            self.word(small);
        } else {
            self.prefix(true, 0, to, false);
            self.code.push(0xb8 | to & 7);
            self.bytes(&n.to_le_bytes());
        }
    }

    pub fn address(&mut self, to: R, symbol: Symbol, plus: i32) {
        if let Symbol::External(_) = symbol {
            self.prefix(true, 0, to, false);
            self.code.push(0xb8 | to & 7);
            self.relocate(Kind::Absolute, symbol, plus);
            self.bytes(&[0; 8]);
        } else {
            self.prefix(true, to, 0, false);
            self.bytes(&[0x8d, (to & 7) << 3 | 5]);
            self.relocate(Kind::Relative, symbol, plus - 4);
            self.word(0);
        }
    }

    /// `to` = `from` + `plus`, for an address.
    pub fn add(&mut self, to: R, from: R, plus: i32) {
        if plus == 0 { self.copy(to, from) } else { self.memory(true, &[0x8d], to, from, plus, false) }
    }

    /// `to` = `base` + `plus` + `index` * `size`. `to` is neither register.
    pub fn index(&mut self, to: R, base: R, plus: i32, index: R, size: u32) {
        let (mut index, mut size) = (index, size);
        if !matches!(size, 1 | 2 | 4 | 8) {
            self.registers(true, &[0x69], to, index);
            self.word(size as i32);
            (index, size) = (to, 1);
        }
        // The only instruction with a base and an index: lea to, [base + index * size + plus].
        self.code.push(0x48 | (to >> 3) << 2 | (index >> 3) << 1 | base >> 3);
        self.bytes(&[0x8d, 0x84 | (to & 7) << 3, (size.ilog2() as u8) << 6 | (index & 7) << 3 | base & 7]);
        self.word(plus);
    }

    pub fn load(&mut self, to: R, base: R, at: i32, size: u32) {
        match size {
            1 => self.memory(false, &[0x0f, 0xb6], to, base, at, false),
            2 => self.memory(false, &[0x0f, 0xb7], to, base, at, false),
            4 => self.memory(false, &[0x8b], to, base, at, false),
            _ => self.memory(true, &[0x8b], to, base, at, false),
        }
    }

    pub fn store(&mut self, from: R, base: R, at: i32, size: u32) {
        match size {
            1 => self.memory(false, &[0x88], from, base, at, true),
            2 => {
                self.code.push(0x66);
                self.memory(false, &[0x89], from, base, at, false);
            }
            4 => self.memory(false, &[0x89], from, base, at, false),
            _ => self.memory(true, &[0x89], from, base, at, false),
        }
    }

    // ---- numbers ----

    /// `to` is none of the operands. `wide` is for 64 bits; with 32, the others become zero.
    pub fn binary(&mut self, op: Binary, wide: bool, to: R, a: R, b: R) {
        let opcode: &[u8] = match op {
            Binary::Add => &[0x01],
            Binary::Sub => &[0x29],
            Binary::And => &[0x21],
            Binary::Or => &[0x09],
            Binary::Xor => &[0x31],
            Binary::Mul => {
                self.copy(to, a);
                return self.registers(wide, &[0x0f, 0xaf], to, b);
            }
            Binary::Shl | Binary::ShrUnsigned | Binary::ShrSigned => {
                self.copy(RCX, b);
                self.copy(to, a);
                return self.registers(wide, &[0xd3], shift(op), to);
            }
            Binary::DivUnsigned | Binary::DivSigned | Binary::RemUnsigned | Binary::RemSigned => {
                self.copy(RAX, a);
                if matches!(op, Binary::DivSigned | Binary::RemSigned) {
                    self.bytes(if wide { &[0x48, 0x99] } else { &[0x99] });
                    self.registers(wide, &[0xf7], 7, b);
                } else {
                    self.constant(RDX, 0);
                    self.registers(wide, &[0xf7], 6, b);
                }
                let result = if matches!(op, Binary::DivUnsigned | Binary::DivSigned) { RAX } else { RDX };
                return self.copy(to, result);
            }
        };
        self.copy(to, a);
        self.registers(wide, opcode, b, to);
    }

    /// The same with a constant. Returns false if there is no such instruction.
    pub fn binary_constant(&mut self, op: Binary, wide: bool, to: R, a: R, b: i32) -> bool {
        let number = match op {
            Binary::Add => 0,
            Binary::Or => 1,
            Binary::And => 4,
            Binary::Sub => 5,
            Binary::Xor => 6,
            Binary::Mul => {
                self.registers(wide, &[0x69], to, a);
                self.word(b);
                return true;
            }
            Binary::Shl | Binary::ShrUnsigned | Binary::ShrSigned => {
                self.copy(to, a);
                self.registers(wide, &[0xc1], shift(op), to);
                self.code.push(b as u8);
                return true;
            }
            _ => return false,
        };
        self.copy(to, a);
        if let Ok(small) = i8::try_from(b) {
            self.registers(wide, &[0x83], number, to);
            self.code.push(small as u8);
        } else {
            self.registers(wide, &[0x81], number, to);
            self.word(b);
        }
        true
    }

    /// The upper half of the product.
    pub fn high(&mut self, to: R, a: R, b: R) {
        self.copy(RAX, a);
        self.registers(true, &[0xf7], 4, b);
        self.copy(to, RDX);
    }

    /// Spreads the sign of a number of `size` bytes over all 64 bits.
    pub fn extend(&mut self, to: R, from: R, size: u32) {
        match size {
            1 => {
                self.prefix(true, to, from, true);
                self.bytes(&[0x0f, 0xbe, 0xc0 | (to & 7) << 3 | from & 7]);
            }
            2 => self.registers(true, &[0x0f, 0xbf], to, from),
            4 => self.registers(true, &[0x63], to, from),
            _ => self.copy(to, from),
        }
    }

    /// Keeps only the lowest `bits`.
    pub fn cut(&mut self, to: R, from: R, bits: u32) {
        match bits {
            1 => {
                self.copy(to, from);
                self.registers(false, &[0x83], 4, to);
                self.code.push(1);
            }
            8 => {
                self.prefix(false, to, from, true);
                self.bytes(&[0x0f, 0xb6, 0xc0 | (to & 7) << 3 | from & 7]);
            }
            16 => self.registers(false, &[0x0f, 0xb7], to, from),
            32 => self.registers(false, &[0x89], from, to),
            _ => self.copy(to, from),
        }
    }

    pub fn compare(&mut self, wide: bool, a: R, b: R) {
        self.registers(wide, &[0x39], b, a);
    }

    pub fn compare_constant(&mut self, wide: bool, a: R, b: i32) -> bool {
        if b == 0 {
            self.registers(wide, &[0x85], a, a);
        } else if let Ok(small) = i8::try_from(b) {
            self.registers(wide, &[0x83], 7, a);
            self.code.push(small as u8);
        } else {
            self.registers(wide, &[0x81], 7, a);
            self.word(b);
        }
        true
    }

    /// 1 if the last comparison came out like that, and otherwise 0.
    pub fn set(&mut self, to: R, test: Test) {
        self.prefix(false, 0, to, true);
        self.bytes(&[0x0f, 0x90 | condition(test), 0xc0 | to & 7]);
        self.cut(to, to, 8);
    }

    /// `a` if the last comparison came out like that, and otherwise `b`. `to` is neither.
    pub fn select(&mut self, to: R, test: Test, a: R, b: R) {
        self.copy(to, b);
        self.registers(true, &[0x0f, 0x40 | condition(test)], to, a);
    }

    // ---- floats, which are in the same registers as numbers between instructions ----

    /// Moves bits from a register to a float register.
    pub fn bits_to_float(&mut self, float: R, from: R, wide: bool) {
        self.code.push(0x66);
        self.registers(wide, &[0x0f, 0x6e], float, from);
    }

    pub fn float_to_bits(&mut self, to: R, float: R, wide: bool) {
        self.code.push(0x66);
        self.registers(wide, &[0x0f, 0x7e], float, to);
    }

    pub fn float_binary(&mut self, op: FloatBinary, wide: bool, to: R, a: R, b: R) {
        let opcode = match op {
            FloatBinary::Add => 0x58,
            FloatBinary::Mul => 0x59,
            FloatBinary::Sub => 0x5c,
            FloatBinary::Div => 0x5e,
        };
        self.bits_to_float(0, a, wide);
        self.bits_to_float(1, b, wide);
        self.bytes(&[if wide { 0xf2 } else { 0xf3 }, 0x0f, opcode, 0xc1]);
        self.float_to_bits(to, 0, wide);
    }

    pub fn float_compare(&mut self, test: Test, wide: bool, to: R, a: R, b: R) {
        // Without a number, the flags say "below or equal". So everything is asked the other way around.
        let (a, b, test) = match test {
            Test::Less => (b, a, Test::Above),
            Test::LessEqual => (b, a, Test::AboveEqual),
            Test::Greater => (a, b, Test::Above),
            Test::GreaterEqual => (a, b, Test::AboveEqual),
            _ => (a, b, test),
        };
        self.bits_to_float(0, a, wide);
        self.bits_to_float(1, b, wide);
        if wide {
            self.code.push(0x66);
        }
        self.bytes(&[0x0f, 0x2e, 0xc1]);
        self.set(to, test);
        // Whether both were numbers is a flag of its own.
        let (number, joined) = match test {
            Test::Equal => (0x9b, 0x21),
            Test::NotEqual => (0x9a, 0x09),
            _ => return,
        };
        self.bytes(&[0x0f, number, 0xc0]);
        self.cut(RAX, RAX, 8);
        self.registers(false, &[joined], RAX, to);
    }

    pub fn negate(&mut self, to: R, a: R, wide: bool) {
        self.copy(to, a);
        // Flips the highest bit.
        self.registers(wide, &[0x0f, 0xba], 7, to);
        self.code.push(if wide { 63 } else { 31 });
    }

    /// To the other kind of float.
    pub fn convert(&mut self, to: R, a: R, from_wide: bool) {
        self.bits_to_float(0, a, from_wide);
        self.bytes(&[if from_wide { 0xf2 } else { 0xf3 }, 0x0f, 0x5a, 0xc0]);
        self.float_to_bits(to, 0, !from_wide);
    }

    /// From a number of 64 bits with a sign.
    pub fn widen_signed(&mut self, to: R, a: R, into_wide: bool) {
        self.code.push(if into_wide { 0xf2 } else { 0xf3 });
        self.registers(true, &[0x0f, 0x2a], 0, a);
        self.float_to_bits(to, 0, into_wide);
    }

    // ---- memory that threads share ----

    pub fn load_ordered(&mut self, to: R, base: R) {
        self.load(to, base, 0, 8);
    }

    pub fn store_ordered(&mut self, from: R, base: R) {
        self.store(from, base, 0, 8);
    }

    /// Adds or puts `value` there, and `to` becomes what was there. `to` is neither of the others.
    pub fn atomic(&mut self, add: bool, to: R, base: R, value: R) {
        self.copy(to, value);
        if add {
            self.code.push(0xf0);
            self.memory(true, &[0x0f, 0xc1], to, base, 0, false);
        } else {
            self.memory(true, &[0x87], to, base, 0, false);
        }
    }

    /// Puts `new` there if there is `old`. `to` becomes what was there, and the test `Equal` whether it was replaced.
    pub fn atomic_replace(&mut self, to: R, base: R, old: R, new: R) {
        self.copy(RAX, old);
        self.code.push(0xf0);
        self.memory(true, &[0x0f, 0xb1], new, base, 0, false);
        self.copy(to, RAX);
    }
}

fn shift(op: Binary) -> u8 {
    match op {
        Binary::Shl => 4,
        Binary::ShrUnsigned => 5,
        _ => 7,
    }
}

/// Puts the address of something into the code. Fails if it is too far away.
pub fn link(code: &mut [u8], base: u64, relocation: &Relocation, target: u64) -> Option<()> {
    let at = relocation.at as usize;
    let target = target.wrapping_add_signed(i64::from(relocation.plus));
    match relocation.kind {
        Kind::Absolute => code[at..at + 8].copy_from_slice(&target.to_le_bytes()),
        Kind::Relative => {
            let distance = target.wrapping_sub(base + u64::from(relocation.at)) as i64;
            code[at..at + 4].copy_from_slice(&i32::try_from(distance).ok()?.to_le_bytes());
        }
    }
    Some(())
}
