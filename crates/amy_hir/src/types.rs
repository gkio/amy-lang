//! Interned types. A `Ty` is an index, so comparing and copying types is free.
use amy_ast::Mode;
use amy_ast::intern::{Map, Name};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ty(pub u32);

impl Ty {
    /// For tables, since types are numbered from 0.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum T {
    Void,
    /// The type of code that does not return.
    Never,
    /// The type of the literal `null` before it meets a `T | null`.
    Null,
    Bool,
    Int { bits: u8, signed: bool },
    Float(u8),
    /// Unchecked pointer; usable only in `unsafe` code.
    Ptr(Ty),
    Ref(Ty),
    Mut(Ty),
    /// `T | null`.
    Option(Ty),
    /// This many items, stored in place. It has no methods of its own: a borrow of it stands in for one of an array.
    Fixed(Ty, u64),
    /// A struct declaration applied to type arguments.
    Struct(usize, Vec<Ty>),
    /// A union declaration applied to type arguments: one of several types.
    Union(usize, Vec<Ty>),
    /// An enum declaration. Its values are stored as `u8`.
    Enum(usize),
    /// One arrow function, and the type arguments of the function it is written in. Every arrow has a type of
    /// its own, so that code calling it is compiled for it.
    Closure(usize, Vec<Ty>),
    /// The address of a function that C can call: the types of its parameters and its result, and whether it can be
    /// `null`. Only parameters of `extern` functions have it.
    ForC(Vec<Ty>, bool),
    /// A function that is kept: the types of its parameters and its result, and how it gets each parameter. It has one
    /// owner, and is the address of a block that starts with what to call and how to drop it.
    Function(Vec<Ty>, Vec<Mode>),
    Var(usize),
}

impl T {
    /// The types this one is built from.
    pub fn parts(&self) -> &[Ty] {
        match self {
            T::Ptr(a) | T::Ref(a) | T::Mut(a) | T::Option(a) | T::Fixed(a, _) => std::slice::from_ref(a),
            T::Struct(_, args) | T::Union(_, args) | T::Closure(_, args) | T::ForC(args, _) | T::Function(args, _) => args,
            T::Void | T::Never | T::Null | T::Bool | T::Int { .. } | T::Float(_) | T::Enum(_) | T::Var(_) => &[],
        }
    }
}

pub const VOID: Ty = Ty(0);
pub const NEVER: Ty = Ty(1);
pub const NULL: Ty = Ty(2);
pub const BOOL: Ty = Ty(3);
pub const I64: Ty = Ty(4);
pub const U8: Ty = Ty(5);
pub const F64: Ty = Ty(6);
pub const STR: Ty = Ty(7);
pub const U64: Ty = Ty(13);

/// The structs behind `T[]` and `string`, `Map`, and that behind `[A, B]`, which has a field for each of its types. The core
/// library declares them first.
pub const ARRAY: usize = 0;
pub const STRING: usize = 1;
pub const MAP: usize = 2;
pub const TUPLE: usize = 3;
/// The field of an array that borrows of it leave out.
pub const ROOM: usize = 2;

const NAMED: &[(&str, T)] = &[
    ("void", T::Void),
    ("never", T::Never),
    ("null", T::Null),
    ("bool", T::Bool),
    ("i64", T::Int { bits: 64, signed: true }),
    ("u8", T::Int { bits: 8, signed: false }),
    ("f64", T::Float(64)),
    ("string", T::Struct(STRING, Vec::new())),
    ("i8", T::Int { bits: 8, signed: true }),
    ("i16", T::Int { bits: 16, signed: true }),
    ("i32", T::Int { bits: 32, signed: true }),
    ("u16", T::Int { bits: 16, signed: false }),
    ("u32", T::Int { bits: 32, signed: false }),
    ("u64", T::Int { bits: 64, signed: false }),
    ("f32", T::Float(32)),
];

/// An inference variable: unknown, or known to be some integer type.
struct Var {
    bound: Option<Ty>,
    int: bool,
}

struct Info {
    kind: T,
    /// How deeply type constructors nest; plain types are 0.
    depth: u32,
    /// Whether a variable occurs anywhere inside. Types without one never change, so most
    /// operations can return at once.
    open: bool,
}

