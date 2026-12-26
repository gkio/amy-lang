//! Translates LLVM IR from `amy_codegen` into machine code in memory, without `clang`.
//!
//! For programs that run only once, like tests, or until their source changes: the code is slower than what LLVM makes of it,
//! but there within microseconds. Whatever this does not know is an error, and then `clang` can do it.
#[cfg(target_arch = "aarch64")]
#[path = "aarch64.rs"]
mod cpu;
#[cfg(target_arch = "x86_64")]
#[path = "x86_64.rs"]
mod cpu;
mod pack;
mod read;
mod translate;

pub use pack::{pack, run};

use amy_ast::intern::Map;
use amy_codegen::Generated;
use amy_codegen::places::Places;
use amy_system::memory::{self, PAGE, Place, Room};
use cpu::Machine;
use read::{Function, Globals, Reader, Symbol};
use std::cell::Cell;
use std::ffi::{CStr, CString};
use translate::Translator;

/// How an address goes into the code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// In full.
    Absolute,
    /// As the distance from where it is used.
    Relative,
    /// As the distance in pages, and then the place in the page.
    #[cfg(target_arch = "aarch64")]
    Page,
}

/// A place in the code that needs the address of something.
#[derive(Debug)]
pub struct Relocation {
    at: u32,
    kind: Kind,
    symbol: Symbol,
    plus: i32,
}

/// Machine code that has no place in memory yet.
#[derive(Default)]
struct Unit {
    machine: Machine,
    functions: Vec<(Symbol, u32)>,
    globals: Globals,
    /// The calls that a failure can come from: where each returns to, and the number of its place in the source.
    calls: Vec<(u32, u32)>,
}

/// Translates a program part by part, as the code generator makes it.
#[derive(Default)]
pub struct Translation {
    unit: Unit,
    /// One of each is used for all functions.
    function: Function,
    translator: Translator,
    /// Why the program cannot be translated.
    problem: Option<String>,
}

impl Translation {
    /// Goes on with a part that ends after a function. Returns whether the program can still be translated.
    pub fn add(&mut self, ir: &str) -> bool {
        self.problem = self.translate(ir).err();
        self.problem.is_none()
    }

