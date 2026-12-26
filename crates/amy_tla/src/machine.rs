//! Runs typed functions of Amy step by step, exactly as compiled programs do, and remembers which line changed what.
//!
//! It works out how a model starts, and goes through what TLC reports: if this comes to another state than TLC did, the
//! translation is wrong, and nothing that TLC says counts. It never calls C, so nothing outside of the model can notice.
use crate::facts::{array_of, builtin, is_exclusive, Builtin};
use crate::translate::text_of;
use crate::value::{item, unsupported, Value};
use amy_ast::{BinOp, UnOp};
use amy_checker::Program;
use amy_common::source::{Diag, Sources, Span};
use amy_hir::{Callee, E, K, L};
use amy_hir::types::{Ty, BOOL, T};
use std::mem::replace;

/// After so many steps, a call counts as one that does not end.
const STEPS: u64 = 20_000_000;
const DEPTH: usize = 2_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Field(usize),
    Item(usize),
}

/// A change of a part of a variable, and where in the source that is written.
#[derive(Clone, Debug)]
pub struct Change {
    pub path: Vec<Part>,
    pub span: Span,
}

/// Why something did not come to its end.
pub enum Stop {
    Return(Value),
    /// How many loops further out the one is that this is about.
    Break(usize),
    Continue(usize),
    Panic(Span, String),
    /// Something that a model cannot have.
    Refused(Diag),
}

pub type Run<V> = Result<V, Box<Stop>>;

/// What a call came to.
pub struct Called {
    pub value: Value,
    /// The arguments after it, and what changed them.
    pub args: Vec<Value>,
    pub changes: Vec<Vec<Change>>,
}

#[derive(Clone)]
struct Place {
    root: L,
    path: Vec<Part>,
}

enum Slot {
    Value(Value, Vec<Change>),
    Alias(Place),
}

pub struct Machine<'a> {
    program: &'a Program,
    sources: &'a Sources,
    steps: u64,
    depth: usize,
    /// The last place outside of the standard library that led here.
    user: Span,
    slots: Vec<Option<Slot>>,
}

impl<'a> Machine<'a> {
    pub fn new(program: &'a Program, sources: &'a Sources) -> Self {
        Machine { program, sources, steps: 0, depth: 0, user: Span::default(), slots: Vec::new() }
    }

    /// Runs statements outside of functions, and returns what the variables are after them.
    pub fn top_level(&mut self, code: &'a E, locals: usize) -> Run<Vec<Option<Value>>> {
        self.steps = 0;
        self.slots = (0..locals).map(|_| None).collect();
        self.value(code)?;
        Ok(self.slots.drain(..).map(|slot| if let Some(Slot::Value(value, _)) = slot { Some(value) } else { None }).collect())
    }

    pub fn call(&mut self, id: usize, args: Vec<Value>) -> Run<Called> {
        (self.steps, self.depth) = (0, 0);
        self.enter(id, args)
    }

    fn enter(&mut self, id: usize, args: Vec<Value>) -> Run<Called> {
        let function = &self.program.functions[id];
        if self.depth == DEPTH {
            return self.refuse(function.code.first_span().unwrap_or_default(), "a call this deep");
        }
        let mut slots: Vec<Option<Slot>> = (0..function.locals.len()).map(|_| None).collect();
        for (l, arg) in function.params.iter().zip(args) {
            slots[*l] = Some(Slot::Value(arg, Vec::new()));
        }
        let outer = replace(&mut self.slots, slots);
        self.depth += 1;
        let ended = self.value(&function.code);
        self.depth -= 1;
        let mut slots = replace(&mut self.slots, outer);
        let value = match ended.map_err(|stop| *stop) {
            Ok(value) | Err(Stop::Return(value)) => value,
            Err(stop) => return Err(stop.into()),
        };
        let mut called = Called { value, args: Vec::new(), changes: Vec::new() };
        for l in &function.params {
            let Some(Slot::Value(value, changes)) = slots[*l].take() else { unreachable!("a parameter has a value") };
            called.args.push(value);
            called.changes.push(changes);
        }
        Ok(called)
    }

    /// The last part of a condition that decides that it is false, if `args` are those of a function that returns one.
    pub fn reason(&mut self, id: usize, args: &[Value]) -> Option<Span> {
        let function = &self.program.functions[id];
        let mut code = &function.code;
        while let K::Block(statements) = &code.k {
            let [only] = &statements[..] else { return None };
            code = only;
        }
        let K::Return(Some(condition)) = &code.k else { return None };
        self.slots = (0..function.locals.len()).map(|_| None).collect();
        for (l, arg) in function.params.iter().zip(args) {
            self.slots[*l] = Some(Slot::Value(arg.clone(), Vec::new()));
        }
        let mut condition: &E = condition;
        while let K::If(first, then, other) = &condition.k {
            if !matches!(other.k, K::Bool(false)) {
                break;
            }
            condition = if self.value(first).ok()? == Value::Bool(true) { then } else { first };
        }
        Some(condition.span)
    }

