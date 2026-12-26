//! Generates random functions that create, move, replace and drop heap values under random
//! control flow, with calls that fail at times and tasks on other threads. Functions the compiler rejects are left out;
//! the rest must run without an invalid access, a leak or a data race, whichever paths they take.
//!
//! A second kind of program changes numbers and lengths in arrays of arrays, all in the same loops. A third one gives away texts
//! that are parts of structs, which the compiler moves if it can and copies otherwise. A fourth one compares fields with `null`, and
//! asks itself whether they are there wherever the compiler lets it use them. A fifth one names texts in a struct while its methods
//! change that or leave it alone, and a sixth takes parts from texts until little is left. Both have to do the same as with a copy
//! of each.
use std::fmt::Write;
use std::path::Path;
use std::process::Command;

const FUNCTIONS: usize = 400;
const PROGRAMS: u64 = 4;
/// Functions with a loop over rows in each program of the second kind.
const LOOPS: usize = 100;
/// Methods, and functions that call them, in each program of the fourth kind.
const METHODS: usize = 24;
const READERS: usize = 120;
/// Functions that make texts shorter in each program of the kind that does that.
const SHORTER: usize = 150;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }
}

struct Gen {
    rng: Rng,
    code: String,
    names: usize,
    /// The boxes in scope, and whether each probably still has its value.
    boxes: Vec<(String, bool)>,
    /// Borrows that can probably still be used.
    refs: Vec<Ref>,
    /// For each enclosing loop, how many boxes were in scope outside it.
    loops: Vec<usize>,
    /// How many enclosing expressions and loops are using the list, so should not change it.
    list_users: usize,
    /// Boxes moved on the way out of a loop, so gone after it.
    left: Vec<String>,
    /// How many boxes are outside of the arrow function being generated, which cannot move those.
    outside: usize,
    /// Whether calls that can fail need no `try` here.
    can_fail: bool,
    /// Whether a `break` here would belong to a `switch`, where it can only come last.
    in_case: bool,
    /// Whether the function asked what `any` is since it changed. Asking again is mostly an error.
    asked: bool,
    /// Whether to use other threads.
    threads: bool,
    /// Whether every run has to do the same. An error cancels other tasks sooner or later, so then only one task in a
    /// group, or in the groups in it, can fail.
    certain: bool,
    /// How many groups are open, and whether something in them can fail.
    groups: usize,
    failing: bool,
    /// The functions that are kept in a variable in scope.
    runs: Vec<Run>,
    /// Boxes that a function took over, so nothing else can be put there.
    taken: Vec<String>,
}

struct Run {
    name: String,
    /// Whether it probably still has its value.
    here: bool,
    /// In how many loops, and with how many boxes outside of the arrow function, it was declared.
    place: (usize, usize),
}

#[derive(Clone)]
struct Ref {
    name: String,
    /// The box it borrows, or `list`.
    from: String,
    mutable: bool,
}

/// The variable that something is in.
fn root(place: &str) -> &str {
    place.split(['.', '[']).next().expect("splitting gives at least one part")
}

/// Generated code mostly avoids what the compiler should reject, or little would be left to run.
/// At times it does not, to try the compiler.
impl Gen {
    fn wild(&mut self) -> bool {
        self.rng.below(60) == 0
    }

    fn name(&mut self, prefix: &str) -> String {
        self.names += 1;
        format!("{prefix}{}", self.names)
    }

    fn condition(&mut self) -> String {
        format!("(seed + n) % {} == {}", 2 + self.rng.below(3), self.rng.below(2))
    }

    /// Something changes or moves `name`, which ends the borrows of it.
    fn changes(&mut self, name: &str) {
        if !self.wild() {
            // One that chose between two places is listed once for each.
            let ended: Vec<String> = self.refs.iter().filter(|r| r.from == name).map(|r| r.name.clone()).collect();
            self.refs.retain(|r| !ended.contains(&r.name));
        }
    }

    fn pick(&mut self, moves: bool) -> Option<usize> {
        if self.wild() {
            return Some(self.rng.below(self.boxes.len()));
        }
        let first = if moves { self.loops.last().copied().unwrap_or(0).max(self.outside) } else { 0 };
        // An arrow function cannot know that something around it is still not null, or what it was found to be.
        let known = |i: usize| i >= self.outside || !self.boxes[i].0.starts_with(['o', 'd']);
        let good: Vec<_> = (first..self.boxes.len()).filter(|i| self.boxes[*i].1 && known(*i)).collect();
        if good.is_empty() { None } else { Some(good[self.rng.below(good.len())]) }
    }

    /// An expression to look at, and what it borrows if that is a place.
    fn look(&mut self) -> (String, Option<String>) {
        match self.rng.below(5) {
            4 if self.can_fail => ("certain(n, list[0])".into(), Some("list".into())),
            0 | 1 if !self.refs.is_empty() => {
                let r = &self.refs[self.rng.below(self.refs.len())];
                (r.name.clone(), Some(r.from.clone()))
            }
            2 => ("list[0]".into(), Some("list".into())),
            3 => ("list.slice(0, 1)[0]".into(), Some("list".into())),
            _ => match self.pick(false) {
                Some(i) => (self.boxes[i].0.clone(), Some(self.boxes[i].0.clone())),
                None => ("Box.new(n)".into(), None),
            },
        }
    }

    /// An expression that hands over a box.
    fn owned(&mut self, depth: usize) -> String {
        match self.rng.below(if depth > 2 { 4 } else { 9 }) {
            8 if self.can_fail && self.rng.below(2) == 0 => format!("risky(n, {})", self.owned(depth + 1)),
            8 => self.attempt(depth),
            0 => "Box.new(n)".into(),
            1 | 2 => match self.pick(true) {
                Some(i) => {
                    self.boxes[i].1 = false;
                    let name = self.boxes[i].0.clone();
                    self.changes(&name);
                    name
                }
                None => "Box.new(n)".into(),
            },
            3 if self.list_users == 0 || self.wild() => {
                self.changes("list");
                ["renew(mut list, n)", "refill(list, n)"][self.rng.below(2)].into()
            }
            3 => "Box.new(n)".into(),
            4 | 5 => format!("same({})", self.owned(depth + 1)),
            6 => format!("either({}, {})", self.owned(depth + 1), self.owned(depth + 1)),
            _ => format!("({} ? {} : {})", self.condition(), self.owned(depth + 1), self.owned(depth + 1)),
        }
    }

    /// An expression that can fail. The error leaves the function or the block, unless there is another value.
    fn attempt(&mut self, depth: usize) -> String {
        let outer = std::mem::replace(&mut self.can_fail, true);
        let value = self.owned(depth + 1);
        self.can_fail = outer;
        if self.rng.below(2) == 0 || self.outside > 0 && !self.can_fail {
            return format!("(try risky(n, {value}) catch {})", self.owned(depth + 1));
        }
        format!("(try risky(n, {value}))")
    }

    /// A block that can fail at many places, and what happens then.
    fn try_catch(&mut self, depth: usize) {
        let outer = std::mem::replace(&mut self.can_fail, true);
        self.code.push_str("try ");
        let start = self.code.len();
        self.block(depth);
        for b in &mut self.boxes {
            // What gets a new value in there may be null again after it, as far as the compiler can tell.
            b.1 &= !(b.0.starts_with('o') && self.code[start..].contains(&format!("{} = ", b.0)));
        }
        assert_eq!(self.code.split_off(self.code.len() - 2), "}\n");
        self.code.push_str("check(n); } catch (e) ");
        self.can_fail = outer;
        self.block(depth);
        if self.can_fail && self.rng.below(3) == 0 {
            self.code.truncate(self.code.len() - 2);
            let condition = self.condition();
            writeln!(self.code, "if ({condition}) throw e; }}").unwrap();
        }
    }

    /// A box for an expression that uses the list itself.
    fn owned_beside_list(&mut self) -> String {
        self.list_users += 1;
        let value = self.owned(0);
        self.list_users -= 1;
        value
    }

    fn block(&mut self, depth: usize) {
        let (boxes, runs, refs) = (self.boxes.len(), self.runs.len(), self.refs.clone());
        self.code.push_str("{\n");
        for _ in 0..1 + self.rng.below(4) {
            self.statement(depth + 1);
        }
        self.code.push_str("}\n");
        self.boxes.truncate(boxes);
        self.runs.truncate(runs);
        let left = std::mem::take(&mut self.refs);
        self.refs = refs.into_iter().filter(|r| left.iter().any(|l| l.name == r.name)).collect();
    }

    fn borrow(&mut self) {
        let (value, from) = self.look();
        let mutable = !value.contains('(') && self.refs.iter().all(|r| r.name != value) && self.rng.below(2) == 0;
        let name = self.name("r");
        let (value, from) = match (self.rng.below(3), mutable) {
            (_, true) => (value, from),
            (0, _) => (format!("ref_({value})"), from),
            (1, _) => {
                let (other, _) = self.look();
                (format!("pick_({value}, {other})"), from)
            }
            _ => (value, from),
        };
        writeln!(self.code, "{} {name} = {value};", if mutable { "mut" } else { "const" }).unwrap();
        if let Some(from) = from {
            if mutable {
                self.changes(&from.clone());
            }
            self.refs.push(Ref { name, from, mutable });
        }
    }

    /// Uses a borrow for the last time in the expression that ends its source. The compiler has
    /// to reject every one of these.
    fn trap(&mut self) {
        let r = self.name("t");
        let maybe = format!("let {r}: Box<i64> | null = maybe(n, Box.new(n)); if ({r} != null)");
        let chosen = format!("let {r}: Box<i64> | null = maybe(n, Box.new(n)); const {r}b = {r} ?? list[0];");
        let code = match self.rng.below(61) {
            56 => format!("for (const {r} of boxesOf(list)) {{ list = []; n += look({r}); }}"),
            57 => format!("for (const {r} of list.values().filter(b => look(b) > 0)) {{ list.push(Box.new(n)); n += look({r}); }}"),
            58 => format!("for (const {r} of freshOnes(n)) runs.push(() => look({r}));"),
            59 => format!("for (const {r} of freshOnes(n)) take({r});"),
            60 => format!("let {r} = Box.new(n); for (const {r}i of upTo(2)) take({r});"),
            54 => format!("n += each(holder.boxes, {r} => {{ holder.boxes = []; return look({r}); }});"),
            55 => format!("const {r} = () => {{ holder.sum += 1; return holder.sum; }}; n += {r}() + holder.sum; n += {r}();"),
            43 => format!("let {r} = Box.new(n); runs.push(() => {r}.get()); n += look({r});"),
            44 => format!("let {r} = Box.new(n); const {r}f: () => bool = () => take({r}); if ({r}f() && {r}f()) n += 1;"),
            45 => format!("{{ const {r} = Box.new(n); const {r}f = () => {r}.get(); runs.push({r}f); }} n += runs[runs.length - 1]();"),
            46 => format!("const {r} = list[0]; runs.push(() => look({r})); renew(mut list, n); n += runs[runs.length - 1]();"),
            47 => format!("const {r} = Box.new(n); for (let i = 0; i < 2; i++) runs.push(() => {r}.get());"),
            48 => "n += meanwhile(runs[0], () => { runs = [() => 1]; return 0; });".into(),
            49 => format!("let {r} = holds(Box.new(n)); n += meanwhile({r}, () => {{ {r} = () => 1; return 0; }});"),
            50 => format!("const {r} = runs[0]; runs = [holds(Box.new(n))]; n += {r}();"),
            51 => format!("let {r} = Box.new(n); const {r}f = holds2({r}, () => {{ {r} = Box.new(n); return 0; }}); n += {r}f();"),
            52 => format!("const {r} = holder.run; holder = {{ run: () => 1, box: Box.new(n), boxes: [], sum: 0 }}; n += {r}();"),
            53 => format!("let {r} = Box.new(n); const {r}f: () => i64 = () => {r}.get(); {r} = Box.new(n + 1); n += {r}f() + {r}.get();"),
            25 => "if (any instanceof Pair) { any = n; n += look(any.right); }".into(),
            26 => format!("if (any instanceof Pair) {{ for (let {r} = 0; {r} < 2; {r}++) {{ n += look(any.right); settle(mut any, Box.new(n)); }} }}"),
            27 => format!("if (any instanceof Pair) {{ mut {r}: Any | null = any; {r} = n; n += look(any.right); }}"),
            28 => format!("const {r} = any; if ({r} instanceof Pair) {{ any = n; n += look({r}.right); }}"),
            29 => "if (any instanceof Pair) n += twice(() => { n += look(any.right); any = n; return 0; });".into(),
            24 => format!("let {r} = [[Box.new(n)]]; n += look({r}[0][remadeRows(mut {r})]);"),
            20 => format!("const {r} = list[0]; {r}.set(1); renew(mut list, n); {r}.set(2);"),
            21 => format!("const {r} = list[0]; {r}.set(1); n += look(list[0]); {r}.set(2);"),
            30 => format!("const {r} = map.get(n % 5); map.set(n % 7, Box.new(n)); if ({r} != null) {r}.set(n);"),
            31 => format!("const {r} = map.getOrInsert(n % 5, Box.new(n)); map.delete(n % 5); {r}.set(n);"),
            32 => format!("const {r} = map.getOrInsert(n % 5, Box.new(n)); map.getOrInsert(n % 7, Box.new(n)).set(1); n += look({r});"),
            33 => format!("for (const [_, {r}] of map) {{ map.set(n % 7, Box.new(n)); {r}.set(n); }}"),
            34 => format!("const {r} = firstOf(list); renew(mut list, n); {r}.set(n);"),
            35 => "firstOf(list) = renew(mut list, n);".into(),
            36 => format!("const {r} = found(list, n); const {r}b = found(list, n); if ({r} != null && {r}b != null) {{ {r}.set(n); n += look({r}b); }}"),
            37 => "map.getOrInsert(n % 5, Box.new(n)) = refresh(map, n);".into(),
            38 => format!("const {r}: View = {{ item: list[0], n }}; renew(mut list, n); n += look({r}.item);"),
            39 => format!("const {r} = viewed(list[0], n); const {r}b = {r}; n += {r}.n; renew(mut list, n); n += look({r}b.item);"),
            40 => "n += viewed(list[0], renewed(mut list)).item.get();".into(),
            41 => format!("const {r}: View = {{ item: list[0], n: renewed(mut list) }}; n += look({r}.item);"),
            42 => format!("let {r} = Box.new(n); const {r}v: View = n % 2 == 0 ? {{ item: {r}, n }} : viewed(Box.new(n), take({r}) ? 1 : 2); n += look({r}v.item);"),
            22 => format!("const {r} = cells[0]; n += touch({r}, cells[0]);"),
            23 => format!("for (const {r} of cells) n += touch({r}, cells[0]);"),
            14 => format!("const {r} = list[0]; n += once(() => {{ renew(mut list, n); return look({r}); }});"),
            15 => format!("const {r} = list[0]; n += once(() => {{ list = []; return 0; }}); n += look({r});"),
            16 => format!("n += each(list, {r} => {{ list.push(Box.new(n)); renew(mut list, n); return look({r}); }});"),
            17 => format!("remake(mut list, {r} => {{ renew(mut list, n); return Box.new(look({r})); }});"),
            18 => format!("let {r} = Box.new(n); n += twice(() => {{ take({r}); return 0; }});"),
            19 => format!("let {r} = Box.new(n); n += during(mut {r}, () => {{ {r} = Box.new(n); return 0; }});"),
            10 => format!("const {r} = list.at(0) ?? list[0]; renew(mut list, n); n += look({r});"),
            11 => format!("{chosen} {r} = null; n += look({r}b);"),
            12 => format!("{chosen} renew(mut list, n); n += look({r}b);"),
            13 => "n += keep(maybe(n, Box.new(n)) ?? list[0], renew(mut list, n));".into(),
            5 => ["n += touch(mut cell, cell);", "n += touch(cell, cell);", "n += raise(cell, cell);"][self.rng.below(3)].into(),
            6 => format!("{maybe} {{ for (let i = 0; i < 2; i++) {{ n += look({r}); {r} = null; }} }}"),
            7 => format!("{maybe} {{ empty(mut {r}); n += look({r}); }}"),
            8 => format!("{maybe} {{ {r} = null; n += look({r}); }}"),
            9 => format!("const {r} = list.at(0); renewed(mut list); if ({r} != null) n += look({r});"),
            0 => format!("const {r} = list[0]; n += keep({r}, renew(mut list, n));"),
            1 => format!("mut {r} = list[0]; put(mut {r}, renew(mut list, n));"),
            2 => format!("mut {r} = list[0]; {r} = renew(mut list, n);"),
            3 => format!("const {r} = list.slice(0, 1); n += look({r}[renewed(mut list)]);"),
            _ => format!("const {r} = list[0]; const {r}b = ref_({r}); renew(mut list, n); n += look({r}b);"),
        };
        // Neither the function that does the same without saying so, nor its caller, makes it any better.
        let code = if self.rng.below(2) == 0 { code.replace("renew(mut list, n)", "refill(list, n)") } else { code };
        writeln!(self.code, "{code}").unwrap();
    }

