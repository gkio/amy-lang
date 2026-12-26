//! Cuts a large program into units, so that several `clang` compile it at the same time, and after an edit only those that the edit
//! changed. One of them uses one processor, and needs seconds for a large program.
//!
//! LLVM knows less about a function in another unit. So that the code stays nearly as fast:
//!
//! - Small functions are in each unit that calls them, to be built into their callers there. Only one unit has the code.
//! - A function with one caller is in the unit of that, since LLVM builds it in whatever its size.
//! - Units follow the order of calls, and what only one unit uses stays unknown to the others.
//!
//! So that the text of a unit stays the same while something else in the program changes:
//!
//! - Functions and variables are named after what they are, not after how many there are before them.
//! - Texts, types, loops and the places of calls have numbers of their own in each unit. Those of the places are replaced in the
//!   object file, so that reports find them.
//! - What is about the whole program is in the last unit, such as the text that says where calls are in the source.
//! - The program is cut before certain functions, whatever is in front of them.
use amy_ast::intern::{Map, Set};
use std::fmt::Write;
use std::hash::{DefaultHasher, Hash, Hasher};

/// A program with fewer lines is not cut.
const LARGE: usize = 16_000;
/// About how many lines are worth a process of their own, which takes as long to start as to compile 500. Twice as many, or
/// four times and so on, for programs that would be more than `MOST` units.
const LINES: usize = 2_000;
const MOST: usize = 96;
/// Up to how many lines a function is small. LLVM makes much less of them: 94 lines can be 88 instructions.
const SMALL: usize = 100;

/// A part of a program for one `clang`.
pub struct Unit {
    pub text: String,
    /// Which place in the program each number of a place means that the unit has, see `Places`. The last unit has no calls and
    /// no table of them.
    pub places: Vec<u32>,
}

/// Something with a name: a function, a variable or a constant.
struct Item<'a> {
    text: &'a str,
    lines: usize,
    kind: Kind,
    /// Which others it names, each once, in the order of the text.
    names: Vec<usize>,
    /// Its name without the number at the end, if it has one and nothing outside of the program can use it.
    base: Option<&'a str>,
    /// What it is called in all units, if several have it.
    name: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Function,
    /// One that is a part of each caller, and nowhere else.
    Inlined,
    /// What the system has, and constants without an address of their own. Each unit can have them.
    Anywhere,
    Variable,
    /// Something about the whole program that changes with nearly every edit. Only the last unit has it.
    Last,
}

/// What the program looks into for the calls of all units. The last unit has the real ones.
const ABOUT_UNITS: &str = "@amy.units.count = internal constant i64 0
@amy.units.calls = internal constant [0 x ptr] []
";

/// These say it for a program of one unit, see `amy_calls` in `lib.rs`, and are replaced.
const LOOKUPS: [(&str, &str); 2] = [
    ("define internal i64 @amy_units(", "define internal i64 @amy_units() alwaysinline nounwind {
  %count = load i64, ptr @amy.units.count
  ret i64 %count
}
"),
    ("define internal ptr @amy_calls(", "define internal ptr @amy_calls(i64 %unit) noinline nounwind {
  %at = getelementptr ptr, ptr @amy.units.calls, i64 %unit
  %calls = load ptr, ptr %at
  %table = call ptr %calls()
  ret ptr %table
}
"),
];

/// Whether a program is large enough for units.
pub fn are_worth_it(ir: &str) -> bool {
    ir.lines().nth(LARGE - 1).is_some()
}

