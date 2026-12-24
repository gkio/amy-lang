//! What the compiler works out: constants, tables of them, and the defaults of fields.
//!
//! A number or a text is checked again at every use, as if it stood there. An array or a struct made of constants is
//! a table: it exists once, in memory that nothing can change, and every use borrows it. In the file being run, one
//! that no function uses is a variable like any other, so the statements there can change it or give it away.
use super::{node, Checker, Constant, Entry, Frame, Group, Implied, Item};
use amy_ast::*;
use amy_ast::intern::{Name, Set};
use amy_common::pool::Id;
use amy_common::source::{err, Diag, Res, Span};
use amy_hir::{E, K};
use amy_hir::types::{Ty, NEVER, T, VOID};

/// What a constant can be.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Number,
    Text,
    Table,
}

impl<'a> Checker<'a> {
    /// Finds the constants among the statements of the current module, which is or is not the file to run.
    pub(super) fn declare_constants(&mut self, runs: bool) {
        let m = &self.modules[self.module].module;
        for stmt in &m.main {
            let (name, problem) = match stmt.kind {
                StmtKind::Let { bind: Bind::Const, name, ty, init: Some(value) } => match self.constancy(value) {
                    Ok(kind) => {
                        // Only what stands in a place can be compared with `null` first and used afterwards.
                        let kind = if ty.is_some_and(|ty| self.has_choices(ty)) { Kind::Table } else { kind };
                        let (name, at) = self.declared(name);
                        self.define(name, Item::Const(self.constants.len()), m.exported.contains(&name), stmt.span);
                        self.constants.push(Constant { name, at, span: stmt.span, module: self.module, ty, value, kind, table: None });
                        continue;
                    }
                    Err(problem) => (Some(self.declared(name).0), Some(problem)),
                },
                StmtKind::Let { name, .. } => (Some(self.declared(name).0), None),
                _ => (None, None),
            };
            let msg = match name {
                Some(name) if m.exported.contains(&name) => format!("`{name}` can only be exported if it is made of numbers, text and other constants"),
                _ if !runs => "only the file being run can have top-level statements, except for constants".into(),
                _ => continue,
            };
            self.errors.push(Diag { span: stmt.span, msg, note: problem });
            if !runs {
                return;
            }
        }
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
            let Constant { module, span, kind, name, .. } = self.constants[id];
            let checked = if kind != Kind::Table {
                self.f = Frame::new(VOID);
                self.constant(id).and_then(|value| self.finish(Vec::new(), value)).err()
            } else if !variables.contains(&module) || self.modules[module].module.exported.contains(&name) || self.implied.contains(&Implied::Table(span)) {
                self.table(id).err()
            } else {
                None
            };
            self.errors.extend(checked);
        }
    }

    /// What `id` is, if it always has the same value. Otherwise the part of it that is in the way.
    fn constancy(&self, id: Id<Expr>) -> Result<Kind, (Span, &'static str)> {
        let Expr { kind, span } = self.ast().exprs[id];
        let number = |id| match self.constancy(id)? {
            Kind::Number => Ok(Kind::Number),
            _ => Err((self.ast().exprs[id].span, "only numbers can be combined here")),
        };
        match kind {
            ExprKind::Str(_) => Ok(Kind::Text),
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) => Ok(Kind::Number),
            ExprKind::Unary(_, a) | ExprKind::Cast(a, _) => number(a),
            ExprKind::Binary(_, a, b) => number(a).and(number(b)),
            ExprKind::Array(items) => items.ids().try_for_each(|item| self.part(item)).map(|()| Kind::Table),
            ExprKind::Object(fields) => self.ast().fields[fields].iter().try_for_each(|(_, value)| self.part(*value)).map(|()| Kind::Table),
            ExprKind::Ident(name) => match self.lookup(name) {
                Some(Item::Const(id)) if self.constants[id].kind != Kind::Table => Ok(self.constants[id].kind),
                Some(Item::Const(_)) => Err((span, "write it out here; only constant numbers and texts can be used by name")),
                _ => Err((span, "this is not a constant from above or from another file")),
            },
            ExprKind::Member(base, _) if matches!(self.ast().exprs[base].kind, ExprKind::Ident(name) if matches!(self.lookup(name), Some(Item::Enum(_)))) => {
                Ok(Kind::Number)
            }
            _ => Err((span, "this is only known when the program runs")),
        }
    }

    /// Whether `id` can be an item or a field in a constant.
    fn part(&self, id: Id<Expr>) -> Result<(), (Span, &'static str)> {
        if let ExprKind::Null = self.ast().exprs[id].kind { Ok(()) } else { self.constancy(id).map(|_| ()) }
    }

    /// The value of a constant where it is used at `span`. It does not see the variables of the function that uses it.
    pub(super) fn use_constant(&mut self, id: usize, span: Span) -> Res<E> {
        let Constant { name, kind, span: declared, .. } = self.constants[id];
        if kind != Kind::Table {
            let value = self.constant(id)?;
            return Ok(node(value.k, value.ty, span));
        }
        if self.question.is_some() && self.constants[id].table.is_none() {
            // There is no next attempt, and the statements around it are done with it.
            let made = self.table(id);
            self.go_on(made, ())?;
        }
        let Some((ty, table)) = self.constants[id].table else {
            // The next attempt knows that something besides the statements around it uses this one.
            self.imply(Implied::Table(declared));
            return err(span, format!("`{name}` has a mistake"));
        };
        if ty == NEVER {
            return Ok(node(K::Void, NEVER, span));
        }
        let borrow = self.types.add(T::Ref(ty));
        Ok(node(K::Deref(node(K::Table(table), borrow, span).into()), ty, span))
    }

    /// The value of a constant, which has the same types as if it stood there itself.
    pub(super) fn constant(&mut self, id: usize) -> Res<E> {
        let Constant { module, ty, value, kind, .. } = self.constants[id];
        self.apart(module, |c| {
            c.f.constant = kind == Kind::Table;
            let ty = ty.map(|ty| c.ty(c.ast().types[ty])).transpose()?;
            match ty {
                Some(ty) => c.value(value, ty),
                None => c.expr(value, None),
            }
        })
    }

    /// Makes the one value that all uses of a table share.
    fn table(&mut self, id: usize) -> Res<()> {
        // If this fails, that is reported once. `never` fits anywhere, so its uses add no noise.
        self.constants[id].table = Some((NEVER, usize::MAX));
        let Constant { name, span, .. } = self.constants[id];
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

    /// The name of the constant that a table was made for.
    pub(super) fn table_name(&self, table: usize) -> Name {
        self.constants.iter().find(|c| c.table.is_some_and(|(_, id)| id == table)).expect("every table has a constant").name
    }

    // ---- defaults ----

    /// The value of a field that a record at `span` leaves out.
    pub(super) fn default(&mut self, record: Ty, field: usize, span: Span) -> Res<E> {
        let T::Struct(id, targs) = self.types.kind(record).clone() else { unreachable!("a record is a struct") };
        let Group { decl, module, .. } = self.structs[id];
        let Field { name, ty, default, .. } = decl.fields[field];
        let Some(value) = default else { return err(span, format!("`{name}` is missing")) };
        let written = self.modules[module].module.ast.exprs[value].span;
        if self.filling.contains(&written) {
            return err(written, format!("the default of `{name}` would contain itself"));
        }
        self.filling.push(written);
        // It belongs to the struct, so it sees nothing of the function that leaves it out.
        let visible = std::mem::take(&mut self.f.visible);
        let outer = self.f.outer.take();
        let env = decl.tparams.iter().copied().zip(targs).collect();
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
        let env: Vec<_> = decl.tparams.iter().copied().zip(targs.iter().copied()).collect();
        let user = std::mem::replace(&mut self.f, Frame { constant: true, ..Frame::new(VOID) });
        let checked = self.within(module, env, |c| {
            for Field { ty, default, .. } in &decl.fields {
                let Some(default) = *default else { continue };
                if let Err((span, _)) = c.part(default) {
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
        let float = |t| self.types.is_float(t);
        let single = |t| matches!(self.types.kind(t), T::Float(32));
        e.k = match &e.k {
            K::Float(n) if single(e.ty) => K::Float(*n as f32 as f64),
            K::Un(op, a) => match (op, &a.k) {
                (UnOp::Neg, K::Float(n)) => K::Float(-n),
                (UnOp::Neg, K::Int(n)) => K::Int(self.wrap(-n, e.ty)),
                (UnOp::BitNot, K::Int(n)) => K::Int(self.wrap(!n, e.ty)),
                (UnOp::Not, K::Bool(b)) => K::Bool(!b),
                _ => unreachable!("the checker applies operators to numbers"),
            },
            K::Bin(op, a, b) => match (&a.k, &b.k) {
                (K::Float(a), K::Float(b)) => match compare(*op, a, b) {
                    Some(b) => K::Bool(b),
                    None if single(e.ty) => K::Float(arithmetic(*op, *a as f32, *b as f32) as f64),
                    None => K::Float(arithmetic(*op, *a, *b)),
                },
                (K::Bool(a), K::Bool(b)) => K::Bool(compare(*op, a, b).expect("nothing else applies to them")),
                (K::Int(x), K::Int(y)) => match compare(*op, x, y) {
                    Some(b) => K::Bool(b),
                    None if matches!(op, BinOp::Div | BinOp::Rem) && *y == 0 => return err(e.span, "division by zero"),
                    None => K::Int(self.wrap(self.whole(*op, *x, *y, e.ty), e.ty)),
                },
                _ => unreachable!("both sides have the same type"),
            },
            K::Cast(a) => match &a.k {
                K::Float(n) if single(e.ty) => K::Float(*n as f32 as f64),
                K::Float(n) if float(e.ty) => K::Float(*n),
                K::Float(n) => {
                    let (min, max) = self.types.int_range(e.ty);
                    K::Int((*n as i128).clamp(min, max))
                }
                K::Int(n) if single(e.ty) => K::Float(*n as f32 as f64),
                K::Int(n) if float(e.ty) => K::Float(*n as f64),
                K::Int(n) => K::Int(self.wrap(*n, e.ty)),
                K::Bool(b) if float(e.ty) => K::Float(*b as u8 as f64),
                K::Bool(b) => K::Int(*b as i128),
                _ => unreachable!("only numbers are converted"),
            },
            _ => return Ok(()),
        };
        Ok(())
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