    /// Values with several boxes in them. Each part is a box like any other, which can move out and come back alone.
    fn parts(&mut self, depth: usize) {
        let shapes: [(&str, &[&str]); 3] =
            [("Two", &[".left", ".right"]), ("[Box<i64>, Box<i64>]", &["[0]", "[1]"]), ("Three", &[".two.left", ".two.right", ".last"])];
        let (shape, parts) = shapes[self.rng.below(3)];
        let pattern = |names: &[String]| match names {
            [a, b] if shape == "Two" => format!("{{ left: {a}, right: {b} }}"),
            [a, b] => format!("[{a}, {b}]"),
            [a, b, c] => format!("{{ last: {c}, two: {{ left: {a}, right: {b} }} }}"),
            _ => unreachable!("two or three parts"),
        };
        // One whose parts are all there, which this function can take apart.
        let first = self.loops.last().copied().unwrap_or(0).max(self.outside);
        let whole = (first..self.boxes.len()).rev().filter_map(|i| self.boxes[i].0.strip_suffix(parts[0]).map(String::from)).find(|whole| {
            parts.iter().all(|part| self.boxes.iter().any(|(name, here)| *here && *name == format!("{whole}{part}")))
        });
        let names: Vec<String> = parts.iter().map(|_| self.name("b")).collect();
        if let (0, Some(whole)) = (self.rng.below(4), &whole)
            && depth <= 4
        {
            return self.cases(whole, parts, &names, &pattern(&names), depth);
        }
        match (self.rng.below(6), whole) {
            (0 | 1, Some(whole)) => {
                for part in parts {
                    let name = format!("{whole}{part}");
                    self.changes(&name);
                    self.boxes.iter_mut().filter(|(b, _)| *b == name).for_each(|b| b.1 = false);
                }
                writeln!(self.code, "let {} = {whole};", pattern(&names)).unwrap();
                self.boxes.extend(names.into_iter().map(|name| (name, true)));
            }
            (2, Some(whole)) => {
                writeln!(self.code, "const {} = {whole};", pattern(&names)).unwrap();
                self.refs.extend(names.into_iter().zip(parts).map(|(name, part)| Ref { name, from: format!("{whole}{part}"), mutable: false }));
            }
            (3, Some(whole)) => {
                parts.iter().for_each(|part| self.changes(&format!("{whole}{part}")));
                writeln!(self.code, "mut {} = {whole};", pattern(&names)).unwrap();
                self.refs.extend(names.into_iter().zip(parts).map(|(name, part)| Ref { name, from: format!("{whole}{part}"), mutable: true }));
            }
            (how, whole) => {
                let values: Vec<_> = parts.iter().map(|_| self.owned(1)).collect();
                let value = match &values[..] {
                    [a, b] if shape == "Two" => format!("two({a}, {b})"),
                    [a, b] => format!("[{a}, {b}]"),
                    values => format!("{{ two: two({}, {}), last: {} }}", values[0], values[1], values[2]),
                };
                if let (4, Some(whole)) = (how, &whole) {
                    parts.iter().for_each(|part| self.changes(&format!("{whole}{part}")));
                    return writeln!(self.code, "{whole} = {value};").unwrap();
                }
                if how == 5 {
                    let suffix = if shape == "Three" { " as Three" } else { "" };
                    writeln!(self.code, "let {} = {value}{suffix};", pattern(&names)).unwrap();
                    return self.boxes.extend(names.into_iter().map(|name| (name, true)));
                }
                let name = self.name("p");
                writeln!(self.code, "let {name}: {shape} = {value};").unwrap();
                self.boxes.extend(parts.iter().map(|part| (format!("{name}{part}"), true)));
            }
        }
    }

    /// A `switch` that names the parts of something, with a condition on one of them. The names borrow as long as they are
    /// used, and the parts themselves can move after that.
    fn cases(&mut self, whole: &str, parts: &[&str], names: &[String], pattern: &str, depth: usize) {
        let borrowed: Vec<_> = names.iter().zip(parts).map(|(name, part)| Ref { name: name.clone(), from: format!("{whole}{part}"), mutable: false }).collect();
        writeln!(self.code, "switch ({whole}) {{").unwrap();
        let outer = std::mem::replace(&mut self.in_case, true);
        for last in [false, true] {
            let condition = match self.rng.below(3) {
                _ if last => String::new(),
                0 => format!(" if ({})", self.condition()),
                _ => format!(" if (look({}) % 2 == 0)", names[self.rng.below(names.len())]),
            };
            write!(self.code, "case {pattern}{condition}: ").unwrap();
            self.refs.extend(borrowed.iter().cloned());
            self.block(depth);
            self.refs.retain(|r| !names.contains(&r.name));
        }
        self.in_case = outer;
        self.code.push_str("}\n");
    }

    /// Something that can be missing. Once it is known not to be, it is a box like any other.
    fn nullable(&mut self) {
        let name = self.name("o");
        if self.rng.below(3) == 0 && self.may_leave() {
            writeln!(self.code, "const {name} = list.at({});\nif ({name} == null) return n;", self.rng.below(2) as i64 - 1).unwrap();
            return self.refs.push(Ref { name, from: "list".into(), mutable: false });
        }
        let value = match self.rng.below(4) {
            0 => "null".into(),
            1 if self.list_users == 0 => {
                self.changes("list");
                "popped(mut list)".into()
            }
            _ => format!("maybe(n, {})", self.owned(0)),
        };
        let first = !self.may_leave() as usize;
        let otherwise = ["return n;".into(), format!("{name} = Box.new(n);")][first.max(self.rng.below(2))].clone();
        writeln!(self.code, "let {name}: Box<i64> | null = {value};\nif ({name} == null) {otherwise}").unwrap();
        self.boxes.push((name, true));
    }

    /// `a ?? b`, with something borrowed, owned or new on either side.
    fn choice(&mut self) {
        let (left, from) = match self.rng.below(4) {
            0 => (format!("list.at({})", self.rng.below(3) as i64 - 1), Some("list".to_string())),
            1 => (format!("maybe(n, {})", self.owned(1)), None),
            _ => {
                let (name, value) = (self.name("q"), self.owned(1));
                writeln!(self.code, "let {name}: Box<i64> | null = maybe(n, {value});").unwrap();
                (name.clone(), Some(name))
            }
        };
        if from.is_none() || self.rng.below(3) == 0 {
            // Taking the value over is fine if the left side is new or a whole variable.
            if from.as_deref() != Some("list") && self.rng.below(2) == 0 {
                let (value, name) = (self.owned(1), self.name("b"));
                writeln!(self.code, "let {name} = {left} ?? {value};").unwrap();
                return self.boxes.push((name, true));
            }
            let (right, _) = self.look();
            return writeln!(self.code, "n += look({left} ?? {right});").unwrap();
        }
        let ((right, other), name) = (self.look(), self.name("r"));
        writeln!(self.code, "const {name} = {left} ?? {right};").unwrap();
        if let (Some(from), Some(other)) = (from, other) {
            self.refs.extend([from, other].map(|from| Ref { name: name.clone(), from, mutable: false }));
        }
    }

    /// Takes the value out of something that can be missing, in one of two ways.
    fn empty(&mut self) {
        let Some(i) = (0..self.boxes.len()).rev().find(|i| self.boxes[*i].0.starts_with('o') && self.boxes[*i].1) else {
            return self.nullable();
        };
        self.boxes[i].1 = false;
        let name = self.boxes[i].0.clone();
        self.changes(&name);
        let code = [format!("{name} = null;"), format!("empty(mut {name});")][self.rng.below(2)].clone();
        writeln!(self.code, "{code}\nif ({name} != null) n += look({name});").unwrap();
    }

    /// Something with boxes in it that can be missing, or something else. Where a check says that it is there, each of them
    /// is a box like any other, which can move out and come back alone while the rest stays.
    fn apart(&mut self, depth: usize) {
        let shapes: [(&str, &str, &str, &[&str]); 3] = [
            ("Two | null", "maybeTwo", "!= null", &[".left", ".right"]),
            ("Whole", "whole", "instanceof Two", &[".left", ".right"]),
            ("Link | null", "link", "!= null", &[".box"]),
        ];
        let (shape, make, check, parts) = shapes[self.rng.below(3)];
        let (name, a, b) = (self.name("d"), self.owned(1), self.owned(1));
        write!(self.code, "let {name}: {shape} = {make}(n, {a}, {b});\nif ({name} {check}) ").unwrap();
        let outer = self.boxes.len();
        self.boxes.extend(parts.iter().map(|part| (format!("{name}{part}"), true)));
        self.block(depth);
        self.boxes.truncate(outer);
    }

