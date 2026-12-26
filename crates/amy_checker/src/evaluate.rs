//! Runs functions while compiling, to make the table for `const table = squares()`.
//!
//! This walks through the same tree that code is generated from, after the ownership check. A value is a tree of numbers here,
//! not bytes, and a pointer names a place in one, so the worst that wrong code can do is to end in an error. What is not Amy,
//! such as files, the clock and C, does not run. Numbers are computed like those in constants, for the system that the program
//! is built for.
use super::constant::Number;
use super::{node, Checker, Decl, Owner, State};
use amy_hir::{Callee, Function, Intrinsic, E, K, L};
use amy_ast::intern::{Map, Name};
use amy_common::source::{Diag, Span};
use amy_hir::types::{Ty, ARRAY, STRING, T};
use std::rc::Rc;

/// As in Zig, there is a limit, since nobody can tell whether a function ends. These are nodes of the tree, so that the longest
/// wait is the same for all functions: about a second.
const MOST_STEPS: usize = 10_000_000;
/// How far the tree goes down, with that of every function and constant that waits for another. The stack has to hold this.
const DEEPEST: usize = 6_000;
const MOST_ITEMS: usize = 1 << 22;

#[derive(Clone)]
enum V {
    /// Moved away, or never there.
    Gone,
    Void,
    Null,
    Number(Number),
    /// Only read and passed on. Whoever looks inside gets its bytes from `Machine::texts`.
    Text(Name),
    Place(Place),
    /// A struct, a closure, or an array of a fixed length. An array has its three fields.
    Fields(Vec<V>),
    Choice(usize, Box<V>),
}

impl V {
    fn parts(&self) -> usize {
        match self {
            V::Fields(parts) => parts.iter().map(V::parts).sum(),
            V::Choice(_, inside) => inside.parts(),
            _ => 1,
        }
    }
}

/// A piece of memory, the value in it, and the way to a part of that. Most places are whole values, which takes no allocation.
#[derive(Clone)]
struct Place {
    memory: usize,
    value: usize,
    path: Vec<usize>,
}

impl Place {
    fn new(memory: usize, value: usize) -> Place {
        Place { memory, value, path: Vec::new() }
    }

    fn part(mut self, i: usize) -> Place {
        self.path.push(i);
        self
    }

    /// The place `n` items further on.
    fn ahead(mut self, n: i128) -> Place {
        let last = self.path.last_mut().unwrap_or(&mut self.value);
        *last = (*last as i128 + n).try_into().unwrap_or(usize::MAX);
        self
    }
}

/// Why a value never arrives.
enum Exit {
    /// How many loops further out the one is that this is about.
    Break(usize),
    Continue(usize),
    Return(V),
    /// With a mistake, or without one if that is reported already.
    Stop(Option<Diag>),
}

type Run<R> = Result<R, Exit>;

impl From<Diag> for Exit {
    fn from(d: Diag) -> Exit {
        Exit::Stop(Some(d))
    }
}

fn stop<R>(span: Span, msg: impl Into<String>) -> Run<R> {
    Err(Exit::Stop(Some(Diag::new(span, msg))))
}

/// The end of the message for everything that is not done here. If it is about something in the library, the name of what the
/// program calls there comes before it.
const LATER: &str = "only runs with the program";
const MEMORY: &str = "code that works on memory directly";
const KEPT: &str = "a function that is kept";
const TEXTS: &str = "texts can only be read and passed on while compiling";

fn later<R>(span: Span, what: &str) -> Run<R> {
    stop(span, format!("{what} {LATER}"))
}

