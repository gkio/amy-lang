//! Typed IR to textual LLVM IR. Locals live in stack slots; LLVM turns them into registers.
use crate::ast::{BinOp, UnOp};
use crate::check::Program;
use crate::hir::{Callee, Function, E, K};
use crate::layout::{Layout, Layouts};
use crate::source::{Sources, Span};
use crate::types::{Ty, BOOL, NEVER, T, VOID};
use std::collections::HashSet;
use std::fmt::Write;

/// Everything a program needs besides its own code: a way to stop with a message.
const PRELUDE: &str = "
define internal void @amy.panic(ptr %text, i64 %len) cold noinline noreturn nounwind {
  %n = call i64 @write(i32 2, ptr %text, i64 %len)
  call void @_exit(i32 101)
  unreachable
}
";

pub fn generate(program: &Program, sources: &Sources) -> String {
    let layouts = Layouts::new(&program.types, &program.structs);
    let mut g = Gen { p: program, layouts, sources, module: PRELUDE.into(), strings: 0, declared: HashSet::new(), code: Code::default() };
    g.declare("write", "i64 @write(i32, ptr, i64)");
    g.declare("_exit", "void @_exit(i32) noreturn");
    for (id, function) in program.functions.iter().enumerate() {
        match function {
            Some(f) => g.function(&g.symbol(id), f),
            None => g.external(id),
        }
    }
    g.function("@amy.main", &program.main);
    g.module.push_str("\ndefine i32 @main() nounwind {\n  call void @amy.main()\n  ret i32 0\n}\n");
    g.module
}

struct Gen<'a> {
    p: &'a Program,
    layouts: Layouts,
    sources: &'a Sources,
    module: String,
    strings: u32,
    declared: HashSet<String>,
    code: Code,
}

/// The function being generated.
#[derive(Default)]
struct Code {
    /// Kept apart from the body because LLVM only promotes slots allocated on entry.
    slots: String,
    body: String,
    names: u32,
    /// The label instructions are currently being added under.
    block: String,
    /// Targets of `break` and `continue` for each enclosing loop.
    loops: Vec<(String, String)>,
}

macro_rules! emit {
    ($g:expr, $($text:tt)*) => {{
        $g.code.body.push_str("  ");
        writeln!($g.code.body, $($text)*).unwrap();
    }};
}

