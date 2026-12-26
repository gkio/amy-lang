//! Syntax tree, stored in flat pools. Sugar such as `x++` is already lowered by the parser.
pub mod intern;
pub mod symbol;
use amy_common::pool::{Id, List, Pool};
use amy_common::source::Span;
use crate::intern::Name;

#[derive(Default)]
pub struct Ast {
    pub exprs: Pool<Expr>,
    pub fields: Pool<(Name, Id<Expr>)>,
    pub arrows: Pool<Arrow>,
    pub arms: Pool<Arm>,
    pub parts: Pool<Part>,
    pub signatures: Pool<Signature>,
    pub stmts: Pool<Stmt>,
    pub types: Pool<TyExpr>,
    /// Every name that is given a new value, passed as `mut` or has another `mut` name, with the
    /// offset where the name ends. In source order.
    pub changed: Vec<(u32, Name)>,
}

#[derive(Default)]
pub struct Module {
    pub ast: Ast,
    pub imports: Vec<Import>,
    pub funcs: Vec<Func>,
    pub structs: Vec<Struct>,
    pub enums: Vec<Enum>,
    pub unions: Vec<Union>,
    pub extends: Vec<Extend>,
    /// Top-level statements: the program body of the entry module, and constants.
    pub main: Vec<Stmt>,
    /// The constants among them that other files can use.
    pub exported: Vec<Name>,
    /// `extern library "z"`: what the `extern` functions of this file are in, besides the C library.
    pub libraries: Vec<Library>,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Library {
    pub name: Name,
    /// Whether it is a framework of macOS.
    pub framework: bool,
}

pub struct Import {
    /// What each name is called here, and where that is written.
    pub names: Vec<(Name, Span)>,
    /// What each is called in the file that it comes from: another name after `import { parse as parseDate }`.
    pub sources: Vec<Name>,
    pub path: Name,
    /// Whether those who import this file can have the names too: `export { a } from "./b"`.
    pub exported: bool,
    pub span: Span,
}

/// `T` or `T extends Shape`.
#[derive(Clone, Copy)]
pub struct TypeParam {
    pub name: Name,
    /// The interface that says what it can do.
    pub limit: Option<(Name, Span)>,
}

pub struct Struct {
    pub name: Name,
    /// `interface Shape { ... }`: only the methods matter, and they have no bodies. The one field is there so that nothing takes
    /// a value for one that can be copied or left alone.
    pub interface: bool,
    /// `ref struct`: its fields borrow what they are given, so nothing can keep it for longer than that.
    pub borrows: bool,
    /// `extern struct`: its fields are in memory as C has them, so that C can read it and get one.
    pub for_c: bool,
    pub tparams: Vec<TypeParam>,
    pub fields: Vec<Field>,
    pub methods: Vec<Func>,
    pub exported: bool,
    pub span: Span,
}

#[derive(Clone, Copy)]
pub struct Field {
    pub name: Name,
    pub ty: TyExpr,
    /// What a record has here that leaves the field out.
    pub default: Option<Id<Expr>>,
    /// The name.
    pub span: Span,
}

/// `enum Color { Red, Green }`: numbers with names, from 0.
pub struct Enum {
    pub name: Name,
    pub members: Vec<(Name, Span)>,
    pub exported: bool,
    pub span: Span,
}

/// `type Shape = Circle | Square`: one of several types.
pub struct Union {
    pub name: Name,
    pub tparams: Vec<TypeParam>,
    pub members: Vec<TyExpr>,
    pub exported: bool,
    pub span: Span,
}

/// `extend<T> T[] { ... }`: methods on an existing type.
pub struct Extend {
    pub tparams: Vec<TypeParam>,
    pub target: TyExpr,
    pub methods: Vec<Func>,
}

pub struct Func {
    pub name: Name,
    /// What C calls it. The same as `name`, except after `extern function a as b`.
    pub symbol: Name,
    pub tparams: Vec<TypeParam>,
    /// Methods carry `this` as their first parameter.
    pub params: Vec<Param>,
    /// How many of the first ones are variables of the top level that its body uses. Nobody wrote them.
    pub shared: usize,
    pub ret: Option<TyExpr>,
    /// Absent for `extern` functions that are written in C.
    pub body: Option<Block>,
    /// `extern` with a body: C can call it by its name.
    pub for_c: bool,
    /// Whether it takes any number of arguments after those, as `printf` does. Only `extern` functions can.
    pub variadic: bool,
    /// Whether some `return` carries a value. If none does, no inference is needed.
    pub returns_value: bool,
    /// Whether an error can leave it: it says `throws`, or has a `throw` or `try` that no `catch` handles.
    pub fails: bool,
    /// The type parameter that says whether it really does, as in `throws E`: not if that is `never`.
    pub error: Option<Name>,
    /// `function*`: its last parameter is the function that it calls with each value, `GIVE`, and it returns whether that
    /// always wanted more.
    pub generator: bool,
    pub exported: bool,
    pub span: Span,
}

/// What a generator hands its values to.
pub const GIVE: &str = "(give)";

/// What a loop with a pattern goes through. Its body starts with an `Unpack` of that.
pub const EACH: &str = "(each)";

pub struct Param {
    pub name: Name,
    pub mode: Mode,
    /// Absent only for `this` and for arrow parameters typed by context.
    pub ty: Option<TyExpr>,
    /// A literal to use when the caller leaves the argument out, or `__caller`.
    pub default: Option<Id<Expr>>,
    /// Whether the function may put another value in its place, rather than just change something in it.
    pub replaced: bool,
    /// Where it starts, and where its name is.
    pub span: Span,
    pub at: Span,
}

impl Param {
    /// Whether it takes a function that is only used during the call.
    pub fn takes_function(&self) -> bool {
        self.mode == Mode::Borrow && matches!(self.ty, Some(TyExpr { kind: TyKind::Fn(..), .. }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Borrow,
    Mut,
    Own,
}

#[derive(Clone, Copy)]
pub struct TyExpr {
    pub kind: TyKind,
    pub span: Span,
}

#[derive(Clone, Copy)]
pub enum TyKind {
    Name(Name, List<TyExpr>),
    Array(Id<TyExpr>),
    /// `[A, B]`
    Tuple(List<TyExpr>),
    /// `T[4]`: this many items, stored in place.
    Fixed(Id<TyExpr>, u64),
    /// `T | null`
    Null(Id<TyExpr>),
    /// `ref T`: a borrow. Legal only in return types and local annotations.
    Ref(Id<TyExpr>),
    /// `(x: T) => U`. A parameter that is neither `mut` nor `own` only borrows the function.
    Fn(Id<Signature>),
    /// `own T`: what the function gets becomes its own. Legal only in the type of a function.
    Own(Id<TyExpr>),
    /// `mut T`: the function can change what it gets. Legal only in the type of a function.
    Mut(Id<TyExpr>),
    /// The type of a function that C calls, and whether it can be `null`. A parameter of an `extern` function has it
    /// that is written like one that takes a function.
    ForC(Id<Signature>, bool),
}

/// The type of a function, `(x: T) => U throws E`.
pub struct Signature {
    pub params: List<TyExpr>,
    pub ret: Id<TyExpr>,
    /// The type parameter that becomes `Error` if the function that is passed can fail, and `never` if not.
    /// Without one, it must not fail.
    pub error: Option<Name>,
}

pub type Block = List<Stmt>;

#[derive(Clone, Copy)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bind {
    Const,
    Let,
    /// `mut p = place`: an exclusive borrow.
    Mut,
}

/// The names of variables are stored as expressions, which know their place.
#[derive(Clone, Copy)]
pub enum StmtKind {
    Let { bind: Bind, name: Id<Expr>, ty: Option<Id<TyExpr>>, init: Option<Id<Expr>> },
    /// `const { x, y: [a, b] } = init`. The pattern is what an expression with the same text would be. The names it declares are
    /// `Ident`s.
    Unpack { bind: Bind, pattern: Id<Expr>, ty: Option<Id<TyExpr>>, init: Id<Expr> },
    Expr(Id<Expr>),
    If(Id<Expr>, Block, Block),
    While(Id<Expr>, Block),
    For { init: Option<Id<Stmt>>, cond: Option<Id<Expr>>, step: Option<Id<Expr>>, body: Block },
    ForOf { bind: Bind, name: Id<Expr>, iter: Id<Expr>, body: Block },
    /// `for (const k in x)`: unrolled over the fields of a struct at compile time.
    ForIn { name: Id<Expr>, object: Id<Expr>, body: Block },
    Switch(Id<Expr>, List<Arm>),
    Return(Option<Id<Expr>>),
    /// The number says how many loops further out the one is that this leaves or goes on with. It is 0 without a label.
    Break(usize),
    Continue(usize),
    Throw(Id<Expr>),
    /// The name is that of the error, if the handler uses it.
    Try { body: Block, name: Option<Id<Expr>>, handler: Block },
    Block(Block),
    Unsafe(Block),
}

/// `case a: case b: ...` in a `switch`, or `default: ...`, which has no cases.
pub struct Arm {
    pub cases: Vec<Case>,
    pub body: Block,
    pub span: Span,
}

/// `case label if (guard):`
#[derive(Clone, Copy)]
pub struct Case {
    pub label: Label,
    pub guard: Option<Id<Expr>>,
    pub span: Span,
}

#[derive(Clone, Copy)]
pub enum Label {
    Type(TyExpr),
    /// A value, or the name of a type. Which one it is depends on what the name stands for. Within another label, it can also
    /// be a new name.
    Value(Id<Expr>),
    /// A new name for a part, as `x` in `{ x }`.
    Name(Id<Expr>),
    /// `Circle { radius: 1 }`
    Of(Id<TyExpr>, List<Part>, Span),
    /// `{ x: 1, y }`
    Object(List<Part>, Span),
    /// `[0, { x }]`. One in which all parts are values is a value as well.
    Tuple(List<Part>, Span),
}

/// What a label asks of a part. Those of a tuple have no names.
#[derive(Clone, Copy)]
pub struct Part {
    pub name: Name,
    pub label: Label,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UnOp {
    Neg,
    Not,
    BitNot,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BinOp {
    Add, Sub, Mul, Div, Rem,
    And, Or, Xor, Shl, Shr,
    Eq, Ne, Lt, Le, Gt, Ge,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Logic {
    And,
    Or,
    /// `a ?? b`
    Coalesce,
}

#[derive(Clone, Copy)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

pub struct Arrow {
    pub params: Vec<Param>,
    pub ret: Option<TyExpr>,
    pub body: Block,
    /// Whether its body returns a value somewhere.
    pub returns_value: bool,
    /// Whether it is the block after a call, as in `row { ... }`, and not among the arguments.
    pub follows: bool,
}

#[derive(Clone, Copy)]
pub enum ExprKind {
    Int(u64),
    Float(f64),
    Str(Name),
    /// What `embedBytes` read from a file.
    Bytes(&'static Vec<u8>),
    Template(List<Expr>),
    Bool(bool),
    Null,
    This,
    Ident(Name),
    /// Nothing, where an expression belongs. Only in a file that someone is still writing.
    Missing,
    Array(List<Expr>),
    Object(List<(Name, Id<Expr>)>),
    Arrow(Id<Arrow>),
    Unary(UnOp, Id<Expr>),
    Binary(BinOp, Id<Expr>, Id<Expr>),
    Logic(Logic, Id<Expr>, Id<Expr>),
    Assign(Option<BinOp>, Id<Expr>, Id<Expr>),
    Cond(Id<Expr>, Id<Expr>, Id<Expr>),
    Cast(Id<Expr>, Id<TyExpr>),
    /// `a instanceof T`
    Is(Id<Expr>, Id<TyExpr>),
    Member(Id<Expr>, Name),
    Index(Id<Expr>, Id<Expr>),
    Call(Id<Expr>, List<Expr>),
    /// The `f<T>` of `f<T>(x)`; only ever a callee.
    Generic(Id<Expr>, List<TyExpr>),
    New(Id<TyExpr>, List<Expr>),
    /// `mut x`; only ever an argument.
    Mut(Id<Expr>),
    /// The argument for the parameter with this name, as an attribute of an element is one: `<Card title="Sound">`.
    Named(Name, Id<Expr>),
    /// `try a`: if something in `a` fails, the error leaves the function. `try a catch b` is `b` then.
    Try(Id<Expr>, Option<Id<Expr>>),
}

// Every node counts: a large program has millions.
const _: () = assert!(size_of::<Expr>() == 24 && size_of::<TyExpr>() == 24 && size_of::<Stmt>() <= 32);
