//! Name resolution, type inference and lowering of the syntax tree to typed IR.
use crate::ast::*;
use crate::hir::{Body, Callee, Function, Local, E, K, L};
use crate::intern::Name;
use crate::pool::{Id, List};
use crate::source::{err, Diag, Res, Span};
use crate::types::{Ty, Types, BOOL, F64, NEVER, T, VOID};
use std::collections::HashMap;

pub struct Program {
    pub types: Types,
    /// `None` for `extern` declarations.
    pub functions: Vec<Option<Function>>,
    pub signatures: Vec<Signature>,
    /// `f`, or `Point.f` for a method.
    pub names: Vec<String>,
    pub structs: Vec<StructDef>,
    pub main: Function,
}

pub struct StructDef {
    pub name: Name,
    pub fields: Vec<(Name, Ty)>,
}

#[derive(Clone)]
pub struct Signature {
    pub params: Vec<Ty>,
    pub ret: Ty,
}

enum State {
    Unchecked,
    InProgress,
    Failed,
    Done(Option<Function>, Signature),
}

pub fn check(module: &Module) -> Result<Program, Vec<Diag>> {
    let mut c = Checker {
        module,
        ast: &module.ast,
        types: Types::new(),
        scope: HashMap::new(),
        decls: Vec::new(),
        methods: Vec::new(),
        structs: Vec::new(),
        states: Vec::new(),
        f: Frame::new(VOID),
        errors: Vec::new(),
    };
    c.items();
    for id in 0..c.decls.len() {
        if matches!(c.states[id], State::Unchecked) {
            c.function(id);
        }
    }
    let main = match c.main() {
        Ok(main) if c.errors.is_empty() => main,
        result => {
            c.errors.extend(result.err());
            // Several callers can run into the same mistake in a callee's declaration.
            c.errors.sort_by_key(|d| d.span.lo);
            c.errors.dedup_by_key(|d| d.span);
            return Err(c.errors);
        }
    };
    let name = |d: &Decl| match d.owner {
        Some(id) => format!("{}.{}", c.structs[id].name, d.func.name),
        None => d.func.name.to_string(),
    };
    let names = c.decls.iter().map(name).collect();
    let (mut functions, mut signatures) = (Vec::new(), Vec::new());
    for state in c.states {
        let State::Done(function, signature) = state else { unreachable!("unchecked function without an error") };
        functions.push(function);
        signatures.push(signature);
    }
    Ok(Program { types: c.types, functions, signatures, names, structs: c.structs, main })
}

struct Checker<'a> {
    module: &'a Module,
    ast: &'a Ast,
    types: Types,
    scope: HashMap<Name, Item>,
    /// Every function and method; an index here identifies it everywhere.
    decls: Vec<Decl<'a>>,
    /// For each struct, the ids of its methods.
    methods: Vec<std::ops::Range<usize>>,
    structs: Vec<StructDef>,
    states: Vec<State>,
    f: Frame,
    errors: Vec<Diag>,
}

#[derive(Clone, Copy)]
enum Item {
    Func(usize),
    Struct(usize),
}

#[derive(Clone, Copy)]
struct Decl<'a> {
    func: &'a Func,
    /// The struct this is a method of.
    owner: Option<usize>,
}

/// The function being checked.
struct Frame {
    ret: Ty,
    locals: Vec<Local>,
    /// Visible locals, innermost last; blocks truncate it on exit.
    visible: Vec<L>,
    /// For each enclosing loop, whether a `break` leaves it.
    loops: Vec<bool>,
    in_unsafe: bool,
}

impl Frame {
    fn new(ret: Ty) -> Self {
        Frame { ret, locals: Vec::new(), visible: Vec::new(), loops: Vec::new(), in_unsafe: false }
    }
}

fn node(k: K, ty: Ty, span: Span) -> E {
    E { k, ty, span }
}