/// What a function is, and what it does if it is not simply run.
#[derive(Clone)]
enum Code {
    Amy(Rc<Function>),
    Library(&'static str),
}

/// These work on bytes, or never come back. So do `new` of an error and `clone` of a text.
const LIBRARY: [&str; 5] = ["grow", "panic", "freeBox", "sameText", "compareText"];

#[derive(Default)]
struct Machine {
    memory: Vec<Option<Vec<V>>>,
    /// The one with the variables of the function that runs.
    frame: usize,
    steps: usize,
    items: usize,
    code: Map<usize, Code>,
    tables: Map<usize, usize>,
    /// Where the bytes of a text are, once something read them. Nothing can change them.
    texts: Map<Name, usize>,
    /// The memory of all of them.
    fixed: Map<usize, ()>,
}

impl Machine {
    fn allocate(&mut self, values: Vec<V>) -> usize {
        self.memory.push(Some(values));
        self.memory.len() - 1
    }

    fn at(&mut self, place: &Place) -> Option<&mut V> {
        let mut v = self.memory[place.memory].as_mut()?.get_mut(place.value)?;
        for i in &place.path {
            v = match v {
                V::Fields(fields) => fields.get_mut(*i)?,
                V::Choice(_, inside) => inside,
                _ => return None,
            };
        }
        Some(v)
    }

    /// What is in a place now.
    fn read(&mut self, place: &Place, span: Span) -> Run<V> {
        if self.at(place).is_some() {
            return Ok(self.at(place).expect("just looked").clone());
        }
        for (i, _) in place.path.iter().enumerate() {
            let (whole, inside) = place.path.split_at(i);
            if let (Some(V::Text(text)), [_, inside @ ..]) = (self.at(&Place { path: whole.to_vec(), ..*place }), inside) {
                let text = *text;
                let bytes = V::Fields(vec![self.bytes(text, span)?]);
                let bytes = Place::new(self.allocate(vec![bytes]), 0).part(0);
                return self.read(&inside.iter().fold(bytes, |place, i| place.part(*i)), span);
            }
        }
        later(span, MEMORY)
    }

    /// The array with the bytes of a text.
    fn bytes(&mut self, text: Name, span: Span) -> Run<V> {
        let length = text.text().len();
        let memory = match self.texts.get(&text) {
            Some(memory) => *memory,
            None => {
                self.need(length, span)?;
                let memory = self.allocate(text.text().bytes().map(|byte| V::Number(Number::Int(byte.into()))).collect());
                self.texts.insert(text, memory);
                self.fixed.insert(memory, ());
                memory
            }
        };
        Ok(V::Fields(vec![V::Place(Place::new(memory, 0)), V::Number(Number::Int(length as i128)), V::Number(Number::Int(0))]))
    }

    /// The same place to change what is in it.
    fn slot(&mut self, place: &Place, span: Span) -> Run<&mut V> {
        if self.fixed.contains_key(&place.memory) {
            return stop(span, TEXTS);
        }
        if self.at(place).is_none() {
            let of_text = place.path.split_last().is_some_and(|(_, path)| matches!(self.at(&Place { path: path.to_vec(), ..*place }), Some(V::Text(_))));
            return if of_text { stop(span, TEXTS) } else { later(span, MEMORY) };
        }
        Ok(self.at(place).expect("just looked"))
    }

    fn local(&self, l: L) -> Place {
        Place::new(self.frame, l)
    }

    fn need(&mut self, items: usize, span: Span) -> Run<()> {
        self.items = self.items.saturating_add(items);
        if self.items > MOST_ITEMS {
            return stop(span, format!("this needs room for more than {MOST_ITEMS} items"));
        }
        Ok(())
    }
}

impl Checker<'_> {
    /// What `function` returns, which takes nothing. Fails with `None` if a mistake in the way is reported already.
    pub(super) fn evaluate(&mut self, function: Function) -> Result<E, Option<Diag>> {
        let (ret, span) = (function.ret, function.code.span);
        let mut m = Machine::default();
        let result = self.enter(&mut m, &function, Vec::new()).and_then(|v| self.finished(&mut m, v, ret, span));
        result.map_err(|exit| match exit {
            Exit::Stop(mistake) => mistake,
            _ => unreachable!("a function ends all others"),
        })
    }