/// The units of a program. The first one has `main`.
pub fn split(ir: &str) -> Vec<Unit> {
    let mut whole = read(ir);
    link(&mut whole);
    name(&mut whole.items);
    let items = &whole.items;
    let calls: Vec<Vec<usize>> = (0..items.len()).map(|item| if items[item].is_code() { called(items, item) } else { Vec::new() }).collect();
    let (homes, count) = place(items, &calls);
    let contents: Vec<Vec<usize>> = (0..count).map(|unit| content(items, &calls, &homes, unit)).collect();
    let named: Vec<Set<usize>> = contents.iter().map(|content| all_names(items, content)).collect();
    whole.users = (0..items.len()).map(|item| (0..count).filter(|unit| named[*unit].contains(&item)).collect()).collect();
    whole.homes = homes;
    let is_shared = |item: usize| match whole.items[item].kind {
        Kind::Function => whole.users[item].iter().any(|user| Some(*user) != whole.homes[item]),
        Kind::Variable => whole.users[item].len() > 1,
        Kind::Inlined | Kind::Anywhere => false,
        Kind::Last => true,
    };
    whole.is_shared = (0..whole.items.len()).map(is_shared).collect();
    let units = contents.iter().enumerate().map(|(unit, content)| Writer::unit(&whole, unit, content));
    units.chain([Writer::last(&whole, &contents)]).collect()
}

/// The functions that a unit has the text of: its own, and copies of small ones that these call.
fn content(items: &[Item], calls: &[Vec<usize>], homes: &[Option<usize>], unit: usize) -> Vec<usize> {
    let mut content: Vec<usize> = (0..items.len()).filter(|item| homes[*item] == Some(unit)).collect();
    let mut there: Set<usize> = content.iter().copied().collect();
    let mut at = 0;
    while at < content.len() {
        for &callee in &calls[content[at]] {
            let item = &items[callee];
            let is_small = item.lines <= SMALL && !item.head().contains(" noinline");
            if (is_small || item.kind == Kind::Inlined) && there.insert(callee) {
                content.push(callee);
            }
        }
        at += 1;
    }
    content
}

/// What functions name, also through constants and variables. Assembly has other names for variables, so all that it could
/// mean are in a list for LLVM, and here in each unit.
fn all_names(items: &[Item], functions: &[usize]) -> Set<usize> {
    let lists = (0..items.len()).filter(|item| items[*item].text.starts_with("@llvm.compiler.used"));
    let (mut found, mut open) = (Set::default(), functions.iter().copied().chain(lists).collect::<Vec<_>>());
    while let Some(item) = open.pop() {
        open.extend(items[item].names.iter().filter(|name| found.insert(**name) && !items[**name].is_code()));
    }
    found
}

/// The program before it is cut, and where its parts go.
struct Whole<'a> {
    items: Vec<Item<'a>>,
    numbers: Map<&'a str, usize>,
    /// Lines that all units need: notes for LLVM.
    common: String,
    /// What the linker is told, which only the last unit says.
    libraries: String,
    /// What follows after `%stored.N = `.
    types: Map<usize, &'a str>,
    /// What follows after `!N = distinct !{!N`.
    loops: Map<usize, &'a str>,
    /// The unit that has the code of a function.
    homes: Vec<Option<usize>>,
    /// The units that name something. The first of them has it if it is a variable, and the others only know of it.
    users: Vec<Vec<usize>>,
    /// Whether another unit than the one that has it names it.
    is_shared: Vec<bool>,
}

/// Numbers that only count within a unit, in the order in which they come up.
#[derive(Default)]
struct Own {
    numbers: Map<usize, usize>,
    all: Vec<usize>,
}

impl Own {
    fn number(&mut self, of: usize) -> usize {
        *self.numbers.entry(of).or_insert_with(|| {
            self.all.push(of);
            self.all.len() - 1
        })
    }
}

/// One unit while its text is written.
struct Writer<'w, 'a> {
    whole: &'w Whole<'a>,
    text: String,
    /// What the text names, and so has to say something about.
    named: Own,
    /// What no other unit knows under this name.
    own: Own,
    types: Own,
    loops: Own,
    /// The places of its calls.
    places: Own,
}

impl<'w, 'a> Writer<'w, 'a> {
    fn empty(whole: &'w Whole<'a>) -> Self {
        Writer { whole, text: String::new(), named: Own::default(), own: Own::default(), types: Own::default(), loops: Own::default(), places: Own::default() }
    }