    /// Something that is one of several types, and can contain itself. Where it is known what it is, a box in it can be
    /// borrowed until it changes.
    fn union(&mut self, depth: usize) {
        let ask = depth <= 4 && (!self.asked || self.wild());
        match self.rng.below(if ask { 10 } else { 4 }) {
            0 | 1 => {
                let value = self.owned(0);
                self.changes("any");
                self.asked = false;
                let code = [format!("any = next(n, {value});"), format!("settle(mut any, {value});")][self.rng.below(2)].clone();
                writeln!(self.code, "{code}").unwrap();
            }
            2 | 3 => writeln!(self.code, "n += size(any);").unwrap(),
            4 if self.outside == 0 => {
                self.changes("any");
                writeln!(self.code, "if (any instanceof Pair) {{ const rest = any.left; any = rest; }}").unwrap();
                self.asked = true;
            }
            kind => {
                let mut members = vec![("Box<i64>", Some("any")), ("Pair", Some("any.right")), ("string", None), ("i64", None), ("null", None)];
                let left = if kind < 7 { self.rng.below(4) } else { 4 };
                while kind < 9 && members.len() > left.max(1) {
                    members.remove(self.rng.below(members.len()));
                }
                let all = members.len() == 5;
                if kind < 7 && members[0].0 != "null" {
                    members.truncate(1);
                    write!(self.code, "if (any instanceof {}) ", members[0].0).unwrap();
                    self.known_block(members[0].1, depth);
                    self.code.push_str("else ");
                    return self.known_block(None, depth);
                }
                self.code.push_str("switch (any) {\n");
                let outer = std::mem::replace(&mut self.in_case, true);
                for (member, place) in members {
                    if member == "Pair" && self.rng.below(2) == 0 {
                        let name = self.name("c");
                        let condition = if self.rng.below(2) == 0 { format!(" if (look({name}) % 2 == 0)") } else { String::new() };
                        write!(self.code, "case Pair {{ right: {name} }}{condition}: ").unwrap();
                        self.known_block(Some(&name), depth);
                        if condition.is_empty() {
                            continue;
                        }
                    }
                    write!(self.code, "case {member}: ").unwrap();
                    self.known_block(place, depth);
                }
                if !all {
                    self.code.push_str("default: ");
                    self.known_block(None, depth);
                }
                self.in_case = outer;
                self.code.push_str("}\n");
            }
        }
    }

    /// A block in which it is known what `any` is, with a box at `place`.
    fn known_block(&mut self, place: Option<&str>, depth: usize) {
        self.asked = true;
        self.refs.extend(place.map(|name| Ref { name: name.into(), from: "any".into(), mutable: false }));
        self.block(depth);
        self.refs.retain(|r| Some(r.name.as_str()) != place);
    }

    /// Passes on an arrow function that uses what is around it, and is called any number of times.
    fn arrow(&mut self, depth: usize) {
        if self.rng.below(5) == 0 && (self.list_users == 0 || self.wild()) {
            self.changes("list");
            let (item, outside) = (self.name("c"), std::mem::replace(&mut self.outside, self.boxes.len()));
            let can_fail = std::mem::take(&mut self.can_fail);
            self.list_users += 1;
            let value = self.owned(1);
            self.list_users -= 1;
            (self.outside, self.can_fail) = (outside, can_fail);
            return writeln!(self.code, "remake(mut list, {item} => look({item}) % 2 == 0 ? {value} : Box.new(look({item})));").unwrap();
        }
        let item = (self.rng.below(3) == 0).then(|| self.name("c"));
        match &item {
            Some(item) => write!(self.code, "n += each(list, {item} => ").unwrap(),
            None => {
                let call = ["once(", "twice(", "passOn(", "sometimes(n, "][self.rng.below(4)];
                write!(self.code, "n += {call}() => ").unwrap();
            }
        }
        // A function cannot use a borrow and also change what it borrows from. Mostly, avoid one of the two.
        let (refs, reads) = (self.refs.clone(), self.rng.below(2) == 0 || item.is_some());
        if !reads {
            self.refs.clear();
        }
        self.refs.extend(item.iter().map(|item| Ref { name: item.clone(), from: "list".into(), mutable: false }));
        self.list_users += reads as usize;
        let (loops, left) = (std::mem::take(&mut self.loops), std::mem::take(&mut self.left));
        let outside = std::mem::replace(&mut self.outside, self.boxes.len());
        let can_fail = std::mem::take(&mut self.can_fail);
        self.block(depth);
        (self.loops, self.left, self.outside, self.can_fail) = (loops, left, outside, can_fail);
        self.list_users -= reads as usize;
        self.refs = if reads { refs.into_iter().filter(|r| self.refs.iter().any(|l| l.name == r.name)).collect() } else { Vec::new() };
        // Every function here returns a number.
        assert_eq!(self.code.split_off(self.code.len() - 2), "}\n");
        self.code.push_str("return n; });\n");
    }

    /// Starts tasks and joins them at once, later or not at all. What they do depends on nothing but the copy of `n` they
    /// begin with, so the result is the same in every order. Of tasks that can fail, some may never begin after another
    /// failed, so those change nothing.
    fn tasks(&mut self, depth: usize) {
        let (boxes, refs, group) = (self.boxes.len(), self.refs.clone(), self.name("g"));
        writeln!(self.code, "{{\nconst {group} = new Group();").unwrap();
        // Tasks borrow what they use, so nothing from outside moves meanwhile.
        let outside = std::mem::replace(&mut self.outside, boxes);
        let may_fail = outside == 0 || self.can_fail;
        self.list_users += 1;
        self.groups += 1;
        let mut open = Vec::new();
        for _ in 0..1 + self.rng.below(3) {
            let (copy, task) = (self.name("m"), self.name("t"));
            writeln!(self.code, "const {copy} = n;").unwrap();
            let can_fail = std::mem::take(&mut self.can_fail);
            let join = match self.rng.below(5) {
                0 if may_fail && self.may_fail() => {
                    let (a, _) = self.look();
                    writeln!(self.code, "const {task} = try {group}.run(() => {{ try check({copy}); return look({a}); }});").unwrap();
                    format!("n += try {task}.join();\n")
                }
                1 => {
                    let (value, (a, _), how) = (self.owned(1), self.look(), ["run", "task", "thread"][self.rng.below(3)]);
                    writeln!(self.code, "const {task} = {group}.{how}(own => look(own) + look({a}), {value});").unwrap();
                    format!("n += {task}.join();\n")
                }
                2 => {
                    // The result owns memory, whether anyone asks for it or not.
                    let (a, _) = self.look();
                    writeln!(self.code, "const {task} = {group}.run(() => Box.new(look({a}) + {copy}));").unwrap();
                    format!("n += take({task}.join()) ? 1 : 2;\n")
                }
                _ => {
                    let how = ["run", "task"][self.rng.below(2)];
                    writeln!(self.code, "const {task} = {group}.{how}(() => {{ let n = {copy};").unwrap();
                    let (loops, left) = (std::mem::take(&mut self.loops), std::mem::take(&mut self.left));
                    let (outside, refs) = (std::mem::replace(&mut self.outside, self.boxes.len()), self.refs.clone());
                    self.block(depth);
                    (self.loops, self.left, self.outside, self.refs) = (loops, left, outside, refs);
                    self.code.push_str("return n; });\n");
                    format!("n += {task}.join();\n")
                }
            };
            self.can_fail = can_fail;
            if self.rng.below(3) == 0 {
                self.statement(depth + 1);
            }
            if self.rng.below(2) == 0 { self.code.push_str(&join) } else { open.push(join) }
        }
        while !open.is_empty() {
            let join = open.swap_remove(self.rng.below(open.len()));
            if self.rng.below(3) > 0 {
                self.code.push_str(&join);
            }
        }
        self.code.push_str("}\n");
        self.list_users -= 1;
        self.groups -= 1;
        self.failing &= self.groups > 0;
        self.outside = outside;
        self.boxes.truncate(boxes);
        self.refs = refs.into_iter().filter(|r| self.refs.iter().any(|l| l.name == r.name)).collect();
    }

    /// Whether a jump may end the block of a group. That cancels a task which can fail, sooner or later.
    fn may_leave(&self) -> bool {
        !(self.certain && self.failing)
    }

    /// Whether another task can fail, which this one does then.
    fn may_fail(&mut self) -> bool {
        let may = !(self.certain && self.failing);
        self.failing |= self.groups > 0;
        may
    }

    /// A box that belongs to a mutex, which lets it be changed from arrow functions and by several tasks.
    fn guarded(&mut self) {
        let (value, guard, item) = (self.owned(1), self.name("x"), self.name("c"));
        writeln!(self.code, "const {guard} = new Mutex({value});").unwrap();
        for _ in 0..1 + self.rng.below(3) {
            let (copy, can_fail) = (self.name("m"), std::mem::take(&mut self.can_fail));
            let (a, _) = self.look();
            self.can_fail = can_fail;
            writeln!(self.code, "const {copy} = n;").unwrap();
            let code = match self.rng.below(5) {
                0 => format!("n += {guard}.use({item} => {{ {item} = Box.new(look({a}) + {copy}); return look({item}); }});"),
                1 => format!("n += take({guard}.use({item} => Box.new(look({item}) + look({a})))) ? 1 : 2;"),
                2 if self.outside == 0 && self.can_fail => format!("n += try {guard}.use({item} => {{ put(mut {item}, Box.new(look({a}))); try check({copy}); return {item}.get(); }});"),
                3 if self.threads => {
                    // In any order, the sum is the same.
                    let (group, kinds) = (self.name("g"), ["task", "thread"]);
                    let mut start = || format!("{group}.{}(() => {guard}.use({item} => {{ {item}.set({item}.get() + look({a}) + {copy}); }}));", kinds[self.rng.below(2)]);
                    format!("{{\nconst {group} = new Group();\n{}\n{}\n}}", start(), start())
                }
                // The error leaves it as it is by then.
                _ => format!("n += (try {guard}.use({item} => {{ {item}.set({item}.get() + look({a})); try check({copy}); return {item}.get(); }}) catch 1);"),
            };
            writeln!(self.code, "{code}").unwrap();
        }
        writeln!(self.code, "n += {guard}.use({item} => look({item}));").unwrap();
    }

    /// Maps the list on several threads.
    fn parallel(&mut self) {
        let (item, copy, can_fail) = (self.name("c"), self.name("m"), std::mem::take(&mut self.can_fail));
        let (a, _) = self.look();
        self.can_fail = can_fail;
        writeln!(self.code, "const {copy} = n;").unwrap();
        let code = match self.rng.below(3) {
            0 if self.list_users == 0 => {
                self.changes("list");
                format!("list = list.parallelMap({item} => same(Box.new(look({item}) + look({a}) + {copy})));")
            }
            1 if self.may_fail() => format!("n += (try list.parallelMap({item} => {{ try check(look({item}) + {copy}); return Box.new(look({a})); }}) catch []).length;"),
            _ => format!("n += list.parallelMap(({item}, i) => look({item}) * i + look({a}) + n).reduce((sum, x) => sum + x, 0);"),
        };
        writeln!(self.code, "{code}").unwrap();
    }

    /// An expression that hands over a function. `copy` is a number that nothing changes any more.
    fn run(&mut self, copy: &str, depth: usize) -> String {
        match self.rng.below(if depth > 2 { 6 } else { 11 }) {
            0 => ["() => 5", "fixed"][self.rng.below(2)].into(),
            1 => format!("() => {copy} * 3"),
            2 | 3 => match self.pick(true) {
                Some(i) => {
                    let name = self.boxes[i].0.clone();
                    // The function takes over the whole variable.
                    let whole = root(&name).to_string();
                    for part in 0..self.boxes.len() {
                        let part_name = self.boxes[part].0.clone();
                        if root(&part_name) == whole {
                            self.boxes[part].1 = false;
                            self.changes(&part_name);
                            self.taken.push(part_name);
                        }
                    }
                    match self.rng.below(3) {
                        0 => format!("() => look({name}) + {copy}"),
                        1 => format!("() => {{ const inner = holds(Box.new({copy})); return inner() + look({name}); }}"),
                        _ => format!("() => [{copy}, 2].map(x => x * 2 + look({name})).reduce((a, b) => a + b, 0)"),
                    }
                }
                None => format!("() => {copy} + 1"),
            },
            4 => {
                let value = self.owned(depth + 1);
                format!("holds({value})")
            }
            5 | 6 => {
                let place = (self.loops.len(), self.outside);
                match self.runs.iter_mut().find(|run| run.here && run.place == place) {
                    Some(run) => {
                        run.here = false;
                        run.name.clone()
                    }
                    None => format!("() => {copy}"),
                }
            }
            7 => format!("joined({}, {})", self.run(copy, depth + 1), self.run(copy, depth + 1)),
            8 => format!("chosen({copy}, {}, {})", self.run(copy, depth + 1), self.run(copy, depth + 1)),
            9 => format!("({} ? {} : {})", self.condition(), self.run(copy, depth + 1), self.run(copy, depth + 1)),
            _ => {
                let outer = std::mem::replace(&mut self.can_fail, false);
                let value = self.owned(depth + 1);
                self.can_fail = outer;
                format!("(try late({copy}, {value}) catch {})", self.run(copy, depth + 1))
            }
        }
    }

