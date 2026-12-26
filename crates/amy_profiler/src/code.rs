//! The machine code of a program, function by function, as the text that clang writes of it: which functions two programs
//! have in common, what the others do more or less, and the same code at other places in memory.
//!
//! The text has what an executable no longer has: where each function begins, and what it calls or reads by name. LLVM's
//! assembler makes the same instructions of it that clang makes at once.
use amy_driver::cache;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

const BEGIN: &str = "-- Begin function ";
const END: &str = "-- End function";

/// How many functions that changed are shown.
const SHOWN: usize = 10;

pub struct Function {
    /// Without the number that the compiler adds, which is another one as soon as the library has one more function.
    name: String,
    /// Stands for all instructions, with what they name.
    body: u64,
    instructions: usize,
    calls: BTreeMap<String, usize>,
}

pub struct Code {
    functions: Vec<Function>,
    /// Stands for constants and variables, in any order.
    data: u64,
}

/// A function that is not the same in two programs. `None` where it does not exist.
pub struct Change {
    pub name: String,
    pub instructions: [Option<usize>; 2],
    /// Of which functions it has more or fewer calls.
    calls: Vec<(String, [usize; 2])>,
}

pub struct Changes {
    pub same: usize,
    pub changed: Vec<Change>,
    instructions: [usize; 2],
    /// Whether constants or variables differ.
    pub data: bool,
    /// Whether the functions are in another order.
    pub moved: bool,
}