    fn unit(whole: &'w Whole<'a>, unit: usize, content: &[usize]) -> Unit {
        let mut own = Writer::empty(whole);
        own.text += &whole.common;
        own.text += &super::CALLS.replace("internal ptr @amy_calls(i64 %unit)", &format!("hidden ptr {}()", whole.table(content))).replace("ATTRIBUTES", "nounwind");
        for &item in content {
            let is_shared = whole.is_shared[item];
            let is_copy = whole.homes[item] != Some(unit);
            let item = &whole.items[item];
            match item.kind {
                Kind::Function if is_copy => own.add_as("available_externally hidden", item.text),
                Kind::Function if is_shared => own.add_as("hidden", item.text),
                _ => own.add(item.text),
            }
        }
        for list in whole.items.iter().filter(|item| item.is_list()) {
            for &name in &list.names {
                own.named.number(name);
            }
        }
        own.finish(Some(unit), &content.iter().copied().collect());
        Unit { text: own.text, places: own.places.all.into_iter().map(|place| place as u32).collect() }
    }

    /// The unit for what is about the whole program: where the tables and the calls of the others are, and which libraries it needs.
    fn last(whole: &'w Whole<'a>, contents: &[Vec<usize>]) -> Unit {
        let mut own = Writer::empty(whole);
        let tables: Vec<String> = contents.iter().map(|content| format!("ptr {}", whole.table(content))).collect();
        tables.iter().for_each(|table| writeln!(own.text, "declare hidden {table}()").unwrap());
        let count = tables.len();
        writeln!(own.text, "@amy.units.count = hidden constant i64 {count}\n@amy.units.calls = hidden constant [{count} x ptr] [{}]", tables.join(", ")).unwrap();
        for item in whole.items.iter().filter(|item| item.kind == Kind::Last && !ABOUT_UNITS.contains(item.text)) {
            own.add_as("hidden", item.text);
        }
        own.finish(None, &(0..whole.items.len()).filter(|item| whole.items[*item].kind == Kind::Last).collect());
        own.text += &whole.libraries;
        Unit { text: own.text, places: Vec::new() }
    }

    /// Adds what the text names and does not have yet, and the numbered notes.
    fn finish(&mut self, unit: Option<usize>, there: &Set<usize>) {
        let whole = self.whole;
        let mut at = 0;
        while let Some(&name) = self.named.all.get(at) {
            at += 1;
            if there.contains(&name) {
                continue;
            }
            let (item, users) = (&whole.items[name], &whole.users[name]);
            match item.kind {
                Kind::Function | Kind::Inlined => self.add(&declared(item.head())),
                Kind::Last => self.add(&outside(item.text)),
                Kind::Variable if users.first().copied() != unit => self.add(&outside(item.text)),
                Kind::Variable if whole.is_shared[name] => self.add_as("hidden", item.text),
                Kind::Variable | Kind::Anywhere => self.add(item.text),
            }
        }
        // A type has to be there before a constant that has it.
        let rest = std::mem::take(&mut self.text);
        at = 0;
        while let Some(of) = self.types.all.get(at) {
            write!(self.text, "%stored.{at} = ").unwrap();
            self.add(whole.types[of]);
            at += 1;
        }
        self.text += &rest;
        for (at, of) in self.loops.all.iter().enumerate() {
            let id = super::FIRST_LOOP + at;
            write!(self.text, "!{id} = distinct !{{!{id}{}", whole.loops[of]).unwrap();
        }
    }

    /// Appends a part of the program, with the names and numbers of this unit.
    fn add(&mut self, text: &str) {
        let whole = self.whole;
        let mut marks = Marks { rest: text };
        while let Some((before, mark)) = marks.next() {
            self.text += before;
            let number = match mark {
                Mark::Name(name) => {
                    let Some(&item) = whole.numbers.get(name) else {
                        self.text += name;
                        continue;
                    };
                    self.named.number(item);
                    match whole.items[item].base {
                        Some(base) if !whole.is_shared[item] => write!(self.text, "{base}.{}{}", self.own.number(item), end(name)).unwrap(),
                        _ => self.text += &whole.items[item].name,
                    }
                    continue;
                }
                Mark::Place(place) => self.places.number(place),
                Mark::Loop(id) => super::FIRST_LOOP + self.loops.number(id),
                Mark::Type(id) => self.types.number(id),
            };
            write!(self.text, "{number}").unwrap();
        }
        self.text += marks.rest;
    }

