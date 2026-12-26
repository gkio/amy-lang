//! What the compiler works out: constants, tables of them, and the defaults of fields.
//!
//! A number or a text is checked again at every use, as if it stood there. An array or a struct made of constants is
//! a table: it exists once, in memory that nothing can change, and every use borrows it. In the file being run, one
//! that no function uses is a variable like any other, so the statements there can change it or give it away.
use super::{node, Checker, Constant, Entry, Frame, Group, Implied, Item, Loaded};
use amy_ast::*;
use amy_hir::{E, K};
use amy_ast::intern::{Name, Set};
use amy_common::pool::Id;
use amy_common::source::{err, Diag, Res, Span};
use amy_hir::types::{Ty, NEVER, T, VOID};

/// What a constant can be.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Number,
    Text,
    Table,
}

/// What constants are computed with.
#[derive(Clone, Copy)]
pub(super) enum Number {
    Int(i128),
    Float(f64),
    Bool(bool),
}

impl Number {
    fn of(k: &K) -> Option<Number> {
        match k {
            K::Int(n) => Some(Number::Int(*n)),
            K::Float(n) => Some(Number::Float(*n)),
            K::Bool(b) => Some(Number::Bool(*b)),
            _ => None,
        }
    }
}

impl From<Number> for K {
    fn from(n: Number) -> K {
        match n {
            Number::Int(n) => K::Int(n),
            Number::Float(n) => K::Float(n),
            Number::Bool(b) => K::Bool(b),
        }
    }
}

impl<'a> Checker<'a> {
    /// Finds the constants among the statements of the current module, which is or is not the file to run.
    pub(super) fn declare_constants(&mut self, mut runs: bool) {
        let m = &self.modules[self.module].module;
        for stmt in &m.main {
            if let StmtKind::Let { bind: Bind::Const, name, ty, init: Some(value) } = stmt.kind {
                let kind = self.constancy(value);
                // Whoever uses it does not wait for the statements around it, so functions make it while compiling.
                let shared = !runs || m.exported.contains(&self.declared(name).0) || self.implied.contains(&Implied::Table(stmt.span));
                if kind.is_ok() || shared {
                    // Only what stands in a place can be compared with `null` first and used afterwards.
                    let in_place = ty.is_some_and(|ty| self.has_choices(ty));
                    self.declare_constant(stmt, if in_place { Kind::Table } else { kind.unwrap_or(Kind::Table) }, kind.is_err());
                    continue;
                }
            }
            // One is enough, but the constants after it are there all the same.
            if !std::mem::replace(&mut runs, true) {
                self.errors.push(Diag::new(stmt.span, "only the file being run can have top-level statements, except for constants"));
            }
        }
    }

    /// Declares the one in `stmt`. `runs` tells whether functions have to run to make it.
    pub(super) fn declare_constant(&mut self, stmt: &Stmt, kind: Kind, runs: bool) -> usize {
        let StmtKind::Let { name, ty, init: Some(value), .. } = stmt.kind else { unreachable!("a constant has a value") };
        let (name, at) = self.declared(name);
        let exported = self.modules[self.module].module.exported.contains(&name);
        self.define(name, Item::Const(self.constants.len()), exported, stmt.span);
        self.constants.push(Constant { name, at, span: stmt.span, module: self.module, ty, value, kind, runs, table: None });
        self.constants.len() - 1
    }

    /// Declares a `const` of the current module that functions use, but have to make first.
    pub(super) fn declare_made(&mut self, name: Name) -> Option<usize> {
        let module: &'a Loaded = self.modules[self.module];
        let named = |stmt: &&Stmt| matches!(stmt.kind, StmtKind::Let { bind: Bind::Const, name: other, init: Some(_), .. } if self.declared(other).0 == name);
        let stmt = module.module.main.iter().find(named)?;
        // The next attempt knows this from the start. This one goes on, to find all of them at once.
        self.imply(Implied::Table(stmt.span));
        Some(self.declare_constant(stmt, Kind::Table, true))
    }

