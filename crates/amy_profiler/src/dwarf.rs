//! Says which functions, files and lines an address belongs to. Reads what LLVM makes of the metadata in `debug.rs`,
//! which is version 4 of DWARF, and nothing else.
use super::object::{Image, number};
use std::collections::HashMap;
use std::ops::Range;

/// A function that an address is in, and the line in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub function: String,
    pub file: String,
    pub line: u32,
    pub column: u32,
}

#[derive(Default)]
pub struct Places {
    functions: Vec<Function>,
    rows: Vec<Row>,
    files: Vec<String>,
    names: HashMap<usize, String>,
}

struct Function {
    code: Range<u64>,
    origin: usize,
    symbol: String,
    /// The functions built into it, each after the one it is in.
    inlined: Vec<Inlined>,
}

struct Inlined {
    code: Vec<Range<u64>>,
    origin: usize,
    /// Where it was called.
    file: usize,
    line: u32,
    column: u32,
}

struct Row {
    address: u64,
    file: usize,
    line: u32,
    column: u32,
    end: bool,
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn number(&mut self, size: usize) -> Option<u64> {
        let number = number(self.bytes, self.at, size)?;
        self.at += size;
        Some(number)
    }

    fn unsigned(&mut self) -> Option<u64> {
        let (mut number, mut shift) = (0, 0);
        loop {
            let byte = self.number(1)?;
            if shift < 64 {
                number |= (byte & 0x7f) << shift;
            }
            shift += 7;
            if byte & 0x80 == 0 {
                return Some(number);
            }
        }
    }

    fn signed(&mut self) -> Option<i64> {
        let (mut number, mut shift) = (0i64, 0);
        loop {
            let byte = self.number(1)?;
            if shift < 64 {
                number |= ((byte & 0x7f) as i64) << shift;
            }
            shift += 7;
            if byte & 0x80 == 0 {
                return Some(if shift < 64 && byte & 0x40 != 0 { number | -1 << shift } else { number });
            }
        }
    }

    fn skip(&mut self, size: usize) -> Option<&'a [u8]> {
        let bytes = self.bytes.get(self.at..self.at.checked_add(size)?)?;
        self.at += size;
        Some(bytes)
    }

    fn text(&mut self) -> Option<&'a str> {
        let rest = self.bytes.get(self.at..)?;
        let end = rest.iter().position(|byte| *byte == 0)?;
        self.at += end + 1;
        str::from_utf8(&rest[..end]).ok()
    }
}

/// The attributes that matter, by their numbers in the standard.
const NAME: u64 = 0x03;
const LOW: u64 = 0x11;
const HIGH: u64 = 0x12;
const ORIGIN: u64 = 0x31;
const RANGES: u64 = 0x55;
const CALL_COLUMN: u64 = 0x57;
const CALL_FILE: u64 = 0x58;
const CALL_LINE: u64 = 0x59;
const SYMBOL: u64 = 0x6e;

const UNIT: u64 = 0x11;
const SUBPROGRAM: u64 = 0x2e;
const INLINED: u64 = 0x1d;

struct Shape {
    tag: u64,
    children: bool,
    attributes: Vec<(u64, u64)>,
}

/// What an attribute can hold here.
#[derive(Default, Clone, Copy)]
struct Value<'a> {
    number: u64,
    /// Whether `HIGH` is an address and not a size.
    address: bool,
    bytes: &'a [u8],
}

impl Places {
    /// `None` if something is in there that this does not know.
    pub fn read(image: &Image) -> Option<Places> {
        let mut places = Places::default();
        let mut unit = 0;
        while unit < image.information.len() {
            unit = places.unit(image, unit)?;
        }
        places.functions.sort_by_key(|function| function.code.start);
        places.lines(&image.lines)?;
        places.rows.sort_by_key(|row| (row.address, !row.end));
        Some(places)
    }

    /// Reads the unit at `start` and returns where the next one starts.
    fn unit(&mut self, image: &Image, start: usize) -> Option<usize> {
        let mut reader = Reader { bytes: &image.information, at: start };
        let end = reader.number(4)? as usize + start + 4;
        if reader.number(2)? != 4 {
            return None;
        }
        let shapes = shapes(&image.abbreviations, reader.number(4)? as usize)?;
        if reader.number(1)? != 8 {
            return None;
        }
        let (mut depth, mut base) = (0, 0);
        while reader.at < end {
            let offset = reader.at;
            let code = reader.unsigned()?;
            if code == 0 {
                depth -= 1;
                if depth == 0 { break } else { continue }
            }
            let shape = shapes.get(&code)?;
            let mut values = HashMap::new();
            for (attribute, form) in &shape.attributes {
                values.insert(*attribute, value(&mut reader, *form, start, &image.strings)?);
            }
            let get = |attribute| values.get(&attribute).map(|value: &Value| value.number);
            let text = |attribute| values.get(&attribute).and_then(|value| str::from_utf8(value.bytes).ok()).unwrap_or_default().to_string();
            if shape.tag == UNIT {
                base = get(LOW).unwrap_or(0);
            }
            let code: Vec<Range<u64>> = match (get(LOW), values.get(&HIGH)) {
                (Some(low), Some(high)) => std::iter::once(low..if high.address { high.number } else { low + high.number }).collect(),
                _ => match get(RANGES) {
                    Some(at) => ranges(&image.ranges, at as usize, base)?,
                    None => Vec::new(),
                },
            };
            match shape.tag {
                SUBPROGRAM => {
                    if values.contains_key(&NAME) {
                        self.names.insert(offset, text(NAME));
                    }
                    let origin = get(ORIGIN).map_or(offset, |origin| origin as usize);
                    let symbol = text(SYMBOL);
                    self.functions.extend(code.first().map(|code| Function { code: code.clone(), origin, symbol, inlined: Vec::new() }));
                }
                INLINED => {
                    let small = |attribute| get(attribute).unwrap_or(0) as u32;
                    let inlined = Inlined { code, origin: get(ORIGIN)? as usize, file: get(CALL_FILE).unwrap_or(0) as usize, line: small(CALL_LINE), column: small(CALL_COLUMN) };
                    self.functions.last_mut()?.inlined.push(inlined);
                }
                _ => {}
            }
            if shape.children {
                depth += 1;
            }
        }
        Some(end)
    }