/// What a line of the text is about, with the part of it that matters.
enum Line<'a> {
    Instruction(&'a str),
    Label(&'a str),
    Directive(&'a str),
    Nothing,
}

struct Reader<'a> {
    /// What comments begin with, which depends on the processor and the system.
    comment: &'a str,
    /// What the names of functions begin with on this system.
    prefix: &'a str,
    /// What is at the labels that only this file knows. Their names are numbers, so they say nothing.
    constants: HashMap<&'a str, Vec<&'a str>>,
    /// What stands for a constant, by how far it is followed. On x86-64, each entry of a table of jumps names the table itself:
    /// written out each time, one with 100 entries would have 100 million lines.
    digests: RefCell<HashMap<(&'a str, usize), u64>>,
}

/// How far constants that name others are followed.
const DEEP: usize = 4;

impl<'a> Reader<'a> {
    fn of(text: &'a str) -> Reader<'a> {
        let marker = text.lines().find_map(|line| line.split_once(BEGIN)).map_or("", |(before, _)| before);
        let comment = marker.split_whitespace().last().unwrap_or("#");
        let mut reader = Reader { comment, prefix: if text.contains(".subsections_via_symbols") { "_" } else { "" }, constants: HashMap::new(), digests: RefCell::default() };
        let mut at = None;
        for line in text.lines() {
            match reader.line(line) {
                Line::Label(name) => {
                    at = (is_private(name) && !is_block(name)).then_some(name);
                    at.map(|name| reader.constants.insert(name, Vec::new()));
                }
                Line::Directive(directive) if is_content(directive) => {
                    at.and_then(|name| reader.constants.get_mut(name)).into_iter().for_each(|content| content.push(directive));
                }
                Line::Nothing => {}
                _ => at = None,
            }
        }
        reader
    }

    fn line(&self, line: &'a str) -> Line<'a> {
        let text = without_comment(line, self.comment).trim_end();
        let inside = text.trim_start();
        match inside.as_bytes().first() {
            None => Line::Nothing,
            _ if inside.len() == text.len() && text.ends_with(':') => Line::Label(&text[..text.len() - 1]),
            Some(b'.') => Line::Directive(inside),
            _ => Line::Instruction(inside),
        }
    }

    /// Adds `line` to `all`, with names that say what they stand for.
    fn add(&self, line: &str, deep: usize, all: &mut String) {
        let mut rest = line;
        while let Some(first) = rest.chars().next() {
            let size = if first == '"' {
                rest[1..].find('"').map_or(rest.len(), |end| end + 2)
            } else if is_name(first) {
                rest.find(|c| !is_name(c)).unwrap_or(rest.len())
            } else {
                all.push(first);
                rest = &rest[first.len_utf8()..];
                continue;
            };
            let name = &rest[..size];
            rest = &rest[size..];
            let (symbol, how) = name.split_once('@').unwrap_or((name, ""));
            if symbol.ends_with("_MergedGlobals") {
                // Where a variable is among the others changes with each new one.
                all.push_str("variable ");
                rest = rest.trim_start_matches(|c: char| c == '+' || c.is_ascii_digit());
            } else if is_block(symbol) {
                // The number of the function, and then that of the block. Others have only one, which is of the whole file.
                all.push_str("block ");
                all.push_str(symbol.rsplit_once('_').map_or("", |(_, block)| block));
            } else if let Some((name, content)) = self.constants.get_key_value(symbol) {
                all.push_str("constant ");
                if deep > 0 {
                    all.push_str(&self.digest(name, content, deep - 1).to_string());
                }
            } else {
                all.push_str(&without_numbers(symbol));
            }
            all.push_str(how);
        }
        all.push('\n');
    }

    fn digest(&self, name: &'a str, content: &[&str], deep: usize) -> u64 {
        if let Some(known) = self.digests.borrow().get(&(name, deep)) {
            return *known;
        }
        let mut all = String::new();
        content.iter().for_each(|line| self.add(line, deep, &mut all));
        let digest = cache::hash(&all);
        self.digests.borrow_mut().insert((name, deep), digest);
        digest
    }

    /// The function that an instruction calls, or goes to without coming back, if it says which.
    fn called(&self, instruction: &str) -> Option<String> {
        let (what, to) = instruction.split_once(char::is_whitespace)?;
        if !["bl", "b", "call", "callq", "jmp", "jmpq"].contains(&what) {
            return None;
        }
        let to = to.trim().split('@').next()?.trim_matches('"');
        let is_symbol = !is_private(to) && to.starts_with(is_name);
        is_symbol.then(|| without_numbers(to.strip_prefix(self.prefix).unwrap_or(to)).into_owned())
    }
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '$' | '@')
}

fn is_private(name: &str) -> bool {
    // Those of a program begin with `_` where these begin with `L` or `l`, and elsewhere these have a point.
    name.starts_with(".L") || cfg!(target_os = "macos") && name.starts_with(['L', 'l'])
}

/// Whether this is a place in a function, or next to one.
fn is_block(name: &str) -> bool {
    is_private(name) && ["BB", "tmp", "func", "loh"].iter().any(|kind| name.trim_start_matches(['.', 'L', 'l']).starts_with(kind))
}

fn is_content(directive: &str) -> bool {
    ![".section", ".text", ".data", ".bss", ".p2align", ".align", ".globl", ".type", ".size", ".hidden", ".local", ".weak"].iter().any(|other| directive.starts_with(other))
}

/// `Array._grow:248.cold.1` is `Array._grow.cold`, and `forC.308` is `forC`.
pub fn without_numbers(name: &str) -> Cow<'_, str> {
    let mut all = String::new();
    let mut rest = name;
    while let Some(at) = rest.find([':', '.']) {
        let (before, after) = rest.split_at(at);
        let left = after[1..].trim_start_matches(|c: char| c.is_ascii_digit());
        // Only a whole part, so that `x.2d` stays.
        let is_number = left.len() + 1 < after.len() && !left.starts_with(is_name_part);
        all.push_str(before);
        if !is_number {
            all.push_str(&after[..1]);
        }
        rest = if is_number { left } else { &after[1..] };
    }
    if all.is_empty() { name.into() } else { (all + rest).into() }
}

fn is_name_part(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn without_comment<'a>(line: &'a str, comment: &str) -> &'a str {
    let (mut quoted, mut escaped) = (false, false);
    for (at, c) in line.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = quoted,
            '"' => quoted = !quoted,
            _ if !quoted && line[at..].starts_with(comment) => return &line[..at],
            _ => {}
        }
    }
    line
}

/// The lines that belong to no function.
fn outside(text: &str) -> impl Iterator<Item = &str> {
    let mut inside = false;
    // The table of calls has numbers of functions and distances in it. It is the last thing in the file, if it is there.
    text.lines().take_while(|line| !line.contains("LLVM_StackMaps:")).filter(move |line| {
        inside |= line.contains(BEGIN);
        let is_outside = !inside;
        inside &= !line.contains(END);
        is_outside
    })
}