    /// Whether `name` is one of those in a pattern.
    fn declares(&self, pattern: Id<Expr>, name: Name) -> bool {
        match self.ast().exprs[pattern].kind {
            ExprKind::Object(fields) => self.ast().fields[fields].iter().any(|(_, part)| self.declares(*part, name)),
            ExprKind::Array(parts) => parts.ids().any(|part| self.declares(part, name)),
            _ => self.declared(pattern).0 == name,
        }
    }

    /// The value of something that nothing here declares yet.
    pub(super) fn use_undeclared(&mut self, name: Name, span: Span) -> Res<E> {
        if let Some(constant) = self.declare_made(name) {
            return self.use_constant(constant, span);
        }
        let variable = |stmt: &Stmt| matches!(stmt.kind, StmtKind::Let { name: part, .. } | StmtKind::Unpack { pattern: part, .. } if self.declares(part, name));
        let is_later = self.modules[self.module].module.main.iter().any(variable);
        let more = if is_later {
            " here: it is no constant, so only the statements after it can use it".to_string()
        } else {
            super::library_module(name.text()).map_or(String::new(), |module| format!("; it is in the library: `import {{ {name} }} from \"{module}\"`"))
        };
        err(span, format!("`{name}` is not defined{more}"))
    }

    /// Whether a value of this type can be one of several: `T | null`, or a `type`.
    fn has_choices(&self, ty: Id<TyExpr>) -> bool {
        match self.ast().types[ty].kind {
            TyKind::Null(_) => true,
            TyKind::Name(name, _) => matches!(self.lookup(name), Some(Item::Union(_))),
            _ => false,
        }
    }

    /// Checks the constants from `first` on, once every name is known.
    pub(super) fn check_constants(&mut self, first: usize, entries: &[Entry]) {
        // In a part of a file, all of them are tables: what the other parts do with them does not show there.
        let variables: Set<usize> = entries.iter().filter(|entry| entry.is_whole()).map(|entry| entry.file).collect();
        for id in first..self.constants.len() {
            let Constant { module, span, kind, name, runs, .. } = self.constants[id];
            if runs {
                continue;
            }
            let checked = if kind != Kind::Table {
                self.f = Frame::new(VOID);
                self.constant(id).and_then(|value| self.finish(None, Vec::new(), value)).err()
            } else if !variables.contains(&module) || self.modules[module].module.exported.contains(&name) || self.implied.contains(&Implied::Table(span)) {
                let cut = entries.iter().any(|entry| entry.file == module && !entry.is_whole());
                self.table(id).err().or_else(|| (cut && self.shows_drop(id)).then(|| Diag::new(span, "only the whole file can tell when this is dropped")))
            } else {
                None
            };
            self.errors.extend(checked);
        }
    }

    /// Whether a `drop` of the program runs when this constant goes away, which it never does if it is a table.
    fn shows_drop(&self, id: usize) -> bool {
        let (mut next, mut seen) = (Vec::from_iter(self.constants[id].table.map(|(ty, _)| ty)), Set::default());
        while let Some(ty) = next.pop() {
            if !self.shapes.needs_drop(ty) || !seen.insert(ty) {
                continue;
            }
            if self.shapes.drops.contains_key(&ty) && self.home(ty).is_some_and(|home| !self.modules[home].standard) {
                return true;
            }
            // What an array or a map of the library has is behind a pointer, so only its type says it.
            next.extend(self.types.kind(ty).parts());
            next.extend(self.shapes.fields.get(&ty).into_iter().flat_map(|fields| fields.iter().map(|(_, field)| *field)));
        }
        false
    }