    // ---- ends ----

    fn own(&self, span: Span) -> Span {
        if span != Span::default() && !self.sources.is_standard(span) { span } else { self.user }
    }

    fn refuse<V>(&self, span: Span, what: &str) -> Run<V> {
        Err(Stop::Refused(Diag::new(self.own(span), format!("a model cannot have {what}"))).into())
    }

    fn panic<V>(&self, span: Span, what: &str) -> Run<V> {
        Err(Stop::Panic(self.own(span), what.into()).into())
    }

    // ---- places ----

    fn index(&mut self, items: usize, i: &'a E, span: Span) -> Run<usize> {
        let Value::Int(i) = self.value(i)? else { unreachable!("an index is a number") };
        match usize::try_from(i) {
            Ok(i) if i < items => Ok(i),
            _ => self.panic(span, "index out of bounds"),
        }
    }

    fn place(&mut self, e: &'a E) -> Run<Place> {
        match &e.k {
            K::Local(l) => Ok(match &self.slots[*l] {
                Some(Slot::Alias(place)) => place.clone(),
                _ => Place { root: *l, path: Vec::new() },
            }),
            K::Field(base, i) if item(self.program, base.ty).is_none() => {
                let mut place = self.place(base)?;
                place.path.push(Part::Field(*i));
                Ok(place)
            }
            K::Index(base, i) => {
                let mut place = self.place(base)?;
                let Value::Array(items) = self.read(&place) else { unreachable!("only arrays have an index") };
                let count = items.len();
                place.path.push(Part::Item(self.index(count, i, e.span)?));
                Ok(place)
            }
            K::Member(base, _) | K::Deref(base) | K::Borrow(base, _) => self.place(base),
            K::Seq(code, base) => {
                self.all(code)?;
                self.place(base)
            }
            _ => self.refuse(e.span, "a change of something without a name"),
        }
    }