impl Code {
    pub fn read(text: &str) -> Code {
        let reader = Reader::of(text);
        let mut functions = Vec::new();
        let mut current: Option<(Function, String)> = None;
        for line in text.lines() {
            if let Some((_, name)) = line.split_once(BEGIN) {
                let name = without_numbers(name.trim()).into_owned();
                current = Some((Function { name, body: 0, instructions: 0, calls: BTreeMap::new() }, String::new()));
                continue;
            }
            let Some((function, body)) = &mut current else { continue };
            match reader.line(line) {
                Line::Instruction(instruction) => {
                    function.instructions += 1;
                    if let Some(name) = reader.called(instruction) {
                        *function.calls.entry(name).or_default() += 1;
                    }
                    reader.add(instruction, DEEP, body);
                }
                // The others are for the linker and for debuggers.
                Line::Label(name) if is_block(name) && name.contains("BB") => reader.add(name, 0, body),
                _ => {}
            }
            if line.contains(END) && let Some((mut function, body)) = current.take() {
                function.body = cache::hash(&body);
                functions.push(function);
            }
        }
        let mut data: Vec<String> = outside(text).filter_map(|line| match reader.line(line) {
            Line::Directive(directive) if is_content(directive) => Some(directive),
            _ => None,
        }).map(|directive| {
            let mut all = String::new();
            reader.add(directive, DEEP, &mut all);
            all
        }).collect();
        data.sort_unstable();
        Code { functions, data: cache::hash(&data) }
    }

    /// What `new` has that this does not have, and the other way around. The largest change comes first.
    pub fn compare(&self, new: &Code) -> Changes {
        let mut named: BTreeMap<&str, [Vec<&Function>; 2]> = BTreeMap::new();
        for (which, code) in [self, new].into_iter().enumerate() {
            code.functions.iter().for_each(|function| named.entry(&function.name).or_default()[which].push(function));
        }
        let mut changes = Changes {
            same: 0,
            changed: Vec::new(),
            instructions: [self, new].map(|code| code.functions.iter().map(|function| function.instructions).sum()),
            data: self.data != new.data,
            moved: !self.functions.iter().map(|f| (&f.name, f.body)).eq(new.functions.iter().map(|f| (&f.name, f.body))),
        };
        for (name, [mut old, mut new]) in named {
            // Copies of one function for several types have the same name.
            old.retain(|function| {
                let twin = new.iter().position(|other| other.body == function.body);
                twin.map(|at| new.remove(at)).is_none() || { changes.same += 1; false }
            });
            [&mut old, &mut new].into_iter().for_each(|functions| functions.sort_by_key(|function| function.instructions));
            for i in 0..old.len().max(new.len()) {
                let pair = [old.get(i), new.get(i)];
                let calls = |which: usize, name: &str| pair[which].and_then(|function| function.calls.get(name)).copied().unwrap_or(0);
                let mut names: Vec<&String> = pair.iter().flatten().flat_map(|function| function.calls.keys()).collect();
                names.sort_unstable();
                names.dedup();
                let calls = names.into_iter().map(|name| (name.clone(), [calls(0, name), calls(1, name)])).filter(|(_, [a, b])| a != b).collect();
                changes.changed.push(Change { name: name.into(), instructions: pair.map(|function| function.map(|function| function.instructions)), calls });
            }
        }
        changes.changed.sort_by_key(|change| std::cmp::Reverse(change.difference().unsigned_abs()));
        changes
    }
}

impl Change {
    fn difference(&self) -> i64 {
        let [old, new] = self.instructions.map(|n| n.unwrap_or(0) as i64);
        new - old
    }
}

impl Changes {
    /// Whether both programs do the same steps, wherever these are.
    pub fn none(&self) -> bool {
        self.changed.is_empty() && !self.data
    }

    pub fn json(&self) -> Value {
        let count = |is: fn(&Change) -> bool| self.changed.iter().filter(|change| is(change)).count();
        let rows: Vec<Value> = self.changed.iter().take(SHOWN).map(|change| {
            let calls: serde_json::Map<String, Value> = change.calls.iter().map(|(name, counts)| (name.clone(), json!(counts))).collect();
            json!({ "function": change.name, "machine_instructions": change.instructions, "calls": calls })
        }).collect();
        json!({
            "same": self.same,
            "larger": count(|change| change.instructions[0].is_some() && change.difference() > 0 && change.instructions[1].is_some()),
            "smaller": count(|change| change.instructions[1].is_some() && change.difference() < 0),
            "rewritten": count(|change| change.difference() == 0),
            "added": count(|change| change.instructions[0].is_none()),
            "removed": count(|change| change.instructions[1].is_none()),
            "machine_instructions": self.instructions, "data_changed": self.data, "changed": rows,
        })
    }
}