    /// Makes, calls, replaces or hands over functions that somebody owns.
    fn kept(&mut self) {
        let (copy, name) = (self.name("m"), self.name("k"));
        writeln!(self.code, "const {copy} = n;").unwrap();
        let here = self.runs.iter().position(|run| run.here);
        let code = match self.rng.below(17) {
            0..4 => {
                let value = self.run(&copy, 0);
                self.runs.push(Run { name: name.clone(), here: true, place: (self.loops.len(), self.outside) });
                format!("let {name}: () => i64 = {value};")
            }
            4 | 5 if let Some(i) = here => {
                let run = self.runs[i].name.clone();
                [format!("n += {run}() + {run}();"), format!("n += twice({run});"), format!("n += passOn(() => {run}());")][self.rng.below(3)].clone()
            }
            6 if let Some(i) = here => {
                let run = self.runs[i].name.clone();
                match self.rng.below(2) {
                    0 => format!("{run} = {};", self.run(&copy, 0)),
                    _ => format!("instead(mut {run}, {});", self.owned(0)),
                }
            }
            7 if let Some(i) = here => {
                // Gone in one of two branches, or both.
                let (place, condition) = ((self.loops.len(), self.outside), self.condition());
                if self.runs[i].place != place && !self.wild() {
                    return;
                }
                self.runs[i].here = false;
                let run = self.runs[i].name.clone();
                format!("if ({condition}) n += finish({run}); else {{ {run} = () => {copy}; n += {run}(); }}")
            }
            8 | 9 => format!("runs.push({});", self.run(&copy, 0)),
            10 => format!("runs[0] = {};", self.run(&copy, 0)),
            11 => {
                let value = self.run(&copy, 0);
                match self.rng.below(2) {
                    0 => format!("holder.run = {value};"),
                    _ => format!("holder = {{ run: {value}, box: {}, boxes: [Box.new({copy})], sum: 0 }};", self.owned(0)),
                }
            }
            12 => {
                let (a, _) = self.look();
                format!("const {name} = () => look({a}) + {copy}; n += {name}() + twice({name});")
            }
            // These use other fields than the function that is passed.
            13 => format!("n += each(holder.boxes, {name} => {{ holder.sum = (holder.sum + look({name})) % 1000; return holder.sum + look(holder.box); }});"),
            14 => format!("remake(mut holder.boxes, {name} => Box.new(look({name}) % 100 + holder.sum + holder.run()));"),
            15 => format!("const {name} = () => {{ holder.box.set({copy}); return holder.sum; }}; n += {name}() + look(holder.boxes[0]) + holder.run() + {name}();"),
            _ => format!("n += changed(mut holder.box, (mut b, x) => {{ b.set(x + {copy}); }}, {copy});"),
        };
        writeln!(self.code, "{code}\nn += runAll(runs) + holder.run() + look(holder.box);\nif (runs.length > 4) runs = [runs.pop() ?? fixed];").unwrap();
    }

    /// Uses text without a thought for who owns it. All of this has to be accepted.
    fn text(&mut self) {
        let any = |g: &mut Self| ["text", "note", "words[0]", "words[words.length - 1]", "words[0].slice(0, 1)", "`${n}`"][g.rng.below(6)];
        let (a, b, name) = (any(self), any(self), self.name("w"));
        let code = match self.rng.below(11) {
            0 => format!("text = {a};"),
            1 => format!("words.push({a}); words.push({b});"),
            2 => format!("words[0] = {a};"),
            3 => format!("{} {name} = {a}; words[0] = {b}; text = {b}; n += {name}.length;", ["const", "let"][self.rng.below(2)]),
            4 => format!("let {name} = {a}; {name} += {b}; note = {name}; n += {name}.length;"),
            5 => format!("n += store(words, {a}, {b});"),
            6 => format!("for (let {name} = 0; {name} < 2; {name}++) {{ words.push({a}); n += once(() => {{ words.push({b}); return words.length; }}); }}"),
            7 => format!("const {name} = {} ? {a} : {b}; text = \"new\"; words = [note]; n += {name}.length;", self.condition()),
            8 => format!("text = `${{text}}, ${{{a}}}${{{b}}}`; note = note + {a} + text.length;"),
            9 => format!("words[0] = `${{words[0]}}${{{a}}}`; words[words.length - 1] = words[words.length - 1] + {a} + {b};"),
            _ => format!("n += words.map({name} => {name}).join({a}).length;"),
        };
        // Words grow with every round, so they start anew once there are many.
        writeln!(self.code, "{code}\nif (words.length > 20 || text.length + note.length > 200) {{ words = [`${{n}}`]; text = words[0]; note = text; }}").unwrap();
    }

    /// Changes what a function returned a borrow of, in the list or in a map.
    fn lent(&mut self) {
        let of_map = self.rng.below(2) == 0;
        if self.list_users > 0 && !self.wild() {
            return writeln!(self.code, "n += look(map.get(n % 7) ?? list[0]);").unwrap();
        }
        self.changes(if of_map { "map" } else { "list" });
        let r = self.name("r");
        let code = match (of_map, self.rng.below(6)) {
            (true, 0) => format!("map.set(n % 7, {});", self.owned(1)),
            (true, 1) => "map.delete(n % 7);".into(),
            (true, 2) => format!("map.getOrInsert(n % 7, {}).set(n);", self.owned(1)),
            (true, 3) => format!("for (const [{r}k, {r}] of map) {r}.set({r}.get() + {r}k);"),
            (true, 4) => format!("const {r} = map.get(n % 7);\nif ({r} != null) {r}.set({r}.get() + n);"),
            (true, _) => {
                // One that is only looked at, and so can be used for longer.
                let value = self.owned(1);
                self.refs.push(Ref { name: r.clone(), from: "map".into(), mutable: false });
                format!("const {r} = map.getOrInsert(n % 7, {value});")
            }
            (false, 0) => "firstOf(list).set(n);".into(),
            (false, 1) => format!("firstOf(list) = {};", self.owned_beside_list()),
            (false, 2) => format!("const {r} = found(list, n);\nif ({r} != null) {r}.set({r}.get() + n);"),
            (false, 3) => format!("const {r} = firstOf(list);\nconst {r}b = {r};\n{r}b.set(n);\nn += look({r});"),
            (false, 4) => format!("put(mut firstOf(list), {});", self.owned_beside_list()),
            (false, _) => format!("const {r} = firstOf(list);\nn += twice(() => {{ {r}.set(n); return {r}.get(); }});"),
        };
        writeln!(self.code, "{code}").unwrap();
    }

    /// A struct that borrows, made from a place, by a function or from another one. Its field is a borrow like others.
    fn view(&mut self) {
        let ((place, from), name) = (self.look(), self.name("v"));
        let Some(from) = from else { return writeln!(self.code, "n += viewed({place}, n).item.get();").unwrap() };
        let code = match self.rng.below(4) {
            0 => format!("const {name} = viewed({place}, n);"),
            1 => format!("const {name}o: View = {{ item: {place}, n }};\nconst {name} = later({name}o);"),
            2 => format!("const {name}: View = {} ? {{ item: {place}, n }} : viewed({place}, 1);", self.condition()),
            _ => format!("const {name}: View = {{ item: {place}, n }};\n{name}.n += 1;"),
        };
        writeln!(self.code, "{code}\nn += {name}.n % 7 + look(itemOf({name}));").unwrap();
        self.refs.push(Ref { name: format!("{name}.item"), from, mutable: false });
    }

    fn statement(&mut self, depth: usize) {
        if self.rng.below(60) == 0 {
            return self.trap();
        }
        match self.rng.below(26) {
            24 | 25 if depth <= 4 => return self.apart(depth),
            20 => return self.lent(),
            21 if depth <= 4 => return self.guarded(),
            22 | 23 => return self.view(),
            0 | 1 => return self.nullable(),
            2 => return self.empty(),
            3 => {
                let call = ["touch(mut cell, other)", "touch(cell, other)", "raise(cell, other)"][self.rng.below(3)];
                return writeln!(self.code, "n += {call} + cell.value;").unwrap();
            }
            10 if self.list_users == 0 => {
                // Changed through a name that does not say so, which ends the borrows of the list.
                self.changes("list");
                let name = self.name("a");
                let how = [format!("const {name} = list[0];\n"), format!("for (const {name} of list) ")][self.rng.below(2)].clone();
                return writeln!(self.code, "{how}{name}.set({name}.get() + n);").unwrap();
            }
            11 | 12 => return self.text(),
            13 | 14 => return self.union(depth),
            4 | 5 => return self.choice(),
            6 | 7 if depth <= 4 => return self.arrow(depth),
            8 | 9 if depth <= 4 => return self.try_catch(depth),
            15 | 16 if self.threads && depth <= 3 => return self.tasks(depth),
            17 if self.threads => return self.parallel(),
            // Other threads cannot use these.
            18 | 19 if self.groups == 0 => return self.kept(),
            _ => {}
        }
        let mut kind = self.rng.below(if depth > 4 { 12 } else { 17 });
        if matches!(kind, 3 | 4) && self.list_users > 0 && !self.wild() {
            kind = 5;
        }
        match kind {
            0 if self.rng.below(2) == 0 => self.parts(depth),
            0 | 1 => {
                let value = self.owned(0);
                let name = self.name("b");
                writeln!(self.code, "let {name} = {value};").unwrap();
                self.boxes.push((name, true));
            }
            2 => {
                let i = self.rng.below(self.boxes.len());
                let name = self.boxes[i].0.clone();
                if self.taken.contains(&name) && !self.wild() {
                    return self.text();
                }
                self.changes(&name);
                let value = self.owned(0);
                self.boxes[i].1 = true;
                writeln!(self.code, "{name} = {value};").unwrap();
            }
            3 => {
                self.changes("list");
                let value = self.owned_beside_list();
                writeln!(self.code, "list.push({value});").unwrap();
            }
            4 => {
                self.changes("list");
                let value = self.owned_beside_list();
                writeln!(self.code, "list[0] = {value};").unwrap();
            }
            5 => {
                let ((a, _), (b, _), (c, _)) = (self.look(), self.look(), self.look());
                let condition = self.condition();
                let choice = if b.contains('(') || c.contains('(') { b } else { format!("{condition} ? {b} : {c}") };
                writeln!(self.code, "n += look({a}) + look({choice});").unwrap();
            }
            6 => {
                let (condition, value) = (self.condition(), self.owned(0));
                let op = ["&&", "||"][self.rng.below(2)];
                writeln!(self.code, "if ({condition} {op} take({value})) n += 1;").unwrap();
            }
            7 if self.may_leave() => {
                let jumps = ["return n;", "continue;", "break;"];
                let jump = jumps[self.rng.below(if self.loops.is_empty() { 1 } else { 3 - self.in_case as usize })];
                let condition = self.condition();
                // Leaving a loop is the one chance to move a box from outside it.
                let leaving = (self.outside..self.boxes.len()).find(|i| self.boxes[*i].1).filter(|_| jump != "continue;" && self.rng.below(2) == 0);
                let last = leaving.map_or(String::new(), |i| format!("take({});", self.boxes[i].0));
                if let (Some(i), "break;") = (leaving, jump) {
                    self.left.push(self.boxes[i].0.clone());
                }
                writeln!(self.code, "if ({condition}) {{ n += 1; {last} {jump} }}").unwrap();
            }
            8 | 9 => self.borrow(),
            10 => {
                // A borrow used while its source may change under it.
                let value = if self.rng.below(12) == 0 { self.owned(0) } else { self.owned_beside_list() };
                match self.refs.iter().rev().find(|r| r.mutable).map(|r| r.name.clone()) {
                    Some(name) if self.rng.below(2) == 0 => writeln!(self.code, "{name} = {value};"),
                    Some(name) => writeln!(self.code, "put(mut {name}, {value});"),
                    None => {
                        let (a, _) = self.look();
                        writeln!(self.code, "n += keep({a}, {value});")
                    }
                }
                .unwrap();
            }
            11 => {
                let name = self.name("s");
                writeln!(self.code, "const {name} = list.slice(0, 1);").unwrap();
                let index = if self.rng.below(20) == 0 { "renewed(mut list)" } else { "n - n" };
                writeln!(self.code, "n += look({name}[{index}]);").unwrap();
            }
            12 | 13 => {
                let condition = self.condition();
                write!(self.code, "if ({condition}) ").unwrap();
                self.block(depth);
                if self.rng.below(2) == 0 {
                    self.code.push_str("else ");
                    self.block(depth);
                }
            }
            14 | 15 => {
                let name = self.name("i");
                // The body of a loop over a generator is a function, which cannot move what is around it.
                let lazy = self.rng.below(2) == 0;
                let of_list = self.rng.below(3) == 0;
                if of_list {
                    let lists = ["boxesOf(list)", "list.values()", "list.values().filter(b => look(b) % 2 == 0)", "list.values().take(1)"];
                    let from = if lazy { lists[self.rng.below(lists.len())] } else { "list" };
                    write!(self.code, "for (const {name} of {from}) ").unwrap();
                    self.refs.push(Ref { name: name.clone(), from: "list".into(), mutable: false });
                } else if lazy && self.rng.below(3) == 0 {
                    write!(self.code, "for (const {name} of freshOnes(n)) ").unwrap();
                    self.refs.push(Ref { name: name.clone(), from: "nothing".into(), mutable: false });
                } else if lazy {
                    write!(self.code, "for (const {name} of upTo(3)) ").unwrap();
                } else {
                    write!(self.code, "for (let {name} = 0; {name} < 3; {name}++) ").unwrap();
                }
                let outside = self.outside;
                if lazy {
                    self.outside = self.boxes.len();
                }
                self.loops.push(self.boxes.len());
                self.list_users += of_list as usize;
                let in_case = std::mem::take(&mut self.in_case);
                self.block(depth);
                self.in_case = in_case;
                self.list_users -= of_list as usize;
                self.outside = outside;
                self.loops.pop();
                self.refs.retain(|r| r.name != name);
                for b in &mut self.boxes {
                    b.1 &= !self.left.contains(&b.0);
                }
            }
            _ => self.block(depth),
        }
    }
}