    /// The same for an item with other words in place of `internal` or `private`. `main` and the functions for C have neither.
    fn add_as(&mut self, words: &str, text: &str) {
        let head = &text[..text.find('(').unwrap_or(text.len())];
        let Some((at, word)) = ["internal ", "private "].iter().find_map(|word| Some((head.find(word)?, word))) else {
            return self.add(text);
        };
        self.add(&text[..at]);
        self.text += words;
        self.text.push(' ');
        self.add(&text[at + word.len()..]);
    }
}

impl Whole<'_> {
    /// The function that returns the table of calls of the unit with this content. A number would change with those before it.
    fn table(&self, content: &[usize]) -> String {
        format!("@\"amy_calls.{}\"", self.items[content[0]].name.trim_matches(['@', '"']))
    }
}

impl Item<'_> {
    fn is_code(&self) -> bool {
        matches!(self.kind, Kind::Function | Kind::Inlined)
    }

    /// Whether it lists what assembly can mean, for LLVM.
    fn is_list(&self) -> bool {
        self.text.starts_with("@llvm.compiler.used")
    }

    fn head(&self) -> &str {
        self.text.lines().next().unwrap_or_default()
    }
}

/// Everything with a name, and what else there is.
fn read(ir: &str) -> Whole<'_> {
    let mut whole = Whole { items: Vec::new(), numbers: Map::default(), common: String::new(), libraries: String::new(), types: Map::default(), loops: Map::default(), homes: Vec::new(), users: Vec::new(), is_shared: Vec::new() };
    for mut rest in [ir, ABOUT_UNITS] {
        while !rest.is_empty() {
            let line = rest.split_inclusive('\n').next().expect("the rest is not empty");
            let is_function = line.starts_with("define ");
            let size = if is_function && !line.trim_end().ends_with('}') { rest.find("\n}\n").map_or(rest.len(), |at| at + 3) } else { line.len() };
            let (text, after) = rest.split_at(size);
            rest = after;
            let kind = if is_function {
                if line.contains(" alwaysinline") { Kind::Inlined } else { Kind::Function }
            } else if line.starts_with("@amy.places = ") || line.starts_with("@amy.units.") {
                Kind::Last
            } else if line.starts_with("declare ") || line.starts_with('@') && (line.contains(" = external ") || line.contains(" unnamed_addr constant ")) {
                Kind::Anywhere
            } else if line.starts_with('@') {
                Kind::Variable
            } else {
                whole.note(line);
                continue;
            };
            let text = LOOKUPS.iter().find(|(start, _)| text.starts_with(start)).map_or(text, |(_, instead)| instead);
            whole.items.push(Item { text, lines: text.lines().count(), kind, names: Vec::new(), base: base(text), name: String::new() });
        }
    }
    whole
}

impl<'a> Whole<'a> {
    /// Reads a line that has no item.
    fn note(&mut self, line: &'a str) {
        let after = |start: &str| {
            let rest = line.strip_prefix(start)?;
            let (number, rest) = rest.split_at(rest.find(|c: char| !c.is_ascii_digit())?);
            Some((number.parse::<usize>().ok()?, rest))
        };
        if let Some((number, rest)) = after("%stored.") {
            self.types.insert(number, rest.trim_start_matches(" = "));
        } else if let Some((number, rest)) = after("!").filter(|(number, _)| *number >= super::FIRST_LOOP) {
            match rest.strip_prefix(&format!(" = distinct !{{!{number}")) {
                Some(rest) => drop(self.loops.insert(number, rest)),
                None => self.libraries += line,
            }
        } else if line.starts_with("!llvm.linker.options") {
            self.libraries += line;
        } else if !line.trim().is_empty() && !line.starts_with(';') {
            self.common += line;
        }
    }
}

