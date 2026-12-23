//! Typed IR to textual LLVM IR. Locals live in stack slots; LLVM turns them into registers.
use crate::ast::{BinOp, UnOp};
use crate::check::{Extern, Program};
use crate::hir::{Callee, Function, Intrinsic, E, K};
use crate::layout::{layouts, scalar, sharing, Layout};
use crate::powers::powers_of_ten;
use crate::source::{Sources, Span};
use crate::types::{Ty, BOOL, NEVER, T, VOID};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

/// Everything a program needs besides its own code: a way to stop with a message.
const PRELUDE: &str = "
define internal void @amy.panic(ptr %text, i64 %len) cold noinline noreturn nounwind {
  call void @amy.finish()
  %n = call i64 @write(i32 2, ptr %text, i64 %len)
  call void @_exit(i32 101)
  unreachable
}
";

/// The LLVM type of a borrowed array or string.
const VIEW: &str = "{ ptr, i64 }";

/// What the standard library declares as `extern` but gets from here: an argument of the program as
/// C text, or null after the last, the upper half of a 128-bit product, the number of zeros at either end
/// of a number, the places where new boxes come from, how many of the next 16 bytes can be copied into or out of JSON text as they are, the
/// `Output` of the program, and the random numbers for hashes.
const HELPERS: &str = "
@amy.output = internal global [7 x i64] zeroinitializer
define internal ptr @amy_output() alwaysinline nounwind { ret ptr @amy.output }
@amy.secrets = internal global [2 x i64] zeroinitializer
define internal ptr @amy_secrets() alwaysinline nounwind { ret ptr @amy.secrets }
@amy.shelves = internal global [129 x [2 x ptr]] zeroinitializer
define internal ptr @amy_shelves() alwaysinline nounwind { ret ptr @amy.shelves }
@amy.arguments = internal global ptr null
define internal ptr @amy_argument(i64 %i) nounwind {
  %arguments = load ptr, ptr @amy.arguments
  %place = getelementptr ptr, ptr %arguments, i64 %i
  %argument = load ptr, ptr %place
  ret ptr %argument
}
define internal i64 @amy_plainText(ptr %text) alwaysinline nounwind {
  %bytes = load <16 x i8>, ptr %text, align 1
  %quote = icmp eq <16 x i8> %bytes, <i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34>
  %backslash = icmp eq <16 x i8> %bytes, <i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92>
  %control = icmp ult <16 x i8> %bytes, <i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32>
  %either = or <16 x i1> %quote, %backslash
  %special = or <16 x i1> %either, %control
  %mask = bitcast <16 x i1> %special to i16
  %wide = zext i16 %mask to i64
  %bounded = or i64 %wide, 65536
  %count = call i64 @llvm.cttz.i64(i64 %bounded, i1 true)
  ret i64 %count
}
define internal i64 @amy_highHalf(i64 %a, i64 %b) alwaysinline nounwind {
  %x = zext i64 %a to i128
  %y = zext i64 %b to i128
  %product = mul nuw i128 %x, %y
  %shifted = lshr i128 %product, 64
  %half = trunc nuw i128 %shifted to i64
  ret i64 %half
}
declare i64 @llvm.ctlz.i64(i64, i1)
declare i64 @llvm.cttz.i64(i64, i1)
define internal i64 @amy_leadingZeros(i64 %n) alwaysinline nounwind {
  %count = call i64 @llvm.ctlz.i64(i64 %n, i1 false)
  ret i64 %count
}
define internal i64 @amy_trailingZeros(i64 %n) alwaysinline nounwind {
  %count = call i64 @llvm.cttz.i64(i64 %n, i1 false)
  ret i64 %count
}
";

/// The function returning the table that `powers_of_ten` makes. Few programs need it.
const POWERS: &str = "amy_powersOfTen";

/// The entry point.
const MAIN: &str = "
define i32 @main(i32 %count, ptr %arguments) nounwind {
  store ptr %arguments, ptr @amy.arguments
  %status = call i32 @amy.main()
  call void @amy.finish()
  ret i32 %status
}
";

/// The entry point of a sanitized program, which also checks that everything was freed.
const SANITIZED_MAIN: &str = "
declare i64 @__sanitizer_get_current_allocated_bytes()
@amy.leak = private unnamed_addr constant [33 x i8] c\"error: some memory was not freed\\0A\"
define i32 @main(i32 %count, ptr %arguments) nounwind {
  store ptr %arguments, ptr @amy.arguments
  %before = call i64 @__sanitizer_get_current_allocated_bytes()
  %status = call i32 @amy.main()
  call void @amy.finish()
  %after = call i64 @__sanitizer_get_current_allocated_bytes()
  %leaks = icmp ne i64 %before, %after
  br i1 %leaks, label %leak, label %clean
leak:
  call void @amy.panic(ptr @amy.leak, i64 33)
  unreachable
clean:
  ret i32 %status
}
";

/// `sanitize` makes the program check its own memory accesses while it runs.
pub fn generate(program: &Program, sources: &Sources, sanitize: bool) -> String {
    let layouts = layouts(&program.types, &program.shapes);
    let sharing = sharing(&program.types, &program.shapes);
    let attributes = if sanitize { "nounwind sanitize_address" } else { "nounwind" };
    let mut g = Gen { p: program, sanitize, attributes, layouts, sharing, sources, module: PRELUDE.to_string() + HELPERS, strings: 0, declared: HashSet::from(["amy_argument", "amy_output", "amy_secrets", "amy_highHalf", "amy_leadingZeros", "amy_trailingZeros", "amy_plainText", "amy_onX86", "amy_neverWait", "amy_shelves", "amy_hasPages", POWERS].map(String::from)), known: HashSet::new(), wanted: Vec::new(), code: Code::default() };
    g.declare("write", "i64 @write(i32, ptr, i64)");
    g.declare("_exit", "void @_exit(i32) noreturn");
    g.system();
    for external in &program.externs {
        g.external(external);
    }
    g.function("@amy.main", &program.main, Exit::Status);
    let finish = g.symbol(program.finish);
    g.want(Wanted::Function(program.finish));
    g.module.push_str(&format!("define internal void @amy.finish() alwaysinline nounwind {{ call void {finish}() ret void }}\n"));
    // Only what the program can reach. Generating one function can ask for more.
    while let Some(id) = g.wanted.pop() {
        match id {
            Wanted::Function(id) => {
                let f = &program.functions[id];
                g.function(&g.symbol(id), f, if f.fails { Exit::Error } else { Exit::Value });
            }
            Wanted::Drop(ty) => g.drop_function(ty, false),
            Wanted::DropBox(ty) => g.drop_function(ty, true),
        }
    }
    if g.module.contains(&format!("@{POWERS}(")) {
        g.powers();
    }
    g.module.push_str(if sanitize { SANITIZED_MAIN } else { MAIN });
    g.module.push_str(TAGS);
    g.module
}