/// One value on the heap, behind a pointer that has to stay on its thread, or in an array that does not.
const BOX: &str = "import { Mutex } from \"shared\";\nimport { Box } from \"./memory\";\n";
const BOX_FOR_THREADS: &str = r#"import { Mutex } from "shared";
import { Group } from "tasks";
struct Box<T> {
  items: T[]
  static new(own value: T): Box<T> { return { items: [value] }; }
  item(): ref T { return this.items[0]; }
  mut set(own value: T) { this.items = [value]; }
  own again(): Box<T> { return this; }
}
extend Box<i64> { get(): i64 { return this.item(); } }
"#;

const PRELUDE: &str = r#"
function check(n: i64) { if (n % 5 == 3) throw new Error(`check ${n}`); }
function risky(n: i64, own b: Box<i64>): Box<i64> { if ((n + b.get()) % 5 == 3) throw new Error(`risky ${n}`); return b; }
function certain(n: i64, b: Box<i64>): ref Box<i64> { try check(n + 1); return b; }
function same(own b: Box<i64>): Box<i64> { return b.again(); }
function either(own a: Box<i64>, own b: Box<i64>): Box<i64> { return a.get() > b.get() ? a : b; }
function take(own b: Box<i64>): bool { return b.get() % 2 == 0; }
function look(b: Box<i64>): i64 { return b.get(); }
function ref_(b: Box<i64>): ref Box<i64> { return b; }
function pick_(a: Box<i64>, b: Box<i64>): ref Box<i64> { return a.get() > b.get() ? a : b; }
function put(mut to: Box<i64>, own b: Box<i64>) { to = b; }
function keep(a: Box<i64>, own b: Box<i64>): i64 { return a.get() + b.get(); }
// Both free every item and the memory they were in, so that no stale borrow gets away with it.
function renew(mut list: Box<i64>[], n: i64): Box<i64> { list = [Box.new(n)]; return Box.new(n); }
// Does as much without saying so, and by way of another function.
function refill(list: Box<i64>[], n: i64): Box<i64> { return refilled(list, n); }
function refilled(list: Box<i64>[], n: i64): Box<i64> {
  list.clear();
  for (let i = 0; i < 9; i++) list.push(Box.new(n));
  while (list.length > 1) list.pop();
  return Box.new(n);
}
function raise(a: Cell, b: Cell): i64 { return touch(a, b); }
function store(words: string[], a: string, own b: string): i64 { words.push(a); words.push(b); return words.length; }
ref struct View { item: Box<i64>, n: i64 }
function viewed(item: Box<i64>, n: i64): View { return { item, n: n % 100 }; }
function later(view: View): View { return { item: view.item, n: view.n + 1 }; }
function itemOf(view: View): ref Box<i64> { return view.item; }
function firstOf(list: Box<i64>[]): ref Box<i64> { return list[0]; }
function found(list: Box<i64>[], n: i64): ref Box<i64> | null {
  for (const b of list) if (b.get() % 2 == n % 2) return b;
  return null;
}
function refresh(map: Map<i64, Box<i64>>, n: i64): Box<i64> { map.clear(); for (let i = 0; i < 20; i++) map.set(i, Box.new(n)); return Box.new(n); }
function renewed(mut list: Box<i64>[]): i64 { list = [Box.new(1)]; return 0; }
function remadeRows(mut rows: Box<i64>[][]): i64 { rows = [[Box.new(1)]]; return 0; }
function maybe(n: i64, own b: Box<i64>): Box<i64> | null { return n % 3 == 0 ? null : b; }
function popped(mut list: Box<i64>[]): Box<i64> | null { return list.length > 1 ? list.pop() : null; }
function empty(mut b: Box<i64> | null) { b = null; }
function once(run: () => i64): i64 { return run(); }
function twice(run: () => i64): i64 { return run() + run(); }
function passOn(run: () => i64): i64 { return twice(() => run() + 1); }
function sometimes(n: i64, run: () => i64): i64 { return n % 2 == 0 ? run() : 0; }
function during(mut b: Box<i64>, run: () => i64): i64 { const before = b.item(); return run() + before; }
function each(list: Box<i64>[], visit: (b: Box<i64>) => i64): i64 {
  let sum = 0;
  for (const b of list) sum += visit(b);
  return sum;
}
function remake(mut list: Box<i64>[], make: (b: Box<i64>) => Box<i64>) { for (mut b of list) b = make(b); }
type Any = Box<i64> | Pair | string | i64;
struct Pair { left: Any, right: Box<i64> }
struct Two { left: Box<i64>, right: Box<i64> }
struct Three { two: Two, last: Box<i64> }
function two(own left: Box<i64>, own right: Box<i64>): Two { return { left, right }; }
type Whole = Two | Cell;
struct Link { box: Box<i64>, rest: Link | null }
function maybeTwo(n: i64, own left: Box<i64>, own right: Box<i64>): Two | null { return n % 3 == 0 ? null : two(left, right); }
function whole(n: i64, own left: Box<i64>, own right: Box<i64>): Whole { if (n % 3 == 0) return { value: n }; return two(left, right); }
function link(n: i64, own a: Box<i64>, own b: Box<i64>): Link | null { return n % 3 == 0 ? null : { box: a, rest: { box: b, rest: null } }; }
function some(n: i64, own b: Box<i64>): Any {
  switch (n % 4) {
    case 0: return b;
    case 1: return { left: some(n / 4, Box.new(n)), right: b };
    case 2: return `some ${n}`;
    default: return n;
  }
}
function size(any: Any | null): i64 { return any == null ? 0 : sizeOf(any); }
function sizeOf(any: Any): i64 {
  switch (any) {
    case Box<i64>: return any.get();
    case Pair: return sizeOf(any.left) + any.right.get();
    case string: return any.length;
    case i64: return any % 100;
  }
}
function next(n: i64, own b: Box<i64>): Any | null { return n % 5 == 4 ? null : some(n, b); }
function settle(mut any: Any | null, own b: Box<i64>) { any = next(b.get() + 1, b.again()); }
// Functions that somebody owns, with a box in them or not.
struct Holder { run: () => i64, box: Box<i64>, boxes: Box<i64>[], sum: i64 }
function fixed(): i64 { return 7; }
function holds(own b: Box<i64>): () => i64 { return () => b.get(); }
function holds2(b: Box<i64>, run: () => i64): () => i64 { const before = b.item(); const after = run(); return () => before + after; }
function joined(own a: () => i64, own b: () => i64): () => i64 { return () => (a() * 3 + b()) % 1000; }
function chosen(n: i64, own a: () => i64, own b: () => i64): () => i64 { if (n % 2 == 0) return a; return b; }
function late(n: i64, own b: Box<i64>): () => i64 { const run = holds(b); if (n % 5 == 3) throw new Error(`late ${n}`); return run; }
function instead(mut run: () => i64, own b: Box<i64>) { run = () => b.get() + 1; }
function finish(own run: () => i64): i64 { return run(); }
function meanwhile(run: () => i64, other: () => i64): i64 { const before = run(); return other() + run() - before; }
function changed(mut b: Box<i64>, own change: (mut b: Box<i64>, x: i64) => void, x: i64): i64 { change(mut b, x); change(mut b, b.get() % 9); return b.get(); }
function runAll(runs: (() => i64)[]): i64 {
  let sum = 0;
  for (const run of runs) sum = (sum * 7 + run()) % 100003;
  return sum;
}
// Loops over these are functions behind the scenes, but do the same as those over the list and over numbers.
function* boxesOf(list: Box<i64>[]): Generator<Box<i64>> { const last = Box.new(list.length); for (const b of list) yield b; look(last); }
function* upTo(end: i64): Generator<i64> { for (let i = 0; i < end; i++) yield i; }
function* freshOnes(n: i64): Generator<Box<i64>> { for (const i of upTo(3)) { const b = Box.new(n + i); try { check(n + i); yield b; } catch { yield Box.new(i); } } }
struct Cell { value: i64 }
// 0 unless both are the same cell, which is what the optimizer is told cannot be.
function touch(mut a: Cell, b: Cell): i64 { __noInline(); const before = b.value; a.value += 1; return b.value - before; }
"#;

/// The same as the library, with values that contain themselves. Those are freed by the compiler alone.
const CHAIN: &str = r#"
export struct Box<T> {
  _item: T
  _left: Box<T> | null
  _right: Box<T> | null
  static new(own value: T): Box<T> { return { _item: value, _left: null, _right: { _item: value, _left: null, _right: null } }; }
  item(): ref T { return this._item; }
  mut set(own value: T) { this._item = value; this._left = { _item: value, _left: null, _right: null }; }
  own again(): Box<T> {
    let item = this._item;
    let right = this._right;
    if (right == null) return Box.new(item);
    right._left = Box.new(right._item);
    return right;
  }
}
extend Box<i64> { get(): i64 { return this.item(); } }
"#;

fn function(id: usize, rng: &mut Rng, threads: bool, certain: bool) -> String {
    let mut g = Gen {
        rng: Rng(rng.below(usize::MAX) as u64),
        code: String::new(),
        names: 0,
        boxes: vec![("p".into(), true)],
        refs: Vec::new(),
        loops: Vec::new(),
        list_users: 0,
        left: Vec::new(),
        outside: 0,
        can_fail: false,
        in_case: false,
        asked: false,
        threads,
        certain,
        groups: 0,
        failing: false,
        runs: Vec::new(),
        taken: Vec::new(),
    };
    write!(g.code, "function f{id}(seed: i64, own p: Box<i64>): i64 {{\nlet n = 0;\nlet list = [Box.new(seed)];\nlet cell: Cell = {{ value: seed }};\nconst other: Cell = {{ value: 1 }};\nconst cells: Cell[] = [{{ value: 1 }}];\nlet text = `text ${{seed}}`;\nlet note = text;\nlet words = [text, note];\nlet any = next(seed, Box.new(seed));\nconst map = new Map<i64, Box<i64>>();\nlet runs: (() => i64)[] = [fixed];\nlet holder: Holder = {{ run: () => 1, box: Box.new(seed), boxes: [Box.new(1), Box.new(seed)], sum: 0 }};\n").unwrap();
    for _ in 0..4 + g.rng.below(7) {
        g.statement(0);
    }
    g.code + "try check(n);\nreturn n;\n}\n"
}

/// Whether it succeeded, what it printed and what it complained about.
fn amy(args: &[&str], file: &Path) -> (bool, String, String) {
    let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
    let output = amy.env("XDG_CACHE_HOME", env!("CARGO_TARGET_TMPDIR")).args(args).arg(file).output().unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    (output.status.success(), text(&output.stdout), text(&output.stderr))
}

/// Writes a program that runs all of the functions that the compiler accepts. `call` adds one of them to `calls`.
fn leave_out_refused(seed: u64, file: &Path, start: &str, functions: &mut Vec<(usize, String)>, call: impl Fn(usize) -> String) {
    // The compiler reports every function it rejects, by line.
    let all = functions.len();
    let errors = loop {
        let mut source = start.to_string();
        let mut ends = Vec::new();
        for (_, code) in &*functions {
            source += code;
            ends.push(source.lines().count());
        }
        // Through an array, since `clang` builds a function that is called in one place into its caller. With all of them in
        // one, that took most of the time of this test.
        source += "let calls: ((i: i64) => i64)[] = [];\nconst ids: i64[] = [];\n";
        for (id, _) in &*functions {
            source += &call(*id);
            source.push('\n');
        }
        source += "for (let at = 0; at < ids.length; at++) {\n  let sum = 0;\n  for (let i = 0; i < 12; i++) sum = sum * 31 + calls[at](i);\n  print(`f${ids[at]} ${sum}`);\n}\n";
        std::fs::write(file, source).unwrap();
        let (ok, _, errors) = amy(&["ir"], file);
        if ok {
            break errors;
        }
        if functions.len() == all {
            // Why the generator writes too much that is refused, for whoever changes it.
            std::fs::write(file.with_file_name("refused.txt"), &errors).unwrap();
        }
        let bad: Vec<usize> = errors
            .split("error ")
            .filter_map(|e| e.split("main.amy:").nth(1)?.split(':').next()?.parse().ok())
            .map(|line| ends.partition_point(|end| *end < line))
            .collect();
        assert!(!bad.is_empty(), "seed {seed}: the compiler failed without naming a line:\n{errors}");
        let mut i = 0;
        functions.retain(|_| (!bad.contains(&i), i += 1).0);
        assert!(!functions.is_empty(), "seed {seed}: nothing is left, and still:\n{errors}");
    };
    assert_eq!(errors, "");
}