    fn enter(&mut self, m: &mut Machine, function: &Function, args: Vec<V>) -> Run<V> {
        let mut locals = vec![V::Gone; function.locals.len()];
        for (param, arg) in function.params.iter().zip(args) {
            locals[*param] = arg;
        }
        let memory = m.allocate(locals);
        let outer = std::mem::replace(&mut m.frame, memory);
        let result = self.run_code(m, &function.code);
        m.frame = outer;
        // A pointer into it would be a mistake of the check that values live long enough.
        m.memory[memory] = None;
        match result {
            Err(Exit::Return(v)) => Ok(v),
            Ok(_) => Ok(V::Void),
            Err(stop) => Err(stop),
        }
    }

    fn call_function(&mut self, m: &mut Machine, id: usize, args: Vec<V>, span: Span) -> Run<V> {
        let code = match m.code.get(&id) {
            Some(code) => code.clone(),
            None => {
                let code = self.code_of(id, span)?;
                m.code.insert(id, code.clone());
                code
            }
        };
        let function = match code {
            Code::Amy(function) => function,
            Code::Library(name) => return self.library(m, name, args, span),
        };
        let result = self.enter(m, &function, args);
        // The library is right, so what it was called with is not.
        result.map_err(|exit| match exit {
            Exit::Stop(Some(d)) if self.in_library(d.span) && !self.in_library(span) => {
                let msg = match &*self.instances[id].name {
                    _ if !d.msg.ends_with(LATER) => d.msg,
                    "format" | "_formatShown" => format!("putting a text together {LATER}"),
                    name => format!("`{name}` {LATER}"),
                };
                Exit::Stop(Some(Diag { span, msg, ..d }))
            }
            exit => exit,
        })
    }

    fn in_library(&self, span: Span) -> bool {
        self.modules.iter().filter(|m| m.source.base <= span.lo).max_by_key(|m| m.source.base).is_some_and(|m| m.standard)
    }

    fn code_of(&mut self, id: usize, span: Span) -> Run<Code> {
        let decl = self.instance_ids.iter().find(|(_, instance)| **instance == id).map(|((decl, _), _)| &self.decls[*decl]);
        if let Some(Decl { func, module, owner, .. }) = decl
            && self.modules[*module].standard
        {
            let name = func.name.text();
            match owner {
                Owner::None if let Some(name) = LIBRARY.iter().find(|known| name == **known) => return Ok(Code::Library(name)),
                Owner::Struct(of) if name == "new" && self.structs[*of].decl.name.text() == "Error" => return Ok(Code::Library("Error")),
                Owner::Struct(STRING) if name == "clone" => return Ok(Code::Library("clone")),
                _ => {}
            }
        }
        if let State::Unchecked(..) = self.instances[id].state {
            self.function(id);
        }
        match &self.instances[id].state {
            State::Done(function) => {
                let Function { params, ret, locals, code, fails, repeats } = &**function;
                Ok(Code::Amy(Rc::new(Function { params: params.clone(), ret: *ret, locals: locals.clone(), code: code.clone(), fails: *fails, repeats: *repeats })))
            }
            // It is being checked, and got here by using what is made with it.
            State::InProgress => stop(span, format!("`{}` uses a constant that is made with it", self.instances[id].name)),
            _ => Err(Exit::Stop(None)),
        }
    }