/// What a unit has another word for.
enum Mark<'a> {
    Name(&'a str),
    /// The number of a call.
    Place(usize),
    Loop(usize),
    Type(usize),
}

/// What is in front of a number, and what the number then is.
type Numbered = (&'static str, fn(usize) -> Mark<'static>);
const NUMBERED: [Numbered; 3] = [("\"deopt\"(i32 ", Mark::Place), ("!llvm.loop !", Mark::Loop), ("%stored.", Mark::Type)];

/// Finds them in a text, each with what is before it.
struct Marks<'a> {
    rest: &'a str,
}

impl<'a> Marks<'a> {
    fn next(&mut self) -> Option<(&'a str, Mark<'a>)> {
        let (rest, bytes) = (self.rest, self.rest.as_bytes());
        let mut at = 0;
        while at < bytes.len() {
            match bytes[at] {
                b'@' => {
                    let (before, name) = rest.split_at(at);
                    let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '$' | '-');
                    let end = if name[1..].starts_with('"') { name[2..].find('"').map(|at| at + 3) } else { name[1..].find(|c| !is_part(c)).map(|at| at + 1) };
                    let (name, after) = name.split_at(end.unwrap_or(name.len()));
                    self.rest = after;
                    return Some((before, Mark::Name(name)));
                }
                b'"' | b'!' | b'%' => {
                    if let Some((word, mark)) = NUMBERED.iter().find(|(word, _)| bytes.get(at + 1) == word.as_bytes().get(1) && bytes[at..].starts_with(word.as_bytes())) {
                        let (before, number) = rest.split_at(at + word.len());
                        let (number, after) = number.split_at(number.find(|c: char| !c.is_ascii_digit()).unwrap_or(number.len()));
                        self.rest = after;
                        return Some((before, mark(number.parse().expect("the generator writes a number there"))));
                    }
                    if bytes[at] == b'"' {
                        // A text of the program can look like anything.
                        at += 1 + rest[at + 1..].find('"').unwrap_or(0);
                    }
                }
                b';' => at += rest[at..].find('\n').unwrap_or(0),
                _ => {}
            }
            at += 1;
        }
        None
    }
}

/// Every name in a text, with its `@`. What stands in the bytes of a constant is none, such as the `@main` in a list of words.
fn names(text: &str) -> impl Iterator<Item = &str> {
    let mut marks = Marks { rest: text };
    std::iter::from_fn(move || {
        loop {
            if let (_, Mark::Name(name)) = marks.next()? {
                return Some(name);
            }
        }
    })
}

/// Notes which items name which.
fn link(whole: &mut Whole) {
    whole.numbers = whole.items.iter().enumerate().filter_map(|(at, item)| Some((names(item.text).next()?, at))).collect();
    let numbers = &whole.numbers;
    let named = |(at, item): (usize, &Item)| {
        let mut seen = Set::from_iter([at]);
        names(item.text).filter_map(|name| numbers.get(name).copied()).filter(|name| seen.insert(*name)).collect()
    };
    let found: Vec<Vec<usize>> = whole.items.iter().enumerate().map(named).collect();
    whole.items.iter_mut().zip(found).for_each(|(item, names)| item.names = names);
}