    fn translate(&mut self, ir: &str) -> Result<(), String> {
        let Translation { unit, function, translator, .. } = self;
        let mut reader = Reader::new(ir, &mut unit.globals);
        while reader.function(function)? {
            let symbol = function.symbol.expect("every function has a name");
            unit.functions.push((symbol, unit.machine.code.len() as u32));
            translator.function(function, &mut unit.machine).map_err(|what| format!("{what} in {symbol:?}"))?;
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Unit, String> {
        self.unit.calls = self.translator.calls;
        self.problem.map_or(Ok(self.unit), Err)
    }
}

impl Unit {
    fn name(&self, index: u32) -> &str {
        str::from_utf8(&self.globals.names[index as usize]).expect("the code generator writes text")
    }
}

/// Whether `place` finds the functions of a library. Only the linker knows where to look for others than the one with mathematics.
pub fn is_known(library: &str) -> bool {
    library == "m" && memory::open_mathematics()
}

/// Puts a translated program into the room. Functions of the system can be replaced by others.
pub fn place(translation: Translation, Generated { libraries, places, .. }: &Generated, replaced: &[(&str, *const ())], room: &Room) -> Result<Program, String> {
    if let Some(library) = libraries.iter().find(|library| !is_known(library)) {
        return Err(format!("the library {library} is missing"));
    }
    let unit = translation.finish()?;
    let (image, bytes) = link(&unit, places, |size| room.take(size))?;
    let place = Place { start: bytes.as_ptr().addr() as u64, code: image.code, size: image.size };
    let replaced = |name: &str| replaced.iter().find(|(other, _)| *other == name).map(|(_, function)| *function as u64);
    image.settle(bytes, place.start, &unit.globals.names, |name| replaced(name).or_else(|| system(name, memory::function)))?;
    Ok(Program { place, mains: image.mains })
}

/// A program in the room.
pub struct Program {
    pub place: Place,
    /// Where the entry point of each file is, counted from the start of the program.
    pub mains: Vec<usize>,
}

/// A program as if it started at address 0, and what is still missing.
struct Image {
    /// How much of it is machine code.
    machine: usize,
    /// The same with constants, in whole pages. All that comes after it is zeros.
    code: usize,
    size: usize,
    mains: Vec<usize>,
    /// Where it has addresses of its own.
    own: Vec<u32>,
    /// Where it needs those of functions that it does not have, and the numbers of their names.
    others: Vec<(u32, u32)>,
}

impl Image {
    /// Fills in the addresses of a program that is at `start` now.
    fn settle(&self, bytes: &mut [u8], start: u64, names: &[impl AsRef<[u8]>], find: impl Fn(&str) -> Option<u64>) -> Result<(), String> {
        for at in &self.own {
            let address: &mut [u8; 8] = bytes[*at as usize..].first_chunk_mut().expect("an address has 8 bytes");
            *address = (u64::from_le_bytes(*address) + start).to_le_bytes();
        }
        let mut found = vec![0; names.len()];
        for (at, name) in &self.others {
            let known = &mut found[*name as usize];
            if *known == 0 {
                let name = str::from_utf8(names[*name as usize].as_ref()).expect("the code generator writes text");
                *known = find(name).ok_or_else(|| format!("{name} is missing"))?;
            }
            if (*at as usize) < self.machine {
                let relocation = Relocation { at: *at, kind: Kind::Absolute, symbol: Symbol::External(*name), plus: 0 };
                cpu::link(bytes, start, &relocation, *known).expect("any address can be there in full");
            } else {
                bytes[*at as usize..][..8].copy_from_slice(&known.to_le_bytes());
            }
        }
        Ok(())
    }
}

/// The name of the table that `call_table` makes.
const CALLS: &str = "amy.calls";
/// Where it says where the code starts and ends.
const ENDS: [usize; 2] = [16, 40];
/// What `Places::pack` made.
const PLACES: &str = "amy.places";

/// The table that LLVM would make of the calls that a failure can come from, in the third version of its format.
/// `std/core.amy` reads it. It has one function with all calls in it, and one that is only there to say where the code ends.
fn call_table(calls: &[(u32, u32)], end: usize) -> Vec<u8> {
    const VERSION: u32 = 3;
    /// How a constant is stored, and how many values a call has: three say how it was made, the last of them that one
    /// number follows.
    const CONSTANT: u32 = 4;
    const VALUES: u32 = 4;
    let mut table = Vec::with_capacity(64 + 72 * calls.len());
    let mut add = |numbers: &[u32]| numbers.iter().for_each(|n| table.extend_from_slice(&n.to_le_bytes()));
    let count = calls.len() as u32;
    add(&[VERSION, 2, 0, count]);
    add(&[0, 0, 0, 0, count, 0]);
    add(&[end as u32, 0, 0, 0, 0, 0]);
    for (returns_to, place) in calls {
        add(&[0, 0, *returns_to, VALUES << 16]);
        for value in [0, 0, 1, *place] {
            add(&[CONSTANT, 0, value]);
        }
        add(&[0, 0]);
    }
    table
}

/// Puts a program together: the code, then the constants, then memory that starts out as zeros. `take` gives memory for it.
fn link<'a>(unit: &Unit, places: &[u8], take: impl FnOnce(usize) -> Option<&'a mut [u8]>) -> Result<(Image, &'a mut [u8]), String> {
    const ALIGNED: usize = 16;
    let place = |end: &mut usize, size: usize| {
        let start = *end;
        *end = (start + size).next_multiple_of(ALIGNED);
        start
    };
    let machine_size = unit.machine.code.len();
    let calls = call_table(&unit.calls, machine_size);
    let mut end = machine_size.next_multiple_of(ALIGNED);
    let constants = place(&mut end, unit.globals.bytes.len());
    let table = place(&mut end, calls.len());
    let packed = place(&mut end, places.len());
    let code = end.next_multiple_of(PAGE);
    end = code;
    let zeros: Vec<usize> = unit.globals.zeros.iter().map(|(_, size)| place(&mut end, *size)).collect();
    let size = end.next_multiple_of(PAGE);
    let bytes = take(size).ok_or("no memory for the program")?;
    let mut image = Image { machine: machine_size, code, size, mains: Vec::new(), own: ENDS.map(|at| (table + at) as u32).into(), others: Vec::new() };

    let mut numbered = Numbered::default();
    let mut named: Map<&str, u64> = Map::default();
    bytes[table..][..calls.len()].copy_from_slice(&calls);
    bytes[packed..][..places.len()].copy_from_slice(places);
    named.insert(CALLS, table as u64);
    named.insert(PLACES, packed as u64);
    // One is just `main`, and several have their number after it.
    let mut mains = Vec::new();
    for (symbol, at) in &unit.functions {
        let address = u64::from(*at);
        let (Symbol::Named(name) | Symbol::External(name)) = symbol else {
            numbered.set(*symbol, address);
            continue;
        };
        let name = unit.name(*name);
        if let Some(number) = name.strip_prefix("main") {
            let number = number.strip_prefix('.').map_or(Ok(0), str::parse::<usize>);
            mains.push((number.map_err(|e| format!("{name}: {e}"))?, *at as usize));
        }
        named.insert(name, address);
    }
    mains.sort();
    image.mains = mains.into_iter().map(|(_, at)| at).collect();
    for data in &unit.globals.constants {
        let address = (constants + data.bytes.start) as u64;
        match data.symbol {
            Symbol::Named(name) => drop(named.insert(unit.name(name), address)),
            symbol => numbered.set(symbol, address),
        }
    }
    for ((symbol, _), at) in unit.globals.zeros.iter().zip(&zeros) {
        let Symbol::Named(name) = symbol else { return Err(format!("{symbol:?} is zeros")) };
        named.insert(unit.name(*name), *at as u64);
    }

    // Where names lead, as far as something needed them already: into the program, or elsewhere.
    let mut found: Vec<Option<Result<u64, u32>>> = vec![None; unit.globals.names.len()];
    let mut address = |symbol: Symbol| match symbol {
        Symbol::Named(name) | Symbol::External(name) => Ok(*found[name as usize].get_or_insert_with(|| named.get(unit.name(name)).copied().ok_or(name))),
        _ => numbered.get(symbol).map(Ok).ok_or_else(|| format!("{symbol:?} is missing")),
    };
    bytes[constants..][..unit.globals.bytes.len()].copy_from_slice(&unit.globals.bytes);
    for (at, symbol) in &unit.globals.addresses {
        let at = constants + at;
        match address(*symbol)? {
            Ok(own) => {
                bytes[at..][..8].copy_from_slice(&own.to_le_bytes());
                image.own.push(at as u32);
            }
            Err(name) => image.others.push((at as u32, name)),
        }
    }
    let machine = &mut bytes[..machine_size];
    machine.copy_from_slice(&unit.machine.code);
    for relocation in &unit.machine.relocations {
        match (address(relocation.symbol)?, relocation) {
            (Err(name), Relocation { kind: Kind::Absolute, plus: 0, .. }) => image.others.push((relocation.at, name)),
            (Ok(own), Relocation { kind, .. }) if *kind != Kind::Absolute => cpu::link(machine, 0, relocation, own).ok_or("an address is too far away")?,
            _ => return Err(format!("the program does not say where {:?} is", relocation.symbol)),
        }
    }
    Ok((image, bytes))
}

/// The addresses of what has a number in its name, for each kind of name. Those that are not there are `None`.
#[derive(Default)]
struct Numbered([Vec<Option<u64>>; 6]);

impl Numbered {
    fn table(symbol: Symbol) -> (usize, usize) {
        let (kind, number) = match symbol {
            Symbol::Function(number) => (0, number),
            Symbol::Drop(number) => (1, number),
            Symbol::DropBox(number) => (2, number),
            Symbol::ForC(number) => (3, number),
            Symbol::Table(number) => (4, number),
            Symbol::Text(number) => (5, number),
            Symbol::Named(_) | Symbol::External(_) => unreachable!("these are found by name"),
        };
        (kind, number as usize)
    }