    /// Reads which line each instruction comes from.
    fn lines(&mut self, bytes: &[u8]) -> Option<()> {
        let mut reader = Reader { bytes, at: 0 };
        while reader.at < bytes.len() {
            let end = reader.number(4)? as usize + reader.at;
            if reader.number(2)? != 4 {
                return None;
            }
            let program = reader.number(4)? as usize + reader.at;
            let (unit, _, _) = (reader.number(1)?, reader.number(1)?, reader.number(1)?);
            let (line_base, line_range, first_special) = (reader.number(1)? as i8 as i64, reader.number(1)?, reader.number(1)?);
            let lengths: Vec<u8> = reader.skip(first_special.checked_sub(1)? as usize)?.to_vec();
            let mut folders = vec![String::new()];
            while let Some(folder) = reader.text().filter(|folder| !folder.is_empty()) {
                folders.push(format!("{folder}/"));
            }
            // They are counted from 1.
            self.files = vec![String::new()];
            while let Some(name) = reader.text().filter(|name| !name.is_empty()) {
                let folder = reader.unsigned()? as usize;
                reader.unsigned()?;
                reader.unsigned()?;
                self.files.push(format!("{}{name}", folders.get(folder)?));
            }
            reader.at = program;
            let new = || Row { address: 0, file: 1, line: 1, column: 0, end: false };
            let mut row = new();
            let mut add = |row: &Row, end| self.rows.push(Row { end, ..*row });
            while reader.at < end {
                match reader.number(1)? {
                    0 => {
                        let size = reader.unsigned()? as usize;
                        let mut inner = Reader { bytes: reader.skip(size)?, at: 0 };
                        match inner.number(1)? {
                            1 => {
                                add(&row, true);
                                row = new();
                            }
                            2 => row.address = inner.number(8)?,
                            _ => {}
                        }
                    }
                    1 => add(&row, false),
                    2 => row.address += reader.unsigned()? * unit,
                    3 => row.line = (row.line as i64 + reader.signed()?) as u32,
                    4 => row.file = reader.unsigned()? as usize,
                    5 => row.column = reader.unsigned()? as u32,
                    8 => row.address += (255 - first_special) / line_range * unit,
                    9 => row.address += reader.number(2)?,
                    code if code < first_special => {
                        for _ in 0..lengths[code as usize - 1] {
                            reader.unsigned()?;
                        }
                    }
                    code => {
                        let code = code - first_special;
                        row.address += code / line_range * unit;
                        row.line = (row.line as i64 + line_base + (code % line_range) as i64) as u32;
                        add(&row, false);
                    }
                }
            }
            reader.at = end;
        }
        Some(())
    }

    fn function(&self, address: u64) -> Option<&Function> {
        let at = self.functions.partition_point(|function| function.code.start <= address).checked_sub(1)?;
        Some(&self.functions[at]).filter(|function| function.code.contains(&address))
    }

    /// All the code of the function at `address`.
    pub fn range(&self, address: u64) -> Option<Range<u64>> {
        self.function(address).map(|function| function.code.clone())
    }

    /// The functions that code of `name` was built into.
    pub fn holders(&self, name: &str) -> Vec<String> {
        let named = |origin| self.names.get(origin).is_some_and(|n| n == name);
        let mut holders: Vec<String> = self.functions.iter().filter(|f| f.inlined.iter().any(|i| named(&i.origin))).filter_map(|f| self.names.get(&f.origin).cloned()).collect();
        holders.sort();
        holders.dedup();
        holders
    }

    /// The names in the object file of the functions that are called `name` in the source.
    pub fn symbols(&self, name: &str) -> Vec<&str> {
        self.functions.iter().filter(|f| self.names.get(&f.origin).is_some_and(|n| n == name)).map(|f| f.symbol.as_str()).collect()
    }

