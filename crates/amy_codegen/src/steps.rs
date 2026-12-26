//! Makes a function that can wait of its LLVM code: one that returns when it has to wait, and goes on there when it is called again.
//!
//! What it needs again is in its frame, which its caller has room for. A frame begins with a number: 0 if the function is not at work,
//! or which wait it left at. So whoever calls such a function looks at that number afterwards, and returns as well if it is not 0. To
//! go on, the first of them is called again. It jumps to the call that it left at, and so on, until the one that waited is there. Rust
//! does the same.
//!
//! Variables whose address nobody takes stay where LLVM can put them into registers, and only go to the frame at a wait if somebody reads
//! them later. All others are in the frame from the beginning, so their addresses stay the same, unless no wait comes after them.
//!
//! This only knows what this crate writes: each instruction on a line, and each wait in blocks of its own, `call.N`, `away.N` and `on.N`.
use amy_ast::intern::{Map, Set};
use std::fmt::Write;

/// Where the frames of what a function calls begin, for the code before `made` has seen it. Only one of them is at work at a time.
pub(crate) const BELOW: &str = "%below";

/// A function before that.
pub(crate) struct Steps {
    /// Up to the name, and what follows the parameters.
    pub(crate) head: String,
    pub(crate) tail: String,
    /// The type and name of each parameter.
    pub(crate) params: Vec<(String, String)>,
    pub(crate) slots: String,
    pub(crate) body: String,
}

/// How much room a frame needs.
#[derive(Clone, Copy, Default)]
pub(crate) struct Room {
    pub(crate) size: u64,
    pub(crate) align: u64,
}

impl Room {
    pub(crate) fn or(self, other: Room) -> Room {
        Room { size: self.size.max(other.size), align: self.align.max(other.align) }
    }

    /// Adds something and returns where it is.
    fn add(&mut self, more: Room) -> u64 {
        let at = self.size.next_multiple_of(more.align);
        *self = Room { size: at + more.size, align: self.align.max(more.align) };
        at
    }
}

struct Block<'a> {
    label: &'a str,
    lines: Vec<&'a str>,
}

/// Something with a value: a parameter, a result, or a variable whose address nobody takes.
struct Cell<'a> {
    name: &'a str,
    ty: &'a str,
    is_slot: bool,
    /// Where it is in the frame, if that is needed.
    at: Option<u64>,
}

/// A set of cells.
#[derive(Clone, PartialEq)]
struct Which(Vec<u64>);

impl Which {
    fn has(&self, i: usize) -> bool {
        self.0[i / 64] >> (i % 64) & 1 == 1
    }
    fn set(&mut self, i: usize) {
        self.0[i / 64] |= 1 << (i % 64);
    }
    fn add(&mut self, other: &Which) {
        self.0.iter_mut().zip(&other.0).for_each(|(a, b)| *a |= b);
    }
    fn without(mut self, other: &Which) -> Which {
        self.0.iter_mut().zip(&other.0).for_each(|(a, b)| *a &= !b);
        self
    }
}

/// The names in a line, with where each begins, but not those of blocks.
fn names(line: &str) -> impl Iterator<Item = (usize, &str)> {
    line.match_indices('%').filter(|(at, _)| !line[..*at].ends_with("label ")).map(|(at, _)| (at, name_at(&line[at..])))
}

fn name_at(text: &str) -> &str {
    let end = text[1..].find(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '_').map_or(text.len(), |end| end + 1);
    &text[..end]
}

/// The name that a line gives to its result, and what makes that.
fn result(line: &str) -> Option<(&str, &str)> {
    line.strip_prefix("  %").and_then(|_| line[2..].split_once(" = "))
}

/// The value and the block before of each way into a `phi`.
fn ways(line: &str) -> Option<impl Iterator<Item = (&str, &str)>> {
    let (_, made) = result(line)?;
    let ways = made.strip_prefix("phi ")?;
    Some(ways.split("[ ").skip(1).filter_map(|way| way.split(" ]").next()?.rsplit_once(", %")))
}

