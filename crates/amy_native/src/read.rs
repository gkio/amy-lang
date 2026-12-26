//! Reads the LLVM IR that `amy_codegen` writes, one function at a time. Not all of the language, only what is generated.
//!
//! What needs no code of its own is gone afterwards: taking values apart and putting them together, adding a constant to an
//! address, and making an unsigned number wider. Every number is kept in 64 bits, and those it does not use are zero.
use super::cpu::RESULT_ADDRESS;
use amy_ast::intern::Map;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    I1,
    I8,
    I16,
    I32,
    I64,
    F32,
    F64,
    Pointer,
}

impl Scalar {
    pub fn size(self) -> u32 {
        match self {
            Scalar::I1 | Scalar::I8 => 1,
            Scalar::I16 => 2,
            Scalar::I32 | Scalar::F32 => 4,
            Scalar::I64 | Scalar::F64 | Scalar::Pointer => 8,
        }
    }

    pub fn is_float(self) -> bool {
        matches!(self, Scalar::F32 | Scalar::F64)
    }

    pub fn bits(self) -> u32 {
        if self == Scalar::I1 { 1 } else { 8 * self.size() }
    }

    /// `n` without the bits that a number of this type does not have.
    fn cut(self, n: u64) -> u64 {
        n & (u64::MAX >> (64 - self.bits()))
    }
}

/// The most parts a value has: a text or an array view, and an error.
const MOST: usize = 4;

/// The scalars that a value is made of: none for `void`, one for a number or an address, and several for a struct.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    parts: [Scalar; MOST],
    count: u8,
    /// Which part each field starts with, since a field can be a struct.
    fields: [u8; MOST + 1],
}

impl Type {
    pub const VOID: Type = Type { parts: [Scalar::I64; MOST], count: 0, fields: [0; MOST + 1] };

    fn one(scalar: Scalar) -> Type {
        Type { parts: [scalar; MOST], count: 1, fields: [0, 1, 1, 1, 1] }
    }

    pub fn parts(&self) -> &[Scalar] {
        &self.parts[..self.count as usize]
    }

    /// The parts, and how C passes them.
    fn roles(&self, result: Option<u8>) -> impl Iterator<Item = (Scalar, Role)> + '_ {
        let role = move |n| if n == 0 { Role::First(u32::from(self.count)) } else { Role::Other };
        self.parts().iter().enumerate().map(move |(n, part)| (*part, result.map_or_else(|| role(n), Role::Result)))
    }

    /// The parts, and where each is in memory.
    pub fn places(&self) -> impl Iterator<Item = (Scalar, i32)> + '_ {
        let mut end = 0u32;
        self.parts().iter().map(move |part| {
            let at = end.next_multiple_of(part.size());
            end = at + part.size();
            (*part, at as i32)
        })
    }

    fn field(&self, index: usize) -> Range<usize> {
        self.fields[index] as usize..self.fields[index + 1] as usize
    }
}

