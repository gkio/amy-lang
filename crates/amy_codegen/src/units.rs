//! Cuts a large program into units, so that several `clang` compile it at the same time. One of them uses one processor,
//! and needs seconds for a large program.
//!
//! LLVM knows less about a function in another unit. So that the code stays nearly as fast:
//!
//! - Small functions are in each unit that calls them, to be built into their callers there. Only one unit has the code.
//! - A function with one caller is in the unit of that, since LLVM builds it in whatever its size.
//! - Units follow the order of calls, and what only one unit uses stays unknown to the others.
use amy_ast::intern::{Map, Set};
use std::borrow::Cow;

/// How many lines are worth a process of their own.
const LINES: usize = 8_000;
const MOST: usize = 8;
/// Up to how many lines a function is small. LLVM makes much less of them: 94 lines can be 88 instructions.
const SMALL: usize = 100;

/// The parts of its text.
pub type Unit<'a> = Vec<Cow<'a, str>>;

/// Something with a name: a function, a variable or a constant.
struct Item<'a> {
    text: Cow<'a, str>,
    lines: usize,
    kind: Kind,
    /// Which others it names, each once, in the order of the text.
    names: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Function,
    /// One that is a part of each caller, and nowhere else.
    Inlined,
    /// What the system has, and constants without an address of their own. Each unit can have them.
    Anywhere,
    Variable,
}

/// The units of a program that is large enough, at most `processors`. The first one has `main`.
pub fn split(ir: &str, processors: usize) -> Option<Vec<Unit<'_>>> {
    let count = (ir.lines().count() / LINES).min(MOST).min(processors);
    (count > 1).then(|| cut(ir, count))
}

fn cut(ir: &str, count: usize) -> Vec<Unit<'_>> {
    let (mut items, common) = read(ir);
    tell_tables(&mut items, count);
    link(&mut items);
    let calls: Vec<Vec<usize>> = (0..items.len()).map(|item| if items[item].is_code() { called(&items, item) } else { Vec::new() }).collect();
    let homes = place(&items, &calls, count);
    let contents: Vec<Vec<usize>> = (0..count).map(|unit| content(&items, &calls, &homes, unit)).collect();
    let named: Vec<Set<usize>> = contents.iter().map(|content| all_names(&items, content)).collect();
    let users = (0..items.len()).map(|item| (0..count).filter(|unit| named[*unit].contains(&item)).collect()).collect();
    let whole = Whole { items, homes, users };
    let write = |unit: usize| {
        let mut text = vec![common.clone().into(), tables(unit, count).into()];
        whole.write(unit, &contents[unit], &named[unit], &mut text);
        text
    };
    (0..count).map(write).collect()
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
    /// The unit that has the code of a function.
    homes: Vec<Option<usize>>,
    /// The units that name something. The first of them has it if it is a variable, and the others only know of it.
    users: Vec<Vec<usize>>,
}

impl<'a> Whole<'a> {
    fn write(&self, unit: usize, content: &[usize], named: &Set<usize>, text: &mut Unit<'a>) {
        for &item in content {
            let is_shared = self.users[item].iter().any(|user| *user != unit);
            let is_copy = self.homes[item] != Some(unit);
            let item = &self.items[item];
            match item.kind {
                Kind::Function if is_copy => push_as("available_externally hidden", item, text),
                Kind::Function if is_shared => push_as("hidden", item, text),
                _ => text.push(item.text.clone()),
            }
        }
        let there: Set<usize> = content.iter().copied().collect();
        let mut others: Vec<usize> = named.iter().copied().filter(|name| !there.contains(name)).collect();
        others.sort_unstable();
        for name in others {
            let (item, users) = (&self.items[name], &self.users[name]);
            match item.kind {
                Kind::Function | Kind::Inlined => text.push(declared(item.head()).into()),
                Kind::Variable if users[0] != unit => text.push(outside(&item.text).into()),
                Kind::Variable if users.len() > 1 => push_as("hidden", item, text),
                Kind::Variable | Kind::Anywhere => text.push(item.text.clone()),
            }
        }
    }
}

impl Item<'_> {
    fn is_code(&self) -> bool {
        matches!(self.kind, Kind::Function | Kind::Inlined)
    }

    fn head(&self) -> &str {
        self.text.lines().next().unwrap_or_default()
    }
}