fn check(seed: u64, threads: bool) {
    let certain = !threads || seed.is_multiple_of(2);
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("fuzz-{seed}{}", if threads { "-threads" } else { "" }));
    std::fs::create_dir_all(&dir).unwrap();
    let library = if seed.is_multiple_of(2) { CHAIN } else { include_str!("cases/lib/memory.amy") };
    std::fs::write(dir.join("memory.amy"), library).unwrap();
    let file = dir.join("main.amy");
    let mut rng = Rng(seed);
    let mut functions: Vec<_> = (0..FUNCTIONS).map(|id| (id, function(id, &mut rng, threads, certain))).collect();
    let start = [if threads { BOX_FOR_THREADS } else { BOX }, PRELUDE].concat();
    leave_out_refused(seed, &file, &start, &mut functions, |id| format!("calls.push(i => try f{id}(i, Box.new(i)) catch -7); ids.push({id});"));
    let (source, twin) = (std::fs::read_to_string(&file).unwrap(), dir.join("loops.amy"));
    let plain = [("of boxesOf(list))", "of list)"), ("of list.values())", "of list)"), ("of upTo(3))", "of [0, 1, 2])")];
    std::fs::write(&twin, plain.iter().fold(source, |source, (lazy, loop_)| source.replace(lazy, loop_))).unwrap();
    // Without `clang`, which takes most of the time of this test. `compare` runs the program with it.
    let [out, twin_out] = [&file, &twin].map(|file| {
        let (_, out, errors) = amy(&["test"], file);
        let lines: Vec<_> = out.lines().filter(|line| line.starts_with('f')).map(String::from).collect();
        assert_eq!(lines.len(), functions.len(), "seed {seed}, program {}: does not run to its end:\n{errors}", file.display());
        lines
    });
    if certain {
        assert_eq!(out, twin_out, "seed {seed}: loops over generators do something else than those over arrays");
    }
    assert!(functions.len() > FUNCTIONS / 8, "seed {seed}: only {} functions were accepted", functions.len());
    compare(seed, &file, certain);
    if threads {
        race_check(seed, &file);
    }
    println!("seed {seed}{}: ran {} of {FUNCTIONS} functions", if threads { ", threads" } else { "" }, functions.len());
}

/// Optimising relies on what the ownership rules promise, so a broken promise shows up as a difference.
fn compare(seed: u64, file: &Path, certain: bool) {
    let (ok, checked, errors) = amy(&["run", "--sanitize"], file);
    assert!(ok, "seed {seed}, program {}:\n{errors}", file.display());
    let (_, optimised, _) = amy(&["run"], file);
    let differs = checked.lines().zip(optimised.lines()).find(|(a, b)| a != b);
    assert!(!certain || checked == optimised, "seed {seed}, program {}: optimising changes {differs:?}", file.display());
    // For tests, Amy makes the machine code. There are none here, which it says after what the program printed.
    let (_, own, errors) = amy(&["test"], file);
    let differs = checked.lines().zip(own.lines()).find(|(a, b)| a != b);
    assert!(!certain || own.starts_with(&checked), "seed {seed}, program {}: without clang, it differs {differs:?}\n{errors}", file.display());
}

/// No two threads may use the same memory at the same time if one of them changes it.
fn race_check(seed: u64, file: &Path) {
    loop {
        let (ok, _, errors) = amy(&["run", "--sanitize=thread"], file);
        // See `run` in `threads.rs`.
        if !errors.contains("incompatible memory layout") {
            return assert!(ok, "seed {seed}, program {}:\n{errors}", file.display());
        }
    }
}

/// A function with one loop, in which everything that decides about an access can change.
fn loop_over_rows(id: usize, rng: &mut Rng) -> String {
    let array = |rng: &mut Rng| ["g.rows[y]", "g.rows[y]", "g.rows[x % 3]", "g.rows[0]", "g.last"][rng.below(5)];
    let number = |rng: &mut Rng| match rng.below(7) {
        0 => "x".to_string(),
        1 => "n".to_string(),
        2 => "g.count".to_string(),
        3 => "total % 7".to_string(),
        4 => rng.below(9).to_string(),
        _ => format!("{}.length", array(rng)),
    };
    let mut code = format!("function f{id}(mut g: Grid, y: i64, n: i64): i64 {{\n  let total = 0;\n");
    let end = if rng.below(2) == 0 { "n".to_string() } else { format!("{}.length", array(rng)) };
    writeln!(code, "  for (let x = {}; x < {end}; x++) {{", rng.below(2)).unwrap();
    for _ in 0..2 + rng.below(4) {
        let (a, value) = (array(rng), number(rng));
        let statement = match rng.below(10) {
            0..3 => format!("if (x < {a}.length) {a}[x] {} {value};", ["=", "+=", "^="][rng.below(3)]),
            3..5 => format!("total = total * 3 + (x < {a}.length ? {a}[x] : -1);"),
            5 => format!("if ({a}.length < 9) {a}.push({value});"),
            6 => format!("{a}.pop();"),
            7 => format!("g.count += {value};"),
            8 => "g.rows.swap(x % 3, n % 3);".to_string(),
            _ if rng.below(2) == 0 => format!("{a} = [{value}, {}];", number(rng)),
            _ => format!("if ({value} == {}) {};", rng.below(5), ["continue", "break"][rng.below(2)]),
        };
        writeln!(code, "    {statement}").unwrap();
    }
    code + "  }\n  return total;\n}\n"
}

fn check_rows(seed: u64) {
    let mut rng = Rng(seed);
    let mut source = "struct Grid { rows: i64[][], count: i64, last: i64[] }
function grid(): Grid { return { rows: [[1, 2, 3], [4, 5, 6, 7, 8], []], count: 2, last: [9, 8, 7, 6] }; }\n"
        .to_string();
    for id in 0..LOOPS {
        source += &loop_over_rows(id, &mut rng);
    }
    for id in 0..LOOPS {
        writeln!(source, "let g{id} = grid();").unwrap();
        writeln!(source, "for (let n = 0; n < 7; n++) print(`f{id} ${{f{id}(mut g{id}, n % 3, n)}} ${{g{id}.rows}} ${{g{id}.last}} ${{g{id}.count}}`);").unwrap();
    }
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("rows-{seed}.amy"));
    std::fs::write(&file, source).unwrap();
    compare(seed, &file, true);
}

/// Statements that give away parts of `p` and `q`, and of `next` in a loop that has it. `COPY` stands where a program could ask
/// for a copy.
fn texts(rng: &mut Rng, places: &[&str], loops: usize, depth: usize) -> String {
    let mut code = String::new();
    for _ in 0..1 + rng.below(3) {
        let (from, to) = (places[rng.below(places.len())], places[rng.below(2)]);
        let condition = format!("(n + sum) % {} == 0", 2 + rng.below(3));
        let inner = |rng: &mut Rng| texts(rng, places, loops, depth + 1);
        code += &match rng.below(if depth < 3 { 19 } else { 12 }) {
            0..3 => format!("out.push({from}.name COPY);"),
            3 => format!("{{ const city = {from}.city; if (city != null) out.push(city COPY); }}"),
            4 => format!("{to}.name = {from}.name COPY;"),
            5 => format!("{to}.city = text(n + 50);"),
            6 => format!("people.push({to}); {to} = person(sum);"),
            7 => format!("{to} = person(n + 60);"),
            8 if loops > 0 => format!("if ({condition}) {};", ["continue", "break"][rng.below(2)]),
            8 => format!("if ({condition}) return sum;"),
            9 => format!("if ({condition}) throw new Error({from}.name COPY);"),
            10 => {
                let part = |rng: &mut Rng| behind(rng, &["`${AT}`", "(AT ?? \"none\")", "`${AT ?? \"none\"}|`", "otherCity(mut AT, n)"], &format!("{to}.city"));
                format!("{to}.city = (({to}.city ?? \"started \") COPY) + {} + {};", part(rng), part(rng))
            }
            11 => {
                let part = behind(rng, &["all", "all.length", "x", "i", "other(mut all, n)"], "").replace("try odd", "even");
                format!("sum += out.reduce((all, x, i) => all COPY + x.slice(0, 5) + {part}, {from}.name).length;")
            }
            12 => format!("{{ const part = {from}.name.slice(0, 9); out.push({from}.name COPY); sum += part.length + (part[8] as i64); }}"),
            13 => format!("{{ const size = () => {from}.name.length; out.push({from}.name COPY); sum += size(); }}"),
            14 | 15 => format!("if ({condition}) {{\n{}}} else {{\n{}}}", inner(rng), inner(rng)),
            16 => format!("for (let i = 0; i < 2; i++) {{\nsum += i;\n{}}}", texts(rng, places, loops + 1, depth + 1)),
            17 => format!("try {{\nif (n > 1000) throw new Error(\"no\");\n{}}} catch (e) {{\nout.push(e.message);\n}}", inner(rng)),
            _ if places.len() < 3 => {
                let round = texts(rng, &["p", "q", "next"], loops + 1, depth + 1);
                format!("for (let next = rest.pop(); next != null; next = rest.pop()) {{\nsum += next.age;\n{round}}}")
            }
            _ => format!("sum += {from}.name.length;"),
        };
        code.push('\n');
    }
    code
}

/// Something to put behind the text `at`: one of `more`, or what can fail, or has nothing to do with it.
fn behind(rng: &mut Rng, more: &[&str], at: &str) -> String {
    let others = ["\", \"", "n", "text(n)", "out.length", "`${try odd(n)}`", "`${try odd(n + 1)}`"];
    let i = rng.below(others.len() + more.len());
    others.iter().chain(more).nth(i).expect("one of them").replace("AT", at)
}

/// A function that returns a longer text than the one it gets for itself. What it adds can use that one, change it or fail.
fn longer_text(id: usize, rng: &mut Rng) -> String {
    let returns = |rng: &mut Rng| {
        let mut text = || {
            let at = ["t", "t", "p.name"][rng.below(3)];
            let part = |rng: &mut Rng| behind(rng, &["AT", "AT.length", "start(AT)", "part", "same", "other(mut AT, n)", "once(() => AT.length)"], at);
            let (a, b) = (part(rng), part(rng));
            if rng.below(2) == 0 { format!("{at} COPY + {a} + {b}") } else { format!("`${{{at} COPY}}${{{a}}} and a part that is always there, ${{{b}}}`") }
        };
        let (one, another) = (text(), text());
        if rng.below(3) == 0 { format!("return n % 2 == 0 ? {one} : {another};") } else { format!("return {one};") }
    };
    let mut code = format!("function g{id}(own t: string, own p: Person, mut out: string[], n: i64): string throws {{\nconst part = t.slice(0, 9);\nconst same = {};\n", ["t", "p.name"][rng.below(2)]);
    for _ in 0..rng.below(4) {
        code += &match rng.below(6) {
            0 => "out.push(t);".to_string(),
            1 => format!("if (n % 3 == 0) {}", returns(rng)),
            2 => format!("for (let i = 0; i < 3; i++) {{ if (i == n) {} t += i; }}", returns(rng)),
            3 => format!("try {{ if (n > 1000) throw new Error(\"no\"); {} }} catch (e) {{ out.push(e.message + t + p.name); }}", returns(rng)),
            4 => "{ const size = () => t.length; if (n % 3 == 1) return t COPY + size() + size(); }".to_string(),
            _ => "t = p.name;".to_string(),
        };
        code.push('\n');
    }
    code + &returns(rng) + "\n}\n"
}

/// Every such program is right, and does the same as one with a copy wherever a text is given away.
fn check_texts(seed: u64) {
    let mut rng = Rng(seed);
    let mut source = "struct Person { name: string, city: string | null, age: i64 }
function text(i: i64): string { return `a text that needs memory of its own, ${i}`; }
function person(i: i64): Person { return { name: text(i), city: i % 2 == 0 ? null : text(i + 100), age: i }; }
function odd(n: i64): string throws { if (n % 4 == 1) throw new Error(`${n} is odd`); return `${n}`; }
function even(n: i64): string { return `${n * 2}`; }
function start(text: string): ref string { return text.slice(0, 9); }
function once(f: () => i64): i64 { return f(); }
function otherCity(mut text: string | null, n: i64): i64 { text = n % 3 == 0 ? null : `another text for ${n}`; return n; }
function other(mut text: string, n: i64): i64 { text += ` more for ${n}`; return n; }
"
    .to_string();
    for id in 0..FUNCTIONS / 4 {
        writeln!(source, "function f{id}(mut out: string[], n: i64): i64 throws {{\nlet p = person(n);\nlet q = person(n + 1);").unwrap();
        writeln!(source, "let people: Person[] = [];\nlet rest: Person[] = [person(n + 2), person(n + 3)];\nlet sum = 0;").unwrap();
        // Too large a number does nothing, and tells the compiler that anything here can fail.
        source += "if (n > 1000) throw new Error(text(n));\n";
        for _ in 0..3 {
            source += &texts(&mut rng, &["p", "q"], 0, 0);
        }
        source += "return sum + p.name.length + people.length;\n}\n";
        source += &longer_text(id, &mut rng);
    }
    source += "let out: string[] = [];\n";
    for id in 0..FUNCTIONS / 4 {
        writeln!(source, "for (let n = 0; n < 5; n++) {{\ntry {{ print(`f{id} ${{try f{id}(mut out, n)}}`); }} catch (e) {{ print(e.message); }}
try {{ print(try g{id}(text(n), person(n), mut out, n)); }} catch (e) {{ print(e.message); }}\nprint(out); out.clear();\n}}").unwrap();
    }
    let [moved, copied] = [("moved", ""), ("copied", ".clone()")].map(|(name, copy)| {
        let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("texts-{seed}-{name}.amy"));
        std::fs::write(&file, source.replace(" COPY", copy)).unwrap();
        file
    });
    compare(seed, &moved, true);
    let [(ok, out, errors), (_, wanted, _)] = [&moved, &copied].map(|file| amy(&["run"], file));
    assert!(ok, "seed {seed}, program {}:\n{errors}", moved.display());
    let differs = out.lines().zip(wanted.lines()).find(|(a, b)| a != b);
    assert!(out == wanted, "seed {seed}, program {}: copies change {differs:?}", moved.display());
}