pub struct Types {
    /// Whether a type parameter can stand for a borrow, as that of `extend<T> T | null` does for a value that is
    /// borrowed and may be null. Only set while looking for a method.
    pub for_methods: bool,
    infos: Vec<Info>,
    index: Map<T, Ty>,
    vars: Vec<Var>,
    /// Variables in the order they were solved, so a failed attempt can be undone.
    trail: Vec<usize>,
    /// The structs declared as `ref struct`.
    pub ref_structs: Vec<usize>,
    /// The interfaces. A type parameter that extends one is a struct of it, with an argument to tell it from others.
    pub interfaces: Vec<usize>,
}

/// What there was at some point.
pub struct Mark {
    infos: usize,
    vars: usize,
    trail: usize,
}

impl Types {
    pub fn new() -> Self {
        let mut t = Types { infos: Vec::new(), index: Map::default(), vars: Vec::new(), trail: Vec::new(), ref_structs: Vec::new(), interfaces: Vec::new(), for_methods: false };
        for (_, kind) in NAMED {
            t.add(kind.clone());
        }
        t
    }

    /// The types with a name that the program cannot declare.
    pub fn named() -> impl Iterator<Item = (Name, Ty)> {
        (0..).zip(NAMED).map(|(i, (name, _))| (Name::new(name), Ty(i)))
    }

    pub fn add(&mut self, kind: T) -> Ty {
        if let Some(t) = self.index.get(&kind) {
            return *t;
        }
        let t = Ty(self.infos.len() as u32);
        let (mut depth, mut open) = (0, false);
        for part in kind.parts() {
            let part = &self.infos[part.0 as usize];
            depth = depth.max(part.depth + 1);
            open |= part.open;
        }
        self.infos.push(Info { kind: kind.clone(), depth, open });
        self.index.insert(kind, t);
        t
    }

    /// How many types there are. They are numbered from 0.
    pub fn len(&self) -> usize {
        self.infos.len()
    }

    pub fn array(&mut self, item: Ty) -> Ty {
        self.add(T::Struct(ARRAY, vec![item]))
    }

    /// Whether `t` is an array or a string. Borrows of these are an address and a length, so
    /// that a part of one can be borrowed too.
    pub fn is_slice(&self, t: Ty) -> bool {
        matches!(self.kind(t), T::Struct(ARRAY | STRING, _))
    }

    pub fn option(&mut self, value: Ty) -> Ty {
        self.add(T::Option(value))
    }

    /// The `T` of a `T | null`.
    pub fn nullable(&self, t: Ty) -> Option<Ty> {
        if let T::Option(inner) = *self.kind(t) { Some(inner) } else { None }
    }

    /// Whether a value of type `t` is one of several, or null.
    pub fn is_choice(&self, t: Ty) -> bool {
        matches!(self.kind(t), T::Option(_) | T::Union(..))
    }

    pub fn is_union(&self, t: Ty) -> bool {
        matches!(self.kind(t), T::Union(..))
    }

    /// What `t` accepts besides `null`.
    pub fn payload(&self, t: Ty) -> Ty {
        self.nullable(t).map_or(t, |inner| self.payload(inner))
    }

    /// Whether a value of type `t` is or may be a borrow. A closure holds borrows of what it uses.
    pub fn is_borrow(&self, t: Ty) -> bool {
        match self.kind(t) {
            T::Ref(_) | T::Mut(_) | T::Closure(..) => true,
            T::Option(inner) => self.is_borrow(*inner),
            T::Struct(..) | T::Fixed(..) | T::Union(..) | T::Ptr(_) | T::ForC(..) | T::Function(..) | T::Var(_) | T::Void | T::Never | T::Null | T::Bool | T::Int { .. } | T::Float(_) | T::Enum(_) => false,
        }
    }

    /// Whether it stands for any type that has the methods of an interface.
    pub fn is_abstract(&self, t: Ty) -> bool {
        matches!(self.kind(t), T::Struct(id, _) if self.interfaces.contains(id))
    }

    /// Whether a value of type `t` holds or may hold borrows. Besides a borrow itself, that is a `ref struct`.
    pub fn borrows(&self, t: Ty) -> bool {
        match self.kind(t) {
            T::Struct(id, _) => self.ref_structs.contains(id),
            T::Option(inner) => self.borrows(*inner),
            _ => self.is_borrow(t),
        }
    }

