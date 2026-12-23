//! Arrow functions. Each becomes a function of its own with one more parameter: a struct, made where the arrow
//! is written, that holds a borrow of every outer variable the body uses.
//!
//! The body is checked right where it is written, because the call around it may need to know what it returns.
//! Types that are still open then can be settled by code further down, so the function is finished together
//! with the one around it.
use super::{node, Checker, Frame, Instance, State};
use crate::ast::{Arrow, Expr, ExprKind, Mode};
use crate::hir::{Binding, Callee, Function, Local, E, K, L};
use crate::intern::Name;
use crate::pool::{Id, List};
use crate::source::{err, Res, Span};
use crate::types::{Ty, BOOL, NEVER, T, U8, VOID};

/// An arrow function that has been checked.
pub(super) struct Closure {
    /// Index into `Checker::instances`.
    pub function: usize,
    signature: FnType,
    /// Whether an error can leave it.
    fails: bool,
    /// Whether it changes an outer variable. Then only one borrow of it can exist at a time.
    pub exclusive: bool,
    /// The first outer variable that it uses.
    pub captured: Option<Name>,
    /// What is left to finish: the parameters, the state of the checker, and the code.
    unfinished: Option<(Vec<L>, Frame, E)>,
}

/// A function type as written, `(x: T) => U`.
#[derive(Clone)]
pub(super) struct FnType {
    pub params: Vec<Ty>,
    pub ret: Ty,
    /// Whether an error may leave it.
    pub fails: bool,
}

/// The function an arrow function is written in.
pub(super) struct Outer {
    frame: Frame,
    captures: Vec<Capture>,
    /// The whole arrow function.
    span: Span,
}

impl Outer {
    pub fn frame(&self) -> &Frame {
        &self.frame
    }
}

/// An outer variable that an arrow function uses.
struct Capture {
    /// The local standing for it inside, and the variable itself.
    local: L,
    outer: L,
    changed: bool,
    /// What it is known not to be whenever the function runs.
    known: Vec<usize>,
}