/// Gives names to the items that have a number, such as `@"push:12"` or `@drop.7`: the same without it if no other is called so, and
/// if not, with a hash of what it does. So a name says nothing about the rest of the program.
fn name(items: &mut [Item]) {
    let mut like: Map<&str, usize> = Map::default();
    items.iter().filter_map(|item| item.base).for_each(|base| *like.entry(base).or_default() += 1);
    let is_alone: Vec<bool> = items.iter().map(|item| item.base.is_none_or(|base| like[base] == 1)).collect();
    let olds: Vec<&str> = items.iter().map(|item| names(item.text).next().unwrap_or_default()).collect();
    let own: Vec<u64> = (0..items.len()).map(|item| if is_alone[item] { hash(&items[item].base.unwrap_or(olds[item])) } else { likeness(items[item].text) }).collect();
    let mut hashes = own.clone();
    // Functions for two types are often the same but for what they call.
    for _ in 0..DEPTH {
        let with_names = |item: usize| hash(&(own[item], items[item].names.iter().map(|name| hashes[*name]).collect::<Vec<_>>()));
        hashes = (0..items.len()).map(|item| if is_alone[item] { own[item] } else { with_names(item) }).collect();
    }
    let mut same: Map<(&str, u64), usize> = Map::default();
    for (at, item) in items.iter_mut().enumerate() {
        item.name = match item.base {
            None => olds[at].into(),
            Some(base) if is_alone[at] => format!("{base}{}", end(olds[at])),
            Some(base) => {
                let before = same.entry((base, hashes[at])).or_default();
                *before += 1;
                format!("{base}{:016x}.{before}{}", hashes[at], end(olds[at]))
            }
        };
    }
}

/// How many calls deep functions with the same text are compared.
const DEPTH: usize = 3;

/// The name of an item without the number at its end, if only the program itself can use it.
fn base(text: &str) -> Option<&str> {
    let name = names(text).next()?;
    let base = without_number(name);
    let is_numbered = base.len() + end(name).len() < name.len() && base.ends_with([':', '.']);
    let head = &text[..text.find('(').unwrap_or(text.len())];
    (is_numbered && [" internal ", " private "].iter().any(|word| head.contains(word))).then_some(base)
}

fn without_number(name: &str) -> &str {
    name.trim_end_matches('"').trim_end_matches(|c: char| c.is_ascii_digit())
}

/// The quote at the end of a name, if it has one.
fn end(name: &str) -> &'static str {
    if name.ends_with('"') { "\"" } else { "" }
}

/// A hash of a text without its numbers.
fn likeness(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    let mut marks = Marks { rest: text };
    while let Some((before, mark)) = marks.next() {
        before.hash(&mut hasher);
        if let Mark::Name(name) = mark {
            without_number(name).hash(&mut hasher);
        }
    }
    marks.rest.hash(&mut hasher);
    hasher.finish()
}

fn hash(what: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    what.hash(&mut hasher);
    hasher.finish()
}

/// The functions that one names, by itself or through constants and variables.
fn called(items: &[Item], from: usize) -> Vec<usize> {
    let (mut found, mut seen, mut open) = (Vec::new(), Set::default(), vec![from]);
    while let Some(item) = open.pop() {
        for &name in &items[item].names {
            if name != from && seen.insert(name) {
                if items[name].is_code() { &mut found } else { &mut open }.push(name);
            }
        }
    }
    found
}

/// The unit of each function that has code of its own, and how many units there are.
fn place(items: &[Item], calls: &[Vec<usize>]) -> (Vec<Option<usize>>, usize) {
    let mut callers = vec![Vec::new(); items.len()];
    for (caller, callees) in calls.iter().enumerate() {
        callees.iter().for_each(|callee| callers[*callee].push(caller));
    }
    let start = items.iter().position(|item| item.text.starts_with("define i32 @main("));
    let mut order = Vec::new();
    let mut seen = vec![false; items.len()];
    for root in start.into_iter().chain(0..items.len()).filter(|item| items[*item].is_code()) {
        let mut open = vec![root];
        while let Some(item) = open.pop() {
            if !std::mem::replace(&mut seen[item], true) {
                order.push(item);
                open.extend(calls[item].iter().rev());
            }
        }
    }
    order.retain(|item| items[*item].kind == Kind::Function || callers[*item].is_empty());

    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut numbers = Map::default();
    for &item in &order {
        let mut top = item;
        // Functions that only call each other would go round for ever.
        for _ in 0..items.len() {
            let [caller] = callers[top][..] else { break };
            top = caller;
        }
        let number = *numbers.entry(top).or_insert(groups.len());
        if number == groups.len() {
            groups.push((0, Vec::new()));
        }
        groups[number].0 += items[item].lines;
        groups[number].1.push(item);
    }
    let total: usize = groups.iter().map(|group| group.0).sum();
    let mut size = LINES;
    while total / size > MOST {
        size *= 2;
    }
    let mut homes = vec![None; items.len()];
    let (mut unit, mut lines) = (0, 0);
    // A group that is larger than a unit has to be cut.
    for part in groups.iter().flat_map(|(lines, group)| group.chunks(if *lines > size { 1 } else { group.len() })) {
        let more: usize = part.iter().map(|item| items[*item].lines).sum();
        // What decides is the name of the function, so the same ones start a unit after an edit before them. A large one is more
        // likely to: then the units have the same size on average, whatever the size of the functions.
        let is_start = hash(&items[part[0]].name) % (size as u64 / 2) < more as u64;
        if lines >= size / 2 && is_start || lines > 0 && lines + more > size * 2 {
            unit += 1;
            lines = 0;
        }
        lines += more;
        part.iter().for_each(|item| homes[*item] = Some(unit));
    }
    (homes, unit + 1)
}