    pub fn var(&mut self, int: bool) -> Ty {
        self.vars.push(Var { bound: None, int });
        // Nobody looks for it by its kind, so it does not have to be in the index. Most types are such variables.
        let t = Ty(self.infos.len() as u32);
        self.infos.push(Info { kind: T::Var(self.vars.len() - 1), depth: 0, open: true });
        t
    }

    /// The outermost shape of `t`, looking through solved variables.
    pub fn kind(&self, t: Ty) -> &T {
        &self.infos[self.head(t).0 as usize].kind
    }

    pub fn head(&self, mut t: Ty) -> Ty {
        while let T::Var(v) = self.infos[t.0 as usize].kind {
            match self.vars[v].bound {
                Some(next) => t = next,
                None => break,
            }
        }
        t
    }

    pub fn depth(&self, t: Ty) -> u32 {
        self.infos[t.0 as usize].depth
    }

    /// Whether `part` occurs anywhere in `t`.
    pub fn mentions(&self, t: Ty, part: Ty) -> bool {
        t == part || self.kind(t).parts().iter().any(|p| self.mentions(*p, part))
    }

    fn is_open(&self, t: Ty) -> bool {
        self.infos[t.0 as usize].open
    }

    fn map(&mut self, t: Ty, f: &mut dyn FnMut(&mut Self, Ty) -> Ty) -> Ty {
        let kind = match self.kind(t).clone() {
            T::Ptr(a) => T::Ptr(f(self, a)),
            T::Ref(a) => T::Ref(f(self, a)),
            T::Mut(a) => T::Mut(f(self, a)),
            T::Option(a) => T::Option(f(self, a)),
            T::Fixed(a, length) => T::Fixed(f(self, a), length),
            T::Struct(id, args) => T::Struct(id, args.into_iter().map(|a| f(self, a)).collect()),
            T::Union(id, args) => T::Union(id, args.into_iter().map(|a| f(self, a)).collect()),
            T::Closure(id, args) => T::Closure(id, args.into_iter().map(|a| f(self, a)).collect()),
            T::ForC(args, null) => T::ForC(args.into_iter().map(|a| f(self, a)).collect(), null),
            T::Function(args, modes) => T::Function(args.into_iter().map(|a| f(self, a)).collect(), modes),
            T::Void | T::Never | T::Null | T::Bool | T::Int { .. } | T::Float(_) | T::Enum(_) | T::Var(_) => return self.head(t),
        };
        self.add(kind)
    }

    /// Replaces solved variables throughout `t`; unsolved integers become `i64`.
    pub fn resolve(&mut self, t: Ty) -> Ty {
        if !self.is_open(t) {
            return t;
        }
        if self.is_int_var(t) {
            let h = self.head(t);
            self.bind(h, I64);
            return I64;
        }
        self.map(t, &mut |s, a| s.resolve(a))
    }

    pub fn has_vars(&self, t: Ty) -> bool {
        self.is_open(t) && match self.kind(t) {
            T::Var(_) => true,
            kind => kind.parts().iter().any(|part| self.has_vars(*part)),
        }
    }

    pub fn is_int_var(&self, t: Ty) -> bool {
        matches!(self.kind(t), T::Var(v) if self.vars[*v].int)
    }

    pub fn is_int(&self, t: Ty) -> bool {
        matches!(self.kind(t), T::Int { .. }) || self.is_int_var(t)
    }

    pub fn is_signed(&self, t: Ty) -> bool {
        matches!(self.kind(t), T::Int { signed: true, .. } | T::Float(_)) || self.is_int_var(t)
    }

    /// The smallest and largest values of a solved integer type, or that an enum could have.
    pub fn int_range(&self, t: Ty) -> (i128, i128) {
        match *self.kind(t) {
            T::Int { bits, signed: true } => (-1 << (bits - 1), (1 << (bits - 1)) - 1),
            T::Int { bits, signed: false } => (0, (1 << bits) - 1),
            T::Enum(_) => (0, 255),
            _ => unreachable!("not a solved integer type"),
        }
    }

    pub fn is_float(&self, t: Ty) -> bool {
        matches!(self.kind(t), T::Float(_))
    }

    fn bind(&mut self, var: Ty, to: Ty) {
        let T::Var(v) = self.infos[var.0 as usize].kind else { unreachable!("binding a solved type") };
        self.vars[v].bound = Some(to);
        self.trail.push(v);
    }