const USERS: &str = r#"
struct Mayor { name: string, tag: i64 = 77 }
struct City { name: string, tag: i64 = 77, mayor: Mayor | null = null }
struct User { city: City | null, age: i64 }
function city(n: i64): City { return { name: `a name that needs memory of its own, ${n}`, mayor: n % 3 == 0 ? null : { name: `the same for a mayor, ${n}` } }; }
function user(n: i64): User { return { city: n % 4 == 0 ? null : city(n), age: n }; }
// These do not use what the compiler believes.
function sure(user: User) { if (user.city == null) panic("there is no city"); }
function sureOfMayor(user: User) { const city = user.city; if (city == null || city.mayor == null) panic("there is no mayor"); }
function real(city: City): i64 { if (city.tag != 77) panic("this is no city"); return city.name.length; }
function realMayor(mayor: Mayor): i64 { if (mayor.tag != 77) panic("this is no mayor"); return mayor.name.length; }
function look(user: User): i64 { return user.age; }
function maybe(user: User, n: i64): i64 { user.age += 1; if ((n + user.age) % 2 == 0) user.city = null; return n; }
function through(user: User, n: i64): i64 { return maybe(user, n); }
function rename(city: City, n: i64) { city.name = `renamed to something that is long, ${n}`; if (n % 2 == 0) city.mayor = null; }
function clear(mut city: City | null, n: i64) { if (n % 2 == 0) city = null; }
function twice(run: () => void) { run(); run(); }
function fail(n: i64) { if (n % 3 == 0) throw new Error("on purpose"); }
"#;

/// Whether something in the code may change `at.city`.
fn changes(code: &str, at: &str) -> bool {
    [format!("maybe({at},"), format!("through({at},"), format!("{at}.city = "), format!("mut {at}.city"), format!("other = {at};"), format!("{at} = user(")]
        .iter()
        .any(|change| code.contains(change))
}

/// Statements that compare fields of `p` and `q` with `null`, use them and change them. `known` guesses which of them the compiler
/// takes to be there, so that not too much is refused.
fn checks(rng: &mut Rng, known: &mut [bool; 2], loops: bool, arrow: bool, depth: usize) -> String {
    let mut code = String::new();
    for _ in 0..1 + rng.below(3) {
        let i = rng.below(2);
        let at = ["p", "q"][i];
        let n = format!("n + {}", rng.below(5));
        let within = |rng: &mut Rng, mut inner: [bool; 2], loops, arrow| {
            let code = checks(rng, &mut inner, loops, arrow, depth + 1);
            (code, inner)
        };
        // Something that runs again knows only what nothing in it changes.
        let again = |rng: &mut Rng, mut start: [bool; 2], loops, arrow| loop {
            let (code, _) = within(rng, start, loops, arrow);
            let kept = [start[0] && !changes(&code, "p"), start[1] && !changes(&code, "q")];
            if kept == start {
                break (code, start);
            }
            start = kept;
        };
        let (before, risky) = (*known, rng.below(6) == 0);
        code += &match rng.below(if depth < 2 { 24 } else { 14 }) {
            0..5 if known[i] || risky => [
                format!("sure({at}); sum += real({at}.city);"),
                format!("sure({at}); {at}.city.name += \"!\"; sum += {at}.city.name.length;"),
                format!("if ({at}.city.mayor != null) {{ sureOfMayor({at}); sum += realMayor({at}.city.mayor); }}"),
                format!("rename({at}.city, {n}); sure({at}); sum += real({at}.city);"),
                format!("if ({at}.city.mayor != null) {{ {at}.city.name += \"?\"; sureOfMayor({at}); sum += realMayor({at}.city.mayor); }}"),
                format!("{{ const kept = {at}.city; {at}.age += 1; sum += real(kept); }}"),
            ][rng.below(6)].clone(),
            5 if known[i] => {
                known[i] = false;
                format!("sum += {at}.city.name.length + maybe({at}, {n});")
            }
            0..=5 if rng.below(3) > 0 => format!("sum += {at}.city != null && {at}.age > {} ? real({at}.city) : 1;", rng.below(9)),
            0..=5 if risky => format!("sum += {at}.city == null || maybe({at}, {n}) > 3 ? 2 : real({at}.city);"),
            0..=5 => format!("sum += {at}.city == null || look({at}) > 3 ? 2 : real({at}.city);"),
            6 => {
                *known = [i == 0 || known[0], i == 1 || known[1]];
                let leave = if loops { ["continue", "break"][rng.below(2)] } else if arrow { "return" } else { "return sum" };
                format!("if ({at}.city == null) {leave};")
            }
            7 => {
                known[i] = true;
                [format!("{at}.city = city({n});"), format!("if ({at}.city == null) {at}.city = city({n});")][rng.below(2)].clone()
            }
            8 | 9 => {
                known[i] = false;
                [
                    format!("sum += maybe({at}, {n});"),
                    format!("sum += through({at}, {n});"),
                    format!("{at}.city = null;"),
                    format!("{{ const other = {at}; sum += maybe(other, {n}); }}"),
                    format!("{{ const other = {at}; if ({n} > 4) other.city = null; }}"),
                    format!("twice(() => {{ sum += maybe({at}, {n}); }});"),
                ][rng.below(6)].clone()
            }
            10 => format!("sum += look({at}); {at}.age += 1;"),
            11 if !arrow => {
                known[i] = false;
                format!("{at} = user({n});")
            }
            12 if !arrow => {
                known[i] = false;
                format!("clear(mut {at}.city, {n});")
            }
            11..14 => format!("sum += {at}.age;"),
            14..17 => {
                let (mut there, mut gone) = (before, before);
                (there[i], gone[i]) = (true, false);
                let ((a, x), (b, y)) = (within(rng, there, loops, arrow), within(rng, gone, loops, arrow));
                *known = [x[0] && y[0], x[1] && y[1]];
                if rng.below(2) == 0 { format!("if ({at}.city != null) {{\n{a}}} else {{\n{b}}}") } else { format!("if (!({at}.city != null)) {{\n{b}}} else {{\n{a}}}") }
            }
            17 | 18 => {
                let (round, after) = again(rng, before, true, arrow);
                *known = after;
                format!("for (let i = 0; i < 3; i++) {{\n{round}}}")
            }
            19 => {
                let (round, after) = again(rng, [known[0] && i != 0, known[1] && i != 1], false, true);
                *known = [i == 0 || after[0], i == 1 || after[1]];
                // Without a way out of the loop but its end.
                format!("{{ let rounds = 0;\nwhile ({at}.city == null) {{\ntwice(() => {{\n{round}}});\nrounds += 1; if (rounds > 2) {at}.city = city({n});\n}} }}")
            }
            20 | 21 => {
                let (body, after) = again(rng, before, false, true);
                *known = after;
                format!("twice(() => {{\n{body}}});")
            }
            _ => {
                let (body, a) = again(rng, before, false, true);
                let (handler, b) = within(rng, a, loops, arrow);
                *known = [a[0] && b[0], a[1] && b[1]];
                format!("try {{\ntwice(() => {{\n{body}}});\ntry fail({n} + sum);\n}} catch (e) {{\n{handler}}}")
            }
        };
        code.push('\n');
    }
    code
}

/// Wherever the compiler takes a field to be there, it is.
fn check_fields(seed: u64) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("fields-{seed}"));
    std::fs::create_dir_all(&dir).unwrap();
    let (file, mut rng) = (dir.join("main.amy"), Rng(seed));
    let function = |id| {
        let code: String = (0..3).map(|_| checks(&mut rng, &mut [false; 2], false, false, 0)).collect();
        (id, format!("function f{id}(n: i64): i64 {{\nlet p = user(n);\nlet q = user(n + 1);\nlet sum = 0;\n{code}return sum;\n}}\n"))
    };
    let mut functions: Vec<_> = (0..FUNCTIONS / 4).map(function).collect();
    leave_out_refused(seed, &file, USERS, &mut functions, |id| format!("calls.push(i => f{id}(i)); ids.push({id});"));
    assert!(functions.len() > FUNCTIONS / 16, "seed {seed}: only {} functions were accepted", functions.len());
    compare(seed, &file, true);
    println!("seed {seed}, fields: ran {} of {} functions", functions.len(), FUNCTIONS / 4);
}

#[test]
fn a_field_is_what_a_check_said() {
    let first = std::env::var("AMY_FUZZ_SEED").map_or(1, |s| s.parse().unwrap());
    std::thread::scope(|s| {
        for seed in first..first + PROGRAMS {
            s.spawn(move || check_fields(seed));
        }
    });
}

#[test]
fn giving_away_a_text_does_the_same_as_a_copy() {
    let first = std::env::var("AMY_FUZZ_SEED").map_or(1, |s| s.parse().unwrap());
    std::thread::scope(|s| {
        for seed in first..first + PROGRAMS {
            s.spawn(move || check_texts(seed));
        }
    });
}

/// Something in a page called `it` that a method does. It changes one of its texts, or what those are in, or neither.
fn on_page(it: &str, rng: &mut Rng, depth: usize) -> String {
    let inside = |rng: &mut Rng| on_page(it, rng, depth + 1);
    let method = rng.below(METHODS);
    match rng.below(if depth > 2 { 18 } else { 28 }) {
        0..4 => format!("{it}.at += {};", 1 + rng.below(3)),
        4..8 => format!("n += {it}.m{method}(n % 5, deep - 1);"),
        8 => format!("n += {it}.with{method}({it}.{}§, deep - 1);", ["text", "note.name", "names[0]", "text.slice(1, 3)"][rng.below(4)]),
        9 => format!("{it}.note.size += n % 7;"),
        10 => ["{it}.text = fresh(n);", "{it}.text += \" and more of it, so that it has to move\";", "swapTexts(mut {it}.text, mut {it}.title);"][rng.below(3)].replace("{it}", it),
        11 => ["{it}.note.name = fresh(n);", "{it}.note = newNote(n);", "{it}.note.rename(n);", "{it}.noted().name = fresh(n);", "{ const note = {it}.noted(); note.rename(n); }"][rng.below(5)].replace("{it}", it),
        12 => ["{it}.names[0] = fresh(n);", "{it}.names = [fresh(n)];", "for (let i = 0; i < 9; i++) {it}.names.push(fresh(i));", "{it}.names.swap(0, {it}.names.length - 1);"][rng.below(4)].replace("{it}", it),
        13 => ["{it}.notes[0].name = fresh(n);", "for (let i = 0; i < 9; i++) {it}.notes.push(newNote(i));", "{it}.notes[0].size += 1;", "{it}.notes[0].rename(n);"][rng.below(4)].replace("{it}", it),
        14 => ["{it}.hint = null;", "{it}.hint = fresh(n);"][rng.below(2)].replace("{it}", it),
        15 => [format!("{it} = newPage(n);"), format!("replaced(mut {it}, n);"), format!("n += counted(mut {it}).length;")][rng.below(3)].clone(),
        16 => format!("{it}.title = fresh(n);"),
        17 => format!("n += {it}.moved().length;"),
        18 => format!("if (n % 3 == 0) {{ {} }} else {{ {} }}", inside(rng), inside(rng)),
        19 => format!("for (let i = 0; i < 2; i++) {{ {} }}", inside(rng)),
        20 => format!("each([1, 2], x => {{ {} n += x; }});", inside(rng)),
        21 => format!("for (const x of upTo(2)) {{ {} n += x; }}", inside(rng)),
        22 => {
            let name = ["me", "same", "that"][depth];
            format!("{{ mut {name} = {it}; {} }}", on_page(name, rng, depth + 1))
        }
        23 => {
            let name = ["a", "b", "c"][depth];
            format!("n += handed(mut {it}, {name} => {{ let n = 0; {} return n; }});", on_page(name, rng, depth + 1))
        }
        24 => format!("{{ const group = new Group(); group.run(() => {{ {} }}); }}", inside(rng)),
        25 => format!("{{ const text = {it}.text§; {} n += sum(text); }}", inside(rng)),
        26 => format!("if ({it}.hint != null) {{ const hint = {it}.hint§; {} n += sum(hint); }}", inside(rng)),
        _ => format!("try {{ fails(n); {} }} catch {{ {} }}", inside(rng), inside(rng)),
    }
}