/// Everything with a name, and the lines that all units need: types, and notes for LLVM.
fn read(ir: &str) -> (Vec<Item<'_>>, String) {
    let (mut items, mut common, mut rest) = (Vec::new(), String::new(), ir);
    while !rest.is_empty() {
        let line = rest.split_inclusive('\n').next().expect("the rest is not empty");
        let is_function = line.starts_with("define ");
        let size = if is_function && !line.trim_end().ends_with('}') { rest.find("\n}\n").map_or(rest.len(), |at| at + 3) } else { line.len() };
        let (text, after) = rest.split_at(size);
        rest = after;
        let kind = if is_function {
            if line.contains(" alwaysinline") { Kind::Inlined } else { Kind::Function }
        } else if line.starts_with("declare ") || line.starts_with('@') && (line.contains(" = external ") || line.contains(" unnamed_addr constant ")) {
            Kind::Anywhere
        } else if line.starts_with('@') {
            Kind::Variable
        } else {
            common.push_str(text);
            continue;
        };
        items.push(Item { text: text.into(), lines: text.lines().count(), kind, names: Vec::new() });
    }
    (items, common)
}

/// Every name in a text, with its `@`. What stands in the bytes of a constant is none, such as the `@main` in a list of words.
fn names(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let mut at = rest.find('@')?;
        // LLVM writes a quote inside of them as `\22`.
        while let Some(bytes) = rest[..at].find(" c\"") {
            rest = &rest[bytes + 3..];
            rest = &rest[rest.find('"')? + 1..];
            at = rest.find('@')?;
        }
        rest = &rest[at..];
        let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '$' | '-');
        let end = if rest[1..].starts_with('"') { rest[2..].find('"').map(|at| at + 3) } else { rest[1..].find(|c| !is_part(c)).map(|at| at + 1) };
        let (name, after) = rest.split_at(end.unwrap_or(rest.len()));
        rest = after;
        Some(name)
    })
}

/// Notes which items name which.
fn link(items: &mut [Item]) {
    let numbers: Map<&str, usize> = items.iter().enumerate().filter_map(|(at, item)| Some((names(&item.text).next()?, at))).collect();
    let named = |(at, item): (usize, &Item)| {
        let mut seen = Set::from_iter([at]);
        names(&item.text).filter_map(|name| numbers.get(name).copied()).filter(|name| seen.insert(*name)).collect()
    };
    let found: Vec<Vec<usize>> = items.iter().enumerate().map(named).collect();
    items.iter_mut().zip(found).for_each(|(item, names)| item.names = names);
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

/// The unit of each function that has code of its own, about the same number of lines in each.
fn place(items: &[Item], calls: &[Vec<usize>], count: usize) -> Vec<Option<usize>> {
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
    let mut homes = vec![None; items.len()];
    let (mut unit, mut lines) = (0, 0);
    // A group that is larger than a unit has to be cut.
    for part in groups.iter().flat_map(|(size, group)| group.chunks(if size * count > total { 1 } else { group.len() })) {
        let size: usize = part.iter().map(|item| items[*item].lines).sum();
        if unit + 1 < count && lines + size / 2 > total * (unit + 1) / count {
            unit += 1;
        }
        lines += size;
        part.iter().for_each(|item| homes[*item] = Some(unit));
    }
    homes
}

/// Appends an item with other words in place of `internal` or `private`. `main` and the functions for C have neither.
fn push_as<'a>(words: &str, item: &Item<'a>, unit: &mut Unit<'a>) {
    let head = &item.text[..item.text.find('(').unwrap_or(item.text.len())];
    let Some((at, word)) = ["internal ", "private "].iter().find_map(|word| Some((head.find(word)?, word))) else {
        return unit.push(item.text.clone());
    };
    unit.push(format!("{}{words} ", &head[..at]).into());
    let end = at + word.len();
    unit.push(match &item.text {
        Cow::Borrowed(text) => text[end..].into(),
        Cow::Owned(text) => text[end..].to_string().into(),
    });
}

/// The declaration for a function that starts with this line. LLVM also wants to know there whether it is `cold`.
fn declared(head: &str) -> String {
    let name = names(head).next().unwrap_or_default();
    let start = head.find('@').unwrap_or(0) + name.len();
    let head = &head[..start + end(&head[start..], &['{'])];
    head.replacen("define internal", "declare hidden", 1).replacen("define ", "declare ", 1) + "\n"
}

/// The declaration for a variable, which has its type but not its value.
fn outside(text: &str) -> String {
    let kind = if text.contains(" global ") { " global " } else { " constant " };
    let (before, value) = text.split_once(kind).unwrap_or((text, ""));
    let before = before.replacen("= internal", "= external hidden", 1);
    format!("{before}{kind}{}\n", &value[..end(value, &[' ', ',', '\n'])])
}

/// Where the first of these characters is that is not between brackets.
fn end(text: &str, stops: &[char]) -> usize {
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