    pub fn snapshot(&self) -> usize {
        self.trail.len()
    }

    /// Forgets everything solved since `snapshot`.
    pub fn rollback(&mut self, snapshot: usize) {
        for v in self.trail.drain(snapshot..) {
            self.vars[v].bound = None;
        }
    }

    /// How much there is now, for `rewind`.
    pub fn mark(&self) -> Mark {
        Mark { infos: self.infos.len(), vars: self.vars.len(), trail: self.trail.len() }
    }

    /// Forgets all types and variables since `mark`, and what was solved since then.
    pub fn rewind(&mut self, mark: &Mark) {
        self.rollback(mark.trail);
        for info in self.infos.drain(mark.infos..) {
            self.index.remove(&info.kind);
        }
        self.vars.truncate(mark.vars);
    }

    fn occurs(&self, var: Ty, t: Ty) -> bool {
        self.is_open(t) && (self.head(t) == var || self.kind(t).parts().iter().any(|part| self.occurs(var, *part)))
    }

    /// Makes `a` and `b` equal by solving variables; false if they cannot be.
    pub fn unify(&mut self, a: Ty, b: Ty) -> bool {
        let (a, b) = (self.head(a), self.head(b));
        if a == b {
            return true;
        }
        if !self.is_open(a) && !self.is_open(b) {
            return false;
        }
        match (self.kind(a).clone(), self.kind(b).clone()) {
            (T::Var(v), _) => {
                if self.vars[v].int && !self.is_int(b) {
                    return matches!(self.kind(b), T::Var(_)) && self.unify(b, a);
                }
                // A borrow must not end up in an array or a field, where nothing tracks it, and
                // `null` alone is no type to store.
                // A borrow that may be null is the exception: it has no place that could be passed instead of it, and
                // `complete` refuses every type that would keep it.
                let lent = match self.kind(b) {
                    T::Option(inner) => matches!(self.kind(*inner), T::Ref(_)),
                    T::Ref(_) => self.for_methods,
                    _ => false,
                };
                if b == NULL || self.borrows(b) && !lent || self.occurs(a, b) {
                    return false;
                }
                self.bind(a, b);
                true
            }
            (_, T::Var(_)) => self.unify(b, a),
            (T::Ptr(x), T::Ptr(y))
            | (T::Ref(x), T::Ref(y))
            | (T::Mut(x), T::Mut(y))
            | (T::Option(x), T::Option(y)) => self.unify(x, y),
            (T::Fixed(x, n), T::Fixed(y, m)) => n == m && self.unify(x, y),
            (T::Struct(i, xs), T::Struct(j, ys)) | (T::Union(i, xs), T::Union(j, ys)) => {
                i == j && xs.len() == ys.len() && xs.into_iter().zip(ys).all(|(x, y)| self.unify(x, y))
            }
            (T::Function(xs, how), T::Function(ys, wanted)) => how == wanted && xs.into_iter().zip(ys).all(|(x, y)| self.unify(x, y)),
            _ => false,
        }
    }

    /// Whether `unify` would succeed.
    pub fn can_unify(&mut self, a: Ty, b: Ty) -> bool {
        let before = self.snapshot();
        let same = self.unify(a, b);
        self.rollback(before);
        same
    }

    /// Whether every value of `from` is exactly representable in `to`.
    pub fn widens(&self, from: Ty, to: Ty) -> bool {
        match (self.kind(from), self.kind(to)) {
            (T::Int { bits: a, signed: s }, T::Int { bits: b, signed: t }) => a < b && (s == t || *t),
            (T::Int { bits, .. }, T::Float(f)) => *bits < if *f == 64 { 33 } else { 17 },
            (T::Float(a), T::Float(b)) => a < b,
            (T::Enum(_), T::Int { bits, signed }) => *bits > 8 || !signed,
            _ => false,
        }
    }

    /// `name` finds that of a struct, a union or an enum.
    pub fn show(&self, t: Ty, name: &dyn Fn(&T) -> String) -> String {
        self.show_nested(t, name, 0)
    }

