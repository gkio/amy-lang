//! Turns typed functions of Amy into operators of TLA+.
//!
//! A TLA+ operator is an expression, so there are no assignments, and nothing can be left early. Every value a variable gets
//! has a name of its own, `stock_1`, `stock_2`. What comes after an `if` or a loop is an operator too, `next_1`, and whoever
//! gets there calls it with the values the variables have by then. `return` just does not call it. A `mut` parameter is an
//! argument whose last value is part of the result.
//!
//! What this does not know, it refuses. It never leaves anything out.
use crate::facts::{array_of, builtin, is_exclusive, item_of_loop, Builtin, Facts};
use crate::value::{field, identifier, item, target, unsupported, LARGEST, NULL};
use amy_ast::{BinOp, UnOp};
use amy_ast::intern::{Map, Set};
use amy_checker::Program;
use amy_common::source::{Diag, Res, Sources, Span};
use amy_hir::{Callee, Function, Intrinsic, E, K, L};
use amy_hir::types::{Ty, BOOL, NEVER, T, VOID};
use std::fmt::Write;
use std::mem::{replace, take};

/// Operators that a specification only has if it uses them.
const HELPERS: [(&str, &str); 5] = [
    ("Wrap", "\\* What is left of a number in an integer type with `size` values from `low` on.\nWrap(n, low, size) == low + ((n - low) % size)"),
    ("Natural", "\\* An unsigned number below 0 wraps around to one that TLC cannot compute with.\nNatural(n) == IF n >= 0 THEN n ELSE Assert(FALSE, \"an unsigned integer went below 0\")"),
    ("Abs", "Abs(n) == IF n < 0 THEN -n ELSE n"),
    ("Quotient", "\\* Amy rounds towards 0, TLA+ rounds down.\nQuotient(a, b) == IF (a < 0) = (b < 0) THEN Abs(a) \\div Abs(b) ELSE -(Abs(a) \\div Abs(b))"),
    ("Remainder", "Remainder(a, b) == IF a < 0 THEN -(Abs(a) % Abs(b)) ELSE a % Abs(b)"),
];

/// Somewhere a program can panic.
pub struct Site {
    pub span: Span,
    pub what: String,
}

#[derive(Clone, PartialEq)]
struct Place {
    root: L,
    /// How to get from the variable to the place, as in `.items[1]`.
    path: String,
}

#[derive(Clone)]
enum Slot {
    /// A name or a number, never more, so that it can be used any number of times.
    Value(String),
    /// Another name for a place.
    Alias(Place),
}

/// Part of an operator that is being written.
#[derive(Default)]
struct Region {
    text: String,
    /// What has to follow in the end, the last one first.
    after: Vec<String>,
    /// Whether the end cannot be reached any more.
    dead: bool,
    /// Whether it calls what comes after a loop, or gives the result of the function. Then it is no value.
    exits: bool,
    /// Whether it gives the result of the function.
    leaves: bool,
}

impl Region {
    fn finish(self) -> String {
        self.after.iter().rev().fold(self.text, |text, after| text + after)
    }
}

struct Loop<'a> {
    /// What each round begins with, if that is an item that is always there.
    item: Option<&'a E>,
    changed: Vec<L>,
    next: String,
    again: String,
    step: &'a E,
}

#[derive(Default)]
struct Frame<'a> {
    function: usize,
    /// Whether this is the operator of an action, see `action`.
    acts: bool,
    /// The names of the parameters.
    params: Vec<String>,
    env: Vec<Option<Slot>>,
    region: Region,
    loops: Vec<Loop<'a>>,
    /// How many names there are so far that start with each word.
    names: Map<String, usize>,
}

pub struct Translator<'a> {
    program: &'a Program,
    sources: &'a Sources,
    facts: &'a Facts,
    /// Names of the whole specification, which nothing inside an operator may have.
    taken: Set<String>,
    operators: Map<usize, String>,
    /// Functions that are being translated, and those that call themselves.
    open: Vec<usize>,
    recursive: Vec<usize>,
    done: Set<usize>,
    pub definitions: Vec<String>,
    pub sites: Vec<Site>,
    helpers: Set<&'static str>,
    tables: Set<usize>,
    /// The last place outside of the standard library that led here.
    user: Span,
    f: Frame<'a>,
}

/// `text`, in brackets if an operator next to it could take a part of it.
fn tight(text: String) -> String {
    let bytes = text.as_bytes();
    let (mut depth, mut i, mut loose) = (0, 0, text.starts_with('-'));
    while i < bytes.len() {
        match (bytes[i], bytes.get(i + 1)) {
            (b'(' | b'[', _) => depth += 1,
            (b')' | b']', _) => depth -= 1,
            (b'<', Some(b'<')) => (depth, i) = (depth + 1, i + 1),
            (b'>', Some(b'>')) => (depth, i) = (depth - 1, i + 1),
            (b' ' | b'\n', _) => loose |= depth == 0,
            _ => {}
        }
        i += 1;
    }
    if loose { format!("({text})") } else { text }
}