struct Gen<'a> {
    p: &'a Program,
    sanitize: bool,
    /// Attributes of every generated function.
    attributes: &'static str,
    layouts: HashMap<Ty, Layout>,
    /// Types whose values can be where one of another type was.
    sharing: HashSet<Ty>,
    sources: &'a Sources,
    module: String,
    strings: u32,
    declared: HashSet<String>,
    /// Functions called so far, and those among them still to be generated.
    known: HashSet<Wanted>,
    wanted: Vec<Wanted>,
    code: Code,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Wanted {
    /// Index into `Program::functions`.
    Function(usize),
    /// The function dropping values of a type.
    Drop(Ty),
    /// The same for a value in a box, which it frees as well.
    DropBox(Ty),
}

/// What a function returns.
#[derive(Clone, Copy, Default, PartialEq)]
enum Exit {
    #[default]
    Value,
    /// Its value, if it has one that fits in registers, and then the address of an error, or null.
    Error,
    /// The status of the program. An error is reported right here.
    Status,
}

/// The function being generated.
#[derive(Default)]
struct Code {
    exit: Exit,
    /// Its LLVM return type.
    returned: String,
    /// Kept apart from the body because LLVM only promotes slots allocated on entry.
    slots: String,
    body: String,
    /// Whether the function should stay out of its callers.
    no_inline: bool,
    names: u32,
    /// The label instructions are currently being added under.
    block: String,
    /// Targets of `break` and `continue` for each enclosing loop.
    loops: Vec<(String, String)>,
    /// Where an error goes, for each enclosing `catch`.
    handlers: Vec<String>,
}

/// Changing a number, in an array or in a struct, changes neither the address nor the length of any array.
/// LLVM cannot see that by itself and would read both again after every change. Memory accesses without one
/// of these tags may still touch anything.
const HEADER: &str = ", !tbaa !3";
const NUMBER: &str = ", !tbaa !4";
/// The first way of a branch is hardly ever taken.
const UNLIKELY: &str = ", !prof !5";
const TAGS: &str = r#"
!0 = !{!"memory"}
!1 = !{!"address or length of an array", !0}
!2 = !{!"number", !0}
!3 = !{!1, !1, i64 0}
!4 = !{!2, !2, i64 0}
!5 = !{!"branch_weights", i32 1, i32 2000}
"#;

/// Whether the body of a loop uses arrays inside of arrays. Not if it contains a loop itself: that one matters
/// more, and generating both twice would double the code at every level.
fn looks_up_rows(body: &E) -> bool {
    fn in_array(place: &E) -> bool {
        match &place.k {
            K::Index(..) => true,
            K::Field(base, _) | K::Member(base, _) | K::Deref(base) | K::Borrow(base, _) => in_array(base),
            _ => false,
        }
    }
    fn visit(e: &E, found: &mut bool) -> bool {
        *found |= matches!(&e.k, K::Index(array, _) if in_array(array));
        let mut innermost = !matches!(e.k, K::Loop { .. });
        e.each(&mut |child| innermost &= visit(child, found));
        innermost
    }
    let mut found = false;
    visit(body, &mut found) && found
}

macro_rules! emit {
    ($g:expr, $($text:tt)*) => {{
        $g.code.body.push_str("  ");
        writeln!($g.code.body, $($text)*).unwrap();
    }};
}