    fn at<'v>(value: &'v Value, path: &[Part]) -> &'v Value {
        path.iter().fold(value, |value, part| match (value, part) {
            (Value::Struct(parts), Part::Field(i)) | (Value::Array(parts), Part::Item(i)) => &parts[*i],
            _ => unreachable!("the checker knows what has parts"),
        })
    }

    fn read(&self, place: &Place) -> &Value {
        let Some(Slot::Value(value, _)) = &self.slots[place.root] else { unreachable!("the checker knows that it has a value") };
        Self::at(value, &place.path)
    }

    fn store(&mut self, place: &Place, value: Value, changes: impl IntoIterator<Item = Change>) {
        let Some(Slot::Value(whole, log)) = &mut self.slots[place.root] else { unreachable!("the checker knows that it has a value") };
        let target = place.path.iter().fold(whole, |value, part| match (value, part) {
            (Value::Struct(parts), Part::Field(i)) | (Value::Array(parts), Part::Item(i)) => &mut parts[*i],
            _ => unreachable!("the checker knows what has parts"),
        });
        *target = value;
        log.extend(changes.into_iter().map(|change| Change { path: [&place.path[..], &change.path].concat(), span: change.span }));
    }

    fn change(&mut self, place: &Place, value: Value, span: Span) {
        let span = self.own(span);
        self.store(place, value, [Change { path: Vec::new(), span }]);
    }

    // ---- code ----

    fn all(&mut self, code: &'a [E]) -> Run<()> {
        code.iter().try_for_each(|e| self.value(e).map(drop))
    }

    fn condition(&mut self, e: &'a E) -> Run<bool> {
        Ok(self.value(e)? == Value::Bool(true))
    }

    fn values(&mut self, all: &'a [E]) -> Run<Vec<Value>> {
        all.iter().map(|e| self.value(e)).collect()
    }

    fn value(&mut self, e: &'a E) -> Run<Value> {
        self.steps += 1;
        if self.steps > STEPS {
            return self.refuse(e.span, "a call that does not end soon");
        }
        Ok(match &e.k {
            K::Int(n) => Value::Int(*n),
            K::Bool(b) => Value::Bool(*b),
            K::Void => Value::Void,
            K::Null => Value::Null,
            K::Local(_) => {
                let place = self.place(e)?;
                self.read(&place).clone()
            }
            K::Field(base, i) => match (self.value(base)?, item(self.program, base.ty), i) {
                (Value::Array(items), Some(_), 1) => Value::Int(items.len() as i128),
                (Value::Struct(mut fields), None, _) => fields.swap_remove(*i),
                _ => return self.refuse(e.span, "the memory of an array or of text"),
            },
            K::Index(base, i) => {
                let Value::Array(mut items) = self.value(array_of(self.program, base))? else { return self.refuse(e.span, "text") };
                let i = self.index(items.len(), i, e.span)?;
                items.swap_remove(i)
            }
            K::Member(base, _) | K::IsMember(base, _) if self.program.types.nullable(base.ty).is_none() => {
                return self.refuse(e.span, "a value of one of several types");
            }
            K::Borrow(_, true) => return self.refuse(e.span, "a place that is passed on to be changed later"),
            K::Member(base, _) | K::Deref(base) | K::Borrow(base, false) => self.value(base)?,
            K::IsMember(base, _) => Value::Bool(self.value(base)? != Value::Null),
            K::Choice(..) if unsupported(self.program, e.ty).is_some() => return self.refuse(e.span, "a value of one of several types"),
            K::Choice(_, value) => self.value(value)?,
            K::Un(op, a) => match (op, self.value(a)?) {
                (UnOp::Not, Value::Bool(b)) => Value::Bool(!b),
                (UnOp::Neg, Value::Int(n)) => self.fit(-n, e.ty),
                (UnOp::BitNot, Value::Int(n)) => self.fit(!n, e.ty),
                _ => return self.refuse(e.span, "a number with a fraction"),
            },
            K::Bin(op, a, b) => {
                let (x, y) = (self.value(a)?, self.value(b)?);
                self.binary(*op, x, y, e.ty, e.span)?
            }
            K::Cast(a) => match (self.value(a)?, self.program.types.kind(e.ty)) {
                (Value::Bool(b), T::Int { .. }) => Value::Int(b.into()),
                (Value::Int(n), T::Int { .. }) => self.fit(n, e.ty),
                (value, _) if a.ty == e.ty => value,
                _ => return self.refuse(e.span, "this conversion"),
            },
            K::Struct(fields) => {
                let mut values = vec![Value::Void; self.program.shapes.fields[&e.ty].len()];
                for (i, value) in fields {
                    values[*i] = self.value(value)?;
                }
                Value::Struct(values)
            }
            K::Items(items) => Value::Array(self.values(items)?),
            K::Table(i) => self.value(&self.program.tables[*i])?,
            K::Constant(_) => unreachable!("the checker replaces it"),
            K::Assign(place, value) | K::Replace(place, value) => {
                let place = self.place(place)?;
                let value = self.value(value)?;
                self.change(&place, value, e.span);
                Value::Void
            }
            K::OpAssign(op, target, by) => {
                let place = self.place(target)?;
                let (x, y) = (self.read(&place).clone(), self.value(by)?);
                let value = self.binary(*op, x, y, target.ty, e.span)?;
                self.change(&place, value, e.span);
                Value::Void
            }
            K::Let(l, Some(init)) => {
                let slot = if is_exclusive(init) { Slot::Alias(self.place(init)?) } else { Slot::Value(self.value(init)?, Vec::new()) };
                self.slots[*l] = Some(slot);
                Value::Void
            }
            K::Let(_, None) => return self.refuse(e.span, "a variable without a value"),
            K::Drop(_) | K::Free(_) => Value::Void,
            K::If(cond, then, other) => {
                let chosen = if self.condition(cond)? { then } else { other };
                self.value(chosen)?
            }
            K::Loop { cond, step, body } => {
                while self.condition(cond)? {
                    match self.value(body).map_err(|stop| *stop) {
                        Ok(_) | Err(Stop::Continue(0)) => {}
                        Err(Stop::Break(0)) => break,
                        Err(Stop::Break(further)) => return Err(Stop::Break(further - 1).into()),
                        Err(Stop::Continue(further)) => return Err(Stop::Continue(further - 1).into()),
                        Err(stop) => return Err(stop.into()),
                    }
                    self.value(step)?;
                }
                Value::Void
            }
            K::Block(code) => {
                self.all(code)?;
                Value::Void
            }
            K::Seq(code, value) => {
                self.all(code)?;
                self.value(value)?
            }
            K::Return(value) => {
                let value = value.as_ref().map_or(Ok(Value::Void), |value| self.value(value))?;
                return Err(Stop::Return(value).into());
            }
            K::Break(further) => return Err(Stop::Break(*further).into()),
            K::Again => unreachable!("`amy tla` gets the program without this"),
            K::Continue(further) => return Err(Stop::Continue(*further).into()),
            K::Call(Callee::Fn(id), args) => self.function(*id, args, e.span)?,
            K::Call(Callee::Extern(id), _) => {
                return self.refuse(e.span, &format!("the function `{}` of C", self.program.externs[*id].name));
            }
            K::Call(..) | K::Closure(_) | K::Keep(..) | K::Code(..) | K::ForC(..) => return self.refuse(e.span, "a function that is passed or kept"),
            K::Float(_) => return self.refuse(e.span, "a number with a fraction"),
            K::Str(_) => return self.refuse(e.span, "text"),
            K::Bytes(_) => return self.refuse(e.span, "the contents of a file"),
            K::Throw(_) | K::Check(..) | K::Catch(..) => return self.refuse(e.span, "`throw` or `try`"),
            K::Intrinsic(..) | K::IsNull(_) | K::View(..) => return self.refuse(e.span, "`unsafe` code"),
        })
    }

    /// What is left of a number in type `ty`.
    fn fit(&self, n: i128, ty: Ty) -> Value {
        let (low, high) = self.program.types.int_range(ty);
        Value::Int(low + (n - low).rem_euclid(high - low + 1))
    }

    fn binary(&self, op: BinOp, x: Value, y: Value, ty: Ty, span: Span) -> Run<Value> {
        Ok(match (op, &x, &y) {
            (BinOp::Eq, ..) => Value::Bool(x == y),
            (BinOp::Ne, ..) => Value::Bool(x != y),
            (BinOp::Div | BinOp::Rem, Value::Int(_), Value::Int(0)) => return self.panic(span, "division by zero"),
            (_, Value::Int(x), Value::Int(y)) => match op {
                BinOp::Lt => Value::Bool(x < y),
                BinOp::Le => Value::Bool(x <= y),
                BinOp::Gt => Value::Bool(x > y),
                BinOp::Ge => Value::Bool(x >= y),
                BinOp::Add => self.fit(x + y, ty),
                BinOp::Sub => self.fit(x - y, ty),
                BinOp::Mul => self.fit(x * y, ty),
                BinOp::Div => self.fit(x / y, ty),
                BinOp::Rem => self.fit(x % y, ty),
                _ => return self.refuse(span, "an operation on single bits"),
            },
            (BinOp::And, Value::Bool(x), Value::Bool(y)) if ty == BOOL => Value::Bool(x & y),
            (BinOp::Or, Value::Bool(x), Value::Bool(y)) if ty == BOOL => Value::Bool(x | y),
            (BinOp::Xor, Value::Bool(x), Value::Bool(y)) if ty == BOOL => Value::Bool(x ^ y),
            _ => return self.refuse(span, "this operation"),
        })
    }

    fn function(&mut self, id: usize, args: &'a [E], span: Span) -> Run<Value> {
        if id == self.program.panic {
            return self.panic(span, args.first().and_then(text_of).unwrap_or("panic"));
        }
        match builtin(self.program, self.sources, id) {
            Some(Builtin::Empty) => {
                self.values(args)?;
                return Ok(Value::Array(Vec::new()));
            }
            Some(Builtin::Reserve) => return self.values(&args[1..]).map(|_| Value::Void),
            Some(Builtin::Block) => return args.get(2).map_or(Ok(Value::Int(0)), |from| self.value(from)),
            Some(kind) => {
                let place = self.place(&args[0])?;
                let added = self.values(&args[1..])?;
                let Value::Array(mut items) = self.read(&place).clone() else { unreachable!("a method of arrays") };
                let mut value = Value::Void;
                match kind {
                    Builtin::Push => items.extend(added),
                    Builtin::Pop => value = items.pop().unwrap_or(Value::Null),
                    _ => items.clear(),
                }
                self.change(&place, Value::Array(items), span);
                return Ok(value);
            }
            None => {}
        }
        let function = &self.program.functions[id];
        if function.fails {
            return self.refuse(span, "`throw` or `try`");
        }
        // The value of what a function changes is looked up last. Nothing can change it before the call.
        let mut passed = Vec::new();
        for (arg, l) in args.iter().zip(&function.params) {
            passed.push(match self.program.types.kind(function.locals[*l].ty) {
                T::Mut(_) => Err(self.place(arg)?),
                _ => Ok(self.value(arg)?),
            });
        }
        let values = passed.iter().map(|arg| arg.as_ref().map_or_else(|place| self.read(place).clone(), Value::clone)).collect();
        let here = self.own(span);
        let user = replace(&mut self.user, here);
        let called = self.enter(id, values);
        self.user = user;
        let called = called?;
        for ((arg, value), changes) in passed.into_iter().zip(called.args).zip(called.changes) {
            if let (Err(place), false) = (arg, changes.is_empty()) {
                self.store(&place, value, changes);
            }
        }
        Ok(called.value)
    }
}