/// The same program with room of a random size before each function, so that all code is somewhere else. 0 leaves it as it is.
pub fn moved(text: &str, seed: u64) -> Cow<'_, str> {
    if seed == 0 {
        return text.into();
    }
    // Functions begin at multiples of this anyway, and lines of a cache have 64 or 128 bytes.
    let step = if cfg!(target_arch = "aarch64") { 4 } else { 16 };
    let mut random = seed;
    let mut all = String::with_capacity(text.len() + text.len() / 16);
    for line in text.lines() {
        if line.contains(BEGIN) {
            // The generator SplitMix64.
            random = random.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut mixed = random;
            mixed = (mixed ^ mixed >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            mixed = (mixed ^ mixed >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
            all.push_str(&format!("\t.space {}\n", (mixed ^ mixed >> 31) % (128 / step) * step));
        }
        all.push_str(line);
        all.push('\n');
    }
    all.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file with these functions, as clang writes it for this system.
    fn file(functions: &[(&str, &str)], data: &str) -> String {
        let (comment, prefix) = if cfg!(target_os = "macos") { (";", "_") } else if cfg!(target_arch = "aarch64") { ("//", "") } else { ("#", "") };
        let functions: String = functions.iter().map(|(name, body)| format!("\t.p2align\t2 {comment} {BEGIN}{name}\n\"{prefix}{name}\":\n{body}\t{comment} {END}\n")).collect();
        format!("\t.text\n{functions}{data}\n{}", if prefix.is_empty() { "" } else { ".subsections_via_symbols\n" })
    }

    #[test]
    fn numbers_are_no_change() {
        let private = if cfg!(target_os = "macos") { "l_" } else { ".L" };
        let label = if cfg!(target_os = "macos") { "LBB" } else { ".LBB" };
        let program = |n: usize, text: &str| file(&[(&format!("forC.{n}"), "\tret\n"), (&format!("work:{n}.cold.{n}"), &format!("{label}{n}_1:\n\tload\tx0, {private}text.{n}\n\tb\t{label}{n}_1\n"))], &format!("{private}text.{n}:\n\t.asciz \"{text}; # // \\\" {n}\"\n").replace(&format!(" {n}\""), "\""));
        let old = Code::read(&program(12, "one"));
        assert_eq!((old.functions.len(), old.functions[1].name.as_str(), old.functions[1].instructions), (2, "work.cold", 2));
        let same = old.compare(&Code::read(&program(345, "one")));
        assert!(same.none() && same.same == 2 && !same.moved);
        // What it reads is not the same any more.
        let other = old.compare(&Code::read(&program(12, "two")));
        assert!(other.same == 1 && other.changed[0].name == "work.cold" && other.data);
    }

    #[test]
    fn tables_that_name_themselves() {
        let program = |n: usize, last: usize| {
            let entries: String = (0..8).map(|entry| format!("\t.long\t.LBB{n}_{}-.LJTI{n}_0\n", if entry == 7 { last } else { entry })).collect();
            Code::read(&file(&[("pick:1", &format!("\tjmpq\t*.LJTI{n}_0(,%rax,8)\n"))], &format!(".LJTI{n}_0:\n{entries}")))
        };
        let old = program(12, 7);
        assert!(old.compare(&program(345, 7)).none());
        assert!(!old.compare(&program(12, 3)).none());
    }

    #[test]
    fn says_what_changed() {
        let call = if cfg!(target_arch = "aarch64") { "bl" } else { "callq" };
        let malloc = if cfg!(target_os = "macos") { "_malloc" } else { "malloc" };
        let (one, two) = (format!("\t{call}\t{malloc}\n\tret\n"), format!("\t{call}\t{malloc}\n\t{call}\t{malloc}\n\tret\n"));
        let old = Code::read(&file(&[("a:1", &one), ("b:2", "\tret\n"), ("gone:3", "\tret\n")], ""));
        let new = old.compare(&Code::read(&file(&[("b:1", "\tret\n"), ("a:2", &two)], "")));
        let said = new.json();
        assert_eq!((said["same"].as_u64(), said["larger"].as_u64(), said["removed"].as_u64(), new.moved), (Some(1), Some(1), Some(1), true), "{said}");
        let grown = said["changed"].as_array().unwrap().iter().find(|row| row["function"] == "a").unwrap();
        assert_eq!((&grown["machine_instructions"], &grown["calls"]), (&json!([2, 3]), &json!({ "malloc": [1, 2] })), "{said}");
    }

    #[test]
    fn other_places_are_the_same_code() {
        let text = file(&[("a:1", "\tret\n"), ("b:2", "\tret\n")], "");
        let [one, two] = [1, 2].map(|seed| moved(&text, seed));
        assert!(one != two && moved(&text, 0) == text && one == moved(&text, 1));
        let changes = Code::read(&text).compare(&Code::read(&one));
        assert!(changes.changed.is_empty() && changes.same == 2);
    }
}