/// What a name in the IR stands for. The number is always added to an address.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Operand {
    Constant(u64),
    Value(u32, i32),
    /// The address of memory in the frame of the function, an index into `Function::slots`.
    Slot(u32, i32),
    Symbol(Symbol, i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Symbol {
    /// `@"name:12"`: a function of the program.
    Function(u32),
    /// `@drop.12`: what drops a type.
    Drop(u32),
    /// `@dropBox.12`: the same for a value in a box.
    DropBox(u32),
    /// `@forC.12`: what C calls to call a function.
    ForC(u32),
    /// `@table.12`: a constant that the whole program uses.
    Table(u32),
    /// `@text.12` or `@items.12`: a constant of this unit.
    Text(u32),
    /// Anything else, an index into the names of the unit.
    Named(u32),
    /// The same for C functions.
    External(u32),
}

/// Operands or arguments of an instruction, in `Function::operands` or `Function::arguments`.
pub type List = (u32, u32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Binary {
    Add,
    Sub,
    Mul,
    And,
    Or,
    Xor,
    Shl,
    ShrUnsigned,
    ShrSigned,
    DivUnsigned,
    DivSigned,
    RemUnsigned,
    RemSigned,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FloatBinary {
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Test {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Below,
    BelowEqual,
    Above,
    AboveEqual,
}

impl Test {
    pub fn opposite(self) -> Test {
        match self {
            Test::Equal => Test::NotEqual,
            Test::NotEqual => Test::Equal,
            Test::Less => Test::GreaterEqual,
            Test::LessEqual => Test::Greater,
            Test::Greater => Test::LessEqual,
            Test::GreaterEqual => Test::Less,
            Test::Below => Test::AboveEqual,
            Test::BelowEqual => Test::Above,
            Test::Above => Test::BelowEqual,
            Test::AboveEqual => Test::Below,
        }
    }
}

/// How C passes a number, which can be a part of a struct.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    /// The first of this many that belong together: they are all in registers or all on the stack.
    First(u32),
    /// One of the others.
    Other,
    /// It has this register, and does not count as an argument: the address for a result.
    Result(u8),
}

#[derive(Clone, Copy, Debug)]
pub struct Argument {
    pub ty: Scalar,
    pub role: Role,
    pub operand: Operand,
    /// C wants to see the sign in all bits of a small number.
    pub signed: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Callee {
    Symbol(Symbol),
    Pointer(Operand),
}

/// `to` is the value it makes, or the first of several.
#[derive(Clone, Copy, Debug)]
pub enum Instruction {
    Label(u32),
    Load { to: u32, ty: Type, from: Operand, ordered: bool },
    Store { ty: Type, values: List, to: Operand, ordered: bool },
    /// The address of an item.
    Index { to: u32, base: Operand, size: u32, index: Operand },
    Binary { op: Binary, ty: Scalar, to: u32, a: Operand, b: Operand },
    /// The upper half of a product of two numbers without a sign.
    High { to: u32, a: Operand, b: Operand },
    Compare { test: Test, ty: Scalar, to: u32, a: Operand, b: Operand },
    Float { op: FloatBinary, ty: Scalar, to: u32, a: Operand, b: Operand },
    /// The test is one of the first six, and wrong for anything that is no number, except `NotEqual`.
    CompareFloat { test: Test, ty: Scalar, to: u32, a: Operand, b: Operand },
    Negate { ty: Scalar, to: u32, a: Operand },
    /// To a wider number with a sign, a narrower one, the other kind of float, and from a number with a sign.
    Extend { from: Scalar, into: Scalar, to: u32, a: Operand },
    Narrow { into: Scalar, to: u32, a: Operand },
    Convert { from: Scalar, to: u32, a: Operand },
    FromSigned { into: Scalar, to: u32, a: Operand },
    Select { to: u32, condition: Operand, yes: List, no: List },
    /// For each block that leads here the block and as many operands as the value has parts, all in one list.
    Join { to: u32, parts: u32, ways: List },
    /// `fixed` is how many arguments a C function has at least, if it takes more. `place` is the number of the place in
    /// the source, if a failure could come from there.
    Call { to: u32, ty: Type, callee: Callee, arguments: List, fixed: Option<u32>, place: Option<u32> },
    /// Calls a function that returns to where this one was called.
    GoOn { callee: Symbol, arguments: List },
    /// The address of the frame, which starts with that of the caller's and where this function returns to.
    Frame { to: u32 },
    Copy { to: Operand, from: Operand, size: u32 },
    AtomicAdd { to: u32, place: Operand, value: Operand },
    AtomicSwap { to: u32, place: Operand, value: Operand },
    /// The first value is what was there, the second whether it was replaced.
    AtomicReplace { to: u32, place: Operand, old: Operand, new: Operand },
    /// All threads see what is before it before this one reads anything after it.
    Fence,
    Jump(u32),
    Branch { condition: Operand, yes: u32, no: u32 },
    /// Pairs of a constant and a block.
    Switch { value: Operand, cases: List, other: u32 },
    Return(List),
    Unreachable,
}

/// The calls of the code generator that are single instructions here, or none.
const HIGH: &[u8] = b"amy_highHalf";
const FRAME: &[u8] = b"amy_frame";
const CALLS: &[u8] = b"amy_calls";

/// More bytes than this are copied by a function.
const INLINE: u64 = 128;

/// Where a value is made and used.
#[derive(Clone, Copy)]
pub struct Life {
    block: u32,
    /// The last instruction that uses it, or 0.
    pub last: u32,
    /// Whether another block uses it than the one that makes it.
    pub crosses: bool,
}

impl Life {
    pub fn is_used(self) -> bool {
        self.last > 0 || self.crosses
    }
}

/// What C passes to a function and expects from it.
pub struct FromC {
    pub parameters: Vec<(Scalar, Role)>,
    /// Whether the sign has to be in all bits of the result.
    pub signed: bool,
    pub result: Type,
}

/// A function as it was read. One is used for all, since most functions are short.
#[derive(Default)]
pub struct Function {
    pub symbol: Option<Symbol>,
    /// `None` for those that only the program calls.
    pub from_c: Option<FromC>,
    pub instructions: Vec<Instruction>,
    pub operands: Vec<Operand>,
    pub arguments: Vec<Argument>,
    pub values: Vec<Life>,
    /// Size and alignment of memory in the frame.
    pub slots: Vec<(u32, u32)>,
    /// How many values are parameters. They come first.
    pub parameters: u32,
    /// The most arguments that anything is called with.
    pub most_arguments: usize,
    /// Whether it calls a C function that takes any number of them.
    pub variadic: bool,
    pub blocks: u32,
    /// The instructions that join ways, with their blocks.
    pub joins: Vec<(u32, u32)>,
}

/// What a name stands for: operands in `Function::operands`.
type Named = List;

/// Names of one function. Nearly all are a letter and a number, which makes a table do.
#[derive(Default)]
struct Names<'a> {
    numbered: Numbered,
    others: Vec<(&'a [u8], Named)>,
}

#[derive(Default)]
struct Numbered {
    tables: [Vec<(u32, Named)>; 4],
    /// The function that the entries of the tables belong to.
    current: u32,
}

impl<'a> Names<'a> {
    fn clear(&mut self) {
        self.numbered.current += 1;
        self.others.clear();
    }

    fn numbered(name: &[u8]) -> Option<(usize, usize)> {
        let kind = b"vstp".iter().position(|letter| Some(letter) == name.first())?;
        let number = number_of(&name[1..])?;
        Some((kind, number))
    }

    fn set(&mut self, name: &'a [u8], named: Named) {
        match Self::numbered(name) {
            Some((kind, number)) => {
                let table = &mut self.numbered.tables[kind];
                if table.len() <= number {
                    table.resize(number + 1, (0, (0, 0)));
                }
                table[number] = (self.numbered.current, named);
            }
            None => self.others.push((name, named)),
        }
    }

    fn get(&self, name: &[u8]) -> Option<Named> {
        match Self::numbered(name) {
            Some((kind, number)) => self.numbered.tables[kind].get(number).filter(|(function, _)| *function == self.numbered.current).map(|(_, named)| *named),
            None => self.others.iter().rev().find(|(other, _)| *other == name).map(|(_, named)| *named),
        }
    }
}

/// The number that `digits` say, if it is one that a table can have.
fn number_of(digits: &[u8]) -> Option<usize> {
    if digits.is_empty() || digits.len() > 7 {
        return None;
    }
    digits.iter().try_fold(0, |n, digit| digit.is_ascii_digit().then(|| n * 10 + usize::from(digit - b'0')))
}

/// Text or numbers with a name.
pub struct Data {
    pub symbol: Symbol,
    pub bytes: Range<usize>,
}

/// Why something could not be read: the rest of the text there.
pub type Problem = String;

/// What was read so far of a module besides functions.
#[derive(Default)]
pub struct Globals {
    /// Names of symbols that are not numbered.
    pub names: Vec<Box<[u8]>>,
    symbols: Map<Box<[u8]>, Symbol>,
    /// Constants, and memory that starts out as zeros.
    pub constants: Vec<Data>,
    pub bytes: Vec<u8>,
    pub zeros: Vec<(Symbol, usize)>,
    /// Where in the bytes an address belongs.
    pub addresses: Vec<(usize, Symbol)>,
    /// The sizes of the types that have names.
    types: Map<Box<[u8]>, usize>,
    /// Kept for the next function, so that it does not need new memory.
    tables: [Numbered; 2],
}

pub struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    globals: &'a mut Globals,
    values: Names<'a>,
    blocks: Names<'a>,
    block: u32,
}

impl Drop for Reader<'_> {
    fn drop(&mut self) {
        self.globals.tables = [&mut self.values, &mut self.blocks].map(|names| std::mem::take(&mut names.numbered));
    }
}

impl<'a> Reader<'a> {
    /// Reads the next part of a module.
    pub fn new(text: &'a str, globals: &'a mut Globals) -> Reader<'a> {
        let [values, blocks] = std::mem::take(&mut globals.tables).map(|numbered| Names { numbered, others: Vec::new() });
        Reader { text: text.as_bytes(), at: 0, globals, values, blocks, block: 0 }
    }

    /// Reads up to the end of the next function, or to the end of the text and returns false.
    pub fn function(&mut self, f: &mut Function) -> Result<bool, Problem> {
        loop {
            match self.text.get(self.at) {
                None => return Ok(false),
                Some(b'\n' | b' ') => self.at += 1,
                Some(b'@') => self.global().ok_or_else(|| self.problem())?,
                Some(b'%') => self.type_definition().ok_or_else(|| self.problem())?,
                Some(b'd') if self.word(b"declare") => self.declaration().ok_or_else(|| self.problem())?,
                Some(b'd') if self.word(b"define") => {
                    if self.definition(f).ok_or_else(|| self.problem())? {
                        return Ok(true);
                    }
                }
                Some(b'!') => self.line(),
                Some(_) => return Err(self.problem()),
            }
        }
    }

    fn problem(&self) -> Problem {
        let start = self.text[..self.at.min(self.text.len())].iter().rposition(|b| *b == b'\n').map_or(0, |at| at + 1);
        let line = self.text[start..].split(|b| *b == b'\n').next().unwrap_or(b"");
        format!("{} (at {})", String::from_utf8_lossy(line), self.at.saturating_sub(start))
    }

    // ---- words ----

    fn peek(&self) -> u8 {
        self.text.get(self.at).copied().unwrap_or(b'\n')
    }

    fn spaces(&mut self) {
        while self.peek() == b' ' {
            self.at += 1;
        }
    }

    fn line(&mut self) {
        while self.at < self.text.len() && self.text[self.at] != b'\n' {
            self.at += 1;
        }
        self.at += 1;
    }

    /// Goes over `expected` if it comes next, as a whole word.
    fn word(&mut self, expected: &[u8]) -> bool {
        self.spaces();
        let end = self.at + expected.len();
        let found = self.text.get(self.at..end) == Some(expected) && !self.text.get(end).is_some_and(|b| b.is_ascii_alphanumeric());
        if found {
            self.at = end;
        }
        found
    }

    fn symbol(&mut self, expected: u8) -> Option<()> {
        self.spaces();
        (self.peek() == expected).then(|| self.at += 1)
    }

    fn comma(&mut self) -> bool {
        self.symbol(b',').is_some()
    }

    /// The letters, digits, dots and underscores that come next.
    fn name(&mut self) -> &'a [u8] {
        let start = self.at;
        while matches!(self.peek(), b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'_') {
            self.at += 1;
        }
        &self.text[start..self.at]
    }

    fn next_word(&mut self) -> &'a [u8] {
        self.spaces();
        self.name()
    }

    fn integer(&mut self) -> Option<i128> {
        self.spaces();
        let negative = self.peek() == b'-';
        if negative {
            self.at += 1;
        }
        let start = self.at;
        let mut n = 0i128;
        while self.peek().is_ascii_digit() {
            n = n.checked_mul(10)? + i128::from(self.peek() - b'0');
            self.at += 1;
        }
        (self.at > start).then_some(if negative { -n } else { n })
    }

    fn count(&mut self) -> Option<u32> {
        self.integer()?.try_into().ok()
    }

    // ---- types and operands ----

    fn ty(&mut self) -> Option<Type> {
        self.spaces();
        if self.symbol(b'[').is_some() {
            let count = self.count().filter(|count| *count as usize <= MOST)? as u8;
            self.word(b"x").then_some(())?;
            let item = self.scalar()?;
            self.symbol(b']')?;
            return Some(Type { parts: [item; MOST], count, fields: std::array::from_fn(|field| count.min(field as u8)) });
        }
        if self.peek() != b'{' {
            return match self.name() {
                b"void" => Some(Type::VOID),
                name => scalar(name).map(Type::one),
            };
        }
        self.at += 1;
        let (mut ty, mut fields) = (Type::VOID, 0);
        loop {
            let field = self.ty()?;
            for part in field.parts() {
                *ty.parts.get_mut(ty.count as usize)? = *part;
                ty.count += 1;
            }
            fields += 1;
            *ty.fields.get_mut(fields)? = ty.count;
            if !self.comma() {
                break;
            }
        }
        self.symbol(b'}')?;
        Some(ty)
    }

    fn scalar(&mut self) -> Option<Scalar> {
        let ty = self.ty()?;
        (ty.count == 1).then_some(ty.parts[0])
    }

    fn global_name(&mut self) -> Option<Symbol> {
        self.symbol(b'@')?;
        let quoted = self.peek() == b'"';
        let name = if quoted {
            let start = self.at + 1;
            let end = start + self.text[start..].iter().position(|b| *b == b'"')?;
            self.at = end + 1;
            &self.text[start..end]
        } else {
            self.name()
        };
        let numbered = |name: &[u8]| number_of(name).map(|n| n as u32);
        let symbol = if quoted {
            numbered(&name[name.iter().rposition(|b| *b == b':')? + 1..]).map(Symbol::Function)
        } else if let Some(dot) = name.iter().position(|b| *b == b'.') {
            let kind: Option<fn(u32) -> Symbol> = match &name[..dot] {
                b"text" | b"items" => Some(Symbol::Text),
                b"drop" => Some(Symbol::Drop),
                b"dropBox" => Some(Symbol::DropBox),
                b"table" => Some(Symbol::Table),
                b"forC" => Some(Symbol::ForC),
                _ => None,
            };
            kind.zip(numbered(&name[dot + 1..])).map(|(kind, number)| kind(number))
        } else {
            None
        };
        Some(symbol.unwrap_or_else(|| self.named(name, Symbol::Named)))
    }

    /// The symbol that `name` stands for, or a new one of this kind.
    fn named(&mut self, name: &[u8], kind: fn(u32) -> Symbol) -> Symbol {
        if let Some(symbol) = self.globals.symbols.get(name) {
            return *symbol;
        }
        let symbol = kind(self.globals.names.len() as u32);
        self.globals.names.push(name.into());
        self.globals.symbols.insert(name.into(), symbol);
        symbol
    }

    /// The operands that make up a value of type `ty`.
    fn operands(&mut self, f: &mut Function, ty: Type) -> Option<List> {
        self.spaces();
        let start = f.operands.len() as u32;
        match self.peek() {
            b'%' => {
                self.at += 1;
                let name = self.name();
                return self.values.get(name).filter(|(_, count)| *count == u32::from(ty.count));
            }
            b'@' => {
                let symbol = self.global_name()?;
                f.operands.push(Operand::Symbol(symbol, 0));
            }
            b'{' => {
                self.at += 1;
                let mut parts = Vec::new();
                loop {
                    let ty = self.ty()?;
                    let (from, count) = self.operands(f, ty)?;
                    parts.extend_from_slice(&f.operands[from as usize..(from + count) as usize]);
                    if !self.comma() {
                        break;
                    }
                }
                self.symbol(b'}')?;
                let start = f.operands.len() as u32;
                f.operands.extend(parts);
                return Some((start, u32::from(ty.count)));
            }
            b'-' | b'0'..=b'9' => {
                let scalar = ty.parts[0];
                let constant = if scalar.is_float() { self.float(scalar)? } else { scalar.cut(self.integer()? as u64) };
                f.operands.push(Operand::Constant(constant));
            }
            _ => {
                let constant = match self.name() {
                    b"true" => 1,
                    b"false" | b"null" | b"poison" | b"undef" | b"zeroinitializer" => 0,
                    _ => return None,
                };
                f.operands.extend(ty.parts().iter().map(|_| Operand::Constant(constant)));
            }
        }
        Some((start, u32::from(ty.count)))
    }

    /// A float as the bits of a `double`, or what little is written in another way.
    fn float(&mut self, scalar: Scalar) -> Option<u64> {
        let hexadecimal = self.text[self.at..].strip_prefix(b"0x");
        let value = match hexadecimal {
            Some(digits) => {
                let count = digits.iter().take_while(|b| b.is_ascii_hexdigit()).count();
                self.at += 2 + count;
                f64::from_bits(u64::from_str_radix(str::from_utf8(&digits[..count]).ok()?, 16).ok()?)
            }
            None => {
                let start = self.at;
                while matches!(self.peek(), b'-' | b'+' | b'.' | b'e' | b'0'..=b'9') {
                    self.at += 1;
                }
                str::from_utf8(&self.text[start..self.at]).ok()?.parse().ok()?
            }
        };
        Some(if scalar == Scalar::F32 { u64::from((value as f32).to_bits()) } else { value.to_bits() })
    }

    fn operand(&mut self, f: &mut Function, scalar: Scalar) -> Option<Operand> {
        let (at, _) = self.operands(f, Type::one(scalar))?;
        Some(f.operands[at as usize])
    }

    /// A type and an operand of it.
    fn typed(&mut self, f: &mut Function) -> Option<(Scalar, Operand)> {
        let scalar = self.scalar()?;
        Some((scalar, self.operand(f, scalar)?))
    }

    fn block(&mut self, f: &mut Function) -> Option<u32> {
        self.word(b"label").then_some(())?;
        self.block_name(f)
    }

    fn block_name(&mut self, f: &mut Function) -> Option<u32> {
        self.symbol(b'%')?;
        let name = self.name();
        Some(self.block_of(f, name))
    }

    fn block_of(&mut self, f: &mut Function, name: &'a [u8]) -> u32 {
        // The code generator numbers them as well, but with whole words in front.
        let digits = name.iter().rev().take_while(|b| b.is_ascii_digit()).count();
        let number = &name[name.len() - digits..];
        let numbered = number_of(number).filter(|_| digits < name.len());
        if let Some(number) = numbered {
            let current = self.blocks.numbered.current;
            let table = &mut self.blocks.numbered.tables[0];
            if table.len() <= number {
                table.resize(number + 1, (0, (0, 0)));
            }
            // Two blocks of a function never have the same number.
            let (function, (block, first)) = table[number];
            if function != current {
                table[number] = (current, (f.blocks, u32::from(name[0])));
                f.blocks += 1;
                return f.blocks - 1;
            }
            if first == u32::from(name[0]) {
                return block;
            }
        }
        if let Some((block, _)) = self.blocks.others.iter().find(|(other, _)| *other == name).map(|(_, named)| *named) {
            return block;
        }
        self.blocks.others.push((name, (f.blocks, 0)));
        f.blocks += 1;
        f.blocks - 1
    }

    // ---- the whole text ----

    fn declaration(&mut self) -> Option<()> {
        while self.peek() != b'@' {
            if self.peek() == b'\n' {
                return None;
            }
            self.at += 1;
        }
        self.at += 1;
        let name = self.name();
        self.named(name, Symbol::External);
        self.line();
        Some(())
    }

    fn type_definition(&mut self) -> Option<()> {
        self.at += 1;
        let name = self.name();
        self.symbol(b'=')?;
        self.word(b"type").then_some(())?;
        let size = self.size()?;
        self.globals.types.insert(name.into(), size);
        Some(())
    }

    /// Reads a type of a constant and returns how large it is. Nothing is between the parts of one.
    fn size(&mut self) -> Option<usize> {
        self.spaces();
        match self.peek() {
            b'%' => {
                self.at += 1;
                let name = self.name();
                self.globals.types.get(name).copied()
            }
            b'[' => {
                self.at += 1;
                let count = self.count()? as usize;
                self.word(b"x").then_some(())?;
                let size = count.checked_mul(self.size()?)?;
                self.symbol(b']')?;
                Some(size)
            }
            b'<' => {
                self.at += 1;
                self.symbol(b'{')?;
                let mut size = self.size()?;
                while self.comma() {
                    size += self.size()?;
                }
                self.symbol(b'}')?;
                self.symbol(b'>')?;
                Some(size)
            }
            _ => self.scalar().map(|scalar| scalar.size() as usize),
        }
    }

    fn global(&mut self) -> Option<()> {
        let symbol = self.global_name()?;
        self.symbol(b'=')?;
        while matches!(self.peek(), b' ' | b'a'..=b'z' | b'_') && !matches!(self.text[self.at..], [b'p', b't', b'r', ..] | [b'i', b'6', b'4', ..]) {
            self.at += 1;
        }
        let ty = self.at;
        let size = self.size()?;
        // Everything else ends up where the program can only read.
        if self.word(b"zeroinitializer") || self.word(b"null") || self.word(b"0") {
            self.globals.zeros.push((symbol, size));
            self.line();
            return Some(());
        }
        self.spaces();
        if self.peek() != b'c' {
            // Numbers have to be where a load of eight bytes may be.
            self.globals.bytes.resize(self.globals.bytes.len().next_multiple_of(8), 0);
        }
        let start = self.globals.bytes.len();
        self.at = ty;
        self.constant()?;
        self.globals.constants.push(Data { symbol, bytes: start..self.globals.bytes.len() });
        self.line();
        Some(())
    }

    /// Reads a type and a value of it, and writes that as it is in memory.
    fn constant(&mut self) -> Option<()> {
        self.spaces();
        let scalar = if matches!(self.peek(), b'%' | b'[' | b'<') { None } else { Some(self.scalar()?) };
        let size = scalar.map_or_else(|| self.size(), |scalar| Some(scalar.size() as usize))?;
        let start = self.globals.bytes.len();
        self.spaces();
        match (self.peek(), scalar) {
            (b'<', _) => {
                self.at += 1;
                self.symbol(b'{')?;
                self.constants(b'}')?;
                self.symbol(b'>')?;
            }
            (b'[', _) => {
                self.at += 1;
                self.constants(b']')?;
            }
            (b'c', _) => {
                self.at += 1;
                self.characters()?;
            }
            (b'@', _) => {
                let symbol = self.global_name()?;
                self.globals.addresses.push((start, symbol));
                self.globals.bytes.extend_from_slice(&[0; 8]);
            }
            (b'-' | b'0'..=b'9', Some(scalar)) => {
                let n = if scalar.is_float() { self.float(scalar)? } else { self.integer()? as u64 };
                self.globals.bytes.extend_from_slice(&n.to_le_bytes()[..size]);
            }
            _ => {
                let byte = match self.name() {
                    b"true" => 1,
                    b"false" | b"null" | b"zeroinitializer" => 0,
                    _ => return None,
                };
                self.globals.bytes.push(byte);
                self.globals.bytes.resize(start + size, 0);
            }
        }
        (self.globals.bytes.len() - start == size).then_some(())
    }

    fn constants(&mut self, end: u8) -> Option<()> {
        self.constant()?;
        while self.comma() {
            self.constant()?;
        }
        self.symbol(end)
    }

    fn characters(&mut self) -> Option<()> {
        self.symbol(b'"')?;
        loop {
            let rest = &self.text[self.at..];
            let plain = rest.iter().position(|b| matches!(b, b'"' | b'\\'))?;
            self.globals.bytes.extend_from_slice(&rest[..plain]);
            self.at += plain + 1;
            if rest[plain] == b'"' {
                return Some(());
            }
            let digits = str::from_utf8(rest.get(plain + 1..plain + 3)?).ok()?;
            self.globals.bytes.push(u8::from_str_radix(digits, 16).ok()?);
            self.at += 2;
        }
    }

    /// Returns false for a function that is an instruction here.
    fn definition(&mut self, f: &mut Function) -> Option<bool> {
        // No code from here relies on a function to keep more registers than others do, so that needs nothing special.
        while self.word(b"internal") || self.word(b"preserve_mostcc") || self.word(b"zeroext") {}
        let signed = self.word(b"signext");
        let result = self.ty()?;
        let symbol = self.global_name()?;
        f.symbol = Some(symbol);
        f.instructions.clear();
        f.operands.clear();
        f.arguments.clear();
        f.values.clear();
        f.slots.clear();
        f.joins.clear();
        (f.blocks, f.most_arguments, f.variadic, self.block) = (0, 0, false, 0);
        self.values.clear();
        self.blocks.clear();
        self.symbol(b'(')?;
        let mut parameters = Vec::new();
        while self.symbol(b')').is_none() {
            let ty = self.ty()?;
            if let Symbol::ForC(_) = symbol {
                // What C passes and in which way depends on these, so nothing unknown may be among them.
                let (result, _) = self.promises()?;
                parameters.extend(ty.roles(result));
                self.spaces();
            } else {
                while !matches!(self.peek(), b'%' | b'\n') {
                    self.at += 1;
                }
            }
            self.symbol(b'%')?;
            let name = self.name();
            self.make(f, name, ty);
            self.comma();
        }
        f.parameters = f.values.len() as u32;
        f.from_c = matches!(symbol, Symbol::ForC(_)).then_some(FromC { parameters, signed, result });
        // Attributes, up to the body, which can start in the same line.
        while self.peek() != b'{' {
            self.at += 1;
        }
        self.at += 1;
        if let Symbol::Named(name) = symbol && *self.globals.names[name as usize] == *HIGH {
            self.at += self.text[self.at..].iter().position(|b| *b == b'}')? + 1;
            return Some(false);
        }
        // The first instruction has number 1, so that 0 can mean that nothing uses a value.
        f.instructions.push(Instruction::Label(0));
        f.blocks = 1;
        let mut first = true;
        loop {
            while matches!(self.peek(), b' ' | b'\n') {
                self.at += 1;
            }
            match self.peek() {
                b'}' => {
                    self.at += 1;
                    return Some(true);
                }
                b'%' => self.assignment(f)?,
                _ => {
                    let start = self.at;
                    let word = self.name();
                    if self.peek() == b':' {
                        self.at += 1;
                        // The block that the function starts with may have a name.
                        if first && f.blocks == 1 {
                            self.blocks.others.push((word, (0, 0)));
                        } else {
                            self.block = self.block_of(f, word);
                            f.instructions.push(Instruction::Label(self.block));
                        }
                    } else {
                        self.at = start;
                        self.statement(f)?;
                    }
                }
            }
            first = false;
            if self.peek() == b'}' {
                continue;
            }
            // What follows is only for LLVM, unless it is a word: that would be an instruction.
            if self.peek().is_ascii_alphabetic() {
                return None;
            }
            while !matches!(self.peek(), b'\n' | b'}') && !self.instruction_follows() {
                self.at += 1;
            }
        }
    }

    /// What is said about an argument or parameter after its type: the register, if it is the address for a result of C, and
    /// whether C wants a small number with its sign. Stops at the first unknown word.
    fn promises(&mut self) -> Option<(Option<u8>, bool)> {
        let result = self.result_address()?;
        let mut signed = false;
        loop {
            if self.word(b"signext") {
                signed = true;
            } else if self.word(b"align") {
                self.count()?;
            } else if self.word(b"alignstack") {
                self.symbol(b'(')?;
                self.count()?;
                self.symbol(b')')?;
            } else if !(self.word(b"zeroext") || self.word(b"noalias") || self.word(b"nocapture")) {
                return Some((result, signed));
            }
        }
    }

    /// The register for an address where a C function puts its result, if this is one. Fails for what no register is for.
    fn result_address(&mut self) -> Option<Option<u8>> {
        if self.word(b"byval") {
            return None;
        }
        if !self.word(b"sret") {
            return Some(None);
        }
        self.symbol(b'(')?;
        self.size()?;
        self.symbol(b')')?;
        Some(Some(RESULT_ADDRESS?))
    }

    /// Short functions have several instructions in a line.
    fn instruction_follows(&self) -> bool {
        self.peek() == b' ' && matches!(self.text[self.at + 1..], [b'r', b'e', b't', b' ', ..] | [b'u', b'n', b'r', b'e', b'a', b'c', b'h', ..])
    }

    /// Gives a name to new values.
    fn make(&mut self, f: &mut Function, name: &'a [u8], ty: Type) -> u32 {
        let first = f.values.len() as u32;
        let start = f.operands.len() as u32;
        for part in 0..u32::from(ty.count) {
            f.values.push(Life { block: self.block, last: 0, crosses: false });
            f.operands.push(Operand::Value(first + part, 0));
        }
        self.values.set(name, (start, u32::from(ty.count)));
        first
    }

    /// Notes that the instruction that is added next uses a value.
    fn uses(&self, f: &mut Function, operand: Operand) {
        if let Operand::Value(id, _) = operand {
            let life = &mut f.values[id as usize];
            life.last = f.instructions.len() as u32;
            life.crosses |= life.block != self.block;
        }
    }

    fn uses_all(&self, f: &mut Function, (start, count): List) {
        for at in start..start + count {
            self.uses(f, f.operands[at as usize]);
        }
    }

    fn alias(&mut self, f: &mut Function, name: &'a [u8], operand: Operand) {
        f.operands.push(operand);
        self.values.set(name, (f.operands.len() as u32 - 1, 1));
    }

    fn assignment(&mut self, f: &mut Function) -> Option<()> {
        self.at += 1;
        let name = self.name();
        self.symbol(b'=')?;
        let op = self.next_word();
        let instruction = match op {
            b"load" => {
                let ordered = self.word(b"atomic");
                let ty = self.ty()?;
                self.comma().then_some(())?;
                let (_, from) = self.typed(f)?;
                self.uses(f, from);
                Instruction::Load { to: self.make(f, name, ty), ty, from, ordered }
            }
            b"alloca" => {
                self.spaces();
                let (size, align) = if self.peek() == b'[' {
                    self.at += 1;
                    let count = self.count()?;
                    self.word(b"x").then_some(())?;
                    let item = self.scalar()?;
                    self.symbol(b']')?;
                    self.comma().then_some(())?;
                    self.word(b"align").then_some(())?;
                    (count * item.size(), self.count()?)
                } else {
                    let ty = self.ty()?;
                    let end = ty.places().last().map_or(0, |(part, at)| at as u32 + part.size());
                    (end, ty.parts().iter().map(|part| part.size()).max()?)
                };
                f.slots.push((size, align));
                self.alias(f, name, Operand::Slot(f.slots.len() as u32 - 1, 0));
                return Some(());
            }
            b"getelementptr" => {
                self.word(b"inbounds");
                self.spaces();
                let size = if self.peek() == b'[' {
                    self.at += 1;
                    let count = self.count()?;
                    self.word(b"x").then_some(())?;
                    let size = count * self.scalar()?.size();
                    self.symbol(b']')?;
                    size
                } else {
                    self.scalar()?.size()
                };
                self.comma().then_some(())?;
                let (_, base) = self.typed(f)?;
                self.comma().then_some(())?;
                let (_, index) = self.typed(f)?;
                if let Operand::Constant(index) = index
                    && let Some(plus) = (index as i64).checked_mul(i64::from(size)).and_then(|plus| i32::try_from(plus).ok())
                    && let Some(moved) = moved(base, plus)
                {
                    self.alias(f, name, moved);
                    return Some(());
                }
                self.uses(f, base);
                self.uses(f, index);
                Instruction::Index { to: self.make(f, name, Type::one(Scalar::Pointer)), base, size, index }
            }
            b"extractvalue" => {
                let ty = self.ty()?;
                let (start, _) = self.operands(f, ty)?;
                self.comma().then_some(())?;
                let field = ty.field(self.count()? as usize);
                self.values.set(name, (start + field.start as u32, field.len() as u32));
                return Some(());
            }
            b"insertvalue" => {
                let ty = self.ty()?;
                let (whole, count) = self.operands(f, ty)?;
                self.comma().then_some(())?;
                let part = self.ty()?;
                let (from, _) = self.operands(f, part)?;
                self.comma().then_some(())?;
                let field = ty.field(self.count()? as usize);
                let start = f.operands.len();
                f.operands.extend_from_within(whole as usize..(whole + count) as usize);
                for (at, part) in field.enumerate() {
                    f.operands[start + part] = f.operands[from as usize + at];
                }
                self.values.set(name, (start as u32, count));
                return Some(());
            }
            b"icmp" => {
                let test = match self.next_word() {
                    b"eq" => Test::Equal,
                    b"ne" => Test::NotEqual,
                    b"slt" => Test::Less,
                    b"sle" => Test::LessEqual,
                    b"sgt" => Test::Greater,
                    b"sge" => Test::GreaterEqual,
                    b"ult" => Test::Below,
                    b"ule" => Test::BelowEqual,
                    b"ugt" => Test::Above,
                    b"uge" => Test::AboveEqual,
                    _ => return None,
                };
                let (ty, a, b) = self.pair(f)?;
                Instruction::Compare { test, ty, to: self.make(f, name, Type::one(Scalar::I1)), a, b }
            }
            b"fcmp" => {
                let test = match self.next_word() {
                    b"oeq" => Test::Equal,
                    b"une" => Test::NotEqual,
                    b"olt" => Test::Less,
                    b"ole" => Test::LessEqual,
                    b"ogt" => Test::Greater,
                    b"oge" => Test::GreaterEqual,
                    _ => return None,
                };
                let (ty, a, b) = self.pair(f)?;
                Instruction::CompareFloat { test, ty, to: self.make(f, name, Type::one(Scalar::I1)), a, b }
            }
            b"fadd" | b"fsub" | b"fmul" | b"fdiv" => {
                let op = match op {
                    b"fadd" => FloatBinary::Add,
                    b"fsub" => FloatBinary::Sub,
                    b"fmul" => FloatBinary::Mul,
                    _ => FloatBinary::Div,
                };
                let (ty, a, b) = self.pair(f)?;
                Instruction::Float { op, ty, to: self.make(f, name, Type::one(ty)), a, b }
            }
            b"frem" => {
                let (ty, a, b) = self.pair(f)?;
                let helper: &[u8] = if ty == Scalar::F32 { b"native.remainder32" } else { b"native.remainder64" };
                self.helper(f, name, helper, &[a, b], ty)
            }
            b"fneg" => {
                let (ty, a) = self.typed(f)?;
                self.uses(f, a);
                Instruction::Negate { ty, to: self.make(f, name, Type::one(ty)), a }
            }
            b"zext" | b"ptrtoint" | b"inttoptr" => {
                self.word(b"nneg");
                let (_, a) = self.typed(f)?;
                self.word(b"to").then_some(())?;
                self.scalar()?;
                self.alias(f, name, a);
                return Some(());
            }
            b"trunc" | b"sext" | b"sitofp" | b"uitofp" | b"fpext" | b"fptrunc" => {
                self.word(b"nuw");
                let (from, a) = self.typed(f)?;
                self.word(b"to").then_some(())?;
                let into = self.scalar()?;
                if let (b"uitofp", Scalar::I64) = (op, from) {
                    let helper: &[u8] = if into == Scalar::F32 { b"native.float32" } else { b"native.float64" };
                    self.helper(f, name, helper, &[a], into)
                } else {
                    let a = if let (b"sitofp", Scalar::I8 | Scalar::I16 | Scalar::I32) = (op, from) {
                        self.uses(f, a);
                        let to = self.make(f, b"", Type::one(Scalar::I64));
                        f.instructions.push(Instruction::Extend { from, into: Scalar::I64, to, a });
                        Operand::Value(to, 0)
                    } else {
                        a
                    };
                    self.uses(f, a);
                    let to = self.make(f, name, Type::one(into));
                    match op {
                        b"trunc" => Instruction::Narrow { into, to, a },
                        b"sext" => Instruction::Extend { from, into, to, a },
                        // Without a sign, a number of up to 32 bits is the same as one with a sign and more bits.
                        b"sitofp" | b"uitofp" => Instruction::FromSigned { into, to, a },
                        _ => Instruction::Convert { from, to, a },
                    }
                }
            }
            b"select" => {
                let (_, condition) = self.typed(f)?;
                self.comma().then_some(())?;
                let ty = self.ty()?;
                let yes = self.operands(f, ty)?;
                self.comma().then_some(())?;
                self.ty()?;
                let no = self.operands(f, ty)?;
                self.uses(f, condition);
                self.uses_all(f, yes);
                self.uses_all(f, no);
                Instruction::Select { to: self.make(f, name, ty), condition, yes, no }
            }
            b"phi" => {
                let ty = self.ty()?;
                let mut ways = Vec::new();
                loop {
                    self.symbol(b'[')?;
                    let (start, count) = self.operands(f, ty)?;
                    self.comma().then_some(())?;
                    let block = self.block_name(f)?;
                    self.symbol(b']')?;
                    ways.push(Operand::Constant(u64::from(block)));
                    for at in start..start + count {
                        let operand = f.operands[at as usize];
                        if let Operand::Value(id, _) = operand {
                            f.values[id as usize].crosses = true;
                        }
                        ways.push(operand);
                    }
                    if !self.comma() {
                        break;
                    }
                }
                let list = (f.operands.len() as u32, ways.len() as u32);
                f.operands.extend(ways);
                f.joins.push((self.block, f.instructions.len() as u32));
                let to = self.make(f, name, ty);
                f.values[to as usize..].iter_mut().for_each(|life| life.crosses = true);
                Instruction::Join { to, parts: u32::from(ty.count), ways: list }
            }
            b"call" | b"tail" => {
                if op == b"tail" {
                    self.word(b"call").then_some(())?;
                }
                return self.call(f, name);
            }
            b"atomicrmw" => {
                let op = self.next_word();
                let (_, place) = self.typed(f)?;
                self.comma().then_some(())?;
                let (ty, value) = self.typed(f)?;
                (ty == Scalar::I64).then_some(())?;
                self.uses(f, place);
                self.uses(f, value);
                let to = self.make(f, name, Type::one(ty));
                match op {
                    b"add" => Instruction::AtomicAdd { to, place, value },
                    b"xchg" => Instruction::AtomicSwap { to, place, value },
                    _ => return None,
                }
            }
            b"cmpxchg" => {
                let (_, place) = self.typed(f)?;
                self.comma().then_some(())?;
                let (ty, old) = self.typed(f)?;
                self.comma().then_some(())?;
                let (_, new) = self.typed(f)?;
                (ty == Scalar::I64).then_some(())?;
                [place, old, new].into_iter().for_each(|operand| self.uses(f, operand));
                let both = Type { parts: [Scalar::I64, Scalar::I1, Scalar::I64, Scalar::I64], count: 2, fields: [0, 1, 2, 2, 2] };
                Instruction::AtomicReplace { to: self.make(f, name, both), place, old, new }
            }
            _ => {
                let op = match op {
                    b"add" => Binary::Add,
                    b"sub" => Binary::Sub,
                    b"mul" => Binary::Mul,
                    b"and" => Binary::And,
                    b"or" => Binary::Or,
                    b"xor" => Binary::Xor,
                    b"shl" => Binary::Shl,
                    b"lshr" => Binary::ShrUnsigned,
                    b"ashr" => Binary::ShrSigned,
                    b"udiv" => Binary::DivUnsigned,
                    b"sdiv" => Binary::DivSigned,
                    b"urem" => Binary::RemUnsigned,
                    b"srem" => Binary::RemSigned,
                    _ => return None,
                };
                while self.word(b"nuw") || self.word(b"nsw") || self.word(b"exact") {}
                let (ty, a, b) = self.pair(f)?;
                Instruction::Binary { op, ty, to: self.make(f, name, Type::one(ty)), a, b }
            }
        };
        f.instructions.push(instruction);
        Some(())
    }

    /// Two operands of the same type.
    fn pair(&mut self, f: &mut Function) -> Option<(Scalar, Operand, Operand)> {
        let (ty, a) = self.typed(f)?;
        self.comma().then_some(())?;
        let b = self.operand(f, ty)?;
        self.uses(f, a);
        self.uses(f, b);
        Some((ty, a, b))
    }

    /// A call of one of the functions in `amy_native` for what takes many instructions.
    fn helper(&mut self, f: &mut Function, name: &'a [u8], helper: &'static [u8], operands: &[Operand], ty: Scalar) -> Instruction {
        let start = f.arguments.len() as u32;
        for operand in operands {
            self.uses(f, *operand);
            f.arguments.push(Argument { ty: Scalar::I64, role: Role::First(1), operand: *operand, signed: false });
        }
        let callee = Callee::Symbol(self.named(helper, Symbol::External));
        f.most_arguments = f.most_arguments.max(operands.len());
        let to = self.make(f, name, Type::one(ty));
        // As an integer, since these take and return bits.
        Instruction::Call { to, ty: Type::one(Scalar::I64), callee, arguments: (start, operands.len() as u32), fixed: None, place: None }
    }

    /// A call after the word itself. Without a result, `name` is empty.
    fn call(&mut self, f: &mut Function, name: &'a [u8]) -> Option<()> {
        while self.word(b"preserve_mostcc") || self.word(b"zeroext") || self.word(b"signext") {}
        let ty = self.ty()?;
        self.spaces();
        let fixed = if self.peek() == b'(' {
            // The type of a function that takes any number of arguments.
            let end = self.text[self.at..].iter().position(|b| *b == b')')?;
            let types = &self.text[self.at..self.at + end];
            self.at += end + 1;
            types.ends_with(b"...").then(|| types.iter().filter(|b| **b == b',').count() as u32)
        } else {
            None
        };
        self.spaces();
        let at = self.at;
        let callee = if self.peek() == b'%' { Callee::Pointer(self.operand(f, Scalar::Pointer)?) } else { Callee::Symbol(self.global_name()?) };
        let called = &self.text[at + 1..self.at];
        self.symbol(b'(')?;
        let start = f.arguments.len();
        while self.symbol(b')').is_none() {
            let ty = self.ty()?;
            let (result, signed) = self.promises()?;
            let (at, count) = self.operands(f, ty)?;
            for ((ty, role), at) in ty.roles(result).zip(at..at + count) {
                f.arguments.push(Argument { ty, role, operand: f.operands[at as usize], signed });
            }
            self.comma();
        }
        if let Callee::Symbol(Symbol::Named(_) | Symbol::External(_)) = callee {
            let argument = |number: usize| f.arguments[start + number].operand;
            let instruction = if called == HIGH {
                let (a, b) = (argument(0), argument(1));
                self.uses(f, a);
                self.uses(f, b);
                Some(Instruction::High { to: self.make(f, name, ty), a, b })
            } else if called.starts_with(b"llvm.memcpy.") {
                let (to, from, size) = (argument(0), argument(1), argument(2));
                f.arguments.truncate(start + 3);
                match size {
                    Operand::Constant(size) if size <= INLINE => {
                        self.uses(f, to);
                        self.uses(f, from);
                        Some(Instruction::Copy { to, from, size: size as u32 })
                    }
                    _ => {
                        let callee = Callee::Symbol(self.named(b"memcpy", Symbol::External));
                        self.add_call(f, name, Type::VOID, callee, start, None, None);
                        return Some(());
                    }
                }
            } else if called.starts_with(b"llvm.memset.") {
                f.arguments.truncate(start + 3);
                let callee = Callee::Symbol(self.named(b"memset", Symbol::External));
                self.add_call(f, name, Type::VOID, callee, start, None, None);
                return Some(());
            } else if called.starts_with(b"llvm.fpto") {
                let small = called.ends_with(b"f32");
                let (into, helper): (Scalar, &'static [u8]) = match (called[9], self.scalar_in(called)?) {
                    (b's', Scalar::I64) => (Scalar::I64, if small { b"native.signed64of32" } else { b"native.signed64" }),
                    (b's', Scalar::I32) => (Scalar::I32, if small { b"native.signed32of32" } else { b"native.signed32" }),
                    (b'u', Scalar::I64) => (Scalar::I64, if small { b"native.unsigned64of32" } else { b"native.unsigned64" }),
                    (b'u', Scalar::I32) => (Scalar::I32, if small { b"native.unsigned32of32" } else { b"native.unsigned32" }),
                    (b'u', Scalar::I8) => (Scalar::I8, if small { b"native.unsigned8of32" } else { b"native.unsigned8" }),
                    (b's', Scalar::I8) => (Scalar::I8, if small { b"native.signed8of32" } else { b"native.signed8" }),
                    (b'u', Scalar::I16) => (Scalar::I16, if small { b"native.unsigned16of32" } else { b"native.unsigned16" }),
                    (b's', Scalar::I16) => (Scalar::I16, if small { b"native.signed16of32" } else { b"native.signed16" }),
                    _ => return None,
                };
                let a = argument(0);
                f.arguments.truncate(start);
                Some(self.helper(f, name, helper, &[a], into))
            } else if let b"llvm.minimum.f64" | b"llvm.maximum.f64" = called {
                let (a, b) = (argument(0), argument(1));
                f.arguments.truncate(start);
                let helper: &[u8] = if called == b"llvm.minimum.f64" { b"native.minimum" } else { b"native.maximum" };
                Some(self.helper(f, name, helper, &[a, b], Scalar::F64))
            } else if let b"llvm.aarch64.isb" | b"llvm.x86.sse2.pause" = called {
                // It only saves the processor some work.
                f.arguments.truncate(start);
                return Some(());
            } else if called == FRAME {
                Some(Instruction::Frame { to: self.make(f, name, ty) })
            } else if called == CALLS {
                f.arguments.truncate(start);
                let table = self.named(b"amy.calls", Symbol::Named);
                self.alias(f, name, Operand::Symbol(table, 0));
                return Some(());
            } else if called.starts_with(b"llvm.") {
                return None;
            } else {
                None
            };
            if let Some(instruction) = instruction {
                f.instructions.push(instruction);
                return Some(());
            }
        }
        let place = if self.text[self.at..].starts_with(b" [") { Some(self.call_place()?) } else { None };
        // The type names the address for a result too, which does not count.
        let results = f.arguments[start..].iter().filter(|argument| matches!(argument.role, Role::Result(_))).count() as u32;
        self.add_call(f, name, ty, callee, start, fixed.map(|fixed| fixed - results), place);
        Some(())
    }

    /// The number in `[ "deopt"(i32 12) ]`.
    fn call_place(&mut self) -> Option<u32> {
        self.symbol(b'[')?;
        self.symbol(b'"')?;
        self.word(b"deopt").then_some(())?;
        self.symbol(b'"')?;
        self.symbol(b'(')?;
        self.scalar()?;
        let place = self.count()?;
        self.symbol(b')')?;
        self.symbol(b']')?;
        Some(place)
    }

    /// The number type in the name of an intrinsic like `llvm.fptosi.sat.i64.f64`.
    fn scalar_in(&self, name: &[u8]) -> Option<Scalar> {
        name.split(|b| *b == b'.').find_map(|part| scalar(part).filter(|s| !s.is_float()))
    }

    #[allow(clippy::too_many_arguments)]
    fn add_call(&mut self, f: &mut Function, name: &'a [u8], ty: Type, callee: Callee, start: usize, fixed: Option<u32>, place: Option<u32>) {
        for at in start..f.arguments.len() {
            self.uses(f, f.arguments[at].operand);
        }
        if let Callee::Pointer(pointer) = callee {
            self.uses(f, pointer);
        }
        let count = f.arguments.len() - start;
        f.most_arguments = f.most_arguments.max(count);
        f.variadic |= fixed.is_some();
        let to = self.make(f, name, ty);
        f.instructions.push(Instruction::Call { to, ty, callee, arguments: (start as u32, count as u32), fixed, place });
    }

    fn statement(&mut self, f: &mut Function) -> Option<()> {
        let instruction = match self.next_word() {
            b"store" => {
                let ordered = self.word(b"atomic");
                let ty = self.ty()?;
                let values = self.operands(f, ty)?;
                self.comma().then_some(())?;
                let (_, to) = self.typed(f)?;
                self.uses_all(f, values);
                self.uses(f, to);
                Instruction::Store { ty, values, to, ordered }
            }
            b"br" => {
                if self.word(b"label") {
                    Instruction::Jump(self.block_name(f)?)
                } else {
                    let (_, condition) = self.typed(f)?;
                    self.comma().then_some(())?;
                    let yes = self.block(f)?;
                    self.comma().then_some(())?;
                    let no = self.block(f)?;
                    self.uses(f, condition);
                    Instruction::Branch { condition, yes, no }
                }
            }
            b"switch" => {
                let (ty, value) = self.typed(f)?;
                self.comma().then_some(())?;
                let other = self.block(f)?;
                self.symbol(b'[')?;
                let mut cases = Vec::new();
                while self.symbol(b']').is_none() {
                    while matches!(self.peek(), b' ' | b'\n') {
                        self.at += 1;
                    }
                    self.scalar()?;
                    cases.push(Operand::Constant(ty.cut(self.integer()? as u64)));
                    self.comma().then_some(())?;
                    cases.push(Operand::Constant(u64::from(self.block(f)?)));
                    while matches!(self.peek(), b' ' | b'\n') {
                        self.at += 1;
                    }
                }
                self.uses(f, value);
                let list = (f.operands.len() as u32, cases.len() as u32);
                f.operands.extend(cases);
                Instruction::Switch { value, cases: list, other }
            }
            b"ret" => {
                let ty = self.ty()?;
                let values = if ty.count == 0 { (0, 0) } else { self.operands(f, ty)? };
                self.uses_all(f, values);
                Instruction::Return(values)
            }
            b"unreachable" => Instruction::Unreachable,
            b"fence" => {
                // For the atomic store after it. Every one of those here comes after all that is before it anyway.
                if self.word(b"release") {
                    return Some(());
                }
                self.word(b"seq_cst").then_some(Instruction::Fence)?
            }
            b"call" => return self.call(f, b""),
            b"tail" => {
                self.word(b"call").then_some(())?;
                return self.call(f, b"");
            }
            b"musttail" => {
                self.word(b"call").then_some(())?;
                self.call(f, b"")?;
                let Some(Instruction::Call { ty: Type { count: 0, .. }, callee: Callee::Symbol(callee), arguments, .. }) = f.instructions.pop() else { return None };
                Instruction::GoOn { callee, arguments }
            }
            _ => return None,
        };
        f.instructions.push(instruction);
        Some(())
    }
}

/// `operand` with `plus` added, unless that needs an instruction.
fn moved(operand: Operand, plus: i32) -> Option<Operand> {
    Some(match operand {
        Operand::Constant(n) => Operand::Constant(n.wrapping_add_signed(i64::from(plus))),
        Operand::Value(id, before) => Operand::Value(id, before.checked_add(plus)?),
        Operand::Slot(id, before) => Operand::Slot(id, before.checked_add(plus)?),
        Operand::Symbol(symbol, before) => Operand::Symbol(symbol, before.checked_add(plus)?),
    })
}

fn scalar(name: &[u8]) -> Option<Scalar> {
    Some(match name {
        b"ptr" => Scalar::Pointer,
        b"i64" => Scalar::I64,
        b"i8" => Scalar::I8,
        b"i1" => Scalar::I1,
        b"i32" => Scalar::I32,
        b"double" => Scalar::F64,
        b"i16" => Scalar::I16,
        b"float" => Scalar::F32,
        _ => return None,
    })
}