    /// What `id` is, if it always has the same value. Otherwise the part of it that is in the way.
    fn constancy(&self, id: Id<Expr>) -> Result<Kind, Span> {
        let Expr { kind, span } = self.ast().exprs[id];
        let number = |id| match self.constancy(id)? {
            Kind::Number => Ok(Kind::Number),
            _ => Err(span),
        };
        match kind {
            ExprKind::Str(_) => Ok(Kind::Text),
            ExprKind::Bytes(_) => Ok(Kind::Table),
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) => Ok(Kind::Number),
            ExprKind::Unary(_, a) | ExprKind::Cast(a, _) => number(a),
            ExprKind::Binary(_, a, b) => number(a).and(number(b)),
            ExprKind::Array(items) => items.ids().try_for_each(|item| self.part(item)).map(|()| Kind::Table),
            ExprKind::Object(fields) => self.ast().fields[fields].iter().try_for_each(|(_, value)| self.part(*value)).map(|()| Kind::Table),
            ExprKind::Ident(name) => match self.lookup(name) {
                Some(Item::Const(id)) if self.constants[id].kind != Kind::Table => Ok(self.constants[id].kind),
                _ => Err(span),
            },
            ExprKind::Member(base, _) if matches!(self.ast().exprs[base].kind, ExprKind::Ident(name) if matches!(self.lookup(name), Some(Item::Enum(_)))) => {
                Ok(Kind::Number)
            }
            _ => Err(span),
        }
    }

    /// Whether `id` can be an item or a field in a constant.
    fn part(&self, id: Id<Expr>) -> Result<(), Span> {
        if let ExprKind::Null = self.ast().exprs[id].kind { Ok(()) } else { self.constancy(id).map(|_| ()) }
    }

    /// The value of a constant where it is used at `span`. It does not see the variables of the function that uses it.
    pub(super) fn use_constant(&mut self, id: usize, span: Span) -> Res<E> {
        let Constant { name, kind, span: declared, .. } = self.constants[id];
        if kind != Kind::Table {
            return self.use_number(id, span);
        }
        if self.making.contains(&id) {
            return err(span, format!("`{name}` would need itself"));
        }
        if self.constants[id].table.is_none() {
            // The next attempt knows that something besides the statements around it uses this one. A question has none.
            if self.question.is_none() && !self.constants[id].runs {
                self.imply(Implied::Table(declared));
            }
            let made = self.table(id);
            self.go_on(made, ())?;
        }
        let (ty, table) = self.constants[id].table.expect("it was just made");
        if ty == NEVER {
            return Ok(node(K::Void, NEVER, span));
        }
        if let Some(E { k: k @ (K::Int(_) | K::Float(_) | K::Bool(_) | K::Str(_)), .. }) = self.tables.get(table) {
            return Ok(node(k.clone(), ty, span));
        }
        let borrow = self.types.add(T::Ref(ty));
        Ok(node(K::Deref(node(K::Table(table), borrow, span).into()), ty, span))
    }

    /// The same for a number or a text. If it is made of others, a function gets the calculation, but another constant only the
    /// name: written out, one that uses two others would have twice their size, and so on.
    fn use_number(&mut self, id: usize, span: Span) -> Res<E> {
        if !self.f.named {
            let value = self.constant(id)?;
            return Ok(node(value.k, value.ty, span));
        }
        if let Some((k, ty)) = self.uses.get(&id).cloned() {
            // Only a whole number takes the type that is wanted where it is used.
            let ty = ty.unwrap_or_else(|| self.types.var(true));
            return Ok(node(k, ty, span));
        }
        let value = self.constant(id)?;
        let k = if let K::Int(_) | K::Float(_) | K::Bool(_) | K::Str(_) = value.k { value.k } else { K::Constant(id) };
        let settled = (!self.types.has_vars(value.ty)).then(|| self.types.head(value.ty));
        self.uses.insert(id, (k.clone(), settled));
        Ok(node(k, value.ty, span))
    }

    /// What `K::Constant` stands for, once it is known that its type is `ty`.
    pub(super) fn constant_as(&mut self, id: usize, ty: Ty) -> Res<K> {
        if let Some(value) = self.values.get(&(id, ty)) {
            return Ok(value.clone());
        }
        let mut value = self.constant(id)?;
        self.types.unify(value.ty, ty);
        self.resolve(&mut value)?;
        // What cannot be worked out stays a calculation: a program that divides by zero says where.
        let _ = self.compute(&mut value);
        self.values.insert((id, ty), value.k.clone());
        Ok(value.k)
    }

    /// The value of a constant, which has the same types as if it stood there itself.
    pub(super) fn constant(&mut self, id: usize) -> Res<E> {
        let Constant { module, ty, value, kind, .. } = self.constants[id];
        self.apart(module, |c| {
            (c.f.constant, c.f.named) = (kind == Kind::Table, true);
            let ty = ty.map(|ty| c.ty(c.ast().types[ty])).transpose()?;
            match ty {
                Some(ty) => c.value(value, ty),
                None => c.expr(value, None),
            }
        })
    }

    /// Makes the one value that all uses of a table share.
    pub(super) fn table(&mut self, id: usize) -> Res<()> {
        // If this fails, that is reported once. `never` fits anywhere, so its uses add no noise.
        self.constants[id].table = Some((NEVER, usize::MAX - id));
        let Constant { name, span, runs, .. } = self.constants[id];
        if runs {
            self.making.push(id);
            let made = self.run_for_table(id);
            self.making.pop();
            self.tables.extend(made?);
            return Ok(());
        }
        let value = self.constant(id)?;
        // Numbers without a type are `i64`, so what is left has no type at all.
        let ty = self.types.resolve(value.ty);
        if self.types.has_vars(ty) {
            return err(span, format!("cannot tell the type of `{name}`; write it, as in `const {name}: i64[] = []`"));
        }
        let value = self.worked_out(value)?;
        self.constants[id].table = Some((ty, self.tables.len()));
        self.tables.push(value);
        Ok(())
    }

    /// The value of a constant that functions make, or nothing if there is a mistake that is reported already.
    fn run_for_table(&mut self, id: usize) -> Res<Option<E>> {
        let Constant { module, ty, value, span, .. } = self.constants[id];
        let function = self.apart(module, |c| {
            let ty = ty.map(|ty| c.ty(c.ast().types[ty])).transpose()?;
            let value = match ty {
                Some(ty) => c.value(value, ty)?,
                None => c.expr(value, None)?,
            };
            c.f.ret = value.ty;
            let at = value.span;
            c.finish(None, Vec::new(), node(K::Return(Some(value.into())), NEVER, at))
        })?;
        // Even if there is no value, what uses it can be checked.
        let ty = function.ret;
        self.constants[id].table = Some((ty, usize::MAX - id));
        // What is implied can still change what the functions are, and a question is about no more than the type.
        if self.question.is_some() || !self.found.is_empty() {
            return Ok(None);
        }
        match self.evaluate(function) {
            Ok(value) => {
                self.constants[id].table = Some((ty, self.tables.len()));
                Ok(Some(value))
            }
            Err(Some(mut mistake)) => {
                mistake.note = Some((span, "functions or other files use this constant, so it is made while compiling; pass it to them to make it when the program runs"));
                Err(mistake)
            }
            Err(None) => Ok(None),
        }
    }

    /// The name of the constant that a table was made for.
    /// The constant that a table is for. None for the empty array that stands after a `??` whose left side is borrowed.
    pub(super) fn table_name(&self, table: usize) -> Option<Name> {
        self.constants.iter().find(|c| c.table.is_some_and(|(_, id)| id == table)).map(|c| c.name)
    }

    // ---- defaults ----

    /// The value of a field that a record at `span` leaves out.
    pub(super) fn default(&mut self, record: Ty, field: usize, span: Span) -> Res<E> {
        let T::Struct(id, targs) = self.types.kind(record).clone() else { unreachable!("a record is a struct") };
        let Group { decl, module, .. } = self.structs[id];
        let Field { name, ty, default, .. } = decl.fields[field];
        let Some(value) = default else {
            if name.text() == "(hidden)" {
                return err(span, "nobody knows the fields of this type, only the methods of its interface");
            }
            return err(span, format!("`{name}` is missing"));
        };
        let written = self.modules[module].module.ast.exprs[value].span;
        if self.filling.contains(&written) {
            return err(written, format!("the default of `{name}` would contain itself"));
        }
        self.filling.push(written);
        // It belongs to the struct, so it sees nothing of the function that leaves it out.
        let visible = std::mem::take(&mut self.f.visible);
        let outer = self.f.outer.take();
        let env = decl.tparams.iter().map(|p| p.name).zip(targs).collect();
        let value = self.within(module, env, |c| {
            let ty = c.ty(ty)?;
            c.value(value, ty)
        });
        (self.f.visible, self.f.outer) = (visible, outer);
        self.filling.pop();
        value
    }

    /// Checks the defaults of a struct for some type arguments. Without any, it checks what does not depend on them.
    pub(super) fn check_defaults(&mut self, id: usize, targs: &[Ty]) -> Res<()> {
        let Group { decl, module, .. } = self.structs[id];
        if decl.fields.iter().all(|field| field.default.is_none()) {
            return Ok(());
        }
        let env: Vec<_> = decl.tparams.iter().map(|p| p.name).zip(targs.iter().copied()).collect();
        let user = std::mem::replace(&mut self.f, Frame { constant: true, ..Frame::new(VOID) });
        let checked = self.within(module, env, |c| {
            for Field { ty, default, .. } in &decl.fields {
                let Some(default) = *default else { continue };
                if let Err(span) = c.part(default) {
                    return err(span, "a default has to be made of numbers, text and constants");
                }
                let Ok(ty) = c.ty(*ty) else { continue };
                c.filling.push(c.ast().exprs[default].span);
                let value = c.value(default, ty).and_then(|value| c.worked_out(value));
                c.filling.pop();
                value?;
            }
            Ok(())
        });
        self.f = user;
        checked
    }

    // ---- values ----

    /// Computes a constant whose types are settled, down to plain numbers, texts, and the arrays and structs around them.
    fn worked_out(&mut self, mut value: E) -> Res<E> {
        self.resolve(&mut value)?;
        self.compute(&mut value)?;
        Ok(value)
    }

    fn compute(&self, e: &mut E) -> Res<()> {
        let mut result = Ok(());
        e.each_mut(&mut |part| {
            if result.is_ok() {
                result = self.compute(part);
            }
        });
        result?;
        // What compares values of a `type` is none.
        let number = |e: &E| Number::of(&e.k).ok_or_else(|| Diag::new(e.span, "a constant can only be calculated from numbers; let a function work this out"));
        e.k = match &e.k {
            K::Float(n) if self.is_single(e.ty) => K::Float(*n as f32 as f64),
            K::Un(op, a) => self.invert(*op, number(a)?, e.ty).into(),
            K::Bin(op, a, b) => self.combine(*op, number(a)?, number(b)?, e.ty, e.span)?.into(),
            K::Cast(a) => self.convert(number(a)?, e.ty).into(),
            _ => return Ok(()),
        };
        Ok(())
    }

    fn is_single(&self, t: Ty) -> bool {
        matches!(self.types.kind(t), T::Float(32))
    }

    pub(super) fn invert(&self, op: UnOp, a: Number, ty: Ty) -> Number {
        match (op, a) {
            (UnOp::Neg, Number::Float(n)) => Number::Float(-n),
            (UnOp::Neg, Number::Int(n)) => Number::Int(self.wrap(-n, ty)),
            (UnOp::BitNot, Number::Int(n)) => Number::Int(self.wrap(!n, ty)),
            (UnOp::Not, Number::Bool(b)) => Number::Bool(!b),
            _ => unreachable!("the checker applies operators to numbers"),
        }
    }

    pub(super) fn combine(&self, op: BinOp, a: Number, b: Number, ty: Ty, span: Span) -> Res<Number> {
        Ok(match (a, b) {
            (Number::Float(a), Number::Float(b)) => match compare(op, &a, &b) {
                Some(b) => Number::Bool(b),
                None if self.is_single(ty) => Number::Float(arithmetic(op, a as f32, b as f32) as f64),
                None => Number::Float(arithmetic(op, a, b)),
            },
            (Number::Bool(a), Number::Bool(b)) => Number::Bool(compare(op, &a, &b).expect("nothing else applies to them")),
            (Number::Int(x), Number::Int(y)) => match compare(op, &x, &y) {
                Some(b) => Number::Bool(b),
                None if matches!(op, BinOp::Div | BinOp::Rem) && y == 0 => return err(span, "division by zero"),
                None => Number::Int(self.wrap(self.whole(op, x, y, ty), ty)),
            },
            _ => unreachable!("both sides have the same type"),
        })
    }

    pub(super) fn convert(&self, a: Number, ty: Ty) -> Number {
        let float = self.types.is_float(ty);
        match a {
            Number::Float(n) if self.is_single(ty) => Number::Float(n as f32 as f64),
            Number::Float(n) if float => Number::Float(n),
            Number::Float(n) => {
                let (min, max) = self.types.int_range(ty);
                Number::Int((n as i128).clamp(min, max))
            }
            Number::Int(n) if self.is_single(ty) => Number::Float(n as f32 as f64),
            Number::Int(n) if float => Number::Float(n as f64),
            Number::Int(n) => Number::Int(self.wrap(n, ty)),
            Number::Bool(b) if float => Number::Float(b as u8 as f64),
            Number::Bool(b) => Number::Int(b as i128),
        }
    }

    fn whole(&self, op: BinOp, x: i128, y: i128, ty: Ty) -> i128 {
        // The amount wraps at the width of the type, as it does when the program runs.
        let amount = || y & (self.bits(ty) as i128 - 1);
        match op {
            BinOp::Add => x + y,
            BinOp::Sub => x - y,
            // The lower half is right even if the whole does not fit.
            BinOp::Mul => x.wrapping_mul(y),
            BinOp::Div => x / y,
            BinOp::Rem => x % y,
            BinOp::And => x & y,
            BinOp::Or => x | y,
            BinOp::Xor => x ^ y,
            BinOp::Shl => x << amount(),
            BinOp::Shr => x >> amount(),
            _ => unreachable!("compared before"),
        }
    }

    fn bits(&self, ty: Ty) -> u32 {
        if let T::Int { bits, .. } = self.types.kind(ty) { *bits as u32 } else { 8 }
    }

    /// What is left of `n` in a whole number of type `ty`.
    fn wrap(&self, n: i128, ty: Ty) -> i128 {
        let (min, _) = self.types.int_range(ty);
        n.wrapping_sub(min).rem_euclid(1 << self.bits(ty)) + min
    }
}

fn compare<N: PartialOrd>(op: BinOp, a: &N, b: &N) -> Option<bool> {
    Some(match op {
        BinOp::Eq => a == b,
        BinOp::Ne => a != b,
        BinOp::Lt => a < b,
        BinOp::Le => a <= b,
        BinOp::Gt => a > b,
        BinOp::Ge => a >= b,
        _ => return None,
    })
}

fn arithmetic<N>(op: BinOp, a: N, b: N) -> N
where
    N: std::ops::Add<Output = N> + std::ops::Sub<Output = N> + std::ops::Mul<Output = N> + std::ops::Div<Output = N> + std::ops::Rem<Output = N>,
{
    match op {
        BinOp::Add => a + b,
        BinOp::Sub => a - b,
        BinOp::Mul => a * b,
        BinOp::Div => a / b,
        BinOp::Rem => a % b,
        _ => unreachable!("the other operators need whole numbers"),
    }
}
