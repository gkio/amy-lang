//! Object files and executables, as far as `amy profile` has to read them: what they contain, with every address filled
//! in, and which functions of the system they ask for.
use std::borrow::Cow;
use std::collections::HashMap;

fn part(bytes: &[u8], at: usize, size: usize) -> Option<&[u8]> {
    bytes.get(at..at.checked_add(size)?)
}

pub fn number(bytes: &[u8], at: usize, size: usize) -> Option<u64> {
    let mut number = [0; 8];
    number[..size].copy_from_slice(part(bytes, at, size)?);
    Some(u64::from_le_bytes(number))
}

fn size_at(bytes: &[u8], at: usize) -> Option<usize> {
    number(bytes, at, 4).map(|n| n as usize)
}

fn text(bytes: &[u8], at: usize) -> Option<&str> {
    let rest = bytes.get(at..)?;
    str::from_utf8(&rest[..rest.iter().position(|byte| *byte == 0)?]).ok()
}

/// The sections that say where code comes from, and where `main` is.
#[derive(Default)]
pub struct Image<'a> {
    pub abbreviations: Cow<'a, [u8]>,
    pub information: Cow<'a, [u8]>,
    pub lines: Cow<'a, [u8]>,
    pub strings: Cow<'a, [u8]>,
    pub ranges: Cow<'a, [u8]>,
    pub main: u64,
    /// The functions of an executable by where they start, with their sizes. It has some that nothing describes.
    pub functions: Vec<(u64, u64, &'a str)>,
    /// The same of a file of macOS, with those that are described.
    pub code: Vec<(u64, u64, &'a str)>,
}

impl<'a> Image<'a> {
    /// `None` if this is damaged or something else.
    pub fn read(bytes: &'a [u8]) -> Option<Image<'a>> {
        match bytes.get(..4)? {
            [0xcf, 0xfa, 0xed, 0xfe] => Image::mach(bytes),
            [0x7f, b'E', b'L', b'F'] => Image::elf(bytes),
            _ => None,
        }
    }

    /// Where the functions of the object file `other` are in this executable that was made from it: where each starts
    /// here, its size, and where it starts there. The linker of macOS puts them closer together, each by itself.
    pub fn moved(&self, other: &Image) -> Vec<(u64, u64, u64)> {
        let there: HashMap<&str, u64> = other.code.iter().map(|(start, _, name)| (*name, *start)).collect();
        self.code.iter().filter_map(|(start, size, name)| Some((*start, *size, *there.get(name)?))).collect()
    }

    /// The name of the function at `address`, if the file is an executable.
    pub fn symbol(&self, address: u64) -> Option<&str> {
        let at = self.functions.partition_point(|(start, ..)| *start <= address).checked_sub(1)?;
        let (start, size, name) = self.functions[at];
        (address < start + size).then_some(name)
    }

    /// The same for a file of either kind, without what macOS puts before each name.
    pub fn function(&self, address: u64) -> Option<&str> {
        let (all, prefix) = if self.code.is_empty() { (&self.functions, "") } else { (&self.code, "_") };
        let (start, size, name) = all[all.partition_point(|(start, ..)| *start <= address).checked_sub(1)?];
        (address - start < size).then(|| name.strip_prefix(prefix).unwrap_or(name))
    }

    fn section(&mut self, name: &str, bytes: Cow<'a, [u8]>) {
        match name {
            "debug_abbrev" => self.abbreviations = bytes,
            "debug_info" => self.information = bytes,
            "debug_line" => self.lines = bytes,
            "debug_str" => self.strings = bytes,
            "debug_ranges" => self.ranges = bytes,
            _ => {}
        }
    }

    fn elf(bytes: &'a [u8]) -> Option<Image<'a>> {
        let mut image = Image::default();
        let relocatable = number(bytes, 0x10, 2)? == 1;
        let (table, entry) = (number(bytes, 0x28, 8)? as usize, number(bytes, 0x3a, 2)? as usize);
        let (count, names) = (number(bytes, 0x3c, 2)? as usize, number(bytes, 0x3e, 2)? as usize);
        let header_of = |i: usize| part(bytes, table.checked_add(i.checked_mul(entry)?)?, 64);
        let content = |header: &[u8]| part(bytes, number(header, 24, 8)? as usize, number(header, 32, 8)? as usize);
        let names = content(header_of(names)?)?;
        for section in 0..count {
            let header = header_of(section)?;
            let name = text(names, size_at(header, 0)?)?;
            if let Some(name) = name.strip_prefix('.').filter(|name| name.starts_with("debug_")) {
                // The linker would have to be told to compress it.
                let mut bytes = Cow::from(content(header)?);
                // In an object file, other sections say which numbers the linker writes into this one.
                for i in (0..count).filter(|_| relocatable) {
                    let relocations = header_of(i)?;
                    if (size_at(relocations, 4)?, size_at(relocations, 44)?) != (4, section) {
                        continue;
                    }
                    let symbols = content(header_of(size_at(relocations, 40)?)?)?.as_chunks::<24>().0;
                    for relocation in content(relocations)?.as_chunks::<24>().0 {
                        let (at, symbol) = (number(relocation, 0, 8)? as usize, symbols.get(size_at(relocation, 12)?)?);
                        // Whole addresses and halves of them, on x86 and Arm.
                        let size = match size_at(relocation, 8)? {
                            1 | 257 => 8,
                            10 | 258 => 4,
                            _ => continue,
                        };
                        let sum = number(symbol, 8, 8)?.wrapping_add(number(relocation, 16, 8)?);
                        bytes.to_mut().get_mut(at..at.checked_add(size)?)?.copy_from_slice(&sum.to_le_bytes()[..size]);
                    }
                }
                image.section(name, bytes);
            }
            if name == ".symtab" {
                let texts = content(header_of(size_at(header, 40)?)?)?;
                for symbol in content(header)?.as_chunks::<24>().0 {
                    let (name, at) = (text(texts, size_at(symbol, 0)?)?, number(symbol, 8, 8)?);
                    if name == "main" {
                        image.main = at;
                    }
                    if symbol[4] & 15 == 2 && at != 0 {
                        image.functions.push((at, number(symbol, 16, 8)?, name));
                    }
                }
                image.functions.sort_unstable();
            }
        }
        (image.main != 0 || relocatable).then_some(image)
    }

    fn mach(bytes: &'a [u8]) -> Option<Image<'a>> {
        let Mach { sections, symbols, names, .. } = Mach::read(bytes)?;
        let mut image = Image::default();
        let value = |i: usize| number(symbols.get(i)?, 8, 8);
        let is_code = |section: u8| sections.get((section as usize).wrapping_sub(1)).is_some_and(|header| header.starts_with(b"__text\0"));
        // Those for debuggers have one of the upper three bits.
        for symbol in symbols.iter().filter(|symbol| symbol[4] & 0xee == 0x0e && is_code(symbol[5])) {
            let (name, at) = (text(bytes, names + size_at(symbol, 0)?)?, number(symbol, 8, 8)?);
            if name == "_main" {
                image.main = at;
            }
            image.code.push((at, 0, name));
        }
        image.code.sort_unstable();
        let ends: Vec<u64> = image.code.iter().skip(1).map(|(next, ..)| *next).chain([u64::MAX]).collect();
        image.code.iter_mut().zip(ends).for_each(|(function, end)| function.1 = end - function.0);
        for header in sections {
            if !header[16..].starts_with(b"__DWARF\0") {
                continue;
            }
            let end = header[..16].iter().position(|byte| *byte == 0).unwrap_or(16);
            let name = str::from_utf8(&header[..end]).ok()?.strip_prefix("__")?;
            let content = part(bytes, size_at(header, 48)?, number(header, 40, 8)? as usize)?;
            let relocations = part(bytes, size_at(header, 56)?, size_at(header, 60)?.checked_mul(8)?)?.as_chunks::<8>().0;
            if relocations.is_empty() {
                image.section(name, content.into());
                continue;
            }
            let mut content = content.to_vec();
            let mut less = 0;
            for relocation in relocations {
                let (at, what) = (size_at(relocation, 0)?, number(relocation, 4, 4)?);
                let (index, external, kind) = (what as usize & 0xff_ffff, what >> 27 & 1 == 1, what >> 28);
                // A number of a section says nothing new: the address is there already.
                let target = if external { value(index)? } else { 0 };
                match kind {
                    0 => {
                        let size = 1 << (what >> 25 & 3);
                        let sum = number(&content, at, size)?.wrapping_add(target).wrapping_sub(std::mem::take(&mut less));
                        content.get_mut(at..at + size)?.copy_from_slice(&sum.to_le_bytes()[..size]);
                    }
                    // Belongs to the next one.
                    1 => less = target,
                    _ => return None,
                }
            }
            image.section(name, content.into());
        }
        Some(image)
    }
}

struct Mach<'a> {
    sections: Vec<&'a [u8; 80]>,
    symbols: &'a [[u8; 16]],
    /// Where the names of the symbols are, and where that is written.
    names: usize,
    command: usize,
}

impl<'a> Mach<'a> {
    fn read(bytes: &'a [u8]) -> Option<Mach<'a>> {
        let (mut sections, mut table) = (Vec::new(), None);
        let mut at = 32;
        for _ in 0..size_at(bytes, 16)? {
            let command = part(bytes, at, size_at(bytes, at + 4)?.max(8))?;
            match size_at(command, 0)? {
                0x19 => sections.extend(part(command, 72, size_at(command, 64)?.checked_mul(80)?)?.as_chunks::<80>().0),
                2 => table = Some((size_at(command, 8)?, size_at(command, 12)?, size_at(command, 16)?, at)),
                _ => {}
            }
            at += command.len();
        }
        let (symbols, count, names, command) = table?;
        Some(Mach { sections, symbols: part(bytes, symbols, count.checked_mul(16)?)?.as_chunks().0, names, command })
    }
}

/// Has an object file of macOS ask for `amy_profile_malloc` where it asked for `malloc`, and the same for the other
/// `functions`. The linker of Linux does this itself.
pub fn redirect(object: &mut Vec<u8>, functions: &[&str]) -> Option<()> {
    let Mach { symbols, names, command, .. } = Mach::read(object)?;
    let first = symbols.as_ptr() as usize - object.as_ptr() as usize;
    let size = size_at(object, command + 20)?;
    // The names move to the end, where there is room for more.
    let mut texts = part(object, names, size)?.to_vec();
    let mut changed = Vec::new();
    for (i, symbol) in symbols.iter().enumerate() {
        let name = text(object, names + size_at(symbol, 0)?)?.strip_prefix('_');
        if symbol[4] & 0x0e == 0 && name.is_some_and(|name| functions.contains(&name)) {
            changed.push((first + i * 16, texts.len() as u32));
            texts.extend(format!("_amy_profile_{}\0", name.unwrap_or_default()).bytes());
        }
    }
    for (at, name) in changed {
        object[at..at + 4].copy_from_slice(&name.to_le_bytes());
    }
    let place = object.len().next_multiple_of(8);
    object.resize(place, 0);
    object[command + 16..command + 20].copy_from_slice(&u32::try_from(place).ok()?.to_le_bytes());
    object[command + 20..command + 24].copy_from_slice(&u32::try_from(texts.len()).ok()?.to_le_bytes());
    object.extend(texts);
    Some(())
}