impl Gen<'_> {
    // ---- module level ----

    /// What differs between systems. `fcntl` takes any number of arguments, which functions
    /// declared in Amy cannot.
    fn system(&mut self) {
        let x86 = cfg!(target_arch = "x86_64");
        // Sets the flags of a file to `O_NONBLOCK`.
        let flag = if cfg!(target_os = "linux") { 0x800 } else { 4 };
        self.declare("fcntl", "i32 @fcntl(i32, i32, ...)");
        writeln!(self.module, "define internal i1 @amy_onX86() alwaysinline nounwind {{\n  ret i1 {x86}\n}}").unwrap();
        let threads = self.p.externs.iter().any(|e| e.name.text() == "pthread_create");
        writeln!(self.module, "define internal i1 @amy_hasPages() alwaysinline nounwind {{\n  ret i1 {}\n}}", !threads && !self.sanitize).unwrap();
        writeln!(self.module, "define internal i32 @amy_neverWait(i32 %file) nounwind {{\n  %result = call i32 (i32, i32, ...) @fcntl(i32 %file, i32 4, i32 {flag})\n  ret i32 %result\n}}").unwrap();
    }

    /// Each power is stored as its upper and then its lower half.
    fn powers(&mut self) {
        let halves: Vec<String> = powers_of_ten().iter().flat_map(|p| [(p >> 64) as u64, *p as u64]).map(|half| format!("i64 {half}")).collect();
        writeln!(self.module, "@amy.powers = private unnamed_addr constant [{} x i64] [{}]", halves.len(), halves.join(", ")).unwrap();
        writeln!(self.module, "define internal ptr @{POWERS}() alwaysinline nounwind {{\n  ret ptr @amy.powers\n}}").unwrap();
    }

    fn symbol(&self, id: usize) -> String {
        format!("@\"{}.{id}\"", self.p.names[id])
    }

    fn want(&mut self, function: Wanted) {
        if self.known.insert(function) {
            self.wanted.push(function);
        }
    }

    fn declare(&mut self, name: &str, prototype: &str) {
        if self.declared.insert(name.to_string()) {
            writeln!(self.module, "declare {prototype}").unwrap();
        }
    }

    fn external(&mut self, e: &Extern) {
        let params: Vec<_> = e.params.iter().map(|t| format!("{}{}", self.ll(*t), self.extension(*t))).collect();
        let (ext, ret) = (self.extension(e.ret), self.ll(e.ret));
        self.declare(e.name.text(), &format!("{ext} {ret} @{}({})", e.name, params.join(", ")));
    }

    fn function(&mut self, symbol: &str, f: &Function, exit: Exit) {
        let returned = if exit == Exit::Status { "i32".into() } else { self.returned(f.ret, f.fails) };
        self.code = Code { exit, returned, block: "entry".into(), ..Code::default() };
        for (l, local) in f.locals.iter().enumerate() {
            self.slot(&format!("%s{l}"), local.ty);
        }
        let mut params = Vec::new();
        if let Some(Layout { size, align, .. }) = self.layout(f.ret) {
            params.push(format!("ptr noalias nocapture align {align} dereferenceable({size}) %ret"));
        }
        // A returned borrow is the one way a borrowed address can outlive the call.
        let returns_borrow = self.p.types.is_borrow(f.ret);
        let captures = if returns_borrow { "" } else { " nocapture" };
        for l in &f.params {
            let (ty, slot) = (f.locals[*l].ty, format!("%s{l}"));
            if self.ll(ty) == VIEW {
                // Two parameters, since only a plain pointer can be promised not to alias.
                params.push(format!("ptr{}{captures} %p{l}, i64 %p{l}.length", self.promises(ty)));
                emit!(self, "store ptr %p{l}, ptr {slot}");
                let length = self.offset(&slot, 8);
                emit!(self, "store i64 %p{l}.length, ptr {length}");
            } else {
                let captures = if self.promises(ty).is_empty() { "" } else { captures };
                params.push(format!("{}{}{captures} %p{l}", self.ll(ty), self.promises(ty)));
                self.store(ty, &format!("%p{l}"), &slot, "");
            }
        }
        self.value(&f.code);
        if f.code.ty == NEVER {
            emit!(self, "unreachable");
        } else {
            self.leave(VOID, "");
        }
        if exit == Exit::Error {
            self.exit(f.ret);
        }
        let params = params.join(", ");
        let Code { returned, slots, body, no_inline, .. } = &self.code;
        // `cold` spreads: LLVM also gives it to every function that always calls a cold one, and
        // optimises those for size. So only what ends the program may have it.
        let inlining = match f.ret {
            NEVER => "cold noinline ",
            _ if *no_inline => "noinline ",
            _ => "",
        };
        write!(self.module, "\ndefine internal {returned} {symbol}({params}) {inlining}{} {{\nentry:\n{slots}{body}}}\n", self.attributes).unwrap();
    }

    /// A private constant holding `text`.
    fn string(&mut self, text: &str) -> String {
        let name = format!("@text.{}", self.strings);
        self.strings += 1;
        let mut bytes = String::new();
        for b in text.bytes() {
            match b {
                b'"' | b'\\' | 0..=31 | 127.. => write!(bytes, "\\{b:02X}").unwrap(),
                _ => bytes.push(b as char),
            }
        }
        writeln!(self.module, "{name} = private unnamed_addr constant [{} x i8] c\"{bytes}\"", text.len()).unwrap();
        name
    }

    // ---- types ----

    /// The layout of a struct type. Struct values are handled by address; everything else fits
    /// in a register.
    fn layout(&self, t: Ty) -> Option<&Layout> {
        self.layouts.get(&t)
    }

    fn size(&self, t: Ty) -> u64 {
        self.layout(t).map_or_else(|| scalar(&self.p.types, t).unwrap().0, |l| l.size)
    }

    /// The LLVM return type. Structs are written through a pointer the caller passes first.
    fn returned(&self, t: Ty, fails: bool) -> String {
        match if self.layout(t).is_some() { "void" } else { self.ll(t) } {
            "void" if fails => "ptr".into(),
            ty if fails => format!("{{ {ty}, ptr }}"),
            ty => ty.into(),
        }
    }

    fn ll(&self, t: Ty) -> &'static str {
        match self.p.types.kind(t) {
            T::Void | T::Never => "void",
            T::Bool => "i1",
            T::Int { bits: 8, .. } | T::Enum(_) => "i8",
            T::Int { bits: 16, .. } => "i16",
            T::Int { bits: 32, .. } => "i32",
            T::Int { .. } => "i64",
            T::Float(32) => "float",
            T::Float(_) => "double",
            T::Ref(inner) if self.p.types.is_slice(*inner) => VIEW,
            T::Ptr(_) | T::Ref(_) | T::Mut(_) | T::Struct(..) | T::Option(_) | T::Union(..) | T::Closure(..) => "ptr",
            t => unreachable!("no value has type {t:?}"),
        }
    }

    /// What the ownership rules guarantee about a borrowed parameter, for LLVM to rely on.
    /// Nothing else changes the memory during the call, and only a `mut` borrow changes it.
    fn promises(&self, t: Ty) -> String {
        let (inner, access) = match *self.p.types.kind(t) {
            T::Ref(inner) => (inner, " readonly"),
            T::Mut(inner) => (inner, ""),
            _ => return String::new(),
        };
        if self.ll(t) == VIEW {
            // An empty array may have no items to point at.
            return format!(" noalias{access}");
        }
        let (size, align) = self.layout(inner).map_or_else(|| scalar(&self.p.types, inner).unwrap(), |l| (l.size, l.align));
        format!(" noalias{access} align {align} dereferenceable({size})")
    }

    /// C callers extend small integers to a full register, and callees rely on it.
    fn extension(&self, t: Ty) -> &'static str {
        match self.p.types.kind(t) {
            T::Int { bits: 8 | 16, signed: true } => " signext",
            T::Int { bits: 8 | 16, .. } | T::Bool | T::Enum(_) => " zeroext",
            _ => "",
        }
    }

    // ---- instructions ----

    fn name(&mut self, prefix: &str) -> String {
        self.code.names += 1;
        format!("{prefix}{}", self.code.names)
    }

    fn slot(&mut self, name: &str, ty: Ty) {
        let ty = match self.layout(ty) {
            Some(l) => format!("[{} x i8], align {}", l.size, l.align),
            None => self.ll(ty).to_string(),
        };
        writeln!(self.code.slots, "  {name} = alloca {ty}").unwrap();
    }

    fn temporary(&mut self, ty: Ty) -> String {
        let name = self.name("%t");
        self.slot(&name, ty);
        name
    }

    /// Emits an instruction that produces a value.
    fn op(&mut self, instruction: std::fmt::Arguments) -> String {
        let name = self.name("%v");
        emit!(self, "{name} = {instruction}");
        name
    }

    fn label(&mut self, label: String) {
        writeln!(self.code.body, "{label}:").unwrap();
        self.code.block = label;
    }

    /// Ends the block. Whatever follows is unreachable but still needs a block to live in.
    fn terminate(&mut self, instruction: std::fmt::Arguments) {
        emit!(self, "{instruction}");
        self.unreachable();
    }

    /// Starts a block for what follows the end of one.
    fn unreachable(&mut self) -> String {
        let dead = self.name("dead");
        self.label(dead);
        String::new()
    }

    /// Returns from a function that did not fail.
    fn leave(&mut self, ty: Ty, value: &str) {
        let ty = self.ll(ty);
        match self.code.exit {
            Exit::Status => emit!(self, "ret i32 0"),
            Exit::Value => emit!(self, "ret {ty} {value}"),
            Exit::Error => {
                if ty != "void" {
                    emit!(self, "store {ty} {value}, ptr %value");
                }
                emit!(self, "store ptr null, ptr %error");
                emit!(self, "br label %exit");
            }
        }
    }

    /// Returns from a function that failed.
    fn throw(&mut self, error: &str, span: Span) {
        match self.code.exit {
            Exit::Value => unreachable!("the checker marks functions that can fail"),
            Exit::Error => {
                emit!(self, "store ptr {error}, ptr %error");
                emit!(self, "br label %exit");
            }
            Exit::Status => {
                let line = self.sources.line(span);
                let (text, report) = (self.string(&line), self.symbol(self.p.report));
                self.want(Wanted::Function(self.p.report));
                emit!(self, "call void {report}(ptr {error}, ptr {text}, i64 {})", line.len());
                emit!(self, "ret i32 1");
            }
        }
    }

    /// The one place where a function that can fail returns. This way LLVM sees that there is no value after an
    /// error, and passes on what a call returned without looking at it again.
    fn exit(&mut self, ty: Ty) {
        let returned = self.code.returned.clone();
        self.code.slots.push_str("  %error = alloca ptr\n");
        self.label("exit".into());
        let error = self.op(format_args!("load ptr, ptr %error"));
        if returned == "ptr" {
            return emit!(self, "ret ptr {error}");
        }
        self.slot("%value", ty);
        let ty = self.ll(ty);
        let value = self.op(format_args!("load {ty}, ptr %value"));
        let half = self.op(format_args!("insertvalue {returned} poison, {ty} {value}, 0"));
        let both = self.op(format_args!("insertvalue {returned} {half}, ptr {error}, 1"));
        emit!(self, "ret {returned} {both}");
    }

    /// A call that can fail, and what happens then.
    fn check(&mut self, call: &E, error: usize, failed: &E, into: Option<&str>) -> String {
        let K::Call(callee, args) = &call.k else { unreachable!("only calls are checked") };
        let result = self.call(callee, args, call.ty, into);
        let returned = self.returned(call.ty, true);
        let alone = returned == "ptr";
        let raised = if alone { result.clone() } else { self.op(format_args!("extractvalue {returned} {result}, 1")) };
        let bad = self.op(format_args!("icmp ne ptr {raised}, null"));
        let [no, yes] = ["failed", "worked"].map(|l| self.name(l));
        emit!(self, "br i1 {bad}, label %{no}, label %{yes}{UNLIKELY}");
        self.label(no);
        emit!(self, "store ptr {raised}, ptr %s{error}");
        self.value(failed);
        emit!(self, "unreachable");
        self.label(yes);
        if alone { String::new() } else { self.op(format_args!("extractvalue {returned} {result}, 0")) }
    }

    fn panic_if(&mut self, condition: &str, message: &str, span: Span) {
        let text = format!("panic: {message}\n --> {}\n", self.sources.line(span));
        let constant = self.string(&text);
        let (bad, ok) = (self.name("panic"), self.name("ok"));
        emit!(self, "br i1 {condition}, label %{bad}, label %{ok}");
        self.label(bad);
        emit!(self, "call void @amy.panic(ptr {constant}, i64 {})", text.len());
        emit!(self, "unreachable");
        self.label(ok);
    }

    /// Generates `e` and returns its operand: the address of a fresh copy for a struct, empty for
    /// code without a value.
    fn value(&mut self, e: &E) -> String {
        if self.layout(e.ty).is_some() {
            let copy = self.temporary(e.ty);
            self.write(e, &copy);
            return copy;
        }
        match &e.k {
            K::Int(n) => n.to_string(),
            K::Float(n) if self.ll(e.ty) == "float" => format!("0x{:016X}", (*n as f32 as f64).to_bits()),
            K::Float(n) => format!("0x{:016X}", n.to_bits()),
            K::Bool(b) => b.to_string(),
            K::Void => String::new(),
            K::Null => "null".into(),
            K::Local(_) | K::Field(..) | K::Index(..) | K::Member(..) | K::Deref(_) => {
                let (ty, tag, address) = (self.ll(e.ty), self.tag(e), self.address(e));
                self.op(format_args!("load {ty}, ptr {address}{tag}"))
            }
            K::Borrow(a, _) if self.ll(e.ty) == VIEW => match &a.k {
                K::Str(text) => {
                    let constant = self.string(text.text());
                    format!("{{ ptr {constant}, i64 {} }}", text.text().len())
                }
                K::Deref(view) if view.ty == e.ty => self.value(view),
                // The address and length an array starts with are all a borrow of it needs.
                _ => {
                    let address = self.address(a);
                    self.op(format_args!("load {VIEW}, ptr {address}{HEADER}"))
                }
            },
            K::Borrow(a, _) => self.address(a),
            K::View(items, length) => {
                let (items, length) = (self.value(items), self.value(length));
                let half = self.op(format_args!("insertvalue {VIEW} poison, ptr {items}, 0"));
                self.op(format_args!("insertvalue {VIEW} {half}, i64 {length}, 1"))
            }
            K::Intrinsic(Intrinsic::Size, ty, _) => self.size(*ty).to_string(),
            K::Intrinsic(Intrinsic::Zero, ..) => "zeroinitializer".into(),
            K::Intrinsic(Intrinsic::NoInline, ..) => {
                self.code.no_inline = true;
                String::new()
            }
            K::IsNull(a) => {
                let a = self.value(a);
                self.op(format_args!("icmp eq ptr {a}, null"))
            }
            K::IsMember(choice, i) => {
                let address = self.address(choice);
                self.is_member(&address, choice.ty, *i)
            }
            K::Free(place) => {
                let address = self.address(place);
                self.free_box(&address, place.ty)
            }
            K::Seq(code, value) => {
                self.run(code);
                self.value(value)
            }
            K::Drop(place) => {
                let address = self.address(place);
                self.drop_at(place.ty, &address)
            }
            K::Un(op, a) => {
                let (ty, value) = (self.ll(a.ty), self.value(a));
                match op {
                    UnOp::Neg if self.p.types.is_float(a.ty) => self.op(format_args!("fneg {ty} {value}")),
                    UnOp::Neg => self.op(format_args!("sub {ty} 0, {value}")),
                    UnOp::Not | UnOp::BitNot => self.op(format_args!("xor {ty} {value}, -1")),
                }
            }
            K::Bin(op, a, b) => {
                let (x, y) = (self.value(a), self.value(b));
                self.binary(*op, &x, &y, b, e.span)
            }
            K::Cast(a) => {
                let value = self.value(a);
                self.cast(&value, a.ty, e.ty)
            }
            K::Call(callee, args) => self.call(callee, args, e.ty, None),
            K::Let(l, Some(init)) => self.write(init, &format!("%s{l}")),
            K::Assign(place, value) | K::Replace(place, value) => {
                // The value is finished before the store, since it may read the place it replaces.
                let (address, ty, value) = (self.address(place), value.ty, self.value(value));
                if let K::Replace(..) = e.k {
                    self.drop_at(ty, &address);
                }
                self.store(ty, &value, &address, self.tag(place))
            }
            K::OpAssign(op, place, value) => {
                let (ty, tag, address) = (self.ll(place.ty), self.tag(place), self.address(place));
                let x = self.op(format_args!("load {ty}, ptr {address}{tag}"));
                let y = self.value(value);
                let result = self.binary(*op, &x, &y, value, e.span);
                self.store(place.ty, &result, &address, tag)
            }
            K::If(cond, then, other) => self.branch(cond, then, other, e.ty, None),
            K::Loop { cond, step, body } => {
                let end = self.name("end");
                // LLVM cannot look up `rows[i]` before the loop, because something in front of it may end the
                // program first. After a separate first round, it knows the address and length of the row.
                if looks_up_rows(body) {
                    self.round([cond, body, step], &end, false);
                }
                self.round([cond, body, step], &end, true);
                self.label(end);
                String::new()
            }
            K::Block(code) => self.run(code),
            K::Return(value) => {
                let (ty, value) = match value {
                    Some(value) if self.layout(value.ty).is_some() => (VOID, self.write(value, "%ret")),
                    Some(value) => (value.ty, self.value(value)),
                    None => (VOID, String::new()),
                };
                self.leave(ty, &value);
                self.unreachable()
            }
            K::Check(call, error, failed) => self.check(call, *error, failed, None),
            K::Throw(error) => {
                match self.code.handlers.last().cloned() {
                    Some(handler) => emit!(self, "br label %{handler}"),
                    None => {
                        let error = self.op(format_args!("load ptr, ptr %s{error}"));
                        self.throw(&error, e.span);
                    }
                }
                self.unreachable()
            }
            K::Catch(body, handler) => self.catch(body, handler, e.ty, None),
            K::Break | K::Continue => {
                let (end, next) = self.code.loops.last().unwrap().clone();
                let target = if matches!(e.k, K::Break) { end } else { next };
                self.terminate(format_args!("br label %{target}"));
                String::new()
            }
            _ => unreachable!("the checker does not produce this yet"),
        }
    }

    fn run(&mut self, code: &[E]) -> String {
        for e in code {
            self.value(e);
        }
        String::new()
    }

    /// Drops the value stored at `address`.
    fn drop_at(&mut self, ty: Ty, address: &str) -> String {
        self.want(Wanted::Drop(ty));
        emit!(self, "call void @drop.{}(ptr {address})", ty.0);
        String::new()
    }

    /// Generates the function that drops the value of type `ty` at `%p`: its own `drop` method first, then whatever its
    /// fields need. If it is in a box, that is freed as well.
    fn drop_function(&mut self, ty: Ty, boxed: bool) {
        self.code = Code::default();
        let (program, in_box) = (self.p, boxed.then_some(ty));
        if program.types.is_choice(ty) {
            self.drop_choice("%p", ty, in_box);
        } else {
            if let Some(id) = program.shapes.drops.get(&ty) {
                self.want(Wanted::Function(*id));
                emit!(self, "call void {}(ptr %p)", self.symbol(*id));
            }
            let fields = &program.shapes.fields[&ty];
            let last = fields.iter().rposition(|(_, field)| self.holds_box(*field));
            for (i, (_, field)) in fields.iter().enumerate() {
                if Some(i) != last && program.shapes.needs_drop(*field) {
                    let address = self.field("%p", ty, i);
                    self.drop_at(*field, &address);
                }
            }
            match last {
                Some(i) => {
                    let address = self.field("%p", ty, i);
                    self.drop_choice(&address, fields[i].1, in_box);
                }
                None => self.end_drop(in_box),
            }
        }
        let (name, promises) = if boxed { ("dropBox", "") } else { ("drop", " noalias nocapture") };
        let body = &self.code.body;
        write!(self.module, "\ndefine internal void @{name}.{}(ptr{promises} %p) {} {{\n{body}}}\n", ty.0, self.attributes).unwrap();
    }

    /// Ends a function that drops, after freeing the box at `%p` if there is one, of a value of type `boxed`.
    fn end_drop(&mut self, boxed: Option<Ty>) {
        if let Some(ty) = boxed {
            self.free_box("%p", ty);
        }
        emit!(self, "ret void");
    }

    /// Drops the choice at `address` and ends the function. What is in a box is dropped by a jump to another function and
    /// not by a call, so that a list can be of any length without running out of stack.
    fn drop_choice(&mut self, address: &str, ty: Ty, boxed: Option<Ty>) {
        // A union that is null has the tag 0, which none of its members has.
        let ty = self.nullable_union(ty).unwrap_or(ty);
        let members = self.p.shapes.fields[&ty].iter().enumerate().map(|(i, (_, member))| (i, *member));
        let ways: Vec<_> = members.filter(|(i, member)| self.is_boxed(ty, *i) || self.p.shapes.needs_drop(*member)).collect();
        let ways: Vec<_> = ways.into_iter().map(|(i, member)| (i, member, self.name("member"))).collect();
        let none = self.name("none");
        match self.layouts[&ty].tag {
            Some(tag) => {
                let tag = self.offset(address, tag);
                let tag = self.op(format_args!("load i8, ptr {tag}"));
                let ways: String = ways.iter().map(|(i, _, label)| format!(" i8 {}, label %{label}", i + 1)).collect();
                emit!(self, "switch i8 {tag}, label %{none} [{ways} ]");
            }
            None => {
                let present = self.is_member(address, ty, 0);
                emit!(self, "br i1 {present}, label %{}, label %{none}", ways[0].2);
            }
        }
        for (i, member, label) in ways {
            self.label(label);
            if self.is_boxed(ty, i) {
                self.want(Wanted::DropBox(member));
                let value = self.member(address, ty, i);
                if let Some(ty) = boxed {
                    self.free_box("%p", ty);
                }
                emit!(self, "musttail call void @dropBox.{}(ptr {value})", member.0);
                emit!(self, "ret void");
            } else {
                self.drop_at(member, address);
                self.end_drop(boxed);
            }
        }
        self.label(none);
        self.end_drop(boxed);
    }

    /// Frees the box at `address`, of a value of type `ty`.
    fn free_box(&mut self, address: &str, ty: Ty) -> String {
        self.want(Wanted::Function(self.p.free_box));
        emit!(self, "call void {}(ptr {address}, i64 {})", self.symbol(self.p.free_box), self.size(ty));
        String::new()
    }

    /// What LLVM may know about reading and writing the place `e`.
    fn tag(&self, e: &E) -> &'static str {
        let number = matches!(self.p.types.kind(e.ty), T::Int { .. } | T::Float { .. });
        match &e.k {
            K::Field(array, _) if matches!(self.p.types.kind(array.ty), T::Struct(crate::types::ARRAY, _)) => HEADER,
            // The length of an array can have been where the number is now.
            K::Field(base, _) if number && !self.sharing.contains(&base.ty) => NUMBER,
            // Not through a `Ptr`, which unsafe code can point anywhere.
            K::Index(array, _) if number && self.p.types.is_slice(array.ty) => NUMBER,
            _ => "",
        }
    }

    /// One round of a loop, after which it goes on with what is generated next, or `again` from the start.
    fn round(&mut self, [cond, body, step]: [&E; 3], end: &str, again: bool) {
        let [test, run, next] = ["test", "run", "next"].map(|l| self.name(l));
        emit!(self, "br label %{test}");
        self.label(test.clone());
        let cond = self.value(cond);
        emit!(self, "br i1 {cond}, label %{run}, label %{end}");
        self.label(run);
        self.code.loops.push((end.to_string(), next.clone()));
        self.value(body);
        self.code.loops.pop();
        emit!(self, "br label %{next}");
        self.label(next);
        self.value(step);
        if again {
            emit!(self, "br label %{test}");
        }
    }

    /// Copies an operand, which for a struct is an address, into memory.
    fn store(&mut self, ty: Ty, value: &str, address: &str, tag: &str) -> String {
        if let Some(Layout { size, align, .. }) = self.layout(ty) {
            let (size, align) = (*size, *align);
            self.declare("llvm.memcpy.p0.p0.i64", "void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1)");
            emit!(self, "call void @llvm.memcpy.p0.p0.i64(ptr align {align} {address}, ptr align {align} {value}, i64 {size}, i1 false)");
        } else {
            emit!(self, "store {} {value}, ptr {address}{tag}", self.ll(ty));
        }
        String::new()
    }

    /// Generates `e` straight into fresh memory at `to`, which nothing in `e` can observe.
    fn write(&mut self, e: &E, to: &str) -> String {
        if self.layout(e.ty).is_some() {
            match &e.k {
                K::Struct(fields) => {
                    for (i, value) in fields {
                        let field = self.field(to, e.ty, *i);
                        self.write(value, &field);
                    }
                    return String::new();
                }
                K::Null => return self.mark(e.ty, 0, to),
                K::Choice(i, value) => {
                    if self.is_boxed(e.ty, *i) {
                        self.box_value(value, to);
                    } else {
                        self.write(value, to);
                    }
                    // Without a tag, the address of the box tells, and in a union that can be null, the tag of the union.
                    if self.layouts[&e.ty].tag.is_some() && self.nullable_union(e.ty).is_none() {
                        self.mark(e.ty, i + 1, to);
                    }
                    return String::new();
                }
                K::Closure(captures) => {
                    for (i, borrow) in captures.iter().enumerate() {
                        let field = self.field(to, e.ty, i);
                        self.write(borrow, &field);
                    }
                    return String::new();
                }
                K::Str(text) => {
                    let constant = self.string(text.text());
                    emit!(self, "store ptr {constant}, ptr {to}");
                    let length = self.offset(to, 8);
                    emit!(self, "store i64 {}, ptr {length}", text.text().len());
                    let room = self.offset(to, 16);
                    emit!(self, "store i64 0, ptr {room}");
                    return String::new();
                }
                K::Intrinsic(Intrinsic::Zero, ty, _) => {
                    self.declare("llvm.memset.p0.i64", "void @llvm.memset.p0.i64(ptr, i8, i64, i1)");
                    emit!(self, "call void @llvm.memset.p0.i64(ptr {to}, i8 0, i64 {}, i1 false)", self.size(*ty));
                    return String::new();
                }
                K::Call(callee, args) => return self.call(callee, args, e.ty, Some(to)),
                K::Check(call, error, failed) => return self.check(call, *error, failed, Some(to)),
                K::Catch(body, handler) => return self.catch(body, handler, e.ty, Some(to)),
                K::If(cond, then, other) => return self.branch(cond, then, other, e.ty, Some(to)),
                K::Seq(code, value) => {
                    self.run(code);
                    return self.write(value, to);
                }
                _ => {
                    let from = self.address(e);
                    return self.store(e.ty, &from, to, "");
                }
            }
        }
        let value = self.value(e);
        if e.ty == NEVER { String::new() } else { self.store(e.ty, &value, to, "") }
    }

    fn field(&mut self, base: &str, of: Ty, index: usize) -> String {
        self.offset(base, self.layout(of).unwrap().offsets[index])
    }

    fn is_boxed(&self, choice: Ty, i: usize) -> bool {
        self.p.shapes.is_boxed(choice, i)
    }

    /// Whether a value of type `ty` is a choice, and can have its value in a box.
    fn holds_box(&self, ty: Ty) -> bool {
        let ty = self.nullable_union(ty).unwrap_or(ty);
        self.p.types.is_choice(ty) && (0..self.p.shapes.fields[&ty].len()).any(|i| self.is_boxed(ty, i))
    }

    /// The union in a `Union | null`, which is stored in the same way.
    fn nullable_union(&self, ty: Ty) -> Option<Ty> {
        self.p.types.nullable(ty).filter(|inner| self.p.types.is_union(*inner))
    }

    /// Whether the choice at `address` is its member `i`.
    fn is_member(&mut self, address: &str, ty: Ty, i: usize) -> String {
        let Some(tag) = self.layouts[&ty].tag else {
            let value = self.op(format_args!("load ptr, ptr {address}"));
            return self.op(format_args!("icmp ne ptr {value}, null"));
        };
        let tag = self.offset(address, tag);
        let tag = self.op(format_args!("load i8, ptr {tag}"));
        // For a `T | null`, that it is not null. If the value is a union, the tag also says which member that is.
        let nullable = self.p.types.nullable(ty).is_some();
        if nullable { self.op(format_args!("icmp ne i8 {tag}, 0")) } else { self.op(format_args!("icmp eq i8 {tag}, {}", i + 1)) }
    }

    /// Where the value of the choice at `address` is, which is its member `i`.
    fn member(&mut self, address: &str, ty: Ty, i: usize) -> String {
        if self.is_boxed(ty, i) { self.op(format_args!("load ptr, ptr {address}")) } else { address.to_string() }
    }

    /// Notes at `to` which member a choice is, counting from 1. For null, that is 0.
    fn mark(&mut self, ty: Ty, member: usize, to: &str) -> String {
        match self.layouts[&ty].tag {
            Some(tag) => {
                let tag = self.offset(to, tag);
                emit!(self, "store i8 {member}, ptr {tag}");
            }
            None => emit!(self, "store ptr null, ptr {to}"),
        }
        String::new()
    }

    /// Puts a value in a new box, and the address of that at `to`.
    fn box_value(&mut self, value: &E, to: &str) -> String {
        // An error on the way to the value leaves before there is a box to free.
        let ready = value.can_fail().then(|| self.value(value));
        self.want(Wanted::Function(self.p.take_box));
        let new = self.op(format_args!("call ptr {}(i64 {})", self.symbol(self.p.take_box), self.size(value.ty)));
        match ready {
            Some(ready) => self.store(value.ty, &ready, &new, ""),
            None => self.write(value, &new),
        };
        emit!(self, "store ptr {new}, ptr {to}");
        String::new()
    }

    fn offset(&mut self, base: &str, bytes: u64) -> String {
        if bytes == 0 {
            return base.to_string();
        }
        self.op(format_args!("getelementptr inbounds i8, ptr {base}, i64 {bytes}"))
    }

    /// Where `e` is stored; a value that is not stored anywhere is given a temporary.
    fn address(&mut self, e: &E) -> String {
        match &e.k {
            K::Local(l) => format!("%s{l}"),
            K::Field(base, i) => {
                let address = self.address(base);
                self.field(&address, base.ty, *i)
            }
            K::Member(base, i) => {
                let address = self.address(base);
                if self.sanitize {
                    // The checker made sure of this; see that it did.
                    let present = self.is_member(&address, base.ty, *i);
                    let absent = self.op(format_args!("xor i1 {present}, true"));
                    self.panic_if(&absent, "a value is not what it is known to be", e.span);
                }
                self.member(&address, base.ty, *i)
            }
            K::Deref(view) if self.ll(view.ty) == VIEW => {
                // A stored view starts like the array it borrows from, so it can stand in for one.
                if view.is_place() {
                    return self.address(view);
                }
                let (value, slot) = (self.value(view), self.temporary(view.ty));
                self.store(view.ty, &value, &slot, "");
                slot
            }
            K::Deref(pointer) => self.value(pointer),
            K::Index(base, i) => {
                let (base, i) = if self.p.types.is_slice(base.ty) {
                    self.checked_index(base, i, e.span)
                } else {
                    (self.value(base), self.value(i))
                };
                let size = self.size(e.ty);
                self.op(format_args!("getelementptr inbounds [{size} x i8], ptr {base}, i64 {i}"))
            }
            K::Seq(code, place) => {
                self.run(code);
                self.address(place)
            }
            _ => self.value(e),
        }
    }

    /// The address of an array's items and the index, once it is known to be in bounds.
    fn checked_index(&mut self, array: &E, index: &E, span: Span) -> (String, String) {
        let array = self.address(array);
        let i = self.value(index);
        let items = self.op(format_args!("load ptr, ptr {array}{HEADER}"));
        let length = self.offset(&array, 8);
        let length = self.op(format_args!("load i64, ptr {length}{HEADER}"));
        // Unsigned, so that a negative index is out of bounds as well.
        let outside = self.op(format_args!("icmp uge i64 {i}, {length}"));
        self.panic_if(&outside, "index out of bounds", span);
        (items, i)
    }

    fn call(&mut self, callee: &Callee, args: &[E], ret: Ty, into: Option<&str>) -> String {
        let args: Vec<_> = args.iter().map(|a| (a.ty, self.value(a))).collect();
        let (symbol, external, fails) = match callee {
            Callee::Fn(id) => {
                self.want(Wanted::Function(*id));
                (self.symbol(*id), false, self.p.functions[*id].fails)
            }
            Callee::Extern(id) => {
                let external = &self.p.externs[*id];
                if external.noticeable {
                    let flush = self.symbol(self.p.flush);
                    self.want(Wanted::Function(self.p.flush));
                    emit!(self, "call void {flush}()");
                }
                (format!("@{}", external.name), true, false)
            }
            Callee::Pending { .. } => unreachable!("resolved by the checker"),
        };
        let mut list: Vec<_> = into.map(|to| format!("ptr {to}")).into_iter().collect();
        for (t, v) in &args {
            if self.ll(*t) == VIEW {
                let items = self.op(format_args!("extractvalue {VIEW} {v}, 0"));
                let length = self.op(format_args!("extractvalue {VIEW} {v}, 1"));
                list.push(format!("ptr {items}, i64 {length}"));
            } else {
                let extension = if external { self.extension(*t) } else { "" };
                list.push(format!("{}{extension} {v}", self.ll(*t)));
            }
        }
        let extension = if external { self.extension(ret) } else { "" };
        let (list, returned) = (list.join(", "), self.returned(ret, fails));
        if returned == "void" {
            emit!(self, "call void {symbol}({list})");
            if ret == NEVER {
                self.terminate(format_args!("unreachable"));
            }
            return String::new();
        }
        self.op(format_args!("call{extension} {returned} {symbol}({list})"))
    }

    fn value_or_write(&mut self, e: &E, into: Option<&str>) -> String {
        match into {
            Some(to) => self.write(e, to),
            None => self.value(e),
        }
    }

    /// With `into`, each side writes its struct there instead of producing an operand.
    fn branch(&mut self, cond: &E, then: &E, other: &E, ty: Ty, into: Option<&str>) -> String {
        let cond = self.value(cond);
        let [yes, no] = ["then", "else"].map(|l| self.name(l));
        emit!(self, "br i1 {cond}, label %{yes}, label %{no}");
        self.label(yes);
        let a = self.value_or_write(then, into);
        self.meet(a, no, other, ty, into)
    }

    fn catch(&mut self, body: &E, handler: &E, ty: Ty, into: Option<&str>) -> String {
        let label = self.name("catch");
        self.code.handlers.push(label.clone());
        let a = self.value_or_write(body, into);
        self.code.handlers.pop();
        self.meet(a, label, handler, ty, into)
    }

    /// Ends one of two ways to a value, whose operand is `a`, and generates the other one at the label `no`.
    fn meet(&mut self, a: String, no: String, other: &E, ty: Ty, into: Option<&str>) -> String {
        let end = self.name("end");
        let after_yes = self.code.block.clone();
        emit!(self, "br label %{end}");
        self.label(no);
        let b = self.value_or_write(other, into);
        let after_no = self.code.block.clone();
        emit!(self, "br label %{end}");
        self.label(end);
        if ty == VOID || ty == NEVER || into.is_some() {
            return String::new();
        }
        // A side that never finishes produces no operand, but the phi still lists it.
        let operand = |v: String| if v.is_empty() { "poison".to_string() } else { v };
        let (ty, a, b) = (self.ll(ty), operand(a), operand(b));
        self.op(format_args!("phi {ty} [ {a}, %{after_yes} ], [ {b}, %{after_no} ]"))
    }

    /// `divisor` is the right operand, inspected to skip checks a constant makes pointless.
    fn binary(&mut self, op: BinOp, x: &str, y: &str, divisor: &E, span: Span) -> String {
        use BinOp::*;
        let ty = divisor.ty;
        let ll = self.ll(ty);
        let float = self.p.types.is_float(ty);
        let signed = self.p.types.is_signed(ty);
        let instruction = match op {
            Add => "add",
            Sub => "sub",
            Mul => "mul",
            Div | Rem if !float => return self.divide(op, x, y, divisor, span),
            Div => "div",
            Rem => "rem",
            And => "and",
            Or => "or",
            Xor => "xor",
            Shl | Shr => {
                // The amount wraps at the type's width, as in JavaScript.
                let mask = self.p.types.int_range(ty).1.count_ones() + signed as u32 - 1;
                let amount = self.op(format_args!("and {ll} {y}, {mask}"));
                let shift = if op == Shl { "shl" } else if signed { "ashr" } else { "lshr" };
                return self.op(format_args!("{shift} {ll} {x}, {amount}"));
            }
            Eq | Ne | Lt | Le | Gt | Ge => {
                let test = match op {
                    Eq => "eq",
                    Ne => "ne",
                    Lt => "lt",
                    Le => "le",
                    Gt => "gt",
                    _ => "ge",
                };
                if float {
                    // `!=` is the one comparison that holds when an operand is NaN.
                    let order = if op == Ne { 'u' } else { 'o' };
                    return self.op(format_args!("fcmp {order}{test} {ll} {x}, {y}"));
                }
                let sign = if matches!(op, Eq | Ne) || ty == BOOL { "" } else if signed { "s" } else { "u" };
                return self.op(format_args!("icmp {sign}{test} {ll} {x}, {y}"));
            }
        };
        let kind = if float { "f" } else { "" };
        self.op(format_args!("{kind}{instruction} {ll} {x}, {y}"))
    }

    /// LLVM leaves dividing by zero, and the minimum by -1, undefined. Here the first panics and
    /// the second wraps like every other overflow.
    fn divide(&mut self, op: BinOp, x: &str, y: &str, divisor: &E, span: Span) -> String {
        let ll = self.ll(divisor.ty);
        let signed = self.p.types.is_signed(divisor.ty);
        let name = match (op, signed) {
            (BinOp::Div, true) => "sdiv",
            (BinOp::Div, false) => "udiv",
            (_, true) => "srem",
            (_, false) => "urem",
        };
        let constant = if let K::Int(n) = divisor.k { Some(n) } else { None };
        if constant.is_none_or(|n| n == 0) {
            let zero = self.op(format_args!("icmp eq {ll} {y}, 0"));
            self.panic_if(&zero, "division by zero", span);
        }
        if !signed || constant.is_some_and(|n| n != -1) {
            return self.op(format_args!("{name} {ll} {x}, {y}"));
        }
        let minus_one = self.op(format_args!("icmp eq {ll} {y}, -1"));
        let safe = self.op(format_args!("select i1 {minus_one}, {ll} 1, {ll} {y}"));
        let result = self.op(format_args!("{name} {ll} {x}, {safe}"));
        let wrapped = if op == BinOp::Div { self.op(format_args!("sub {ll} 0, {x}")) } else { "0".into() };
        self.op(format_args!("select i1 {minus_one}, {ll} {wrapped}, {ll} {result}"))
    }

    fn cast(&mut self, value: &str, from: Ty, to: Ty) -> String {
        let (a, b) = (self.ll(from), self.ll(to));
        let signed = from != BOOL && self.p.types.is_signed(from);
        let bits = |t: &str| t[1..].parse::<u32>().unwrap_or(0);
        let instruction = match (self.p.types.is_float(from), self.p.types.is_float(to)) {
            _ if a == b => return value.to_string(),
            _ if a == "ptr" => "ptrtoint",
            (true, true) => if a == "float" { "fpext" } else { "fptrunc" },
            (false, true) => if signed { "sitofp" } else { "uitofp" },
            (true, false) => {
                // Saturates, and sends NaN to zero; plain `fptosi` is undefined out of range.
                let sign = if self.p.types.is_signed(to) { "s" } else { "u" };
                let suffix = if a == "float" { "f32" } else { "f64" };
                let intrinsic = format!("llvm.fpto{sign}i.sat.{b}.{suffix}");
                self.declare(&intrinsic, &format!("{b} @{intrinsic}({a})"));
                return self.op(format_args!("call {b} @{intrinsic}({a} {value})"));
            }
            (false, false) if bits(a) > bits(b) => "trunc",
            (false, false) => if signed { "sext" } else { "zext" },
        };
        self.op(format_args!("{instruction} {a} {value} to {b}"))
    }
}
