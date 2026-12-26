//! Typed program: names resolved, generics instantiated, sugar gone. The ownership checker and
//! the code generator both walk this one tree.
pub mod types;
use amy_ast::{BinOp, UnOp};
use amy_ast::intern::Name;
use amy_common::source::Span;
use crate::types::Ty;

pub type L = usize;
pub type B = Box<E>;

#[derive(Clone)]
pub struct E {
    pub k: K,
    pub ty: Ty,
    pub span: Span,
}

/// A program is mostly made of these, so each byte more shows in the memory of the compiler.
const _: () = assert!(size_of::<E>() == 64);

/// `Local`, `Field`, `Index`, `Member` and `Deref` are places. Using a place as a value copies
/// it, or moves it when its type owns memory; `Borrow` takes its address instead.
#[derive(Clone)]
pub enum K {
    Int(i128),
    Float(f64),
    Bool(bool),
    Str(Name),
    /// A `u8[]` in a table.
    Bytes(&'static Vec<u8>),
    Null,
    Void,
    Local(L),
    Field(B, usize),
    Index(B, B),
    /// The value in a choice that is known to be this one of its members. `T | null` is a choice with one member.
    Member(B, usize),
    Deref(B),
    /// The flag is true for an exclusive borrow.
    Borrow(B, bool),
    Un(UnOp, B),
    Bin(BinOp, B, B),
    Cast(B),
    /// Whether a raw pointer is null.
    IsNull(B),
    /// Whether a choice is this one of its members.
    IsMember(B, usize),
    /// A borrow made from an address and a length.
    View(B, B),
    Call(Callee, Vec<E>),
    Intrinsic(Intrinsic, Ty, Vec<E>),
    /// The address of a function, an index into `Program::functions`, and whether another thread will call it.
    Code(usize, bool),
    /// The address of a function that C can call, also an index. If that is an arrow function, it is in the list until
    /// its types are settled.
    ForC(usize, Vec<E>),
    /// Field index and value, in source order.
    Struct(Vec<(usize, E)>),
    /// The items of an array in a table. Elsewhere, code fills the array.
    Items(Vec<E>),
    /// A borrow of an entry of `Program::tables`.
    Table(usize),
    /// A constant that is made of others, named in the value of another one. Its type can still depend on what that is used
    /// for. The checker replaces it by the value as soon as the types are settled, so nothing after that sees one.
    Constant(usize),
    /// A choice that is this one of its members, and the value of that.
    Choice(usize, B),
    /// An arrow function: borrows of the outer variables it uses, or copies of numbers. Its type says which function
    /// it is.
    Closure(Vec<E>),
    /// A function that is kept: its index into `Program::functions`, and the closure it was made from, whose captures
    /// are values that it takes with it.
    Keep(usize, B),
    Assign(B, B),
    /// Drops what the place holds, then assigns.
    Replace(B, B),
    Drop(B),
    /// Frees the box of a `Member` whose value was moved out of it.
    Free(B),
    OpAssign(BinOp, B, B),
    Let(L, Option<B>),
    If(B, B, B),
    Loop { cond: B, step: B, body: B },
    Block(Vec<E>),
    /// Statements followed by a value.
    Seq(Vec<E>, B),
    Return(Option<B>),
    /// The number says how many loops further out the one is that this leaves or goes on with.
    Break(usize),
    Continue(usize),
    /// Runs the function from its start, once its parameters have new values. See `again.rs` in `amy_checker`.
    Again,
    /// Leaves with the error in the local.
    Throw(L),
    /// The value of a call that can fail. If it did, the error is in the local, and the last part runs, which
    /// never finishes.
    Check(B, L, B),
    /// The first part, or the second if an error leaves the first.
    Catch(B, B),
}

#[derive(Clone)]
pub struct Pending {
    pub decl: usize,
    pub targs: Vec<Ty>,
}

#[derive(Clone)]
pub enum Callee {
    /// A generic call whose type arguments may still contain variables. In a box, since only few are there at a time, and this
    /// would make every `E` larger.
    Pending(Box<Pending>),
    /// Index into `Program::functions`.
    Fn(usize),
    /// Index into `Program::externs`.
    Extern(usize),
    /// Whichever function the first argument borrows, which is a kept one.
    Kept,
}

/// What the code generator offers as functions of C, since it takes special instructions. They do nothing that anybody else
/// could notice.
pub const SPECIAL_NAMES: [&str; 14] = ["amy_same", "amy_marks", "amy_words", "amy_between", "amy_foresee", "amy_digits", "amy_leadingZeros", "amy_trailingZeros", "amy_plainText", "amy_escapes", "amy_widen", "amy_spaces", "amy_arePlain", "amy_matches"];

/// The primitives unsafe code is built on, applied to a type or a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Intrinsic {
    Size,
    NeedsDrop,
    /// A value whose memory is all zeros, whatever type is wanted. An array, a text or a map is empty then, and
    /// `T | null` is null.
    Zero,
    /// An array of a fixed length that nobody filled. Each byte has to be written before it is read.
    Uninit,
    /// Moves the value out and leaves the place as if it were empty.
    Read,
    /// Fills an empty place, dropping nothing.
    Write,
    Drop,
    /// Ends a variable without freeing what is in it.
    Forget,
    Address,
    /// Keeps the enclosing function out of its callers.
    NoInline,
    /// The same, and says that the enclosing function is hardly ever called, so that its callers are made for the other ways.
    Rare,
    /// For what a busy caller needs now and then, and sometimes always the first time. It leaves nearly all registers as they
    /// are, so that callers do not have to save what they keep there, and a condition in front of a call is seldom true.
    Apart,
    /// Puts the enclosing function into all of its callers.
    Inline,
    /// The address of the function that a call would run, for another thread. The arguments only say which one it is.
    Code,
    /// The same, if having the address is no reason to expect other threads.
    CodeHere,
    /// The address of what runs a light task without a stack of its own, or null if it needs one. See `tasks.rs` in `amy_codegen`.
    Flat,
    /// Whether the program can start threads. What it asks for is left out of all others.
    Threaded,
    /// Whether this runs on a stack of its own, and not as a part of a light task without one.
    Stack,
}