/// A name like `name` that is not taken yet, and now is.
pub fn unique(taken: &mut Set<String>, name: &str) -> String {
    let base = identifier(name);
    let mut names = std::iter::once(base.clone()).chain((2..).map(|i| format!("{base}_{i}")));
    let name = names.find(|name| !taken.contains(name)).expect("there are more numbers than names");
    taken.insert(name.clone());
    name
}

pub fn apply(operator: &str, args: &[String]) -> String {
    if args.is_empty() { operator.into() } else { format!("{operator}({})", args.join(", ")) }
}

fn is_atom(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl<'a> Translator<'a> {
    /// `taken` are names that the rest of the specification has.
    pub fn new(program: &'a Program, sources: &'a Sources, facts: &'a Facts, taken: Set<String>) -> Self {
        let mut t = Translator {
            program,
            sources,
            facts,
            taken,
            operators: Map::default(),
            open: Vec::new(),
            recursive: Vec::new(),
            done: Set::default(),
            definitions: Vec::new(),
            sites: Vec::new(),
            helpers: Set::default(),
            tables: Set::default(),
            user: Span::default(),
            f: Frame::default(),
        };
        t.taken.extend(HELPERS.iter().map(|(name, _)| name.to_string()));
        t.taken.extend((0..program.tables.len()).map(|i| format!("table_{i}")));
        for id in &facts.functions {
            let name = t.global(&program.names[*id]);
            t.operators.insert(*id, name);
        }
        t
    }

    /// A name that nothing else has.
    pub fn global(&mut self, name: &str) -> String {
        unique(&mut self.taken, name)
    }

    /// The helpers in use, and the functions that have to be announced because they call themselves.
    pub fn preamble(&self) -> Vec<String> {
        let mut parts: Vec<String> = HELPERS.iter().filter(|(name, _)| self.helpers.contains(name)).map(|(_, text)| text.to_string()).collect();
        parts.extend(self.recursive.iter().map(|id| {
            let blanks = vec!["_".to_string(); self.program.functions[*id].params.len()];
            format!("RECURSIVE {}", apply(&self.operators[id], &blanks))
        }));
        parts
    }

    /// The operator that does what a function does.
    pub fn operator(&mut self, id: usize) -> Res<String> {
        let name = self.operators[&id].clone();
        if self.open.contains(&id) && !self.recursive.contains(&id) {
            self.recursive.push(id);
        }
        if self.done.contains(&id) || self.open.contains(&id) {
            return Ok(name);
        }
        self.open.push(id);
        self.define(id, &name, None)?;
        self.open.pop();
        self.done.insert(id);
        Ok(name)
    }

    /// The operator that does what a function does as an action. It gives a set with the one result, without the value of the
    /// function, or `{}` where nothing has changed. Most calls end there, so TLC should not have to compare anything for that.
    /// The first parameters are these variables of the specification, which it reads by itself.
    pub fn action(&mut self, id: usize, variables: Vec<String>) -> Res<String> {
        let name = self.global(&self.program.names[id]);
        self.define(id, &name, Some(variables))?;
        Ok(name)
    }

    fn define(&mut self, id: usize, name: &str, variables: Option<Vec<String>>) -> Res<()> {
        let function = &self.program.functions[id];
        let acts = variables.is_some();
        let mut params = variables.unwrap_or_default();
        let given = params.len();
        let outer = replace(&mut self.f, Frame { function: id, acts, env: vec![None; function.locals.len()], ..Frame::default() });
        for (i, l) in function.params.iter().enumerate() {
            let local = &function.locals[*l];
            self.require(local.ty, local.span)?;
            if i >= given {
                params.push(self.fresh(local.name.text()));
            }
            self.f.env[*l] = Some(Slot::Value(params[i].clone()));
        }
        self.f.params = params.clone();
        if function.fails {
            return Err(self.refuse(function.code.first_span().unwrap_or_default(), "`throw`"));
        }
        self.require(function.ret, function.code.first_span().unwrap_or_default())?;
        self.last(&function.code)?;
        let body = replace(&mut self.f, outer).region.finish();
        let place = function.code.first_span().map_or(String::new(), |span| format!("\\* {}\n", self.sources.position(span)));
        self.definitions.push(format!("{place}{} ==\n{}", apply(name, &params[given..]), indent(&body)));
        Ok(())
    }

    /// Whether the result of a function has several parts, and what they are: 0 or where it panicked, if it can do that,
    /// its value, and what its `mut` parameters became.
    pub fn result(&self, id: usize) -> (bool, bool, Vec<usize>) {
        let writes = self.facts.writes(id);
        let written = (0..writes.len()).filter(|i| writes[*i]).collect();
        (self.facts.panics(id), !matches!(self.program.functions[id].ret, VOID | NEVER), written)
    }

    // ---- writing ----

    fn refuse(&self, span: Span, what: &str) -> Diag {
        let own = span != Span::default() && !self.sources.is_standard(span);
        let through = if own { "" } else { ", which this uses" };
        Diag::new(if own { span } else { self.user }, format!("a model cannot have {what}{through}"))
    }

    fn require(&self, ty: Ty, span: Span) -> Res<()> {
        unsupported(self.program, ty).map_or(Ok(()), |what| Err(self.refuse(span, what)))
    }

    fn fresh(&mut self, name: &str) -> String {
        let base = match name {
            "(hidden)" => "t".into(),
            _ => identifier(name),
        };
        let count = self.f.names.entry(base.clone()).or_default();
        loop {
            *count += 1;
            let name = format!("{base}_{count}");
            if !self.taken.contains(&name) {
                return name;
            }
        }
    }

    fn write(&mut self, text: &str) {
        self.f.region.text.push_str(text);
    }

    /// Gives `value` a name, unless it is one.
    fn bind(&mut self, name: &str, value: String) -> String {
        if is_atom(&value) {
            return value;
        }
        let name = self.fresh(name);
        self.write(&format!("LET {name} == {value} IN\n"));
        name
    }

    fn name_of(&self, l: L) -> &'static str {
        self.program.functions[self.f.function].locals[l].name.text()
    }

    /// The function ends here, with this value.
    fn leave(&mut self, value: Option<String>) {
        let (panics, valued, written) = self.result(self.f.function);
        let params = &self.program.functions[self.f.function].params;
        let valued = valued && !self.f.acts;
        if self.f.acts && written.iter().all(|i| self.current(params[*i]) == self.f.params[*i]) {
            return self.end("{}", true);
        }
        let mut parts = Vec::from_iter(panics.then(|| "0".to_string()));
        parts.extend(value.filter(|_| valued));
        parts.extend(written.iter().map(|i| self.current(params[*i])));
        let result = match parts.len() {
            0 => "TRUE".into(),
            1 if !panics => parts.remove(0),
            _ => format!("<<{}>>", parts.join(", ")),
        };
        self.end(&self.answer(&result), true);
    }

    /// A result of the function.
    fn answer(&self, result: &str) -> String {
        if self.f.acts { format!("{{{result}}}") } else { result.into() }
    }

    /// Ends the region with the result of the function, or by calling what comes next.
    fn end(&mut self, text: &str, leaves: bool) {
        self.write(text);
        let region = &mut self.f.region;
        (region.dead, region.exits) = (true, true);
        region.leaves |= leaves;
    }

    /// The function panics here if `bad` holds.
    fn guard(&mut self, bad: &str, span: Span, what: &str) {
        let site = self.site(span, what);
        self.write(&format!("IF {bad} THEN {}\nELSE ", self.answer(&format!("<<{site}>>"))));
        (self.f.region.exits, self.f.region.leaves) = (true, true);
    }

    /// The number of a place where a program can panic.
    fn site(&mut self, span: Span, what: &str) -> usize {
        let own = span != Span::default() && !self.sources.is_standard(span);
        let span = if own { span } else { self.user };
        if let Some(i) = self.sites.iter().position(|site| site.span == span && site.what == what) {
            return i + 1;
        }
        self.sites.push(Site { span, what: what.into() });
        self.sites.len()
    }

    // ---- variables ----

    fn current(&self, l: L) -> String {
        match self.f.env[l].as_ref().expect("the checker knows that it has a value") {
            Slot::Value(value) => value.clone(),
            Slot::Alias(place) => self.read(place),
        }
    }

    fn read(&self, place: &Place) -> String {
        self.current(place.root) + &place.path
    }

    fn store(&mut self, place: &Place, value: String) {
        let whole = if place.path.is_empty() { value } else { format!("[{} EXCEPT !{} = {value}]", self.current(place.root), place.path) };
        let value = self.bind(self.name_of(place.root), whole);
        self.f.env[place.root] = Some(Slot::Value(value));
    }

    fn place(&mut self, e: &'a E) -> Res<Place> {
        match &e.k {
            K::Local(l) => Ok(match &self.f.env[*l] {
                Some(Slot::Alias(place)) => place.clone(),
                _ => Place { root: *l, path: String::new() },
            }),
            K::Field(base, i) if item(self.program, base.ty).is_none() => {
                let mut place = self.place(base)?;
                write!(place.path, ".{}", field(self.program, base.ty, *i)).unwrap();
                Ok(place)
            }
            K::Index(base, i) => {
                let mut place = self.place(base)?;
                let i = self.value(i)?;
                let i = self.bind("i", i);
                let items = self.read(&place);
                self.check_index(&items, &i, e.span);
                write!(place.path, "[{}]", one_more(&i)).unwrap();
                Ok(place)
            }
            K::Member(base, _) | K::Deref(base) | K::Borrow(base, _) => self.place(base),
            K::Seq(code, base) => {
                self.all(code)?;
                self.place(base)
            }
            K::Closure(_) | K::Keep(..) | K::Code(..) => Err(self.refuse(e.span, "a function that is passed or kept")),
            _ => Err(self.refuse(e.span, "a change of something without a name")),
        }
    }

    fn check_index(&mut self, items: &str, i: &str, span: Span) {
        self.guard(&format!("{i} < 0 \\/ {i} >= Len({items})"), span, "index out of bounds");
    }

    /// The variables from before `parts` that they change.
    fn changed_in(&self, parts: &[&E]) -> Vec<L> {
        let mut names = Map::default();
        for (l, slot) in self.f.env.iter().enumerate() {
            if let Some(Slot::Alias(place)) = slot {
                names.insert(l, place.root);
            }
        }
        let mut found = Vec::new();
        for part in parts {
            self.facts.changed(part, &mut names, &mut |l| found.push(l));
        }
        found.sort_unstable();
        found.dedup();
        found.retain(|l| matches!(self.f.env[*l], Some(Slot::Value(_))));
        found
    }

    fn all_current(&self, locals: &[L]) -> Vec<String> {
        locals.iter().map(|l| self.current(*l)).collect()
    }

    /// Gives each of these variables a new name, and returns the names.
    fn rename(&mut self, locals: &[L]) -> Vec<String> {
        let names: Vec<String> = locals.iter().map(|l| self.fresh(self.name_of(*l))).collect();
        for (l, name) in locals.iter().zip(&names) {
            self.f.env[*l] = Some(Slot::Value(name.clone()));
        }
        names
    }

    // ---- code ----

    fn all(&mut self, code: &'a [E]) -> Res<()> {
        code.iter().try_for_each(|e| self.value(e).map(drop))
    }

    /// Writes what `e` does, and that the function ends after it. Both ways of an `if` end on their own then.
    fn last(&mut self, e: &'a E) -> Res<()> {
        match &e.k {
            K::Block(code) if !code.is_empty() => {
                let (last, before) = code.split_last().expect("it is not empty");
                self.all(before)?;
                if self.f.region.dead { Ok(()) } else { self.last(last) }
            }
            K::If(cond, then, other) if e.ty == VOID => {
                let cond = self.value(cond)?;
                if self.f.region.dead {
                    return Ok(());
                }
                let before = self.f.env.clone();
                let outer = take(&mut self.f.region);
                self.last(then)?;
                let then = take(&mut self.f.region);
                self.f.env = before;
                self.last(other)?;
                let other = replace(&mut self.f.region, outer);
                self.end(&format!("IF {cond} THEN {}\nELSE {}", inner(then), other.finish()), true);
                Ok(())
            }
            _ => {
                self.value(e)?;
                if !self.f.region.dead {
                    self.leave(None);
                }
                Ok(())
            }
        }
    }

    /// Writes what `e` does, and returns what it is: an expression that can be used once. It is empty if there is none.
    fn value(&mut self, e: &'a E) -> Res<String> {
        if self.f.region.dead {
            return Ok(String::new());
        }
        let nothing = String::new;
        Ok(match &e.k {
            K::Int(n) if n.abs() <= LARGEST => if *n < 0 { format!("({n})") } else { n.to_string() },
            K::Int(n) => return Err(self.refuse(e.span, &format!("the number {n}: TLC computes with 32 bits"))),
            K::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
            K::Void => nothing(),
            K::Null => NULL.into(),
            K::Float(_) => return Err(self.refuse(e.span, "a number with a fraction")),
            K::Str(_) => return Err(self.refuse(e.span, "text")),
            K::Bytes(_) => return Err(self.refuse(e.span, "the contents of a file")),
            K::Local(l) => self.current(*l),
            K::Field(base, i) => {
                let is_array = item(self.program, base.ty).is_some();
                self.require(base.ty, e.span)?;
                let base_value = self.value(base)?;
                match (is_array, i) {
                    (true, 1) => format!("Len({base_value})"),
                    (true, _) => return Err(self.refuse(e.span, "the memory of an array")),
                    (false, _) => format!("{}.{}", tight(base_value), field(self.program, base.ty, *i)),
                }
            }
            K::Index(base, i) => {
                let base = array_of(self.program, base);
                self.require(base.ty, e.span)?;
                let items = self.value(base)?;
                let items = if items.contains([' ', '(']) { self.bind("items", items) } else { items };
                let i = self.value(i)?;
                let i = self.bind("i", i);
                if !self.f.loops.last().and_then(|l| l.item).is_some_and(|item| std::ptr::eq(item, e)) {
                    self.check_index(&items, &i, e.span);
                }
                format!("{items}[{}]", one_more(&i))
            }
            K::Member(base, _) | K::IsMember(base, _) if self.program.types.nullable(base.ty).is_none() => {
                return Err(self.refuse(e.span, "a value of one of several types"));
            }
            K::Member(base, _) | K::Deref(base) => self.value(base)?,
            K::Borrow(base, false) => self.value(base)?,
            K::Borrow(_, true) => return Err(self.refuse(e.span, "a place that is passed on to be changed later")),
            K::IsMember(base, _) => format!("{} # {NULL}", tight(self.value(base)?)),
            K::Choice(_, value) => {
                self.require(e.ty, e.span)?;
                self.value(value)?
            }
            K::Un(op, a) => {
                let value = tight(self.value(a)?);
                match op {
                    UnOp::Not => format!("~{value}"),
                    UnOp::Neg => {
                        self.require(e.ty, e.span)?;
                        self.wrapped(format!("-{value}"), e.ty, true)
                    }
                    UnOp::BitNot => return Err(self.refuse(e.span, "an operation on single bits")),
                }
            }
            K::Bin(op, a, b) => {
                self.require(a.ty, a.span)?;
                let (x, y) = (self.value(a)?, self.value(b)?);
                self.binary(*op, x, y, b, e)?
            }
            K::Cast(a) => {
                self.require(a.ty, e.span)?;
                self.require(e.ty, e.span)?;
                let value = self.value(a)?;
                self.cast(value, a.ty, e)?
            }
            K::Struct(fields) => {
                self.require(e.ty, e.span)?;
                let mut parts = Vec::new();
                for (i, value) in fields {
                    parts.push((*i, format!("{} |-> {}", field(self.program, e.ty, *i), self.value(value)?)));
                }
                parts.sort_by_key(|(i, _)| *i);
                format!("[{}]", parts.into_iter().map(|(_, part)| part).collect::<Vec<_>>().join(", "))
            }
            K::Items(items) => {
                let items: Vec<String> = items.iter().map(|item| self.value(item)).collect::<Res<_>>()?;
                format!("<<{}>>", items.join(", "))
            }
            K::Table(i) => self.table(*i)?,
            K::Constant(_) => unreachable!("the checker replaces it"),
            K::Assign(place, value) | K::Replace(place, value) => {
                let place = self.place(place)?;
                let value = self.value(value)?;
                if !self.f.region.dead {
                    self.store(&place, value);
                }
                nothing()
            }
            K::OpAssign(op, target, by) => {
                self.require(target.ty, e.span)?;
                let place = self.place(target)?;
                let (x, y) = (self.read(&place), self.value(by)?);
                if !self.f.region.dead {
                    let whole = E { k: K::Void, ty: target.ty, span: e.span };
                    let value = self.binary(*op, x, y, by, &whole)?;
                    self.store(&place, value);
                }
                nothing()
            }
            K::Let(l, init) => {
                let local = &self.program.functions[self.f.function].locals[*l];
                self.require(local.ty, local.span)?;
                let slot = match init {
                    Some(init) if is_exclusive(init) => Slot::Alias(self.place(init)?),
                    Some(init) => {
                        let value = self.value(init)?;
                        if self.f.region.dead {
                            return Ok(nothing());
                        }
                        Slot::Value(self.bind(local.name.text(), value))
                    }
                    None => return Err(self.refuse(local.span, "a variable without a value")),
                };
                self.f.env[*l] = Some(slot);
                nothing()
            }
            K::If(cond, then, other) => {
                let cond = self.value(cond)?;
                if self.f.region.dead { nothing() } else { self.branch(cond, then, other)? }
            }
            K::Loop { cond, step, body } => {
                self.repeat(cond, step, body, e.ty == NEVER)?;
                nothing()
            }
            K::Block(code) => {
                self.all(code)?;
                nothing()
            }
            K::Seq(code, value) => {
                self.all(code)?;
                self.value(value)?
            }
            K::Return(value) => {
                let value = value.as_ref().map(|value| self.value(value)).transpose()?;
                if !self.f.region.dead {
                    self.leave(value);
                }
                nothing()
            }
            K::Again => unreachable!("`amy tla` gets the program without this"),
            K::Break(1..) | K::Continue(1..) => return Err(self.refuse(e.span, "`break` or `continue` with the label of a loop further out")),
            K::Break(_) => {
                let Loop { next, changed, .. } = self.f.loops.last().expect("the checker found the loop");
                let call = apply(next, &self.all_current(changed));
                self.end(&call, false);
                nothing()
            }
            K::Continue(_) => {
                self.next_round()?;
                nothing()
            }
            // Nothing in a model does anything when it goes away.
            K::Drop(_) | K::Free(_) => nothing(),
            K::Call(Callee::Fn(id), args) => self.call(*id, args, e)?,
            K::Call(Callee::Extern(id), _) => return Err(self.refuse(e.span, &format!("the function `{}` of C", self.program.externs[*id].name))),
            K::Call(..) | K::Closure(_) | K::Keep(..) | K::Code(..) | K::ForC(..) => return Err(self.refuse(e.span, "a function that is passed or kept")),
            K::Throw(_) | K::Check(..) | K::Catch(..) => return Err(self.refuse(e.span, "`throw` or `try`")),
            K::Intrinsic(Intrinsic::NoInline, ..) => nothing(),
            K::Intrinsic(..) | K::IsNull(_) | K::View(..) => return Err(self.refuse(e.span, "`unsafe` code")),
        })
    }

    fn table(&mut self, i: usize) -> Res<String> {
        let name = format!("table_{i}");
        if self.tables.insert(i) {
            let outer = take(&mut self.f);
            let table = &self.program.tables[i];
            self.require(table.ty, table.span)?;
            let value = self.value(table)?;
            self.f = outer;
            self.definitions.push(format!("\\* {}\n{name} == {value}", self.sources.position(table.span)));
        }
        Ok(name)
    }

    fn helper(&mut self, name: &'static str) -> &'static str {
        if matches!(name, "Quotient" | "Remainder") {
            self.helpers.insert("Abs");
        }
        self.helpers.insert(name);
        name
    }

    /// What is left of a number in type `ty`. TLC notices by itself when a number leaves its 32 bits.
    fn wrapped(&mut self, value: String, ty: Ty, can_be_negative: bool) -> String {
        match *self.program.types.kind(ty) {
            T::Int { bits: 8 | 16, .. } => {
                let (low, high) = self.program.types.int_range(ty);
                format!("{}({value}, {low}, {})", self.helper("Wrap"), high - low + 1)
            }
            T::Int { signed: false, .. } if can_be_negative => format!("{}({value})", self.helper("Natural")),
            _ => value,
        }
    }

    fn binary(&mut self, op: BinOp, x: String, y: String, divisor: &E, e: &E) -> Res<String> {
        let sign = match op {
            BinOp::Eq => "=",
            BinOp::Ne => "#",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::And if e.ty == BOOL => "/\\",
            BinOp::Or if e.ty == BOOL => "\\/",
            BinOp::Xor if e.ty == BOOL => "#",
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                let sign = match op {
                    BinOp::Add => "+",
                    BinOp::Sub => "-",
                    _ => "*",
                };
                let value = format!("{} {sign} {}", tight(x), tight(y));
                return Ok(self.wrapped(value, e.ty, op == BinOp::Sub));
            }
            BinOp::Div | BinOp::Rem => {
                let mut y = y;
                if !matches!(divisor.k, K::Int(n) if n != 0) {
                    y = self.bind("by", y);
                    self.guard(&format!("{y} = 0"), e.span, "division by zero");
                }
                let name = self.helper(if op == BinOp::Div { "Quotient" } else { "Remainder" });
                return Ok(self.wrapped(format!("{name}({x}, {y})"), e.ty, false));
            }
            BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Shl | BinOp::Shr => return Err(self.refuse(e.span, "an operation on single bits")),
        };
        Ok(format!("{} {sign} {}", tight(x), tight(y)))
    }

    fn cast(&mut self, value: String, from: Ty, e: &E) -> Res<String> {
        let types = &self.program.types;
        match (types.kind(from), types.kind(e.ty)) {
            _ if from == e.ty => Ok(value),
            (T::Bool, T::Int { .. }) => Ok(format!("(IF {value} THEN 1 ELSE 0)")),
            (T::Int { .. } | T::Enum(_), T::Int { .. }) => {
                let ((low, high), (least, most)) = (types.int_range(from), types.int_range(e.ty));
                Ok(if least <= low && high <= most { value } else { self.wrapped(value, e.ty, low < 0) })
            }
            _ => Err(self.refuse(e.span, "this conversion")),
        }
    }

    /// `if` and `?:`.
    fn branch(&mut self, cond: String, then: &'a E, other: &'a E) -> Res<String> {
        let before = self.f.env.clone();
        let outer = take(&mut self.f.region);
        let a = self.value(then)?;
        let (mut ra, ea) = (take(&mut self.f.region), replace(&mut self.f.env, before.clone()));
        let b = self.value(other)?;
        let (mut rb, eb) = (replace(&mut self.f.region, outer), replace(&mut self.f.env, before));
        match (ra.dead, rb.dead) {
            (true, true) => {
                self.f.region.leaves |= ra.leaves | rb.leaves;
                self.end(&format!("IF {cond} THEN {}\nELSE {}", inner(ra), rb.finish()), false);
                return Ok(String::new());
            }
            (true, false) => {
                self.f.region.leaves |= ra.leaves;
                self.write(&format!("IF {cond} THEN {}\nELSE ", inner(ra)));
                self.go_on(rb, eb);
                return Ok(b);
            }
            (false, true) => {
                self.f.region.leaves |= rb.leaves;
                self.write(&format!("IF ~{} THEN {}\nELSE ", tight(cond), inner(rb)));
                self.go_on(ra, ea);
                return Ok(a);
            }
            (false, false) => {}
        }
        // Both go on, so what differs is decided here.
        let mut differs = Vec::new();
        for l in 0..self.f.env.len() {
            if let (Some(Slot::Value(_)), Some(Slot::Value(x)), Some(Slot::Value(y))) = (&self.f.env[l], &ea[l], &eb[l]) {
                if x == y {
                    self.f.env[l] = Some(Slot::Value(x.clone()));
                } else {
                    differs.push((l, x.clone(), y.clone()));
                }
            }
        }
        let valued = a != b;
        let exits = ra.exits || rb.exits;
        if ra.text.is_empty() && rb.text.is_empty() {
            let cond = if differs.len() + usize::from(valued) > 1 { self.bind("test", cond) } else { cond };
            for (l, x, y) in differs {
                let value = self.bind(self.name_of(l), format!("IF {cond} THEN {x} ELSE {y}"));
                self.f.env[l] = Some(Slot::Value(value));
            }
            return Ok(match (valued, &*a, &*b) {
                (false, ..) => a,
                (_, _, "FALSE") => format!("{} /\\ {}", tight(cond), tight(a)),
                (_, "TRUE", _) => format!("{} \\/ {}", tight(cond), tight(b)),
                _ => format!("(IF {cond} THEN {a} ELSE {b})"),
            });
        }
        if !exits && !valued && differs.is_empty() {
            return Ok(a);
        }
        if !exits && differs.len() + usize::from(valued) == 1 {
            let (l, x, y) = differs.pop().map_or((None, a.clone(), b), |(l, x, y)| (Some(l), x, y));
            ra.text += &x;
            rb.text += &y;
            let value = self.bind(l.map_or("value", |l| self.name_of(l)), format!("IF {cond} THEN {}\nELSE {}", inner(ra), inner(rb)));
            let Some(l) = l else { return Ok(value) };
            self.f.env[l] = Some(Slot::Value(value));
            return Ok(a);
        }
        let next = self.fresh("next");
        let locals: Vec<L> = differs.iter().map(|(l, ..)| *l).collect();
        let mut params = self.rename(&locals);
        let (mut xs, mut ys): (Vec<_>, Vec<_>) = differs.into_iter().map(|(_, x, y)| (x, y)).unzip();
        let value = if valued {
            let name = self.fresh("value");
            params.push(name.clone());
            xs.push(a);
            ys.push(b);
            name
        } else {
            a
        };
        ra.text += &apply(&next, &xs);
        rb.text += &apply(&next, &ys);
        self.write(&format!("LET {} ==\n", apply(&next, &params)));
        let region = &mut self.f.region;
        region.exits |= exits;
        region.leaves |= ra.leaves | rb.leaves;
        region.after.push(format!("\nIN IF {cond} THEN {}\nELSE {}", inner(ra), rb.finish()));
        Ok(value)
    }

    /// Goes on with the one branch that can be finished.
    fn go_on(&mut self, branch: Region, env: Vec<Option<Slot>>) {
        let region = &mut self.f.region;
        region.text += &branch.text;
        region.after.extend(branch.after);
        region.exits = true;
        region.leaves |= branch.leaves;
        self.f.env = env;
    }

    fn repeat(&mut self, cond: &'a E, step: &'a E, body: &'a E, endless: bool) -> Res<()> {
        let changed = self.changed_in(&[cond, step, body]);
        let (next, again) = (self.fresh("next"), self.fresh("again"));
        let start = apply(&again, &self.all_current(&changed));
        let before = self.f.env.clone();
        let outer = take(&mut self.f.region);
        let params = self.rename(&changed);
        let item = item_of_loop(&self.program.functions[self.f.function], cond, body);
        self.f.loops.push(Loop { item, changed: changed.clone(), next: next.clone(), again: again.clone(), step });
        let test = self.value(cond)?;
        if !self.f.region.dead && test != "TRUE" {
            let done = apply(&next, &self.all_current(&changed));
            self.write(&format!("IF ~{} THEN {done}\nELSE ", tight(test)));
        }
        self.value(body)?;
        if !self.f.region.dead {
            self.next_round()?;
        }
        self.f.loops.pop();
        let round = replace(&mut self.f.region, outer);
        self.f.env = before;
        let leaves = round.leaves;
        let blanks = vec!["_".to_string(); changed.len()];
        let looped = format!("LET RECURSIVE {}\n{} ==\n{}\nIN {start}", apply(&again, &blanks), apply(&again, &params), indent(&round.finish()));
        if endless {
            self.end(&looped, leaves);
            return Ok(());
        }
        let params = self.rename(&changed);
        self.write(&format!("LET {} ==\n", apply(&next, &params)));
        let region = &mut self.f.region;
        region.after.push(format!("\nIN {looped}"));
        region.exits |= leaves;
        region.leaves |= leaves;
        Ok(())
    }

    /// Ends a round of the innermost loop.
    fn next_round(&mut self) -> Res<()> {
        let step = self.f.loops.last().expect("the checker found the loop").step;
        self.value(step)?;
        if !self.f.region.dead {
            let Loop { again, changed, .. } = self.f.loops.last().expect("it is still there");
            let call = apply(again, &self.all_current(changed));
            self.end(&call, false);
        }
        Ok(())
    }

    fn call(&mut self, id: usize, args: &'a [E], e: &'a E) -> Res<String> {
        if id == self.program.panic {
            let said = args.first().and_then(text_of).unwrap_or("panic");
            let site = self.site(e.span, said);
            self.end(&self.answer(&format!("<<{site}>>")), true);
            return Ok(String::new());
        }
        if let Some(kind) = builtin(self.program, self.sources, id) {
            return self.builtin(kind, args);
        }
        let function: &'a Function = &self.program.functions[id];
        // The value of what a function changes is looked up last. Nothing can change it before the call.
        let mut passed = Vec::new();
        for (arg, l) in args.iter().zip(&function.params) {
            passed.push(match self.program.types.kind(function.locals[*l].ty) {
                T::Mut(_) => Err(self.place(arg)?),
                _ => Ok(self.value(arg)?),
            });
        }
        if self.f.region.dead {
            return Ok(String::new());
        }
        let own = e.span != Span::default() && !self.sources.is_standard(e.span);
        let user = if own { replace(&mut self.user, e.span) } else { self.user };
        let name = self.operator(id)?;
        self.user = user;
        let values: Vec<String> = passed.iter().map(|arg| arg.as_ref().map_or_else(|place| self.read(place), String::clone)).collect();
        let call = apply(&name, &values);
        let (panics, valued, written) = self.result(id);
        let written = written.into_iter().map(|i| passed[i].as_ref().expect_err("only what is `mut` can change").clone()).collect::<Vec<_>>();
        if !panics && !valued && written.is_empty() {
            return Ok(String::new());
        }
        if !panics && !valued && written.len() == 1 {
            self.store(&written[0], call);
            return Ok(String::new());
        }
        if !panics && written.is_empty() {
            return Ok(call);
        }
        let result = self.bind("result", call);
        let mut parts = 1..;
        if panics {
            let ended = parts.next().expect("they do not end");
            if function.ret == NEVER {
                self.end(&self.answer(&result), true);
                return Ok(String::new());
            }
            self.write(&format!("IF {result}[{ended}] # 0 THEN {}\nELSE ", self.answer(&result)));
            (self.f.region.exits, self.f.region.leaves) = (true, true);
        }
        let mut part = || format!("{result}[{}]", parts.next().expect("they do not end"));
        let value = if valued { part() } else { String::new() };
        let news: Vec<String> = written.iter().map(|_| part()).collect();
        for (place, new) in written.iter().zip(news) {
            self.store(place, new);
        }
        Ok(value)
    }

    fn builtin(&mut self, kind: Builtin, args: &'a [E]) -> Res<String> {
        if kind == Builtin::Block {
            return args.get(2).map_or(Ok("0".into()), |from| self.value(from));
        }
        if let Builtin::Empty | Builtin::Reserve = kind {
            let rest = if kind == Builtin::Reserve { &args[1..] } else { args };
            for arg in rest {
                self.value(arg)?;
            }
            return Ok(if kind == Builtin::Empty { "<<>>".into() } else { String::new() });
        }
        self.require(target(self.program, args[0].ty), args[0].span)?;
        let place = self.place(&args[0])?;
        let added = args.get(1).map(|arg| self.value(arg)).transpose()?;
        if self.f.region.dead {
            return Ok(String::new());
        }
        let items = self.read(&place);
        match (kind, added) {
            (Builtin::Push, Some(added)) => self.store(&place, format!("Append({items}, {added})")),
            (Builtin::Pop, _) => {
                let items = self.bind("items", items);
                let last = self.bind("last", format!("IF Len({items}) = 0 THEN {NULL} ELSE {items}[Len({items})]"));
                self.store(&place, format!("IF Len({items}) = 0 THEN {items} ELSE SubSeq({items}, 1, Len({items}) - 1)"));
                return Ok(last);
            }
            _ => self.store(&place, "<<>>".into()),
        }
        Ok(String::new())
    }
}

/// A region as part of an `IF`, in brackets, since `LET` and `IF` take everything after them.
fn inner(region: Region) -> String {
    let text = region.finish();
    if text.starts_with("LET") || text.starts_with("IF") { format!("(\n{})", indent(&text)) } else { text }
}

pub fn indent(text: &str) -> String {
    text.lines().map(|line| format!("  {line}")).collect::<Vec<_>>().join("\n")
}

/// The position in a sequence, which counts from 1.
fn one_more(i: &str) -> String {
    i.parse().map_or_else(|_| format!("{i} + 1"), |i: i64| (i + 1).to_string())
}

/// The text that is written here, if it is known.
pub fn text_of(e: &E) -> Option<&'static str> {
    match &e.k {
        K::Str(text) => Some(text.text()),
        K::Borrow(e, _) | K::Deref(e) => text_of(e),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brackets_where_they_matter() {
        for (text, expected) in [("a", "a"), ("a + b", "(a + b)"), ("f(a, b)", "f(a, b)"), ("<<a, b>>", "<<a, b>>"), ("(a + b) * c", "((a + b) * c)"), ("-a", "(-a)"), ("x[i + 1]", "x[i + 1]")] {
            assert_eq!(tight(text.into()), expected);
        }
    }
}