    /// All functions that `address` belongs to, each before the one that it was built into. Empty if it is none of the
    /// program's.
    pub fn at(&self, address: u64) -> Vec<Place> {
        let Some(function) = self.function(address) else { return Vec::new() };
        let name = |origin: usize| self.names.get(&origin).cloned().unwrap_or_default();
        let file = |file: usize| self.files.get(file).cloned().unwrap_or_default();
        let mut chain = vec![(function.origin, None)];
        for inlined in function.inlined.iter().filter(|inlined| inlined.code.iter().any(|code| code.contains(&address))) {
            chain.push((inlined.origin, Some(inlined)));
        }
        let row = self.rows.partition_point(|row| row.address <= address).checked_sub(1).map(|at| &self.rows[at]).filter(|row| !row.end);
        let (mut at, mut line, mut column) = row.map_or((0, 0, 0), |row| (row.file, row.line, row.column));
        let mut places = Vec::with_capacity(chain.len());
        for (origin, called) in chain.into_iter().rev() {
            places.push(Place { function: name(origin), file: file(at), line, column });
            if let Some(called) = called {
                (at, line, column) = (called.file, called.line, called.column);
            }
        }
        places
    }
}

fn shapes(bytes: &[u8], at: usize) -> Option<HashMap<u64, Shape>> {
    let mut reader = Reader { bytes, at };
    let mut shapes = HashMap::new();
    loop {
        let code = reader.unsigned()?;
        if code == 0 {
            return Some(shapes);
        }
        let (tag, children) = (reader.unsigned()?, reader.number(1)? != 0);
        let mut attributes = Vec::new();
        loop {
            match (reader.unsigned()?, reader.unsigned()?) {
                (0, 0) => break,
                attribute => attributes.push(attribute),
            }
        }
        shapes.insert(code, Shape { tag, children, attributes });
    }
}

fn value<'a>(reader: &mut Reader<'a>, form: u64, unit: usize, strings: &'a [u8]) -> Option<Value<'a>> {
    let of = |number| Value { number, ..Value::default() };
    Some(match form {
        0x01 => Value { address: true, ..of(reader.number(8)?) },
        0x0b | 0x0c => of(reader.number(1)?),
        0x05 => of(reader.number(2)?),
        0x06 | 0x17 => of(reader.number(4)?),
        0x07 => of(reader.number(8)?),
        0x0d => of(reader.signed()? as u64),
        0x0f => of(reader.unsigned()?),
        0x19 => of(1),
        // Places in this unit, and in the whole section.
        0x13 => of(reader.number(4)? + unit as u64),
        0x10 => of(reader.number(4)?),
        0x08 => Value { bytes: reader.text()?.as_bytes(), ..Value::default() },
        0x0e => Value { bytes: Reader { bytes: strings, at: reader.number(4)? as usize }.text()?.as_bytes(), ..Value::default() },
        0x18 => {
            let size = reader.unsigned()? as usize;
            Value { bytes: reader.skip(size)?, ..Value::default() }
        }
        _ => return None,
    })
}

fn ranges(bytes: &[u8], at: usize, mut base: u64) -> Option<Vec<Range<u64>>> {
    let mut reader = Reader { bytes, at };
    let mut ranges = Vec::new();
    loop {
        match (reader.number(8)?, reader.number(8)?) {
            (0, 0) => return Some(ranges),
            (u64::MAX, new) => base = new,
            (low, high) => ranges.push(base.wrapping_add(low)..base.wrapping_add(high)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compares every address of a program with what LLVM's own reader says. Runs where there is one.
    #[test]
    #[ignore = "needs llvm-symbolizer and an object file, see crates/amy_cli/tests/profile.rs"]
    fn agrees_with_llvm() {
        let path = std::env::var("AMY_OBJECT").unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let places = Places::read(&Image::read(&bytes).unwrap()).unwrap();
        let (first, last) = (places.functions[0].code.start, places.functions.iter().map(|f| f.code.end).max().unwrap());
        let mut input = String::new();
        for address in (first..last).step_by(4) {
            input += &format!("{address:#x}\n");
        }
        let list = std::env::temp_dir().join(format!("amy-addresses.{}", std::process::id()));
        std::fs::write(&list, input).unwrap();
        let output = std::process::Command::new(std::env::var("LLVM_SYMBOLIZER").unwrap()).arg("--obj").arg(&path).arg("--functions=short").arg("--output-style=LLVM").stdin(std::fs::File::open(&list).unwrap()).output().unwrap();
        std::fs::remove_file(list).unwrap();
        let said = String::from_utf8(output.stdout).unwrap();
        let (mut same, mut different) = (0, Vec::new());
        for (address, theirs) in (first..last).step_by(4).zip(said.split("\n\n")) {
            let ours: Vec<String> = places.at(address).iter().map(|p| format!("{}\n{}:{}:{}", p.function, if p.file.is_empty() { "??" } else { &p.file }, p.line, p.column)).collect();
            if ours.join("\n") == theirs.trim() { same += 1 } else { different.push(format!("{address:#x}\n{}\n-- LLVM\n{theirs}\n", ours.join("\n"))) }
        }
        println!("{same} same, {} different", different.len());
        assert!(different.len() * 100 <= same, "{}", different[..different.len().min(5)].concat());
    }
}