#[derive(Clone, Copy)]
pub struct Local {
    pub name: Name,
    pub ty: Ty,
    pub binding: Binding,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Binding {
    /// Cannot be changed. Borrows when initialized with a place whose value has an owner.
    Const,
    /// A `let`, or a parameter that is `own`.
    Let,
    /// Holds an argument or a borrow, neither of which can be replaced.
    Fixed,
    /// Stands for an outer variable that an arrow function uses.
    Captured,
    /// The same in a function that is kept, which has the value for itself.
    Taken,
    /// Added by the compiler.
    Temporary,
}

/// A function instance.
pub struct Function {
    pub params: Vec<L>,
    pub ret: Ty,
    pub locals: Vec<Local>,
    pub code: E,
    /// Whether it returns an error, or null, next to its value.
    pub fails: bool,
    /// Whether an `Again` is in it.
    pub repeats: bool,
}

macro_rules! children {
    ($e:expr, $f:expr, $iter:ident) => {
        match $e {
            K::Int(_) | K::Float(_) | K::Bool(_) | K::Str(_) | K::Bytes(_) | K::Null | K::Void | K::Local(_) | K::Code(..) | K::Table(_) | K::Constant(_)
            | K::Let(_, None) | K::Return(None) | K::Break(_) | K::Continue(_) | K::Again | K::Throw(_) => {}
            K::Field(a, _) | K::Member(a, _) | K::Deref(a) | K::Borrow(a, _) | K::Un(_, a) | K::Cast(a) | K::IsNull(a)
            | K::IsMember(a, _) | K::Choice(_, a) | K::Keep(_, a) | K::Drop(a) | K::Free(a) | K::Let(_, Some(a)) | K::Return(Some(a)) => $f(a),
            K::Index(a, b) | K::View(a, b) | K::Bin(_, a, b) | K::Assign(a, b) | K::Replace(a, b) | K::OpAssign(_, a, b)
            | K::Check(a, _, b) | K::Catch(a, b) => {
                $f(a);
                $f(b);
            }
            K::If(a, b, c) | K::Loop { cond: a, body: b, step: c } => {
                $f(a);
                $f(b);
                $f(c);
            }
            K::Call(_, xs) | K::Intrinsic(_, _, xs) | K::Block(xs) | K::Closure(xs) | K::Items(xs) | K::ForC(_, xs) => xs.$iter().for_each($f),
            K::Struct(xs) => xs.$iter().for_each(|(_, x)| $f(x)),
            K::Seq(xs, x) => {
                xs.$iter().for_each(&mut *$f);
                $f(x);
            }
        }
    };
}

impl E {
    /// Visits direct children in evaluation order.
    pub fn each<'a>(&'a self, f: &mut dyn FnMut(&'a E)) {
        children!(&self.k, f, iter)
    }

    pub fn each_mut(&mut self, f: &mut dyn FnMut(&mut E)) {
        children!(&mut self.k, f, iter_mut)
    }

    /// Whether an error can come out of this, or be handled in it.
    pub fn can_fail(&self) -> bool {
        let mut found = matches!(self.k, K::Throw(_));
        self.each(&mut |child| found |= child.can_fail());
        found
    }

    /// Where the first part of it is that somebody wrote.
    pub fn first_span(&self) -> Option<Span> {
        if self.span != Span::default() {
            return Some(self.span);
        }
        let mut found = None;
        self.each(&mut |child| found = found.or_else(|| child.first_span()));
        found
    }

    pub fn is_place(&self) -> bool {
        matches!(self.k, K::Local(_) | K::Field(..) | K::Index(..) | K::Member(..) | K::Deref(_))
    }
}