    fn library(&mut self, m: &mut Machine, name: &str, args: Vec<V>, span: Span) -> Run<V> {
        match (name, &args[..]) {
            ("grow", [items, V::Number(Number::Int(length)), V::Number(Number::Int(room)), V::Number(Number::Int(least))]) => {
                let more = (*room * 2).max(*least).max(4) as usize;
                m.need(more, span)?;
                let mut moved = match items {
                    V::Place(place) => m.memory[place.memory].take().unwrap_or_default(),
                    _ => Vec::new(),
                };
                moved.truncate(*length as usize);
                moved.resize(more, V::Gone);
                Ok(V::Fields(vec![V::Place(Place::new(m.allocate(moved), 0)), V::Number(Number::Int(more as i128))]))
            }
            ("freeBox", [V::Place(place), ..]) => {
                m.memory[place.memory] = None;
                Ok(V::Void)
            }
            ("sameText" | "compareText", [a, b]) => {
                let mut text = |v: &V| match v {
                    V::Text(text) => Some(*text),
                    V::Place(place) if let Some(V::Text(text)) = m.at(place) => Some(*text),
                    _ => None,
                };
                let (Some(a), Some(b)) = (text(a), text(b)) else { return later(span, MEMORY) };
                let order = a.text().as_bytes().cmp(b.text().as_bytes());
                Ok(V::Number(if name == "sameText" { Number::Bool(order.is_eq()) } else { Number::Int(order as i128) }))
            }
            _ => {
                let text = match args.first() {
                    Some(V::Place(text)) => m.at(text).cloned(),
                    text => text.cloned(),
                };
                if let ("clone", Some(text)) = (name, &text) {
                    return Ok(text.clone());
                }
                let text = if let Some(V::Text(text)) = text { format!(": {}", text.text()) } else { String::new() };
                stop(span, format!("{}{text}", if name == "panic" { "this panics" } else { "this fails with an error" }))
            }
        }
    }

    /// The place of `e`, or a new one with its value.
    fn place(&mut self, m: &mut Machine, e: &E) -> Run<Place> {
        let (base, i) = match &e.k {
            K::Local(l) => return Ok(m.local(*l)),
            K::Deref(borrow) => match self.run_code(m, borrow)? {
                V::Place(place) => return Ok(place),
                _ => return later(e.span, MEMORY),
            },
            K::Field(base, i) => (base, *i),
            K::Member(base, _) => (base, 0),
            K::Index(base, i) => return self.item(m, base, i, e.span),
            _ => {
                let v = self.run_code(m, e)?;
                return Ok(Place::new(m.allocate(vec![v]), 0));
            }
        };
        Ok(self.place(m, base)?.part(i))
    }

    fn item(&mut self, m: &mut Machine, base: &E, index: &E, span: Span) -> Run<Place> {
        let is_pointer = matches!(self.types.kind(base.ty), T::Ptr(_));
        let whole = if is_pointer { self.run_code(m, base)? } else { V::Place(self.place(m, base)?) };
        let Number::Int(i) = self.number(m, index)? else { unreachable!("an index is a whole number") };
        let whole = match whole {
            V::Place(place) if !is_pointer && !matches!(m.at(&place), Some(V::Fields(_))) => {
                let v = match m.read(&place, span)? {
                    V::Text(text) => m.bytes(text, span)?,
                    v => v,
                };
                V::Place(Place::new(m.allocate(vec![v]), 0))
            }
            whole => whole,
        };
        let (first, length) = match whole {
            V::Place(place) if is_pointer => (place, None),
            V::Place(place) => match m.slot(&place, span)? {
                V::Fields(items) if matches!(self.types.kind(base.ty), T::Fixed(..)) => {
                    let length = items.len();
                    (place.part(0), Some(length as i128))
                }
                V::Fields(fields) => match &fields[..] {
                    [V::Place(items), V::Number(Number::Int(length)), _] => (items.clone(), Some(*length)),
                    _ => (place, Some(0)),
                },
                _ => return stop(span, TEXTS),
            },
            _ => return later(span, MEMORY),
        };
        if length.is_some_and(|length| i < 0 || i >= length) {
            return stop(span, format!("Index {i} is outside an array of length {}", length.unwrap_or(0)));
        }
        Ok(first.ahead(i))
    }

    fn number(&mut self, m: &mut Machine, e: &E) -> Run<Number> {
        match self.run_code(m, e)? {
            V::Number(n) => Ok(n),
            _ => later(e.span, MEMORY),
        }
    }