impl Checker<'_> {
    // ---- declarations ----

    /// Registers every name first, so order in the file does not matter.
    fn items(&mut self) {
        let module = self.module;
        for func in &module.funcs {
            self.define(func.name, Item::Func(self.decls.len()), func.span);
            self.decls.push(Decl { func, owner: None });
        }
        for (id, s) in module.structs.iter().enumerate() {
            self.define(s.name, Item::Struct(id), s.span);
            let first = self.decls.len();
            self.decls.extend(s.methods.iter().map(|func| Decl { func, owner: Some(id) }));
            self.methods.push(first..self.decls.len());
            self.structs.push(StructDef { name: s.name, fields: Vec::new() });
        }
        self.states.extend(self.decls.iter().map(|_| State::Unchecked));
        for (id, s) in module.structs.iter().enumerate() {
            for (name, ty) in &s.fields {
                match self.ty(*ty) {
                    Ok(ty) => self.structs[id].fields.push((*name, ty)),
                    Err(e) => self.errors.push(e),
                }
            }
        }
        for (id, s) in module.structs.iter().enumerate() {
            if self.contains(id, id, &mut vec![false; module.structs.len()]) {
                let msg = format!("`{}` contains itself, so it would have infinite size", s.name);
                self.errors.push(Diag { span: s.span, msg });
            }
        }
    }

    fn define(&mut self, name: Name, item: Item, span: Span) {
        if self.scope.insert(name, item).is_some() {
            self.errors.push(Diag { span, msg: format!("`{name}` is already defined") });
        }
    }

    /// Whether a value of struct `outer` stores a value of struct `inner`.
    fn contains(&self, outer: usize, inner: usize, seen: &mut Vec<bool>) -> bool {
        self.structs[outer].fields.iter().any(|(_, t)| match self.types.kind(*t) {
            T::Struct(id, _) if *id == inner => true,
            T::Struct(id, _) if !std::mem::replace(&mut seen[*id], true) => self.contains(*id, inner, seen),
            _ => false,
        })
    }

    // ---- functions ----

    fn main(&mut self) -> Res<Function> {
        self.f = Frame::new(VOID);
        let mut code = Vec::new();
        let module = self.module;
        for stmt in &module.main {
            code.push(self.stmt_node(*stmt)?);
        }
        let ty = if code.iter().any(|e| e.ty == NEVER) { NEVER } else { VOID };
        self.finish(Vec::new(), node(K::Block(code), ty, Span::default()))
    }

    fn function(&mut self, id: usize) {
        self.states[id] = State::InProgress;
        let caller = std::mem::replace(&mut self.f, Frame::new(VOID));
        let checked = self.function_body(self.decls[id]);
        self.f = caller;
        self.states[id] = match checked {
            Ok((function, signature)) => State::Done(function, signature),
            Err(e) => {
                self.errors.push(e);
                State::Failed
            }
        };
    }

    fn function_body(&mut self, decl: Decl) -> Res<(Option<Function>, Signature)> {
        let func = decl.func;
        if !func.tparams.is_empty() {
            return err(func.span, "generic functions are not supported yet");
        }
        let signature = self.declared_params(decl)?;
        let Some(body) = func.body else {
            let ret = func.ret.map_or(Ok(VOID), |t| self.ty(t))?;
            return Ok((None, Signature { params: signature, ret }));
        };
        self.f.ret = match func.ret {
            Some(t) => self.ty(t)?,
            None if !func.returns_value => VOID,
            None => self.types.var(false),
        };
        let mut params = Vec::new();
        for (p, ty) in func.params.iter().zip(&signature) {
            params.push(self.declare(p.name, *ty, p.mode == Mode::Own, p.span));
        }
        let code = self.block(body, func.span)?;
        let returns = code.ty == NEVER || self.types.unify(self.f.ret, VOID);
        if !returns {
            let ret = self.show(self.f.ret);
            return err(func.span, format!("`{}` must return {ret} on every path", func.name));
        }
        let function = self.finish(params, code)?;
        let ret = function.body.ret;
        Ok((Some(function), Signature { params: signature, ret }))
    }

    /// Parameter types as passed. Borrowing a scalar copies it, which is cheaper than pointing.
    fn declared_params(&mut self, decl: Decl) -> Res<Vec<Ty>> {
        let mut params = Vec::new();
        for p in &decl.func.params {
            let ty = match (p.ty, decl.owner) {
                (Some(t), _) => self.ty(t)?,
                (None, Some(id)) => self.types.add(T::Struct(id, Vec::new())),
                (None, None) => unreachable!("only `this` may omit its type"),
            };
            params.push(match p.mode {
                Mode::Mut => self.types.add(T::Mut(ty)),
                Mode::Borrow if self.is_struct(ty) => self.types.add(T::Ref(ty)),
                _ => ty,
            });
        }
        Ok(params)
    }

    fn is_struct(&self, t: Ty) -> bool {
        matches!(self.types.kind(t), T::Struct(..))
    }

    /// The signature of a callee, checking its body first if the return type is inferred.
    fn signature(&mut self, id: usize, span: Span) -> Res<Signature> {
        let decl = self.decls[id];
        let func = decl.func;
        let inferred = func.ret.is_none() && func.returns_value;
        if inferred && matches!(self.states[id], State::Unchecked) {
            self.function(id);
        }
        if let State::Done(_, signature) = &self.states[id] {
            return Ok(signature.clone());
        }
        let ret = match func.ret {
            Some(t) => self.ty(t)?,
            None if !inferred => VOID,
            None if matches!(self.states[id], State::InProgress) => {
                return err(span, format!("`{}` calls itself, so it needs an explicit return type", func.name));
            }
            // It has been reported already. `never` fits anywhere, so callers add no noise.
            None => NEVER,
        };
        Ok(Signature { params: self.declared_params(decl)?, ret })
    }

    /// Solves the remaining type variables and validates what depended on them.
    fn finish(&mut self, params: Vec<L>, mut code: E) -> Res<Function> {
        let mut locals = std::mem::take(&mut self.f.locals);
        for local in &mut locals {
            local.ty = self.types.resolve(local.ty);
        }
        let ret = self.types.resolve(self.f.ret);
        self.resolve(&mut code)?;
        Ok(Function { body: Body { params, ret, code }, locals, closures: Vec::new() })
    }

    fn resolve(&mut self, e: &mut E) -> Res<()> {
        e.ty = self.types.resolve(e.ty);
        if let K::Int(n) = e.k {
            let (min, max) = self.types.int_range(e.ty);
            if n < min || n > max {
                return err(e.span, format!("{n} does not fit in {}", self.show(e.ty)));
            }
        }
        let mut result = Ok(());
        e.each_mut(&mut |child| {
            if result.is_ok() {
                result = self.resolve(child);
            }
        });
        result
    }

    // ---- types ----

    fn show(&self, t: Ty) -> String {
        self.types.show(t, &|id| self.structs[id].name.to_string())
    }

    fn ty(&mut self, t: TyExpr) -> Res<Ty> {
        match t.kind {
            TyKind::Name(name, args) if args.is_empty() => match (Types::named(name.text()), self.scope.get(&name)) {
                (Some(ty), _) => Ok(ty),
                (None, Some(Item::Struct(id))) => Ok(self.types.add(T::Struct(*id, Vec::new()))),
                _ => err(t.span, format!("unknown type `{name}`")),
            },
            _ => err(t.span, "this type is not supported yet"),
        }
    }

    /// Converts `e` to `want`, allowing only conversions that keep the exact value.
    fn coerce(&mut self, mut e: E, want: Ty) -> Res<E> {
        if e.ty == NEVER || self.types.unify(e.ty, want) {
            return Ok(e);
        }
        if let (K::Int(n), true) = (&e.k, self.types.is_float(want)) {
            e.k = K::Float(*n as f64);
            e.ty = want;
            return Ok(e);
        }
        if self.types.widens(e.ty, want) {
            let span = e.span;
            return Ok(node(K::Cast(e.into()), want, span));
        }
        let numeric = |t| self.types.is_int(t) || self.types.is_float(t);
        let hint = if numeric(e.ty) && numeric(want) { "; convert it with `as`" } else { "" };
        err(e.span, format!("expected {}, found {}{hint}", self.show(want), self.show(e.ty)))
    }

    /// Brings two operands to a common type.
    fn join(&mut self, a: E, b: E) -> Res<(E, E)> {
        if a.ty == NEVER || self.types.widens(a.ty, b.ty) {
            let want = b.ty;
            return Ok((self.coerce(a, want)?, b));
        }
        let want = a.ty;
        Ok((a, self.coerce(b, want)?))
    }

    // ---- statements ----

    fn declare(&mut self, name: Name, ty: Ty, mutable: bool, span: Span) -> L {
        self.f.locals.push(Local { name, ty, mutable, span, level: 0 });
        self.f.visible.push(self.f.locals.len() - 1);
        self.f.locals.len() - 1
    }

    fn scoped<T>(&mut self, f: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        let outer = self.f.visible.len();
        let r = f(self);
        self.f.visible.truncate(outer);
        r
    }

    fn block(&mut self, block: Block, span: Span) -> Res<E> {
        self.scoped(|c| {
            let mut ty = VOID;
            let mut code = Vec::new();
            for stmt in block.ids() {
                let e = c.stmt(stmt)?;
                if e.ty == NEVER {
                    ty = NEVER;
                }
                code.push(e);
            }
            Ok(node(K::Block(code), ty, span))
        })
    }

    fn condition(&mut self, id: Id<Expr>) -> Res<E> {
        self.value(id, BOOL)
    }

    fn stmt(&mut self, id: Id<Stmt>) -> Res<E> {
        self.stmt_node(self.ast.stmts[id])
    }

    fn stmt_node(&mut self, Stmt { kind, span }: Stmt) -> Res<E> {
        Ok(match kind {
            StmtKind::Let { bind, name, ty, init } => {
                let declared = ty.map(|t| self.ty(self.ast.types[t])).transpose()?;
                let init = match (init, declared) {
                    (Some(init), Some(ty)) => Some(self.value(init, ty)?),
                    (Some(init), None) => Some(self.expr(init, None)?),
                    // Reading it before assignment must be ruled out by flow analysis first.
                    (None, _) => return err(span, "a variable needs an initial value"),
                };
                let ty = declared.or(init.as_ref().map(|e| e.ty)).unwrap();
                if ty == VOID {
                    return err(span, format!("`{name}` would hold no value"));
                }
                if bind == Bind::Mut {
                    return err(span, "`mut` bindings are not supported yet");
                }
                let local = self.declare(name, ty, bind == Bind::Let, span);
                node(K::Let(local, init.map(Box::new)), VOID, span)
            }
            StmtKind::Expr(e) => self.expr(e, None)?,
            StmtKind::Block(b) => self.block(b, span)?,
            StmtKind::Unsafe(b) => {
                let outer = std::mem::replace(&mut self.f.in_unsafe, true);
                let block = self.block(b, span);
                self.f.in_unsafe = outer;
                block?
            }
            StmtKind::If(cond, then, other) => {
                let cond = self.condition(cond)?;
                let (then, other) = (self.block(then, span)?, self.block(other, span)?);
                let ty = if then.ty == NEVER && other.ty == NEVER { NEVER } else { VOID };
                node(K::If(cond.into(), then.into(), other.into()), ty, span)
            }
            StmtKind::While(cond, body) => {
                let cond = self.condition(cond)?;
                self.loop_(cond, node(K::Void, VOID, span), body, span)?
            }
            StmtKind::For { init, cond, step, body } => self.scoped(|c| {
                let mut code = Vec::new();
                if let Some(init) = init {
                    code.push(c.stmt(init)?);
                }
                let cond = match cond {
                    Some(cond) => c.condition(cond)?,
                    None => node(K::Bool(true), BOOL, span),
                };
                let step = match step {
                    Some(step) => c.expr(step, None)?,
                    None => node(K::Void, VOID, span),
                };
                let looped = c.loop_(cond, step, body, span)?;
                let ty = looped.ty;
                code.push(looped);
                Ok(node(K::Block(code), ty, span))
            })?,
            StmtKind::Return(value) => {
                let ret = self.f.ret;
                let value = match value {
                    Some(value) => Some(Box::new(self.value(value, ret)?)),
                    None if self.types.unify(ret, VOID) => None,
                    None => return err(span, format!("expected a return value of type {}", self.show(ret))),
                };
                node(K::Return(value), NEVER, span)
            }
            StmtKind::Break | StmtKind::Continue if self.f.loops.is_empty() => {
                return err(span, "not inside a loop");
            }
            StmtKind::Break => {
                *self.f.loops.last_mut().unwrap() = true;
                node(K::Break, NEVER, span)
            }
            StmtKind::Continue => node(K::Continue, NEVER, span),
            _ => return err(span, "this statement is not supported yet"),
        })
    }

    fn loop_(&mut self, cond: E, step: E, body: Block, span: Span) -> Res<E> {
        self.f.loops.push(false);
        let body = self.block(body, span)?;
        let breaks = self.f.loops.pop().unwrap();
        let ty = if matches!(cond.k, K::Bool(true)) && !breaks { NEVER } else { VOID };
        Ok(node(K::Loop { cond: cond.into(), step: step.into(), body: body.into() }, ty, span))
    }

    // ---- expressions ----

    fn value(&mut self, id: Id<Expr>, want: Ty) -> Res<E> {
        let e = self.expr(id, Some(want))?;
        self.coerce(e, want)
    }

    fn is_literal(&self, id: Id<Expr>) -> bool {
        match self.ast.exprs[id].kind {
            ExprKind::Int(_) | ExprKind::Float(_) => true,
            ExprKind::Unary(_, a) => self.is_literal(a),
            _ => false,
        }
    }

    /// Checks two operands, letting a literal on either side take the other's type.
    fn operands(&mut self, a: Id<Expr>, b: Id<Expr>, hint: Option<Ty>) -> Res<(E, E)> {
        if self.is_literal(a) && !self.is_literal(b) {
            let b = self.expr(b, hint)?;
            let a = self.expr(a, Some(b.ty))?;
            return self.join(a, b);
        }
        let a = self.expr(a, hint)?;
        let b = self.expr(b, Some(a.ty))?;
        self.join(a, b)
    }

    /// `hint` is the type the context would like; it guides literals and is not enforced.
    fn expr(&mut self, id: Id<Expr>, hint: Option<Ty>) -> Res<E> {
        let Expr { kind, span } = self.ast.exprs[id];
        Ok(match kind {
            ExprKind::Int(n) => match hint {
                Some(t) if self.types.is_float(t) => node(K::Float(n as f64), t, span),
                _ => {
                    let ty = self.types.var(true);
                    node(K::Int(n as i128), ty, span)
                }
            },
            ExprKind::Float(n) => {
                let ty = hint.filter(|t| self.types.is_float(*t)).unwrap_or(F64);
                node(K::Float(n), ty, span)
            }
            ExprKind::Bool(b) => node(K::Bool(b), BOOL, span),
            ExprKind::Ident(name) => match self.local(name) {
                Some(l) => self.place_of(l, span),
                None => return err(span, format!("`{name}` is not defined")),
            },
            ExprKind::This => match self.local(Name::new("this")) {
                Some(l) => self.place_of(l, span),
                None => return err(span, "`this` exists only inside methods"),
            },
            ExprKind::Member(base, name) => {
                let base = self.expr(base, None)?;
                let T::Struct(id, _) = *self.types.kind(base.ty) else {
                    return err(span, format!("{} has no field `{name}`", self.show(base.ty)));
                };
                let Some(i) = self.structs[id].fields.iter().position(|(n, _)| *n == name) else {
                    return err(span, format!("{} has no field `{name}`", self.show(base.ty)));
                };
                node(K::Field(base.into(), i), self.structs[id].fields[i].1, span)
            }
            ExprKind::Object(fields) => self.object(fields, hint, span)?,
            ExprKind::Unary(op, a) => self.unary(op, a, hint, span)?,
            ExprKind::Binary(op, a, b) => self.binary(op, a, b, hint, span)?,
            ExprKind::Logic(op, a, b) => {
                let make = match op {
                    Logic::And => K::And,
                    Logic::Or => K::Or,
                    Logic::Coalesce => return err(span, "`??` is not supported yet"),
                };
                let (a, b) = (self.condition(a)?, self.condition(b)?);
                node(make(a.into(), b.into()), BOOL, span)
            }
            ExprKind::Cond(cond, a, b) => {
                let cond = self.condition(cond)?;
                let (a, b) = self.operands(a, b, hint)?;
                let ty = if a.ty == NEVER { b.ty } else { a.ty };
                node(K::If(cond.into(), a.into(), b.into()), ty, span)
            }
            ExprKind::Cast(a, ty) => {
                let ty = self.ty(self.ast.types[ty])?;
                let a = self.expr(a, None)?;
                let numeric = |t| self.types.is_int(t) || self.types.is_float(t);
                if !numeric(ty) || !(numeric(a.ty) || a.ty == BOOL) {
                    return err(span, format!("cannot convert {} to {}", self.show(a.ty), self.show(ty)));
                }
                node(K::Cast(a.into()), ty, span)
            }
            ExprKind::Assign(op, place, value) => self.assign(op, place, value, span)?,
            ExprKind::Call(callee, args) => self.call(callee, args, span)?,
            ExprKind::Mut(_) => return err(span, "`mut` marks an argument; it has no meaning here"),
            _ => return err(span, "this expression is not supported yet"),
        })
    }

    /// The place a local names. A borrowed parameter names what it borrows.
    fn place_of(&self, l: L, span: Span) -> E {
        let ty = self.f.locals[l].ty;
        let local = node(K::Local(l), ty, span);
        match *self.types.kind(ty) {
            T::Ref(inner) | T::Mut(inner) => node(K::Deref(local.into()), inner, span),
            _ => local,
        }
    }

    fn object(&mut self, fields: List<(Name, Id<Expr>)>, hint: Option<Ty>, span: Span) -> Res<E> {
        let Some((ty, id)) = hint.and_then(|t| match self.types.kind(t) {
            T::Struct(id, _) => Some((t, *id)),
            _ => None,
        }) else {
            return err(span, "cannot tell which struct this is; add a type annotation");
        };
        let mut values: Vec<(usize, E)> = Vec::new();
        for (name, value) in &self.ast.fields[fields] {
            let at = self.ast.exprs[*value].span;
            let Some(i) = self.structs[id].fields.iter().position(|(n, _)| n == name) else {
                return err(at, format!("{} has no field `{name}`", self.show(ty)));
            };
            if values.iter().any(|(j, _)| *j == i) {
                return err(at, format!("`{name}` is given twice"));
            }
            values.push((i, self.value(*value, self.structs[id].fields[i].1)?));
        }
        let given = |i| values.iter().any(|(j, _)| *j == i);
        if let Some((_, (name, _))) = self.structs[id].fields.iter().enumerate().find(|(i, _)| !given(*i)) {
            return err(span, format!("`{name}` is missing"));
        }
        Ok(node(K::Struct(values), ty, span))
    }

    // ---- calls ----

    fn call(&mut self, callee: Id<Expr>, args: List<Expr>, span: Span) -> Res<E> {
        let Expr { kind, span: at } = self.ast.exprs[callee];
        let (id, receiver) = match kind {
            ExprKind::Ident(name) => match self.scope.get(&name) {
                Some(Item::Func(id)) => (*id, None),
                _ => return err(at, format!("`{name}` is not a function")),
            },
            ExprKind::Member(base, name) => {
                let (owner, receiver) = match self.struct_name(base) {
                    Some(id) => (id, None),
                    None => {
                        let base = self.expr(base, None)?;
                        let T::Struct(id, _) = *self.types.kind(base.ty) else {
                            return err(at, format!("{} has no method `{name}`", self.show(base.ty)));
                        };
                        (id, Some(base))
                    }
                };
                let Some(id) = self.methods[owner].clone().find(|m| self.decls[*m].func.name == name) else {
                    return err(at, format!("{} has no method `{name}`", self.structs[owner].name));
                };
                let is_static = self.decls[id].func.params.first().is_none_or(|p| p.ty.is_some());
                if is_static != receiver.is_none() {
                    let kind = if is_static { "is static; call it on the type" } else { "needs a value to act on" };
                    return err(at, format!("`{name}` {kind}"));
                }
                (id, receiver)
            }
            _ => return err(at, "this is not a function"),
        };
        let func = self.decls[id].func;
        if func.body.is_none() && !self.f.in_unsafe {
            return err(span, format!("`{}` is an extern function; call it inside `unsafe {{ }}`", func.name));
        }
        let signature = self.signature(id, span)?;
        let mut params = func.params.iter().map(|p| p.mode).zip(signature.params);
        let mut checked = Vec::new();
        if let Some(receiver) = receiver {
            let (mode, _) = params.next().unwrap();
            checked.push(self.pass(receiver, mode)?);
        }
        if params.len() != args.ids().len() {
            let (want, got) = (params.len(), args.ids().len());
            return err(span, format!("`{}` takes {want} arguments, but {got} were given", func.name));
        }
        for (arg, (mode, ty)) in args.ids().zip(params) {
            checked.push(self.argument(arg, mode, ty)?);
        }
        let callee = if func.body.is_none() { Callee::Extern(id) } else { Callee::Fn(id) };
        Ok(node(K::Call(callee, checked), signature.ret, span))
    }

    /// The struct named by `id`, as in `Point.origin()`, unless a local hides it.
    fn struct_name(&self, id: Id<Expr>) -> Option<usize> {
        match self.ast.exprs[id].kind {
            ExprKind::Ident(name) if self.local(name).is_none() => match self.scope.get(&name) {
                Some(Item::Struct(id)) => Some(*id),
                _ => None,
            },
            _ => None,
        }
    }

    fn argument(&mut self, id: Id<Expr>, mode: Mode, param: Ty) -> Res<E> {
        let (id, marked) = match self.ast.exprs[id].kind {
            ExprKind::Mut(place) => (place, true),
            _ => (id, false),
        };
        let span = self.ast.exprs[id].span;
        if marked != (mode == Mode::Mut) {
            let msg = if marked { "this parameter is not `mut`" } else { "the function changes this argument; pass it as `mut`" };
            return err(span, msg);
        }
        let want = match *self.types.kind(param) {
            T::Ref(t) | T::Mut(t) => t,
            _ => param,
        };
        if !marked {
            let e = self.value(id, want)?;
            return self.pass(e, mode);
        }
        let e = self.expr(id, None)?;
        // Writes go through to the caller, so the type must match exactly, without widening.
        if !self.types.unify(e.ty, want) {
            return err(span, format!("expected {}, found {}", self.show(want), self.show(e.ty)));
        }
        self.pass(e, mode)
    }

    fn pass(&mut self, e: E, mode: Mode) -> Res<E> {
        let (ty, span) = (e.ty, e.span);
        let wrap = match mode {
            Mode::Mut => {
                self.require_mutable(&e)?;
                T::Mut(ty)
            }
            Mode::Borrow if self.is_struct(ty) => T::Ref(ty),
            _ => return Ok(e),
        };
        Ok(node(K::Borrow(e.into(), mode == Mode::Mut), self.types.add(wrap), span))
    }

    fn require_mutable(&self, e: &E) -> Res<()> {
        match &e.k {
            K::Field(base, _) => self.require_mutable(base),
            K::Local(l) if self.f.locals[*l].mutable => Ok(()),
            K::Local(l) => {
                err(e.span, format!("cannot change `{}`; declare it with `let`", self.f.locals[*l].name))
            }
            K::Deref(b) => match (&b.k, self.types.kind(b.ty)) {
                (_, T::Mut(_)) => Ok(()),
                (K::Local(l), _) if self.f.locals[*l].name.text() == "this" => {
                    err(e.span, "this method must be declared `mut` to change `this`")
                }
                (K::Local(l), _) => {
                    err(e.span, format!("`{}` is borrowed; declare the parameter as `mut`", self.f.locals[*l].name))
                }
                _ => err(e.span, "cannot change a borrowed value"),
            },
            _ => err(e.span, "this is a temporary value, so changing it has no effect"),
        }
    }

    fn local(&self, name: Name) -> Option<L> {
        self.f.visible.iter().rev().copied().find(|l| self.f.locals[*l].name == name)
    }

    fn unary(&mut self, op: UnOp, a: Id<Expr>, hint: Option<Ty>, span: Span) -> Res<E> {
        let a = self.expr(a, hint)?;
        let ok = match op {
            UnOp::Not => a.ty == BOOL,
            UnOp::Neg => self.types.is_signed(a.ty),
            UnOp::BitNot => self.types.is_int(a.ty),
        };
        if !ok {
            return err(span, format!("this operator does not apply to {}", self.show(a.ty)));
        }
        let ty = a.ty;
        Ok(match (op, a.k) {
            // Folded so that `-128` is range-checked as one literal.
            (UnOp::Neg, K::Int(n)) => node(K::Int(-n), ty, span),
            (UnOp::Neg, K::Float(n)) => node(K::Float(-n), ty, span),
            (_, k) => node(K::Un(op, node(k, ty, a.span).into()), ty, span),
        })
    }

    fn binary(&mut self, op: BinOp, a: Id<Expr>, b: Id<Expr>, hint: Option<Ty>, span: Span) -> Res<E> {
        use BinOp::*;
        let compares = matches!(op, Eq | Ne | Lt | Le | Gt | Ge);
        let (a, b) = self.operands(a, b, if compares { None } else { hint })?;
        let ty = a.ty;
        let ok = match op {
            Eq | Ne => ty == BOOL || self.types.is_int(ty) || self.types.is_float(ty),
            And | Or | Xor | Shl | Shr => self.types.is_int(ty),
            _ => self.types.is_int(ty) || self.types.is_float(ty),
        };
        if !ok {
            return err(span, format!("this operator does not apply to {}", self.show(ty)));
        }
        Ok(node(K::Bin(op, a.into(), b.into()), if compares { BOOL } else { ty }, span))
    }

    fn assign(&mut self, op: Option<BinOp>, place: Id<Expr>, value: Id<Expr>, span: Span) -> Res<E> {
        let target = self.expr(place, None)?;
        self.require_mutable(&target)?;
        let Some(op) = op else {
            let value = self.value(value, target.ty)?;
            return Ok(node(K::Assign(target.into(), value.into()), VOID, span));
        };
        let combined = self.binary(op, place, value, Some(target.ty), span)?;
        let K::Bin(_, a, b) = combined.k else { unreachable!("arithmetic lowers to Bin") };
        if !a.is_place() {
            // The left side had to widen, so the result would not fit back into it.
            return err(span, format!("cannot store {} in {}; convert it with `as`", self.show(b.ty), self.show(target.ty)));
        }
        Ok(node(K::OpAssign(op, a, b), VOID, span))
    }
}