impl Checker<'_> {
    /// Checks an argument for a parameter that is a function.
    pub(super) fn function_argument(&mut self, id: Id<Expr>, wanted: FnType) -> Res<E> {
        let Expr { kind, span } = self.ast().exprs[id];
        if let ExprKind::Arrow(arrow) = kind {
            return self.arrow(arrow, wanted, span);
        }
        let e = self.expr(id, None)?;
        let given = match self.types.kind(e.ty) {
            T::Closure(closure, _) if e.is_place() => self.closures[*closure].signature.clone(),
            _ => return err(span, format!("expected {}, found {}", self.show_fn(&wanted), self.show(e.ty))),
        };
        let pairs = given.params.iter().zip(&wanted.params).chain([(&given.ret, &wanted.ret)]);
        if given.params.len() != wanted.params.len() || !pairs.into_iter().all(|(a, b)| self.types.unify(*a, *b)) {
            return err(span, format!("expected {}, found {}", self.show_fn(&wanted), self.show_fn(&given)));
        }
        Ok(e)
    }

    fn show_fn(&self, FnType { params, ret, .. }: &FnType) -> String {
        let params: Vec<_> = params.iter().map(|t| self.show(*t)).collect();
        format!("({}) => {}", params.join(", "), self.show(*ret))
    }

    pub(super) fn arrow(&mut self, id: Id<Arrow>, signature: FnType, span: Span) -> Res<E> {
        let mut frame = Frame::new(signature.ret);
        std::mem::swap(&mut self.f, &mut frame);
        self.f.outer = Some(Box::new(Outer { frame, captures: Vec::new(), span }));
        self.f.fails = signature.fails;
        let body = self.arrow_body(&self.ast().arrows[id], &signature, span);
        let Outer { frame, captures, .. } = *self.f.outer.take().expect("set above");
        let mut inner = std::mem::replace(&mut self.f, frame);
        let (mut params, code) = body?;
        // The body may run any number of times during the call.
        self.forget_changed(span);
        let mut borrows = Vec::new();
        for c in &captures {
            let place = self.place_of(c.outer, span);
            let borrow = self.borrow(place, c.changed);
            inner.locals[c.local].ty = borrow.ty;
            borrows.push(borrow);
        }

        let types_around = self.targs.iter().map(|(_, t)| *t).collect();
        let ty = self.types.add(T::Closure(self.closures.len(), types_around));
        self.closures.push(Closure {
            function: self.instances.len(),
            signature,
            fails: inner.failed,
            exclusive: captures.iter().any(|c| c.changed),
            captured: captures.first().map(|c| self.f.locals[c.outer].name),
            unfinished: None,
        });
        self.instances.push(Instance { name: "arrow function".into(), user: self.user, state: State::InProgress });

        // The struct comes in as the last parameter, and the first thing to run takes it apart.
        let struct_ = inner.locals.len();
        let passed = self.passed(ty, Mode::Borrow);
        inner.locals.push(Local { name: Name::new("(captured)"), ty: passed, binding: Binding::Fixed, span });
        params.push(struct_);
        let mut all = Vec::new();
        for (i, c) in captures.iter().enumerate() {
            let whole = node(K::Deref(node(K::Local(struct_), passed, span).into()), ty, span);
            let field = node(K::Field(whole.into(), i), inner.locals[c.local].ty, span);
            all.push(node(K::Let(c.local, Some(field.into())), VOID, span));
        }
        let end = code.ty;
        all.push(code);
        self.closures.last_mut().unwrap().unfinished = Some((params, inner, node(K::Block(all), end, span)));
        Ok(node(K::Closure(borrows), ty, span))
    }

    fn arrow_body(&mut self, arrow: &Arrow, signature: &FnType, span: Span) -> Res<(Vec<L>, E)> {
        let (given, taken) = (signature.params.len(), arrow.params.len());
        if taken > given {
            return err(span, format!("this function takes {taken} arguments, but is called with {given}"));
        }
        if let Some(t) = arrow.ret {
            self.same_type(t, signature.ret)?;
        }
        let gives_value = self.types.head(signature.ret) != VOID;
        let mut params = Vec::new();
        for (i, ty) in signature.params.iter().enumerate() {
            // As in JavaScript, a function may ignore the last arguments.
            let (name, at) = match arrow.params.get(i) {
                Some(p) if p.mode != Mode::Borrow || p.default.is_some() => {
                    return err(p.span, "a parameter of an arrow function can only have a name and a type");
                }
                Some(p) => {
                    if let Some(t) = p.ty {
                        self.same_type(t, *ty)?;
                    }
                    (p.name, p.span)
                }
                None => (Name::new("(unused)"), span),
            };
            if matches!(self.types.kind(*ty), T::Var(_)) && !self.types.is_int_var(*ty) {
                return err(at, "cannot tell the type of this parameter; write it, as in `(x: i64) => ...`");
            }
            let ty = self.passed(*ty, Mode::Borrow);
            let local = self.declare(name, ty, Binding::Fixed, at);
            if let Some(p) = arrow.params.get(i) {
                self.introduce(local, p.at);
            }
            params.push(local);
        }
        let code = self.block(arrow.body, span)?;
        if gives_value && (code.ty != NEVER || self.types.head(signature.ret) == VOID) {
            self.mistake(span, "this function has to return a value on every path")?;
        }
        Ok((params, code))
    }

    /// Checks that a written type is the wanted one.
    fn same_type(&mut self, written: crate::ast::TyExpr, wanted: Ty) -> Res<()> {
        let ty = self.ty(written)?;
        if self.types.unify(ty, wanted) {
            return Ok(());
        }
        err(written.span, format!("expected {}, found {}", self.show(wanted), self.show(ty)))
    }

    /// Finishes the function of a closure, once the types of what it captured are known.
    pub(super) fn finish_closure(&mut self, ty: Ty, captures: &[E]) -> Res<()> {
        let T::Closure(id, _) = *self.types.kind(ty) else { unreachable!("a closure has a type of its own") };
        let fields = captures.iter().map(|c| (Name::new("(captured)"), c.ty)).collect();
        self.shapes.fields.insert(ty, fields);
        let (params, frame, code) = self.closures[id].unfinished.take().expect("every closure is resolved once");
        let outer = std::mem::replace(&mut self.f, frame);
        let function = self.finish(params, code);
        self.f = outer;
        self.instances[self.closures[id].function].state = State::Done(Box::new(Function { fails: self.closures[id].fails, ..function? }));
        Ok(())
    }

    /// What `run` in `std/test.amy` needs to know about the body of a test: its code, and whether it can fail.
    pub(super) fn test_code(&mut self, passed: Ty, span: Span) -> [E; 2] {
        let (T::Ref(ty) | T::Mut(ty)) = *self.types.kind(passed) else { unreachable!("functions are passed as borrows") };
        let T::Closure(id, _) = *self.types.kind(ty) else { unreachable!("`test` takes a function") };
        let Closure { function, fails, .. } = self.closures[id];
        let code = self.types.add(T::Ptr(U8));
        [node(K::Code(function), code, span), node(K::Bool(fails), BOOL, span)]
    }

    /// Calls the function that a parameter holds.
    pub(super) fn call_closure(&mut self, l: L, args: List<Expr>, span: Span) -> Res<E> {
        let place = self.place_of(l, span);
        let T::Closure(id, _) = *self.types.kind(place.ty) else {
            return err(span, format!("`{}` is not a function", self.f.locals[l].name));
        };
        let (function, FnType { params, ret, .. }) = (self.closures[id].function, self.closures[id].signature.clone());
        let given = args.ids().len();
        if given != params.len() {
            let name = self.f.locals[l].name;
            return err(span, format!("`{name}` takes {} arguments, but {given} were given", params.len()));
        }
        let mut checked = Vec::new();
        for (arg, ty) in args.ids().zip(params) {
            checked.push(self.argument(arg, None, ty)?);
        }
        // The function itself comes last. So in `f(f(x))`, the inner call is over before the outer one borrows `f`.
        checked.push(self.pass(place, Mode::Borrow)?);
        Ok(node(K::Call(Callee::Fn(function), checked), ret, span))
    }

    // ---- outer variables ----

    /// Runs `f` as if in the function around the current one.
    fn outside<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let mut outer = self.f.outer.take().expect("only inside of an arrow function");
        std::mem::swap(&mut self.f, &mut outer.frame);
        let r = f(self);
        std::mem::swap(&mut self.f, &mut outer.frame);
        self.f.outer = Some(outer);
        r
    }

    fn captures(&self) -> &[Capture] {
        self.f.outer.as_ref().map_or(&[], |outer| &outer.captures)
    }

    /// The local standing for an outer variable of this name.
    pub(super) fn captured(&mut self, name: Name) -> Option<L> {
        // Most names are those of functions. They are not worth going outside for.
        let mut frame = &self.f;
        while !frame.visible.iter().any(|l| frame.locals[*l].name == name) {
            frame = &frame.outer.as_ref()?.frame;
        }
        let span = self.f.outer.as_ref()?.span;
        if let Some(c) = self.captures().iter().find(|c| self.f.locals[c.local].name == name) {
            return Some(c.local);
        }
        let (outer, variable, mut known) = self.outside(|c| {
            let l = c.local(name)?;
            Some((l, Local { ty: c.place_of(l, span).ty, ..c.f.locals[l] }, c.excluded(l)))
        })?;
        // The function can run again after a change further down in it.
        known.retain(|tag| self.lasts(variable, *tag, span));
        let local = self.f.locals.len();
        self.f.locals.push(Local { binding: Binding::Captured, ..variable });
        self.f.outer.as_mut()?.captures.push(Capture { local, outer, changed: false, known });
        Some(local)
    }

    /// What a local is known not to be at this point; see `Known`.
    pub(super) fn excluded(&self, l: L) -> Vec<usize> {
        let here = self.f.known.iter().filter(|(known, _)| *known == l).map(|(_, tag)| *tag);
        let around = self.captures().iter().filter(|c| c.local == l).flat_map(|c| &c.known);
        here.chain(around.copied()).collect()
    }

    /// Checks that the outer variable `l` stands for may be changed, as in `require_mutable`, and notes that it is.
    pub(super) fn change_captured(&mut self, l: L, within: bool, span: Span) -> Res<()> {
        let i = self.captures().iter().position(|c| c.local == l).expect("every such local has an entry");
        let outer = self.captures()[i].outer;
        self.outside(|c| {
            let place = c.place_of(outer, span);
            c.require_mutable(&place, within)
        })?;
        self.f.outer.as_mut().unwrap().captures[i].changed = true;
        Ok(())
    }
}