    fn truth(&mut self, m: &mut Machine, cond: &E) -> Run<bool> {
        let Number::Bool(b) = self.number(m, cond)? else { unreachable!("a condition is `true` or `false`") };
        Ok(b)
    }

    fn run_code(&mut self, m: &mut Machine, e: &E) -> Run<V> {
        m.steps += 1;
        if m.steps > MOST_STEPS {
            return stop(e.span, format!("this takes more than {MOST_STEPS} steps; is there an end?"));
        }
        self.deeper(e.span, |c| c.run_part(m, e))
    }

    fn deeper<R>(&mut self, span: Span, f: impl FnOnce(&mut Self) -> Run<R>) -> Run<R> {
        if self.depth >= DEEPEST {
            return stop(span, "this makes too many calls inside of one another; is there an end?");
        }
        self.depth += 1;
        let result = f(self);
        self.depth -= 1;
        result
    }

    fn run_part(&mut self, m: &mut Machine, e: &E) -> Run<V> {
        Ok(match &e.k {
            K::Int(n) => V::Number(Number::Int(*n)),
            K::Float(n) => V::Number(Number::Float(*n)),
            K::Bool(b) => V::Number(Number::Bool(*b)),
            K::Str(text) => V::Text(*text),
            K::Null => V::Null,
            K::Void | K::Free(_) => V::Void,
            K::Local(_) | K::Field(..) | K::Index(..) | K::Member(..) | K::Deref(_) => {
                let place = self.place(m, e)?;
                let v = m.read(&place, e.span)?;
                // Copying a large one is as much work as many of these.
                m.steps += v.parts() / 4;
                v
            }
            K::Borrow(place, _) => V::Place(self.place(m, place)?),
            K::Un(op, a) => {
                let a = self.number(m, a)?;
                V::Number(self.invert(*op, a, e.ty))
            }
            K::Bin(op, a, b) => {
                let (a, b) = (self.number(m, a)?, self.number(m, b)?);
                V::Number(self.combine(*op, a, b, e.ty, e.span)?)
            }
            K::Cast(a) => match self.run_code(m, a)? {
                V::Number(n) => V::Number(self.convert(n, e.ty)),
                pointer => pointer,
            },
            K::IsNull(a) => V::Number(Number::Bool(matches!(self.run_code(m, a)?, V::Null))),
            K::IsMember(a, i) => {
                let place = self.place(m, a)?;
                V::Number(Number::Bool(matches!(m.slot(&place, e.span)?, V::Choice(member, _) if member == i)))
            }
            K::View(items, length) => {
                let view = V::Fields(vec![self.run_code(m, items)?, self.run_code(m, length)?, V::Number(Number::Int(0))]);
                V::Place(Place::new(m.allocate(vec![view]), 0))
            }
            K::Call(callee, args) => {
                let args = args.iter().map(|arg| self.run_code(m, arg)).collect::<Run<Vec<_>>>()?;
                match callee {
                    Callee::Fn(id) => self.call_function(m, *id, args, e.span)?,
                    Callee::Extern(id) if let Some(over) = overflows(self.externs[*id].name.text(), &args) => V::Number(Number::Bool(over)),
                    Callee::Extern(id) => return later(e.span, &format!("`{}`, which is not written in Amy,", self.externs[*id].name)),
                    Callee::Kept => return later(e.span, KEPT),
                    Callee::Pending(_) => unreachable!("resolved with the types"),
                }
            }
            K::Intrinsic(kind, ty, args) => self.primitive(m, *kind, *ty, args, e.span)?,
            K::Struct(values) => {
                let count = self.fields(e.ty)?.len();
                let mut fields = vec![V::Gone; count];
                for (i, value) in values {
                    fields[*i] = self.run_code(m, value)?;
                }
                V::Fields(fields)
            }
            K::Items(items) => {
                let items = items.iter().map(|item| self.run_code(m, item)).collect::<Run<Vec<_>>>()?;
                if let T::Fixed(..) = self.types.kind(e.ty) {
                    return if items.is_empty() { self.zero(m, e.ty, e.span) } else { Ok(V::Fields(items)) };
                }
                let length = V::Number(Number::Int(items.len() as i128));
                V::Fields(vec![V::Place(Place::new(m.allocate(items), 0)), length, V::Number(Number::Int(0))])
            }
            K::Bytes(bytes) => {
                m.steps += bytes.len();
                let (length, items) = (V::Number(Number::Int(bytes.len() as i128)), bytes.iter().map(|b| V::Number(Number::Int(*b as i128))).collect());
                V::Fields(vec![V::Place(Place::new(m.allocate(items), 0)), length, V::Number(Number::Int(0))])
            }
            K::Closure(captures) => {
                let mut values = Vec::new();
                for (i, capture) in captures.iter().enumerate() {
                    // A number it only reads is passed as such, though the ownership check sees a borrow.
                    values.push(self.run_code(m, match &capture.k {
                        K::Borrow(place, false) if self.shapes.fields[&e.ty][i].1 == place.ty => place,
                        _ => capture,
                    })?);
                }
                V::Fields(values)
            }
            // ponytail: a list of a million would nest as deep here. Put such values in `memory` if a table ever needs them.
            K::Choice(i, _) if self.shapes.is_boxed(e.ty, *i) => return later(e.span, &format!("{}, which contains itself,", self.show(e.ty))),
            K::Choice(i, value) => V::Choice(*i, self.run_code(m, value)?.into()),
            K::Table(id) => {
                let memory = match m.tables.get(id) {
                    Some(memory) => *memory,
                    None => {
                        // Without one, making it failed.
                        let Some(table) = self.tables.get(*id).cloned() else { return Err(Exit::Stop(None)) };
                        let v = self.run_code(m, &table)?;
                        let memory = m.allocate(vec![v]);
                        m.tables.insert(*id, memory);
                        memory
                    }
                };
                V::Place(Place::new(memory, 0))
            }
            K::Assign(place, value) | K::Replace(place, value) => {
                let place = self.place(m, place)?;
                let new = self.run_code(m, value)?;
                if let K::Replace(..) = e.k {
                    self.drop_value(m, &place, value.ty, e.span)?;
                }
                *m.slot(&place, e.span)? = new;
                V::Void
            }
            K::Drop(place) => {
                let ty = place.ty;
                let place = self.place(m, place)?;
                self.drop_value(m, &place, ty, e.span)?;
                *m.slot(&place, e.span)? = V::Gone;
                V::Void
            }
            K::OpAssign(op, target, value) => {
                let place = self.place(m, target)?;
                let &mut V::Number(old) = m.slot(&place, e.span)? else { return later(e.span, MEMORY) };
                let value = self.number(m, value)?;
                let new = self.combine(*op, old, value, target.ty, e.span)?;
                *m.slot(&place, e.span)? = V::Number(new);
                V::Void
            }
            K::Let(l, value) => {
                let v = if let Some(value) = value { self.run_code(m, value)? } else { V::Gone };
                let local = m.local(*l);
                *m.slot(&local, e.span)? = v;
                V::Void
            }
            K::If(cond, yes, no) => {
                let way = if self.truth(m, cond)? { yes } else { no };
                self.run_code(m, way)?
            }
            K::Loop { cond, step, body } => {
                while self.truth(m, cond)? {
                    match self.run_code(m, body) {
                        Err(Exit::Break(0)) => break,
                        Ok(_) | Err(Exit::Continue(0)) => {}
                        Err(Exit::Break(further)) => return Err(Exit::Break(further - 1)),
                        Err(Exit::Continue(further)) => return Err(Exit::Continue(further - 1)),
                        Err(exit) => return Err(exit),
                    }
                    self.run_code(m, step)?;
                }
                V::Void
            }
            K::Block(code) => {
                for part in code {
                    self.run_code(m, part)?;
                }
                V::Void
            }
            K::Seq(code, value) => {
                for part in code {
                    self.run_code(m, part)?;
                }
                self.run_code(m, value)?
            }
            K::Return(value) => {
                let v = if let Some(value) = value { self.run_code(m, value)? } else { V::Void };
                return Err(Exit::Return(v));
            }
            K::Break(further) => return Err(Exit::Break(*further)),
            K::Continue(further) => return Err(Exit::Continue(*further)),
            // An error ends all of this where it is made, so nothing here ever gets one.
            K::Check(value, _, _) | K::Catch(value, _) => self.run_code(m, value)?,
            K::Throw(_) => unreachable!("only follows an error"),
            K::Again => unreachable!("`again.rs` comes later"),
            K::Code(..) | K::ForC(..) | K::Keep(..) => return later(e.span, KEPT),
            K::Constant(_) => unreachable!("the checker replaces it"),
        })
    }