    fn set(&mut self, symbol: Symbol, address: u64) {
        let (kind, number) = Self::table(symbol);
        let addresses = &mut self.0[kind];
        if addresses.len() <= number {
            addresses.resize(number + 1, None);
        }
        addresses[number] = Some(address);
    }

    fn get(&self, symbol: Symbol) -> Option<u64> {
        let (kind, number) = Self::table(symbol);
        self.0[kind].get(number).copied().flatten()
    }
}

/// The address of a function that is not part of the program, which can be one `of_c`.
fn system(name: &str, of_c: impl Fn(&CStr) -> Option<u64>) -> Option<u64> {
    if name == "amy_change" {
        return Some(change as *const () as u64);
    }
    let helper = HELPERS.iter().find(|(helper, _)| *helper == name).map(|(_, function)| *function as u64);
    helper.or_else(|| of_c(&CString::new(name).ok()?))
}

/// Goes on with another stack. The arguments are in registers, where the code looks for them.
///
/// # Safety
/// Both have to be what `threads/light` calls a `Stack`, and nobody else may be on the second one.
#[unsafe(naked)]
unsafe extern "C" fn change(_from: *mut u8, _to: *mut u8) {
    #[cfg(target_arch = "aarch64")]
    std::arch::naked_asm!(amy_codegen::change_on_arm!());
    #[cfg(target_arch = "x86_64")]
    std::arch::naked_asm!(amy_codegen::change_on_x86!(), options(att_syntax));
}

/// Bytes that the program has at an address.
fn bytes<'a>(address: u64, size: usize) -> &'a [u8] {
    // SAFETY: the standard library only passes addresses with as many bytes behind them as these functions read.
    unsafe { memory::borrowed(address as *const u8, size) }
}

/// Whether a byte is the same inside of JSON text.
fn is_plain(byte: u8) -> bool {
    byte >= 32 && byte != b'"' && byte != b'\\'
}

/// How many of the next 16 bytes come before the first that is not like that.
fn count(address: u64, is_like: impl Fn(u8) -> bool) -> u64 {
    bytes(address, 16).iter().take_while(|byte| is_like(**byte)).count() as u64
}

/// One bit for each of `count` bytes.
fn mask(address: u64, count: usize, is_like: impl Fn(u8) -> bool) -> u64 {
    bytes(address, count).iter().enumerate().fold(0, |mask, (at, byte)| mask | u64::from(is_like(*byte)) << at)
}

/// Copies up to 16 bytes with a backslash in front of those that `special` has a bit for, and says how many those were. Nothing
/// if one of them has no name of a single letter.
fn widen(to: u64, bytes: &[u8], special: u64) -> Option<u64> {
    let name = |byte| match byte {
        8 => Some(b'b'),
        9 => Some(b't'),
        10 => Some(b'n'),
        12 => Some(b'f'),
        13 => Some(b'r'),
        0..32 => None,
        _ => Some(byte),
    };
    let (mut wide, mut length) = ([b'\\'; 32], 0);
    for (at, byte) in bytes.iter().enumerate() {
        length += (special >> at & 1) as usize;
        wide[length] = name(*byte)?;
        length += 1;
    }
    unsafe { std::ptr::copy_nonoverlapping(wide.as_ptr(), to as *mut u8, length) };
    Some((length - bytes.len()) as u64)
}

/// The smaller of two numbers. As in JavaScript, -0 is smaller than 0, and if one is no number, neither is the result.
fn least(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    if a < b || a == b && a.is_sign_negative() { a } else { b }
}

thread_local! {
    /// The places of the program that failed last: where they were packed, and as texts.
    static UNPACKED: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

/// The address of the struct `Places` in `std/core.amy`, for what is packed at an address.
fn unpack(packed: u64) -> u64 {
    let (known, texts) = UNPACKED.get();
    if known == packed {
        return texts;
    }
    let size = u32::from_le_bytes(*bytes(packed, 4).first_chunk().expect("these are 4"));
    let texts = Places::unpack(bytes(packed, size as usize), amy_std::text);
    // Each is the address, the length, and no room of its own, so that nothing frees it.
    let strings = texts.map(|text| {
        let text = text.leak();
        [text.as_ptr() as u64, text.len() as u64, 0]
    });
    let texts = Box::leak(Box::new(strings)).as_ptr() as u64;
    UNPACKED.set((packed, texts));
    texts
}

/// Functions that machine code can call, with names that the reader uses.
macro_rules! helpers {
    ($($name:literal: |$($argument:ident),+| $result:expr;)*) => {
        const HELPERS: &[(&str, *const ())] = &[$(($name, {
            extern "C" fn helper($($argument: u64),+) -> u64 {
                $result
            }
            helper as *const ()
        })),*];
    };
}

// First what `amy_codegen` calls to learn where a failure is, then what it has for LLVM in `SPECIAL`, then what takes many
// instructions. Floats come and go as their bits. Rust converts them as the code generator wants it: what is too large
// becomes the largest number, and what is no number becomes 0.
helpers! {
    "amy_unpack": |packed| unpack(packed);
    "amy_leadingZeros": |n| n.leading_zeros().into();
    "amy_trailingZeros": |n| n.trailing_zeros().into();
    "amy_plainText": |text| count(text, is_plain);
    "amy_escapes": |text| mask(text, 16, |byte| !is_plain(byte));
    "amy_widen": |to, from, special| widen(to, bytes(from, 16), special).unwrap_or(u64::MAX);
    "amy_foresee": |n| n;
    "amy_hide": |n| n;
    "amy_keep": |value| value;
    "amy_spaces": |text| count(text, |byte| byte == b' ');
    "amy_arePlain": |a, b| [a, b].iter().all(|bytes| bytes.to_le_bytes().into_iter().all(is_plain)).into();
    "amy_matches": |one, two, a, b| {
        let both = bytes(one, 64).iter().zip(bytes(two, 64)).map(|(x, y)| *x == a as u8 && *y == b as u8);
        both.enumerate().fold(0, |mask, (at, same)| mask | u64::from(same) << at)
    };
    "amy_same": |text, byte| mask(text, 64, |found| u64::from(found) == byte);
    "amy_marks": |text, bits, a, b, c, d| mask(text, 64, |byte| [a, b, c, d].contains(&(u64::from(byte) | bits)));
    "amy_words": |text| mask(text, 64, |byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$');
    "amy_between": |text, first, last| mask(text, 64, |byte| byte.wrapping_sub(first as u8) <= (last as u8).wrapping_sub(first as u8));
    "amy_digits": |number| {
        let digits = [number, number + 8].map(|half| format!("{:08}", unsafe { *(half as *const u64) }));
        let bytes: Vec<u8> = digits.concat().bytes().map(|digit| digit - b'0').collect();
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), number as *mut u8, 16) };
        0
    };
    "amy_addOverflows": |a, b| (a as i64).checked_add(b as i64).is_none().into();
    "amy_subOverflows": |a, b| (a as i64).checked_sub(b as i64).is_none().into();
    "amy_mulOverflows": |a, b| (a as i64).checked_mul(b as i64).is_none().into();
    "amy_mulOverflowsUnsigned": |a, b| a.checked_mul(b).is_none().into();
    "native.float64": |n| (n as f64).to_bits();
    "native.float32": |n| u64::from((n as f32).to_bits());
    "native.remainder64": |a, b| (f64::from_bits(a) % f64::from_bits(b)).to_bits();
    "native.remainder32": |a, b| u64::from((f32::from_bits(a as u32) % f32::from_bits(b as u32)).to_bits());
    "native.minimum": |a, b| least(f64::from_bits(a), f64::from_bits(b)).to_bits();
    "native.maximum": |a, b| (-least(-f64::from_bits(a), -f64::from_bits(b))).to_bits();
    "native.signed64": |x| f64::from_bits(x) as i64 as u64;
    "native.signed32": |x| u64::from(f64::from_bits(x) as i32 as u32);
    "native.signed16": |x| u64::from(f64::from_bits(x) as i16 as u16);
    "native.signed8": |x| u64::from(f64::from_bits(x) as i8 as u8);
    "native.unsigned64": |x| f64::from_bits(x) as u64;
    "native.unsigned32": |x| u64::from(f64::from_bits(x) as u32);
    "native.unsigned16": |x| u64::from(f64::from_bits(x) as u16);
    "native.unsigned8": |x| u64::from(f64::from_bits(x) as u8);
    "native.signed64of32": |x| f32::from_bits(x as u32) as i64 as u64;
    "native.signed32of32": |x| u64::from(f32::from_bits(x as u32) as i32 as u32);
    "native.signed16of32": |x| u64::from(f32::from_bits(x as u32) as i16 as u16);
    "native.signed8of32": |x| u64::from(f32::from_bits(x as u32) as i8 as u8);
    "native.unsigned64of32": |x| f32::from_bits(x as u32) as u64;
    "native.unsigned32of32": |x| u64::from(f32::from_bits(x as u32) as u32);
    "native.unsigned16of32": |x| u64::from(f32::from_bits(x as u32) as u16);
    "native.unsigned8of32": |x| u64::from(f32::from_bits(x as u32) as u8);
}