/// The declaration for a function that starts with this line. LLVM also wants to know there whether it is `cold`.
fn declared(head: &str) -> String {
    let name = names(head).next().unwrap_or_default();
    let start = head.find('@').unwrap_or(0) + name.len();
    let head = &head[..start + until(&head[start..], &['{'])];
    head.replacen("define internal", "declare hidden", 1).replacen("define ", "declare ", 1) + "\n"
}

/// The declaration for a variable, which has its type but not its value.
fn outside(text: &str) -> String {
    let kind = if text.contains(" global ") { " global " } else { " constant " };
    let (before, value) = text.split_once(kind).unwrap_or((text, ""));
    let before = before.replacen("= internal", "= external hidden", 1);
    format!("{before}{kind}{}\n", &value[..until(value, &[' ', ',', '\n'])])
}

/// Where the first of these characters is that is not between brackets.
fn until(text: &str, stops: &[char]) -> usize {
    let mut depth = 0;
    let is_end = |c: char| {
        let found = depth == 0 && stops.contains(&c);
        depth += i32::from("([{<".contains(c)) - i32::from(")]}>".contains(c));
        found
    };
    text.find(is_end).unwrap_or(text.len())
}

/// Has the program look into the tables of all units, see `amy_calls` in `lib.rs`.
fn tell_tables(items: &mut [Item], count: usize) {
    for item in items {
        if item.text.starts_with("define internal i64 @amy_units(") {
            item.text = format!("define internal i64 @amy_units() alwaysinline nounwind {{ ret i64 {count} }}\n").into();
        } else if item.text.starts_with("define internal ptr @amy_calls(") {
            let cases: String = (0..count).map(|unit| format!(" i64 {unit}, label %in{unit}")).collect();
            let answers: String = (0..count).map(|unit| format!("in{unit}:\n  %table{unit} = call ptr @amy_calls.{unit}()\n  ret ptr %table{unit}\n")).collect();
            item.text = format!("define internal ptr @amy_calls(i64 %unit) noinline nounwind {{\n  switch i64 %unit, label %in0 [{cases} ]\n{answers}}}\n").into();
        }
    }
}

/// The function that returns the table of this unit, and what the others have.
fn tables(own: usize, count: usize) -> String {
    let others: String = (0..count).filter(|unit| *unit != own).map(|unit| format!("declare hidden ptr @amy_calls.{unit}()\n")).collect();
    others + &super::CALLS.replace("internal ptr @amy_calls(i64 %unit)", &format!("hidden ptr @amy_calls.{own}()")).replace("ATTRIBUTES", "nounwind")
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_text_that_looks_like_a_name_is_none() {
        let line = "@words = private constant [2 x ptr] [ptr @one, ptr @two], c\"@main @three\", ptr @\"four five\"";
        assert_eq!(super::names(line).collect::<Vec<_>>(), ["@words", "@one", "@two", "@\"four five\""]);
        assert_eq!(super::names("@text = constant [5 x i8] c\"@main\"").count(), 1);
    }
}