/// The type that a text begins with.
fn leading_type(text: &str) -> Option<&str> {
    if text.starts_with(['{', '[', '<']) {
        let mut depth = 0;
        let end = text.find(|c| {
            depth += i32::from(matches!(c, '{' | '[' | '<')) - i32::from(matches!(c, '}' | ']' | '>'));
            depth == 0
        })?;
        return Some(&text[..=end]);
    }
    let word = &text[..text.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(text.len())];
    let is_type = matches!(word, "ptr" | "float" | "double" | "half" | "void") || word.strip_prefix('i').is_some_and(|bits| !bits.is_empty() && bits.bytes().all(|b| b.is_ascii_digit()));
    is_type.then_some(word)
}

/// The first type among the words of an instruction.
fn first_type(text: &str) -> Option<&str> {
    std::iter::once(0).chain(text.match_indices(' ').map(|(at, _)| at + 1)).find_map(|at| leading_type(&text[at..]))
}

/// The type of what an instruction makes.
fn type_of(made: &str) -> Option<&str> {
    let (word, rest) = made.split_once(' ')?;
    match word {
        "getelementptr" | "inttoptr" | "alloca" => Some("ptr"),
        "icmp" | "fcmp" if !rest.contains('<') => Some("i1"),
        "zext" | "sext" | "trunc" | "ptrtoint" | "bitcast" | "fptosi" | "fptoui" | "sitofp" | "uitofp" | "fpext" | "fptrunc" => first_type(rest.split_once(" to ")?.1),
        "select" => first_type(rest.split_once(", ")?.1),
        "atomicrmw" => first_type(rest.split_once(", ")?.1),
        "extractvalue" => {
            let whole = first_type(rest)?;
            // The value can be a constant, with commas of its own.
            let index: usize = rest.split(", !").next()?.rsplit_once(", ")?.1.parse().ok()?;
            parts(whole).nth(index)
        }
        _ => first_type(rest),
    }
}

/// Whether this module understands each line. Those of functions that never wait are a test for that.
pub(crate) fn understands(body: &str) -> bool {
    body.lines().filter_map(result).all(|(_, made)| type_of(made).is_some_and(|ty| room_of(ty).size > 0) || made.contains('<'))
}

/// The types in a struct.
fn parts(whole: &str) -> impl Iterator<Item = &str> {
    let mut rest = whole.trim_start_matches('{').trim_start();
    std::iter::from_fn(move || {
        let ty = leading_type(rest)?;
        rest = rest[ty.len()..].trim_start_matches([',', ' ']);
        Some(ty)
    })
}

fn room_of(ty: &str) -> Room {
    if ty.starts_with('{') {
        let mut room = Room { size: 0, align: 1 };
        parts(ty).for_each(|part| _ = room.add(room_of(part)));
        return Room { size: room.size.next_multiple_of(room.align), ..room };
    }
    if let Some((count, item)) = ty.strip_prefix(['[', '<']).and_then(|inside| inside.split_once(" x ")) {
        let (item, count) = (room_of(&item[..item.len() - 1]), count.parse::<u64>().expect("a number of items"));
        let size = item.size * count;
        return Room { size, align: if ty.starts_with('<') { size.next_power_of_two().min(16) } else { item.align } };
    }
    let size = match ty {
        "ptr" | "double" => 8,
        "float" => 4,
        "half" => 2,
        _ => ty[1..].parse::<u64>().expect("a number of bits").div_ceil(8).next_power_of_two(),
    };
    Room { size, align: size.min(16) }
}

/// Whether a line only reads or writes the whole variable `slot`, and whether it writes.
fn plainly(line: &str, slot: &str, ty: &str) -> Option<bool> {
    let ends = |rest: &str| rest.strip_prefix(slot).is_some_and(|rest| rest.is_empty() || rest.starts_with(','));
    if let Some(rest) = line.strip_prefix("  store ").and_then(|rest| rest.strip_prefix(ty)) {
        let (value, to) = rest.split_once(", ptr ")?;
        return (value.trim() != slot && ends(to)).then_some(true);
    }
    let (_, made) = result(line)?;
    let from = made.strip_prefix("load ")?.strip_prefix(ty)?.strip_prefix(", ptr ")?;
    ends(from).then_some(false)
}