    /// Cuts off deep types: an error message is no place for a page of brackets.
    fn show_nested(&self, t: Ty, name: &dyn Fn(&T) -> String, level: u32) -> String {
        if level > 4 {
            return "...".into();
        }
        let show = |t: &Ty| self.show_nested(*t, name, level + 1);
        let list = |ts: &[Ty]| ts.iter().map(show).collect::<Vec<_>>().join(", ");
        let part = |t: &Ty| if let T::Function(..) = self.kind(*t) { format!("({})", show(t)) } else { show(t) };
        match self.kind(t) {
            T::Ptr(a) => format!("Ptr<{}>", show(a)),
            T::Ref(a) => format!("ref {}", show(a)),
            T::Mut(a) => format!("mut {}", show(a)),
            T::Option(a) => format!("{} | null", part(a)),
            T::Struct(ARRAY, args) if matches!(self.kind(args[0]), T::Option(_)) => format!("({})[]", show(&args[0])),
            T::Struct(ARRAY, args) => format!("{}[]", part(&args[0])),
            T::Fixed(item, length) if matches!(self.kind(*item), T::Option(_)) => format!("({})[{length}]", show(item)),
            T::Fixed(item, length) => format!("{}[{length}]", part(item)),
            T::Struct(STRING, _) => "string".into(),
            T::Struct(TUPLE, parts) => format!("[{}]", list(parts)),
            t @ T::Struct(id, _) if self.interfaces.contains(id) => name(t),
            t @ (T::Struct(_, args) | T::Union(_, args)) if args.is_empty() => name(t),
            t @ (T::Struct(_, args) | T::Union(_, args)) => format!("{}<{}>", name(t), list(args)),
            t @ T::Enum(_) => name(t),
            T::Closure(..) => "a function".into(),
            T::ForC(types, _) => {
                let (ret, params) = types.split_last().expect("the result is always there");
                format!("({}) => {}", list(params), show(ret))
            }
            T::Function(types, modes) => {
                let (ret, params) = types.split_last().expect("the result is always there");
                let params: Vec<_> = params.iter().zip(modes).map(|(t, how)| match how {
                    Mode::Borrow => show(t),
                    Mode::Mut => format!("mut {}", show(t)),
                    Mode::Own => format!("own {}", show(t)),
                }).collect();
                format!("({}) => {}", params.join(", "), show(ret))
            }
            T::Var(v) if self.vars[*v].int => "integer".into(),
            T::Var(_) => "unknown".into(),
            T::Void | T::Never | T::Null | T::Bool | T::Int { .. } | T::Float(_) => NAMED[self.head(t).0 as usize].0.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> Ty {
        Types::named().find(|(known, _)| known.text() == name).expect("a built-in type").1
    }

    #[test]
    fn named_constants_match_the_table() {
        let expected = [("void", VOID), ("never", NEVER), ("null", NULL), ("bool", BOOL), ("i64", I64), ("u8", U8), ("f64", F64), ("string", STR), ("u64", U64)];
        for (name, ty) in expected {
            assert_eq!(named(name), ty, "{name}");
        }
    }

    #[test]
    fn integer_literals_adopt_the_type_they_meet() {
        let mut t = Types::new();
        let i32 = named("i32");
        let lit = t.var(true);
        let (xs, param) = (t.array(lit), t.array(i32));
        assert!(t.unify(xs, param));
        assert_eq!(t.resolve(xs), param);
        let free = t.var(true);
        assert_eq!(t.resolve(free), I64);
    }

    #[test]
    fn integer_variables_reject_other_types_in_either_order() {
        let mut t = Types::new();
        for ty in [STR, F64, BOOL] {
            let (a, b) = (t.var(true), t.var(true));
            assert!(!t.unify(a, ty) && !t.unify(ty, b));
        }
        let (any, int) = (t.var(false), t.var(true));
        assert!(t.unify(any, int) && !t.unify(any, STR));
    }

    #[test]
    fn a_type_cannot_contain_itself() {
        let mut t = Types::new();
        let v = t.var(false);
        let xs = t.array(v);
        assert!(!t.unify(v, xs));
    }

    #[test]
    fn only_lossless_widening_is_implicit() {
        let t = Types::new();
        for (a, b, ok) in [
            ("i32", "i64", true), ("u8", "i16", true), ("u32", "u64", true), ("i32", "f64", true), ("f32", "f64", true),
            ("i64", "i32", false), ("i8", "u16", false), ("u64", "i64", false), ("i64", "f64", false), ("i32", "f32", false),
        ] {
            assert_eq!(t.widens(named(a), named(b)), ok, "{a} to {b}");
        }
    }
}