    fn primitive(&mut self, m: &mut Machine, kind: Intrinsic, ty: Ty, args: &[E], span: Span) -> Run<V> {
        Ok(match (kind, args) {
            (Intrinsic::NeedsDrop, _) => V::Number(Number::Bool(self.shapes.needs_drop(ty))),
            (Intrinsic::Threaded, _) => V::Number(Number::Bool(false)),
            (Intrinsic::Stack, _) => V::Number(Number::Bool(true)),
            (Intrinsic::NoInline, _) => V::Void,
            (Intrinsic::Size, _) if self.types.is_int(ty) => V::Number(Number::Int(crate::layout::size(&self.types, &self.shapes, ty) as i128)),
            (Intrinsic::Size, _) => return later(span, MEMORY),
            (Intrinsic::Zero, _) => self.zero(m, ty, span)?,
            (Intrinsic::Uninit, _) => return later(span, MEMORY),
            (Intrinsic::Read, [place]) => {
                let place = self.place(m, place)?;
                std::mem::replace(m.slot(&place, span)?, V::Gone)
            }
            (Intrinsic::Write, [place, value]) => {
                let place = self.place(m, place)?;
                let v = self.run_code(m, value)?;
                *m.slot(&place, span)? = v;
                V::Void
            }
            (Intrinsic::Drop, [place]) => {
                let place = self.place(m, place)?;
                self.drop_value(m, &place, ty, span)?;
                V::Void
            }
            (Intrinsic::Forget, _) => V::Void,
            (Intrinsic::Address, [place]) => V::Place(self.place(m, place)?),
            _ => return later(span, KEPT),
        })
    }