impl Gen<'_> {
    // ---- module level ----

    fn symbol(&self, id: usize) -> String {
        format!("@\"{}.{id}\"", self.p.names[id])
    }

    fn declare(&mut self, name: &str, prototype: &str) {
        if self.declared.insert(name.to_string()) {
            writeln!(self.module, "declare {prototype}").unwrap();
        }
    }

    fn external(&mut self, id: usize) {
        let program = self.p;
        let signature = &program.signatures[id];
        let params: Vec<_> = signature.params.iter().map(|t| format!("{}{}", self.ll(*t), self.extension(*t))).collect();
        let name = &program.names[id];
        let (ext, ret) = (self.extension(signature.ret), self.ll(signature.ret));
        self.declare(name, &format!("{ext} {ret} @{name}({})", params.join(", ")));
    }

    fn function(&mut self, symbol: &str, f: &Function) {
        self.code = Code { block: "entry".into(), ..Code::default() };
        for (l, local) in f.locals.iter().enumerate() {
            self.slot(&format!("%s{l}"), local.ty);
        }
        let mut params = Vec::new();
        if self.layout(f.body.ret).is_some() {
            params.push("ptr %ret".to_string());
        }
        for l in &f.body.params {
            let ty = f.locals[*l].ty;
            params.push(format!("{} %p{l}", self.ll(ty)));
            self.store(ty, &format!("%p{l}"), &format!("%s{l}"));
        }
        self.value(&f.body.code);
        if f.body.code.ty == NEVER {
            emit!(self, "unreachable");
        } else {
            emit!(self, "ret void");
        }
        let (ret, params) = (self.returned(f.body.ret), params.join(", "));
        let Code { slots, body, .. } = &self.code;
        write!(self.module, "\ndefine internal {ret} {symbol}({params}) nounwind {{\nentry:\n{slots}{body}}}\n").unwrap();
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
        match self.p.types.kind(t) {
            T::Struct(id, _) => Some(self.layouts.of_struct(*id)),
            _ => None,
        }
    }

    /// The LLVM return type. Structs are written through a pointer the caller passes first.
    fn returned(&self, t: Ty) -> &'static str {
        if self.layout(t).is_some() { "void" } else { self.ll(t) }
    }

    fn ll(&self, t: Ty) -> &'static str {
        match self.p.types.kind(t) {
            T::Void | T::Never => "void",
            T::Bool => "i1",
            T::Int { bits: 8, .. } => "i8",
            T::Int { bits: 16, .. } => "i16",
            T::Int { bits: 32, .. } => "i32",
            T::Int { .. } => "i64",
            T::Float(32) => "float",
            T::Float(_) => "double",
            T::Ref(_) | T::Mut(_) | T::Struct(..) => "ptr",
            t => unreachable!("no value has type {t:?}"),
        }
    }

    /// C callers extend small integers to a full register, and callees rely on it.
    fn extension(&self, t: Ty) -> &'static str {
        match self.p.types.kind(t) {
            T::Int { bits: 8 | 16, signed: true } => " signext",
            T::Int { bits: 8 | 16, .. } | T::Bool => " zeroext",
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
        let dead = self.name("dead");
        self.label(dead);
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
            K::Local(_) | K::Field(..) | K::Deref(_) => {
                let (ty, address) = (self.ll(e.ty), self.address(e));
                self.op(format_args!("load {ty}, ptr {address}"))
            }
            K::Borrow(a, _) => self.address(a),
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
            K::And(a, b) => self.short_circuit(a, b, false),
            K::Or(a, b) => self.short_circuit(a, b, true),
            K::Cast(a) => {
                let value = self.value(a);
                self.cast(&value, a.ty, e.ty)
            }
            K::Call(callee, args) => self.call(callee, args, e.ty, None),
            K::Let(l, Some(init)) => self.write(init, &format!("%s{l}")),
            K::Assign(place, value) => {
                // Finished before the store, since the value may read the place it replaces.
                let (ty, value) = (value.ty, self.value(value));
                let address = self.address(place);
                self.store(ty, &value, &address)
            }
            K::OpAssign(op, place, value) => {
                let y = self.value(value);
                let (ty, address) = (self.ll(place.ty), self.address(place));
                let x = self.op(format_args!("load {ty}, ptr {address}"));
                let result = self.binary(*op, &x, &y, value, e.span);
                self.store(place.ty, &result, &address)
            }
            K::If(cond, then, other) => self.branch(cond, then, other, e.ty, None),
            K::Loop { cond, step, body } => {
                let [test, run, next, end] = ["test", "run", "next", "end"].map(|l| self.name(l));
                emit!(self, "br label %{test}");
                self.label(test.clone());
                let cond = self.value(cond);
                emit!(self, "br i1 {cond}, label %{run}, label %{end}");
                self.label(run);
                self.code.loops.push((end.clone(), next.clone()));
                self.value(body);
                self.code.loops.pop();
                emit!(self, "br label %{next}");
                self.label(next);
                self.value(step);
                emit!(self, "br label %{test}");
                self.label(end);
                String::new()
            }
            K::Block(code) => {
                for e in code {
                    self.value(e);
                }
                String::new()
            }
            K::Return(Some(value)) if self.layout(value.ty).is_some() => {
                self.write(value, "%ret");
                self.terminate(format_args!("ret void"));
                String::new()
            }
            K::Return(Some(value)) => {
                let (ty, value) = (self.ll(value.ty), self.value(value));
                self.terminate(format_args!("ret {ty} {value}"));
                String::new()
            }
            K::Return(None) => {
                self.terminate(format_args!("ret void"));
                String::new()
            }
            K::Break | K::Continue => {
                let (end, next) = self.code.loops.last().unwrap().clone();
                let target = if matches!(e.k, K::Break) { end } else { next };
                self.terminate(format_args!("br label %{target}"));
                String::new()
            }
            _ => unreachable!("the checker does not produce this yet"),
        }
    }

    /// Copies an operand, which for a struct is an address, into memory.
    fn store(&mut self, ty: Ty, value: &str, address: &str) -> String {
        if let Some(Layout { size, align, .. }) = self.layout(ty) {
            let (size, align) = (*size, *align);
            self.declare("llvm.memcpy.p0.p0.i64", "void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1)");
            emit!(self, "call void @llvm.memcpy.p0.p0.i64(ptr align {align} {address}, ptr align {align} {value}, i64 {size}, i1 false)");
        } else {
            emit!(self, "store {} {value}, ptr {address}", self.ll(ty));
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
                K::Call(callee, args) => return self.call(callee, args, e.ty, Some(to)),
                K::If(cond, then, other) => return self.branch(cond, then, other, e.ty, Some(to)),
                _ => {
                    let from = self.address(e);
                    return self.store(e.ty, &from, to);
                }
            }
        }
        let value = self.value(e);
        if e.ty == NEVER { String::new() } else { self.store(e.ty, &value, to) }
    }

    fn field(&mut self, base: &str, of: Ty, index: usize) -> String {
        match self.layout(of).unwrap().offsets[index] {
            0 => base.to_string(),
            offset => self.op(format_args!("getelementptr inbounds i8, ptr {base}, i64 {offset}")),
        }
    }

    /// Where `e` is stored; a value that is not stored anywhere is given a temporary.
    fn address(&mut self, e: &E) -> String {
        match &e.k {
            K::Local(l) => format!("%s{l}"),
            K::Field(base, i) => {
                let address = self.address(base);
                self.field(&address, base.ty, *i)
            }
            K::Deref(pointer) => self.value(pointer),
            _ => self.value(e),
        }
    }

    fn call(&mut self, callee: &Callee, args: &[E], ret: Ty, into: Option<&str>) -> String {
        let args: Vec<_> = args.iter().map(|a| (a.ty, self.value(a))).collect();
        let (symbol, external) = match callee {
            Callee::Fn(id) => (self.symbol(*id), false),
            Callee::Extern(id) => (format!("@{}", self.p.names[*id]), true),
            _ => unreachable!("closures are not supported yet"),
        };
        let extension = |t| if external { self.extension(t) } else { "" };
        let mut list: Vec<_> = into.map(|to| format!("ptr {to}")).into_iter().collect();
        list.extend(args.iter().map(|(t, v)| format!("{}{} {v}", self.ll(*t), extension(*t))));
        let (list, returned, ext) = (list.join(", "), self.returned(ret), extension(ret));
        if returned == "void" {
            emit!(self, "call void {symbol}({list})");
            return String::new();
        }
        self.op(format_args!("call{ext} {returned} {symbol}({list})"))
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
        let [yes, no, end] = ["then", "else", "end"].map(|l| self.name(l));
        emit!(self, "br i1 {cond}, label %{yes}, label %{no}");
        self.label(yes);
        let a = self.value_or_write(then, into);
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

    /// `decided` is the value of `a` that makes `b` irrelevant.
    fn short_circuit(&mut self, a: &E, b: &E, decided: bool) -> String {
        let a = self.value(a);
        let from = self.code.block.clone();
        let [rest, end] = ["rest", "end"].map(|l| self.name(l));
        let (yes, no) = if decided { (&end, &rest) } else { (&rest, &end) };
        emit!(self, "br i1 {a}, label %{yes}, label %{no}");
        self.label(rest);
        let b = self.value(b);
        let after = self.code.block.clone();
        emit!(self, "br label %{end}");
        self.label(end);
        self.op(format_args!("phi i1 [ {decided}, %{from} ], [ {b}, %{after} ]"))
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