/// Replaces names in a line.
fn renamed(line: &str, new: &[(&str, String)]) -> String {
    let mut whole = String::with_capacity(line.len() + 16);
    let mut from = 0;
    for (at, name) in names(line) {
        if let Some((_, new)) = new.iter().find(|(old, _)| *old == name) {
            whole.push_str(&line[from..at]);
            whole.push_str(new);
            from = at + name.len();
        }
    }
    whole + &line[from..]
}

impl Steps {
    /// The code of the function, and how large its frame is. `below` is the room for the frames of what it calls.
    pub(crate) fn made(&self, below: Room) -> (String, Room) {
        let mut blocks = vec![Block { label: "entry", lines: Vec::new() }];
        for line in self.body.lines() {
            match line.strip_suffix(':').filter(|_| !line.starts_with(' ')) {
                Some(label) => blocks.push(Block { label, lines: Vec::new() }),
                None => blocks.last_mut().expect("begins with one").lines.push(line),
            }
        }
        let number: Map<&str, usize> = blocks.iter().enumerate().map(|(i, block)| (block.label, i)).collect();
        let lines = || blocks.iter().flat_map(|block| block.lines.iter().copied());

        // What has a value, and which variables somebody has the address of.
        let mut cells: Vec<Cell> = self.params.iter().map(|(ty, name)| Cell { name, ty, is_slot: false, at: None }).collect();
        let slots: Vec<(&str, &str)> = self.slots.lines().filter_map(result).collect();
        let types: Map<&str, &str> = slots.iter().map(|(name, made)| (*name, first_type(&made["alloca ".len()..]).expect("a type"))).collect();
        let mut is_plain: Map<&str, bool> = types.keys().map(|name| (*name, true)).collect();
        for line in lines() {
            for (_, name) in names(line) {
                if let Some(plain) = is_plain.get_mut(name) {
                    *plain &= plainly(line, name, types[name]).is_some();
                }
            }
        }
        cells.extend(slots.iter().filter(|(name, _)| is_plain[name]).map(|(name, _)| Cell { name, ty: types[name], is_slot: true, at: None }));
        for (name, made) in lines().filter_map(result) {
            cells.push(Cell { name, ty: type_of(made).unwrap_or_else(|| panic!("no type for `{made}`")), is_slot: false, at: None });
        }
        let find: Map<&str, usize> = cells.iter().enumerate().map(|(i, cell)| (cell.name, i)).collect();

        // Which of them each block needs from before.
        let none = Which(vec![0; cells.len().div_ceil(64)]);
        let (mut uses, mut defines, mut at_end) = (vec![none.clone(); blocks.len()], vec![none.clone(); blocks.len()], vec![none.clone(); blocks.len()]);
        let mut next = vec![Vec::new(); blocks.len()];
        for (b, block) in blocks.iter().enumerate() {
            for line in &block.lines {
                next[b].extend(line.split("label %").skip(1).filter_map(|rest| number.get(&name_at(&format!("%{rest}"))[1..]).copied()));
                if let Some(ways) = ways(line) {
                    for (value, before) in ways {
                        if let (Some(cell), Some(before)) = (find.get(value), number.get(before)) {
                            at_end[*before].set(*cell);
                        }
                    }
                } else {
                    let made = result(line).map(|(name, _)| name);
                    for (_, name) in names(line).filter(|(_, name)| Some(*name) != made) {
                        let Some(cell) = find.get(name) else { continue };
                        if cells[*cell].is_slot && plainly(line, name, cells[*cell].ty) == Some(true) {
                            defines[b].set(*cell);
                        } else if !defines[b].has(*cell) {
                            uses[b].set(*cell);
                        }
                    }
                }
                if let Some((name, _)) = result(line) {
                    defines[b].set(find[name]);
                }
            }
        }
        let mut needs = uses.clone();
        let mut changes = true;
        while changes {
            changes = false;
            for b in (0..blocks.len()).rev() {
                let mut after = at_end[b].clone();
                next[b].iter().for_each(|next| after.add(&needs[*next]));
                let mut before = after.without(&defines[b]);
                before.add(&uses[b]);
                if before != needs[b] {
                    needs[b] = before;
                    changes = true;
                }
            }
        }

        // From where a wait can come. What is only mentioned elsewhere is over before this call returns, whoever has its address.
        let mut can_wait: Vec<bool> = blocks.iter().map(|block| block.label.starts_with("away.")).collect();
        let mut changes = true;
        while changes {
            changes = false;
            for b in (0..blocks.len()).rev() {
                if !can_wait[b] && next[b].iter().any(|next| can_wait[*next]) {
                    can_wait[b] = true;
                    changes = true;
                }
            }
        }
        let mut stays: Set<&str> = slots.iter().map(|(name, _)| *name).collect();
        for block in blocks.iter().zip(&can_wait).filter_map(|(block, waits)| waits.then_some(block)) {
            block.lines.iter().flat_map(|line| names(line)).for_each(|(_, name)| {
                stays.remove(name);
            });
        }

        // What is needed after each wait gets a place in the frame. A call happens again, so its result is no part of that.
        let mut frame = Room { size: 8, align: 8 };
        let mut waits = Vec::new();
        for block in &blocks {
            let Some(n) = block.label.strip_prefix("on.") else { continue };
            let call = number.get(&*format!("call.{n}")).copied();
            let kept = needs[number[block.label]].clone();
            let kept = call.map_or(kept.clone(), |call| kept.without(&defines[call]));
            let kept: Vec<usize> = (0..cells.len()).filter(|cell| kept.has(*cell)).collect();
            for cell in &kept {
                if cells[*cell].at.is_none() {
                    cells[*cell].at = Some(frame.add(room_of(cells[*cell].ty)));
                }
            }
            waits.push((n, call.is_some(), kept));
        }

        let params: Vec<String> = self.params.iter().map(|(ty, name)| format!("{ty} {name}")).collect();
        let mut code = format!("{}(ptr %frame{}{}){} {{\nstart:\n", self.head, if params.is_empty() { "" } else { ", " }, params.join(", "), self.tail);
        for (name, made) in &slots {
            if is_plain[name] || stays.contains(name) {
                writeln!(code, "  {name} = {made}").unwrap();
                continue;
            }
            let align = made.rsplit_once(", align ").and_then(|(_, align)| align.parse().ok()).unwrap_or(1);
            let room = room_of(types[name]);
            let at = frame.add(Room { size: room.size, align: room.align.max(align) });
            writeln!(code, "  {name} = getelementptr inbounds i8, ptr %frame, i64 {at}").unwrap();
        }
        // A result that is needed after a wait can come from two sides then. So it gets a variable, and LLVM sorts that out.
        let kept: Vec<&Cell> = cells.iter().filter(|cell| cell.at.is_some() && !cell.is_slot).collect();
        kept.iter().for_each(|cell| writeln!(code, "  {}.kept = alloca {}", cell.name, cell.ty).unwrap());
        let place = |cell: &Cell| if cell.is_slot { cell.name.to_string() } else { format!("{}.kept", cell.name) };
        if below.size > 0 {
            let at = frame.add(below);
            writeln!(code, "  {BELOW} = getelementptr inbounds i8, ptr %frame, i64 {at}").unwrap();
        }
        code.push_str("  %state = load i32, ptr %frame\n  switch i32 %state, label %entry [");
        for (i, (n, ..)) in waits.iter().enumerate() {
            write!(code, " i32 {}, label %resume.{n}", i + 1).unwrap();
        }
        code.push_str(" ]\n");
        for (n, is_call, needed) in &waits {
            writeln!(code, "resume.{n}:").unwrap();
            for (i, cell) in needed.iter().map(|cell| &cells[*cell]).enumerate() {
                let (ty, to, at) = (cell.ty, place(cell), cell.at.expect("given above"));
                writeln!(code, "  %at.{n}.{i} = getelementptr inbounds i8, ptr %frame, i64 {at}\n  %is.{n}.{i} = load {ty}, ptr %at.{n}.{i}\n  store {ty} %is.{n}.{i}, ptr {to}").unwrap();
            }
            writeln!(code, "  br label %{}.{n}", if *is_call { "call" } else { "on" }).unwrap();
        }

        let is_kept = |name: &str| find.get(name).map(|cell| &cells[*cell]).filter(|cell| cell.at.is_some() && !cell.is_slot);
        for (b, block) in blocks.iter().enumerate() {
            writeln!(code, "{}:", block.label).unwrap();
            if b == 0 {
                for cell in cells[..self.params.len()].iter().filter(|cell| cell.at.is_some()) {
                    writeln!(code, "  store {} {}, ptr {}.kept", cell.ty, cell.name, cell.name).unwrap();
                }
                if below.size > 0 {
                    writeln!(code, "  store i32 0, ptr {BELOW}").unwrap();
                }
            }
            // The names that kept values have in this block.
            let mut here: Vec<(&str, String)> = Vec::new();
            let mut late = String::new();
            for (l, line) in block.lines.iter().enumerate() {
                let is_phi = ways(line).is_some();
                if !is_phi {
                    code.push_str(&std::mem::take(&mut late));
                }
                if l + 1 == block.lines.len() {
                    // A `phi` takes a kept value from the end of the block before it.
                    for (value, _) in next[b].iter().flat_map(|next| &blocks[*next].lines).filter_map(|line| ways(line)).flatten().filter(|(_, before)| *before == block.label) {
                        if let Some(cell) = is_kept(value).filter(|cell| !defines[b].has(find[cell.name])) {
                            let name = format!("{value}.for.{}", block.label);
                            if !code[code.rfind(":\n").unwrap_or(0)..].contains(&format!("  {name} = ")) {
                                writeln!(code, "  {name} = load {}, ptr {value}.kept", cell.ty).unwrap();
                            }
                        }
                    }
                }
                let made = result(line).map(|(name, _)| name);
                if is_phi {
                    // Each way by itself: the same value can come from several blocks.
                    let mut whole = line.to_string();
                    for (value, before) in ways(line).into_iter().flatten() {
                        let from = number.get(before).copied();
                        if is_kept(value).is_some() && from.is_some_and(|from| !defines[from].has(find[value])) {
                            whole = whole.replace(&format!("[ {value}, %{before} ]"), &format!("[ {value}.for.{before}, %{before} ]"));
                        }
                    }
                    code.push_str(&whole);
                } else {
                    for (_, name) in names(line).filter(|(_, name)| Some(*name) != made) {
                        let Some(cell) = is_kept(name) else { continue };
                        if !here.iter().any(|(known, _)| *known == name) {
                            let new = format!("{name}.in.{}", block.label);
                            writeln!(code, "  {new} = load {}, ptr {name}.kept", cell.ty).unwrap();
                            here.push((name, new));
                        }
                    }
                    if line.starts_with("  ret ") {
                        self.end(&mut code, block.label, &waits, &cells, place);
                    }
                    code.push_str(&renamed(line, &here));
                }
                code.push('\n');
                if let Some(cell) = made.and_then(is_kept) {
                    let store = format!("  store {} {}, ptr {}.kept\n", cell.ty, cell.name, cell.name);
                    if is_phi { late.push_str(&store) } else { code.push_str(&store) }
                    here.push((cell.name, cell.name.to_string()));
                }
            }
        }
        code.push_str("}\n");
        (code, Room { size: frame.size.next_multiple_of(frame.align), ..frame })
    }

    /// What happens before a `ret`: the function is over, or keeps what it needs.
    fn end(&self, code: &mut String, label: &str, waits: &[(&str, bool, Vec<usize>)], cells: &[Cell], place: impl Fn(&Cell) -> String) {
        let left = label.strip_prefix("away.").and_then(|n| waits.iter().position(|(wait, ..)| *wait == n));
        let Some(i) = left else {
            code.push_str("  store i32 0, ptr %frame\n");
            return;
        };
        let (n, _, needed) = &waits[i];
        for (i, cell) in needed.iter().map(|cell| &cells[*cell]).enumerate() {
            let (ty, from, at) = (cell.ty, place(cell), cell.at.expect("given before"));
            writeln!(code, "  %to.{n}.{i} = getelementptr inbounds i8, ptr %frame, i64 {at}\n  %was.{n}.{i} = load {ty}, ptr {from}\n  store {ty} %was.{n}.{i}, ptr %to.{n}.{i}").unwrap();
        }
        writeln!(code, "  store i32 {}, ptr %frame", i + 1).unwrap();
    }
}