/// A function that names texts of a page and uses them after something was done to it.
fn read_page(id: usize, rng: &mut Rng) -> String {
    let places = [
        "p.source()§", "p.known()§", "p.picked(n)§", "named(p.notes)§",
        "p.text§", "p.text§", "p.title§", "p.note.name§", "p.names[0]§", "p.notes[0].name§", "p.text.slice(1, p.text.length - 1)§", "(p.hint ?? p.text)§",
        "(n % 2 == 0 ? p.title : p.names[0])§", "p.shown()§", "longer(p.text, p.note.name)§",
    ];
    let mut code = format!("function f{id}(mut p: Page, deep: i64): i64 {{\n  let n = p.at;\n");
    let names = 1 + rng.below(3);
    for i in 0..names {
        writeln!(code, "  const t{i} = {};", places[rng.below(places.len())]).unwrap();
    }
    if rng.below(4) == 0 {
        code += "  const { text, note } = p;\n  n += sum(text) + sum(note.name);\n";
    }
    for _ in 0..1 + rng.below(3) {
        writeln!(code, "  {}\n  n = (n * 31 + sum(t{})) % 1000003;", on_page("p", rng, 0), rng.below(names)).unwrap();
        if rng.below(3) == 0 {
            // The last two come from functions, and are no texts to name but what those return.
            writeln!(code, "  n += both({}, p.m{}(n % 5, deep - 1)) % 1000;", places[rng.below(places.len() - 2)], rng.below(METHODS)).unwrap();
        }
    }
    let used: Vec<_> = (0..names).map(|i| format!("sum(t{i})")).collect();
    code + &format!("  return (n + {}) % 1000003;\n}}\n", used.join(" * 3 + "))
}

/// Each text is short in half of the pages, and then in the struct itself.
const PAGES: &str = r#"import { Group } from "tasks";
struct Note { name: string, size: i64
  mut rename(n: i64) { this.name = fresh(n); }
}
struct Page { title: string, text: string, hint: string | null, note: Note, names: string[], notes: Note[], at: i64
  shown(): ref string { return this.text; }
  noted(): ref Note { return this.note; }
  source(): string { return this.text; }
  known(): string { return this.hint ?? this.note.name; }
  picked(n: i64): string { return n % 2 == 0 ? this.names[0] : this.source(); }
  mut moved(): string { const old = this.title; this.title = fresh(old.length); return old; }
"#;
const AROUND_PAGES: &str = r#"
function fresh(n: i64): string { return n % 2 == 0 ? `in ${n % 10}` : `a text with number ${n} that is too long to be stored in place`; }
function named(notes: Note[]): string { for (const note of notes) if (note.size % 3 > 0) return note.name; return "none"; }
function newNote(n: i64): Note { return { name: fresh(n), size: n }; }
function newPage(n: i64): Page { return { title: fresh(n / 2), text: fresh(n), hint: n % 3 == 0 ? null : fresh(n / 4), note: newNote(n / 8), names: [fresh(n), fresh(n + 1)], notes: [newNote(n + 1)], at: n }; }
function replaced(mut p: Page, n: i64) { p = newPage(n); }
function counted(mut p: Page): ref string { p.at += 1; return p.title; }
function handed(mut p: Page, change: (mut p: Page) => i64): i64 { return change(mut p); }
function each(xs: i64[], visit: (x: i64) => void) { for (const x of xs) visit(x); }
function* upTo(end: i64): Generator<i64> { for (let i = 0; i < end; i++) yield i; }
function fails(n: i64) throws { if (n % 4 == 1) throw new Error("no"); }
function swapTexts(mut a: string, mut b: string) { const c = a.clone(); a = b.clone(); b = c; }
function longer(a: string, b: string): ref string { return a.length > b.length ? a : b; }
function both(text: string, n: i64): i64 { return sum(text) + n; }
function sum(text: string): i64 { let sum = text.length; for (let i = 0; i < text.length; i++) sum = (sum * 31 + (text[i] as i64)) % 1000003; return sum; }
"#;

fn check_pages(seed: u64) {
    let mut rng = Rng(seed);
    let mut source = PAGES.to_string();
    for id in 0..METHODS {
        // Most of them do little, or nearly every one would end up changing every text.
        let mut body = on_page("this", &mut rng, 2);
        if rng.below(2) == 0 {
            body += &on_page("this", &mut rng, 1);
        }
        writeln!(source, "  mut m{id}(from: i64, deep: i64): i64 {{\n    if (deep <= 0) return 0;\n    let n = from;\n    {body}\n    return n;\n  }}").unwrap();
        writeln!(source, "  mut with{id}(given: string, deep: i64): i64 {{\n    let n = sum(given);\n    n += this.m{id}(n % 5, deep);\n    return n + sum(given);\n  }}").unwrap();
    }
    source += "}\n";
    source += AROUND_PAGES;
    for id in 0..READERS {
        source += &read_page(id, &mut rng);
    }
    for id in 0..READERS {
        writeln!(source, "for (let i = 0; i < 4; i++) {{ let p = newPage(i); print(`f{id} ${{f{id}(mut p, 3)}} ${{p.at}} ${{sum(p.text)}}`); }}").unwrap();
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let [file, twin] = ["texts", "copies"].map(|kind| dir.join(format!("{kind}-{seed}.amy")));
    std::fs::write(&file, source.replace('§', "")).unwrap();
    std::fs::write(&twin, source.replace('§', ".clone()")).unwrap();
    compare(seed, &file, true);
    let [(ok, borrowed, errors), (_, copied, _)] = [&file, &twin].map(|file| amy(&["run"], file));
    assert!(ok && borrowed.lines().count() == READERS * 4, "seed {seed}, program {}:\n{errors}", file.display());
    let differs = borrowed.lines().zip(copied.lines()).find(|(a, b)| a != b);
    assert!(borrowed == copied, "seed {seed}, program {}: a copy of each text changes {differs:?}", file.display());
}

#[test]
fn texts_that_stay_in_a_struct_are_the_same_as_copies() {
    let first = std::env::var("AMY_FUZZ_SEED").map_or(1, |s| s.parse().unwrap());
    std::thread::scope(|s| {
        for seed in first..first + PROGRAMS {
            s.spawn(move || check_pages(seed));
        }
    });
}

/// Something that happens to the text `rest`, or around it. A `§` is where the other program has a copy.
fn on_rest(rest: &str, rng: &mut Rng, depth: usize) -> String {
    let step = 1 + rng.below(9);
    match rng.below(if depth > 2 { 22 } else { 29 }) {
        0..6 => format!("{rest} = {rest}.slice(n % {step} < {rest}.length ? n % {step} : {rest}.length, {rest}.length)§;"),
        6 => format!("{rest} = {rest}.slice(0, {rest}.length / 2)§;"),
        7 => format!("{rest} = {rest}.trimStart()§;"),
        8 => format!("{rest} = without({rest}, {step})§;"),
        9 => format!("{rest} = ({rest}.length > {step} ? {rest}.slice({step}, {rest}.length) : \"\")§;"),
        10 => format!("{rest} = longer({rest}.slice({rest}.length / 2, {rest}.length), without({rest}, {step}))§;"),
        11..14 => {
            let after = on_rest(rest, rng, depth + 1);
            format!("{{ const part = {rest}.slice(0, {rest}.length / 2)§; {after} n += sum(part); }}")
        }
        14 => format!("n += sum({rest});"),
        15 => format!("n += both({rest}, {});", ["change(mut p, n)", "around(mut p, n)", "sum(given[0])"][rng.below(3)]),
        16 => format!("for (let i = 0; i < {rest}.length; i++) if ({rest}[i] == \" \") n += i;"),
        // What it can be a part of changes, or ends.
        17 => ["p.text = fresh(n);", "p = { text: fresh(n), words: [] };", "p.text += \" and more\";", "p.words.push(p.text);", "n += change(mut p, n);", "n += around(mut p, n);"][rng.below(6)].into(),
        18 => ["given.push(fresh(n));", "given = [fresh(n)];", "given[0] = fresh(n + 1);"][rng.below(3)].into(),
        // It becomes something else, or somebody else gets it.
        19 if rng.below(3) == 0 => [
            "{ const other = fresh(n); REST = longer(REST, other)§; }", "REST = p.text§;", "REST = fresh(n);", "REST += \" x\";", "given.push(REST);", "given = [REST, REST];",
            "each([1, 2], x => { n += x + REST.length; });", "p.text = REST;", "changed(mut REST);",
        ][rng.below(9)].replace("REST", rest),
        19 | 20 => "n += 1;".into(),
        21 => ["if (n % 7 == 3) break;", "if (n % 5 == 3) continue;", "if (n % 11 == 3) return n;"][rng.below(3)].into(),
        22 | 23 => format!("if (n % 3 == 0) {{ {} }} else {{ {} }}", on_rest(rest, rng, depth + 1), on_rest(rest, rng, depth + 1)),
        24 | 25 => format!("for (let i{depth} = 0; i{depth} < 3; i{depth}++) {{ n += 1; {} {} }}", on_rest(rest, rng, depth + 1), on_rest(rest, rng, depth + 1)),
        26 => format!("try {{ {} fails(n); {} }} catch {{ {} }}", on_rest(rest, rng, 3), on_rest(rest, rng, 3), on_rest(rest, rng, 3)),
        _ => {
            let name = ["a", "b", "c"][depth];
            format!("{{ let {name} = {rest}§; let more{depth} = 12; while (more{depth} > 0 && {name}.length > 9) {{ more{depth} -= 1; n += 1; {} {name} = {name}.slice({name}.length > 0 ? 1 : 0, {name}.length)§; }} n += sum({name}); }}", on_rest(name, rng, depth + 1))
        }
    }
}

const AROUND_TEXTS: &str = r#"struct Page { text: string, words: string[] }
function fresh(n: i64): string { return n % 2 == 0 ? ` in ${n % 10} ` : `  a text with number ${n} that is too long to be stored in place `; }
function without(text: string, n: i64): ref string { return text.slice(n < text.length ? n : text.length, text.length); }
function longer(a: string, b: string): ref string { return a.length > b.length ? a : b; }
function changed(mut text: string) { text = "changed"; }
function change(mut p: Page, n: i64): i64 { p.text = fresh(n); return n % 7; }
function around(mut p: Page, n: i64): i64 { p.words.push(fresh(n)); return n % 5; }
function both(text: string, n: i64): i64 { return sum(text) + n; }
function each(xs: i64[], visit: (x: i64) => void) { for (const x of xs) visit(x); }
function fails(n: i64) throws { if (n % 4 == 1) throw new Error("no"); }
function sum(text: string): i64 { let sum = text.length; for (let i = 0; i < text.length; i++) sum = (sum * 31 + (text[i] as i64)) % 1000003; return sum; }
"#;

fn check_shorter_texts(seed: u64) {
    let mut rng = Rng(seed);
    let mut source = AROUND_TEXTS.to_string();
    for id in 0..SHORTER {
        let starts = ["text§", "text§", "p.text§", "given[0]§", "fresh(n)", "(n % 2 == 0 ? text : p.text)§", "text.slice(1, text.length)§", "`${text} and ${n}`"];
        let start = starts[rng.below(starts.len())];
        let body: Vec<_> = (0..1 + rng.below(3)).map(|_| on_rest("rest", &mut rng, 0)).collect();
        let body = body.join("\n    ");
        writeln!(source, "function f{id}(mut p: Page, text: string, start: i64): i64 {{\n  let n = start;\n  let given = [fresh(n), fresh(n + 1)];").unwrap();
        writeln!(source, "  let rest = {start};\n  for (let round = 0; round < 6; round++) {{\n    n = (n * 31 + rest.length) % 1009;\n    {body}\n  }}").unwrap();
        writeln!(source, "  return (n + sum(rest) + given.length) % 1000003;\n}}").unwrap();
    }
    for id in 0..SHORTER {
        let call = "f{id}(mut p, fresh(i + 1), i)".replace("{id}", &id.to_string());
        writeln!(source, "for (let i = 0; i < 4; i++) {{ let p: Page = {{ text: fresh(i), words: [] }}; print(`f{id} ${{{call}}} ${{sum(p.text)}}`); }}").unwrap();
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let [file, twin] = ["shorter", "shorter-copies"].map(|kind| dir.join(format!("{kind}-{seed}.amy")));
    std::fs::write(&file, source.replace('§', "")).unwrap();
    std::fs::write(&twin, source.replace('§', ".clone()")).unwrap();
    compare(seed, &file, true);
    let [(ok, borrowed, errors), (_, copied, _)] = [&file, &twin].map(|file| amy(&["run"], file));
    assert!(ok && borrowed.lines().count() == SHORTER * 4, "seed {seed}, program {}:\n{errors}", file.display());
    let differs = borrowed.lines().zip(copied.lines()).find(|(a, b)| a != b);
    assert!(borrowed == copied, "seed {seed}, program {}: a copy each time changes {differs:?}", file.display());
}

#[test]
fn texts_that_get_shorter_are_the_same_as_copies() {
    let first = std::env::var("AMY_FUZZ_SEED").map_or(1, |s| s.parse().unwrap());
    std::thread::scope(|s| {
        for seed in first..first + PROGRAMS {
            s.spawn(move || check_shorter_texts(seed));
        }
    });
}

#[test]
fn optimising_loops_over_rows_changes_nothing() {
    let first = std::env::var("AMY_FUZZ_SEED").map_or(1, |s| s.parse().unwrap());
    std::thread::scope(|s| {
        for seed in first..first + PROGRAMS {
            s.spawn(move || check_rows(seed));
        }
    });
}

#[test]
fn accepted_programs_neither_leak_nor_touch_freed_memory() {
    let first = std::env::var("AMY_FUZZ_SEED").map_or(1, |s| s.parse().unwrap());
    std::thread::scope(|s| {
        for seed in first..first + PROGRAMS {
            s.spawn(move || check(seed, false));
            s.spawn(move || check(seed, true));
        }
    });
}