    fn zero(&mut self, m: &mut Machine, ty: Ty, span: Span) -> Run<V> {
        Ok(match self.types.kind(ty).clone() {
            T::Int { .. } | T::Enum(_) => V::Number(Number::Int(0)),
            T::Float(_) => V::Number(Number::Float(0.0)),
            T::Bool => V::Number(Number::Bool(false)),
            T::Ptr(_) | T::Option(_) => V::Null,
            T::Fixed(item, length) => {
                m.need(length as usize, span)?;
                V::Fields(vec![self.zero(m, item, span)?; length as usize])
            }
            T::Struct(STRING, _) => V::Text(Name::new("")),
            T::Struct(..) => {
                let fields = self.fields(ty)?;
                V::Fields(fields.iter().map(|(_, ty)| self.zero(m, *ty, span)).collect::<Run<_>>()?)
            }
            _ => return later(span, MEMORY),
        })
    }

    /// Frees what is in a place. The program may do something of its own then, which would have to happen in it.
    fn drop_value(&mut self, m: &mut Machine, place: &Place, ty: Ty, span: Span) -> Run<()> {
        if self.shapes.needs_drop(ty) { self.deeper(span, |c| c.drop_parts(m, place, ty, span)) } else { Ok(()) }
    }

    fn drop_parts(&mut self, m: &mut Machine, place: &Place, ty: Ty, span: Span) -> Run<()> {
        match (self.types.kind(ty).clone(), m.slot(place, span)?.clone()) {
            (T::Struct(STRING, _), _) | (_, V::Gone | V::Null) => {}
            (T::Struct(ARRAY, item), V::Fields(fields)) => {
                let [V::Place(items), V::Number(Number::Int(length)), V::Number(Number::Int(room))] = &fields[..] else { return Ok(()) };
                if *room > 0 {
                    for i in 0..*length as usize {
                        self.drop_value(m, &items.clone().ahead(i as i128), item[0], span)?;
                    }
                    m.memory[items.memory] = None;
                }
            }
            (T::Struct(..), _) if self.shapes.drops.contains_key(&ty) => {
                let what = format!("the `drop` of {}", self.show(ty));
                return later(span, &what);
            }
            (T::Fixed(item, length), _) => {
                for i in 0..length as usize {
                    self.drop_value(m, &place.clone().part(i), item, span)?;
                }
            }
            (_, V::Fields(_)) => {
                let fields = self.fields(ty)?;
                for (i, (_, field)) in fields.iter().enumerate() {
                    self.drop_value(m, &place.clone().part(i), *field, span)?;
                }
            }
            (_, V::Choice(i, _)) => {
                let members = self.fields(ty)?;
                self.drop_value(m, &place.clone().part(0), members[i].1, span)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// The value as a part of a table.
    fn finished(&mut self, m: &mut Machine, v: V, ty: Ty, span: Span) -> Run<E> {
        self.deeper(span, |c| c.finished_part(m, v, ty, span))
    }

    fn finished_part(&mut self, m: &mut Machine, v: V, ty: Ty, span: Span) -> Run<E> {
        let k = match (v, self.types.kind(ty).clone()) {
            (V::Number(n), _) => n.into(),
            (V::Text(text), _) => K::Str(text),
            (V::Null, T::Option(_)) => K::Null,
            (V::Choice(i, v), _) => {
                let members = self.fields(ty)?;
                K::Choice(i, self.finished(m, *v, members[i].1, span)?.into())
            }
            (V::Fields(items), T::Fixed(item, _)) => K::Items(items.into_iter().map(|v| self.finished(m, v, item, span)).collect::<Run<_>>()?),
            (V::Fields(fields), T::Struct(ARRAY, item)) => {
                let mut items = Vec::new();
                if let [V::Place(first), V::Number(Number::Int(length)), _] = &fields[..] {
                    for i in 0..*length as usize {
                        let v = m.slot(&first.clone().ahead(i as i128), span)?.clone();
                        items.push(self.finished(m, v, item[0], span)?);
                    }
                }
                K::Items(items)
            }
            (V::Fields(values), T::Struct(..)) if !self.shapes.drops.contains_key(&ty) => {
                let fields = self.fields(ty)?;
                let values = values.into_iter().zip(fields.iter()).enumerate();
                K::Struct(values.map(|(i, (v, (_, ty)))| Ok((i, self.finished(m, v, *ty, span)?))).collect::<Run<_>>()?)
            }
            _ => return stop(span, format!("a constant that functions use is made of numbers, texts, arrays and structs, and not of {}", self.show(ty))),
        };
        Ok(node(k, ty, span))
    }
}

/// Whether 64 bits have no room for the result.
fn overflows(operation: &str, args: &[V]) -> Option<bool> {
    let [V::Number(Number::Int(a)), V::Number(Number::Int(b))] = args else { return None };
    // Two numbers of 64 bits can be too much for 127 as well.
    let signed = |n: Option<i128>| n.is_none_or(|n| i64::try_from(n).is_err());
    match operation {
        "amy_addOverflows" => Some(signed(a.checked_add(*b))),
        "amy_subOverflows" => Some(signed(a.checked_sub(*b))),
        "amy_mulOverflows" => Some(signed(a.checked_mul(*b))),
        "amy_mulOverflowsUnsigned" => Some(a.checked_mul(*b).is_none_or(|n| u64::try_from(n).is_err())),
        _ => None,
    }
}
