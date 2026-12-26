//! Arrow functions. Each becomes a function of its own with one more parameter: a struct, made where the arrow
//! is written, that holds a borrow of every outer variable the body uses, or the value of a number that it only reads.
//!
//! The body is checked right where it is written, because the call around it may need to know what it returns.
//! Types that are still open then can be settled by code further down, so the function is finished together
//! with the one around it.
//!
//! A function that is kept can outlast the variables around it, so its struct has their values instead: numbers are
//! copied and everything else moves in. It can be called through any number of borrows at once, so it cannot change them.
use super::call::{Arg, Target};
use super::follow::Root;
use super::lend::Of;
use super::own::{numbered, Need, Part};
use super::{node, Checker, Frame, Instance, Item, State};
use amy_ast::{Arrow, BinOp, Expr, ExprKind, Mode, Param, Signature, TyExpr, TyKind};
use amy_ast::intern::Name;
use amy_common::pool::{Id, List};
use amy_common::source::{err, Res, Span};
use amy_hir::{Binding, Callee, Function, Local, E, K, L};
use amy_hir::types::{Ty, BOOL, NEVER, T, U8, VOID};

/// An arrow function that has been checked.
pub(super) struct Closure {
    /// Index into `Checker::instances`.
    pub function: usize,
    pub signature: FnType,
    /// Whether an error can leave it.
    fails: bool,
    /// The outer variables it uses, and where it changes them.
    pub captured: Vec<(Name, Option<Span>)>,
    /// The first of these that is such a function itself.
    pub calls: Option<Name>,
    /// Which parts of each of these it uses, once it is finished.
    pub parts: Vec<Vec<Part>>,
    /// Those of which a function in it keeps a copy, and where that is.
    pub copied: Vec<(usize, Span)>,
    /// What it relies on for them, after checks around it.
    pub needs: Vec<(usize, Need)>,
    /// What is left to finish: the parameters, the state of the checker, and the code. In a box, since most of the many arrow
    /// functions of a program are finished.
    unfinished: Option<Box<(Vec<L>, Frame, E)>>,
}

/// A function type as written, `(x: T) => U`.
#[derive(Clone)]
pub(super) struct FnType {
    /// How each is passed: as the function's own, or borrowed.
    pub params: Vec<(Ty, Mode)>,
    pub ret: Ty,
    /// What becomes `Error` if the function can fail, and `never` if not. Without it, it must not fail.
    pub error: Option<Ty>,
    pub how: Use,
}

/// What a function is for, which decides how it gets the variables around it.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Use {
    /// Whoever it is passed to only calls it.
    Passed,
    /// The same, but it may return nothing: it has the name of a `const`, or whoever calls it only passes its result on.
    Any,
    /// A task runs it. Then it uses the numbers around it as they are when it starts, and may return nothing.
    Task,
    /// Somebody owns it.
    Kept,
}

/// The function an arrow function is written in.
pub(super) struct Outer {
    frame: Frame,
    captures: Vec<Capture>,
    /// The whole arrow function.
    span: Span,
    kept: bool,
}

impl Outer {
    pub fn frame(&self) -> &Frame {
        &self.frame
    }
}

/// An outer variable that an arrow function uses.
pub(super) struct Capture {
    /// The local standing for it inside, and the variable itself.
    pub local: L,
    outer: L,
    /// Where it is changed first, if it is.
    changed: Option<Span>,
    /// What it and its fields are known not to be whenever the function runs; see `known_about`.
    pub known: Vec<(usize, usize)>,
}

impl Closure {
    /// Whether it changes an outer variable. Then only one borrow of it can exist at a time.
    pub fn exclusive(&self) -> bool {
        self.captured.iter().any(|(_, changed)| changed.is_some())
    }
}

/// Where the variable `l` is used first in `e`.
fn first_use(e: &E, l: L) -> Option<Span> {
    if matches!(e.k, K::Local(other) if other == l) {
        return Some(e.span);
    }
    let mut found = None;
    e.each(&mut |child| found = found.or_else(|| first_use(child, l)));
    found
}

impl Checker<'_> {
    /// Checks an argument for a parameter that is a function.
    pub(super) fn function_argument(&mut self, id: Id<Expr>, wanted: FnType) -> Res<E> {
        if self.is_function(id) {
            return self.closure(id, wanted);
        }
        let e = self.expr(id, None)?;
        self.fitting(e, id, wanted)
    }

    /// The function `e`, which is written as `id`, if it can be called as `wanted`.
    pub(super) fn fitting(&mut self, e: E, id: Id<Expr>, mut wanted: FnType) -> Res<E> {
        let Expr { span, .. } = self.ast().exprs[id];
        let (given, fails) = match *self.types.kind(e.ty) {
            T::Closure(closure, _) if e.is_place() => (self.kept_ty(&self.closures[closure].signature.clone()), self.closures[closure].fails),
            T::Function(..) => (e.ty, false),
            _ => return err(span, format!("expected {}, found {}", self.show_fn(&wanted), self.show(e.ty))),
        };
        // Whoever calls it is made for the function that it gets. So if it has a value to give away, it can also lend it. A task
        // is started by a function for all.
        if wanted.how != Use::Task && let T::Function(_, modes) = self.types.kind(given) {
            for ((_, mode), _) in wanted.params.iter_mut().zip(modes).filter(|((_, wanted), mode)| (*wanted, **mode) == (Mode::Own, Mode::Borrow)) {
                *mode = Mode::Borrow;
            }
        }
        let expected = self.kept_ty(&wanted);
        if !self.types.unify(given, expected) {
            // An arrow function may ignore the last arguments, but this one is there already.
            let hint = match (self.signature_of(given), self.ast().exprs[id].kind) {
                (Some(given), ExprKind::Ident(name)) if given.params.len() < wanted.params.len() => {
                    let names: Vec<_> = ["a", "b", "c", "d"].into_iter().take(given.params.len()).collect();
                    let names = names.join(", ");
                    format!("; call it in a new function: `({names}) => {name}({names})`")
                }
                _ => String::new(),
            };
            return err(span, format!("expected {}, found {}{hint}", self.show(expected), self.show(given)));
        }
        self.settle_error(wanted.error, fails, span)?;
        Ok(e)
    }

    /// A function type as written.
    pub(super) fn fn_type(&mut self, id: Id<Signature>, span: Span, how: Use) -> Res<FnType> {
        let Signature { params, ret, error } = self.ast().signatures[id];
        let params = params.ids().map(|t| {
            let t = self.ast().types[t];
            Ok(match t.kind {
                TyKind::Own(inner) => (self.ty(self.ast().types[inner])?, Mode::Own),
                TyKind::Mut(inner) => (self.ty(self.ast().types[inner])?, Mode::Mut),
                _ => (self.ty(t)?, Mode::Borrow),
            })
        }).collect::<Res<_>>()?;
        let error = error.map(|name| self.ty(TyExpr { kind: TyKind::Name(name, List::default()), span })).transpose()?;
        Ok(FnType { params, ret: self.ty(self.ast().types[ret])?, error, how })
    }

    /// The type of a kept function with this signature.
    pub(super) fn kept_ty(&mut self, FnType { params, ret, .. }: &FnType) -> Ty {
        let (mut types, modes): (Vec<_>, _) = params.iter().copied().unzip();
        types.push(*ret);
        self.types.add(T::Function(types, modes))
    }

    /// The signature of a function of type `t`, if that is the type of kept ones.
    fn signature_of(&self, t: Ty) -> Option<FnType> {
        let T::Function(types, modes) = self.types.kind(t) else { return None };
        let (ret, params) = types.split_last().expect("the result is always there");
        Some(FnType { params: params.iter().copied().zip(modes.iter().copied()).collect(), ret: *ret, error: None, how: Use::Kept })
    }

    /// Whether `id` is an arrow function or the name of a declared one.
    pub(super) fn is_function(&mut self, id: Id<Expr>) -> bool {
        matches!(self.ast().exprs[id].kind, ExprKind::Arrow(_)) || self.declared_function(id).is_some()
    }

    fn declared_function(&mut self, id: Id<Expr>) -> Option<usize> {
        match self.ast().exprs[id].kind {
            ExprKind::Ident(name) if self.local(name).is_none() => match self.lookup(name) {
                Some(Item::Func(decl)) => Some(decl),
                _ => None,
            },
            _ => None,
        }
    }

    /// What `id` says about its own signature.
    fn own_signature(&mut self, id: Id<Expr>) -> Res<FnType> {
        let Expr { kind, span } = self.ast().exprs[id];
        if let Some(decl) = self.declared_function(id) {
            let func = self.decls[decl].func;
            if !func.tparams.is_empty() || func.params.iter().any(Param::takes_function) {
                return err(span, format!("cannot tell for which types `{0}` is wanted here; call it in a new function: `(x: i64) => {0}(x)`", func.name));
            }
            let signature = self.signature(decl, &[])?;
            let ret = match signature.ret {
                Some(ret) => ret,
                None => self.inferred_return(decl, &[], span)?,
            };
            let ret = if let T::Ref(inner) = *self.types.kind(ret) { inner } else { ret };
            let params = func.params.iter().zip(&signature.types).map(|(p, ty)| (*ty, self.mode(p, *ty))).collect();
            return Ok(FnType { params, ret, error: None, how: Use::Kept });
        }
        let ExprKind::Arrow(arrow) = kind else { unreachable!("only called for functions") };
        let Arrow { params, ret, returns_value, .. } = &self.ast().arrows[arrow];
        let params = params.iter().map(|p| match p.ty {
            Some(ty) => Ok((self.ty(ty)?, p.mode)),
            None => err(p.span, format!("cannot tell the type of `{0}`; write it, as in `({0}: i64) => ...`", p.name)),
        }).collect::<Res<_>>()?;
        let ret = match ret {
            Some(ty) => self.ty(*ty)?,
            None if *returns_value => self.types.var(false),
            None => VOID,
        };
        Ok(FnType { params, ret, error: None, how: Use::Kept })
    }

    /// A function that a `const` of type `ty` names, which only borrows what it uses.
    pub(super) fn named_function(&mut self, id: Id<Expr>, ty: Option<Ty>) -> Res<E> {
        let signature = match ty.and_then(|ty| self.signature_of(ty)) {
            Some(signature) => signature,
            None => self.own_signature(id)?,
        };
        self.closure(id, FnType { how: Use::Any, ..signature })
    }

    /// A function where a value is wanted: somebody will own it.
    pub(super) fn kept_function(&mut self, id: Id<Expr>, hint: Option<Ty>) -> Res<E> {
        let signature = match hint.and_then(|ty| self.signature_of(ty)) {
            Some(signature) => signature,
            None => self.own_signature(id)?,
        };
        let ty = self.kept_ty(&signature);
        let closure = self.closure(id, signature)?;
        Ok(self.keep_closure(closure, ty))
    }

    fn keep_closure(&mut self, closure: E, ty: Ty) -> E {
        let T::Closure(id, _) = *self.types.kind(closure.ty) else { unreachable!("it was just made") };
        let span = closure.span;
        node(K::Keep(self.closures[id].function, closure.into()), ty, span)
    }

    /// Turns a function that only borrows what it uses into a `want`, which works if it uses nothing.
    pub(super) fn keep_named(&mut self, e: E, want: Ty) -> Res<E> {
        let T::Closure(id, _) = *self.types.kind(e.ty) else { unreachable!("only called for these") };
        let (signature, named) = (self.closures[id].signature.clone(), matches!(e.k, K::Local(_)));
        let first = self.closures[id].captured.first().map(|(name, _)| *name);
        if named && first.is_none() {
            let ty = self.kept_ty(&signature);
            let same = node(K::Closure(Vec::new()), e.ty, e.span);
            let kept = self.keep_closure(same, ty);
            return self.coerce(kept, want);
        }
        let mut place = &e;
        while let K::Deref(inner) = &place.k {
            place = inner;
        }
        let name = if let K::Local(l) = place.k { self.f.locals[l].name } else { Name::new("this") };
        match first.filter(|_| named) {
            Some(uses) => err(e.span, format!("`{name}` borrows `{uses}`, so it cannot be kept; write the function here instead of its name")),
            None => err(e.span, format!("`{name}` only borrows its value; declare the parameter `own` to take it over")),
        }
    }

    /// Notes in the type that stands for its errors whether a function that is passed on can fail.
    fn settle_error(&mut self, error: Option<Ty>, fails: bool, span: Span) -> Res<()> {
        let found = if fails { self.error_ty() } else { NEVER };
        match error {
            Some(wanted) if !self.types.unify(wanted, found) => {
                err(span, format!("expected a function that throws {}, but this one throws {}", self.show(wanted), self.show(found)))
            }
            None if fails => err(span, "an error cannot leave a function that is passed on; handle it in there"),
            _ => Ok(()),
        }
    }

    pub(super) fn is_passed_function(&self, t: Ty) -> bool {
        matches!(*self.types.kind(t), T::Ref(inner) | T::Mut(inner) if matches!(self.types.kind(inner), T::Closure(..)))
    }

    fn show_fn(&mut self, signature: &FnType) -> String {
        let ty = self.kept_ty(signature);
        self.show(ty)
    }

    /// Checks an arrow function, or the name of a declared one, which becomes an arrow function that calls it.
    pub(super) fn closure(&mut self, id: Id<Expr>, signature: FnType) -> Res<E> {
        let Expr { kind, span } = self.ast().exprs[id];
        self.closure_of(span, signature, &mut |c, signature| match kind {
            ExprKind::Arrow(arrow) => c.arrow_body(&c.ast().arrows[arrow], signature, span),
            _ => c.call_declared(id, signature, span),
        })
    }

    /// Makes a function whose parameters and code `check` returns. What that uses from around it is captured.
    #[allow(clippy::type_complexity)]
    pub(super) fn closure_of(&mut self, span: Span, signature: FnType, check: &mut dyn FnMut(&mut Self, &FnType) -> Res<(Vec<L>, E)>) -> Res<E> {
        let known = self.f.known.iter().copied().filter(|(spot, _)| matches!(spot.root, Root::Table(_))).collect();
        let mut frame = Frame { known, ..Frame::new(signature.ret) };
        std::mem::swap(&mut self.f, &mut frame);
        self.f.outer = Some(Box::new(Outer { frame, captures: Vec::new(), span, kept: signature.how == Use::Kept }));
        self.f.fails = signature.error.is_some();
        let body = check(self, &signature);
        let Outer { frame, captures, .. } = *self.f.outer.take().expect("set above");
        let mut inner = std::mem::replace(&mut self.f, frame);
        self.jumped = inner.jump.take();
        let (mut params, code) = body?;
        if self.types.borrows(signature.ret) {
            // A caller assumes that it borrows nothing from the variables around it.
            return err(span, format!("an arrow function cannot return a {}, which only borrows", self.show(signature.ret)));
        }
        // The body may run any number of times during the call.
        self.forget_changed(span);
        let fields = self.known_fields();
        let mut borrows = Vec::new();
        for c in &captures {
            // One that takes a variable over says where it uses that. So does a loop, whose body does not look like a function.
            let at = if signature.how == Use::Kept || self.jumped.is_some() { c.changed.or_else(|| first_use(&code, c.local)).unwrap_or(span) } else { span };
            let place = self.place_of(c.outer, at);
            if signature.how == Use::Kept && self.types.borrows(place.ty) {
                let name = inner.locals[c.local].name;
                let instead = if let T::Closure(..) = self.types.kind(place.ty) { "declare the parameter `own` to take it over" } else { "a function that is kept needs a value of its own" };
                return err(at, format!("`{name}` only borrows its value; {instead}"));
            }
            let borrow = self.borrow(place, c.changed.is_some());
            inner.locals[c.local].ty = borrow.ty;
            borrows.push(borrow);
        }
        self.f.known.retain(|(spot, _)| !spot.is_field());
        self.f.known.extend(fields);

        let (error, fails) = (signature.error, inner.failed);
        self.settle_error(error, fails, span)?;
        let types_around = self.targs.iter().map(|(_, t)| *t).collect();
        let ty = self.types.add(T::Closure(self.closures.len(), types_around));
        self.closures.push(Closure {
            function: self.instances.len(),
            signature,
            fails,
            captured: captures.iter().map(|c| (inner.locals[c.local].name, c.changed)).collect(),
            calls: captures.iter().map(|c| &inner.locals[c.local]).find(|l| self.is_passed_function(l.ty)).map(|l| l.name),
            parts: Vec::new(),
            copied: Vec::new(),
            needs: Vec::new(),
            unfinished: None,
        });
        self.instances.push(Instance { name: "arrow function".into(), user: self.user, state: State::InProgress, decl: None, depth: 0, by: self.checking });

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
        self.closures.last_mut().unwrap().unfinished = Some(Box::new((params, inner, node(K::Block(all), end, span))));
        Ok(node(K::Closure(borrows), ty, span))
    }

    fn arrow_body(&mut self, arrow: &Arrow, signature: &FnType, span: Span) -> Res<(Vec<L>, E)> {
        let (given, taken) = (signature.params.len(), arrow.params.len());
        if taken > given {
            return err(span, format!("this function takes {taken} argument{}, but is called with {given}", if taken == 1 { "" } else { "s" }));
        }
        if let Some(t) = arrow.ret {
            self.same_type(t, signature.ret)?;
        }
        let is_open = self.types.head(signature.ret) != VOID;
        let may_return_nothing = signature.how != Use::Passed;
        let mut params = Vec::new();
        for (i, (ty, mode)) in signature.params.iter().enumerate() {
            // As in JavaScript, a function may ignore the last arguments.
            let (name, at) = match arrow.params.get(i) {
                Some(p) if p.default.is_some() => return err(p.span, "a parameter of an arrow function cannot have a default"),
                Some(p) if ![Mode::Borrow, *mode].contains(&p.mode) => {
                    let how = if p.mode == Mode::Mut { "mut" } else { "own" };
                    let wanted = self.show_fn(signature);
                    return err(p.span, format!("the function is called as {wanted}, so this parameter cannot be `{how}`"));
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
            let local = self.declare_passed(name, *ty, *mode, at);
            if let Some(p) = arrow.params.get(i) {
                self.introduce(local, p.at);
            }
            params.push(local);
        }
        let code = self.block(arrow.body, span)?;
        if may_return_nothing {
            // Unless something else said what it returns.
            self.types.unify(signature.ret, VOID);
        }
        let gives_value = self.types.head(signature.ret) != VOID;
        if gives_value && code.ty != NEVER || is_open && !gives_value && !may_return_nothing {
            self.mistake(span, "this function has to return a value on every path")?;
        }
        Ok((params, code))
    }

    /// Makes `a - b`, as the result of the last function, a comparison. Whoever sorts only asks which of the two is less, and a
    /// difference that does not fit into its type would say the opposite. LLVM also sorts faster with it.
    pub(super) fn compare_differences(&mut self) {
        let Some((_, frame, code)) = self.closures.last_mut().and_then(|closure| closure.unfinished.as_deref_mut()) else { return };
        fn results(e: &mut E, change: &mut dyn FnMut(&mut E)) {
            match &mut e.k {
                K::Return(Some(value)) => result(value, change),
                K::Closure(_) => {}
                _ => e.each_mut(&mut |e| results(e, change)),
            }
        }
        fn result(e: &mut E, change: &mut dyn FnMut(&mut E)) {
            match &mut e.k {
                K::If(_, yes, no) => {
                    result(yes, change);
                    result(no, change);
                }
                K::Seq(_, last) => result(last, change),
                K::Bin(BinOp::Sub, ..) => change(e),
                _ => {}
            }
        }
        let types = &self.types;
        results(code, &mut |e| {
            let (ty, span) = (types.head(e.ty), e.span);
            let K::Bin(_, a, b) = &mut e.k else { unreachable!("only called for differences") };
            if !types.is_int(ty) {
                return;
            }
            let mut keep = |value: &mut E| {
                let local = frame.locals.len();
                frame.locals.push(Local { name: Name::new("(compared)"), ty, binding: Binding::Fixed, span });
                let value = std::mem::replace(value, node(K::Void, VOID, span));
                (local, node(K::Let(local, Some(value.into())), VOID, span))
            };
            let ((a, first), (b, second)) = (keep(a), keep(b));
            let of = |l: L| Box::new(node(K::Local(l), ty, span));
            let is = |op: BinOp| Box::new(node(K::Cast(node(K::Bin(op, of(a), of(b)), BOOL, span).into()), ty, span));
            let sign = node(K::Bin(BinOp::Sub, is(BinOp::Gt), is(BinOp::Lt)), ty, span);
            *e = node(K::Seq(vec![first, second], sign.into()), ty, span);
        });
    }

    /// Declares a parameter of a function that is a value.
    pub(super) fn declare_passed(&mut self, name: Name, ty: Ty, mode: Mode, span: Span) -> L {
        let ty = self.passed(ty, mode);
        self.declare(name, ty, if mode == Mode::Own { Binding::Let } else { Binding::Fixed }, span)
    }

    /// The body of an arrow function that hands its arguments to the declared function `id`. As in JavaScript, that may
    /// take fewer of them.
    fn call_declared(&mut self, id: Id<Expr>, signature: &FnType, span: Span) -> Res<(Vec<L>, E)> {
        let decl = self.declared_function(id).expect("only called for these");
        let func = self.decls[decl].func;
        let (mut params, mut args) = (Vec::new(), Vec::new());
        for (i, (ty, mode)) in signature.params.iter().enumerate() {
            let name = func.params.get(i).map_or(Name::new("(unused)"), |p| p.name);
            let local = self.declare_passed(name, *ty, *mode, span);
            params.push(local);
            if i < func.params.len() {
                args.push(Arg::Made(self.place_of(local, span)));
            }
        }
        let is_open = self.types.head(signature.ret) != VOID;
        // Whether an error may leave depends on where this function goes, which is checked once its body is.
        self.f.marked = true;
        let call = self.apply(Target { decl, targs: Vec::new(), receiver: None }, List::default(), args, is_open.then_some(signature.ret), span)?;
        if !is_open {
            let ret = node(K::Return(None), NEVER, span);
            return Ok((params, node(K::Block(vec![call, ret]), NEVER, span)));
        }
        let value = self.coerce(call, signature.ret)?;
        if value.ty == VOID && signature.how == Use::Passed {
            return err(span, format!("`{}` returns nothing, but a value is needed here", func.name));
        }
        Ok((params, node(K::Return(Some(value.into())), NEVER, span)))
    }

    /// Checks that a written type is the wanted one.
    fn same_type(&mut self, written: amy_ast::TyExpr, wanted: Ty) -> Res<()> {
        let ty = self.ty(written)?;
        if self.types.unify(ty, wanted) {
            return Ok(());
        }
        err(written.span, format!("expected {}, found {}", self.show(wanted), self.show(ty)))
    }

    /// Finishes the function of a closure, once the types of what it captured are known.
    pub(super) fn finish_closure(&mut self, ty: Ty, captures: &mut [E]) -> Res<()> {
        let T::Closure(id, _) = *self.types.kind(ty) else { unreachable!("a closure has a type of its own") };
        // One that uses nothing can be there twice: under its name, and where that is kept.
        let Some(unfinished) = self.closures[id].unfinished.take() else { return Ok(()) };
        let (params, mut frame, mut code) = *unfinished;
        let K::Block(start) = &mut code.k else { unreachable!("it takes the captured variables apart first") };
        let how = self.closures[id].signature.how;
        let mut fields = Vec::new();
        for (capture, let_) in captures.iter_mut().zip(start) {
            let (K::Borrow(place, exclusive), K::Let(l, Some(field))) = (&mut capture.k, &mut let_.k) else { unreachable!("made like this") };
            let is_number = self.passed(place.ty, Mode::Borrow) == place.ty;
            // Through a borrow, a number could be another one after each write, as far as LLVM knows.
            let by_value = is_number && !*exclusive && (how == Use::Task || !frame.addressed.contains(l));
            if by_value {
                (field.ty, frame.locals[*l].ty) = (place.ty, place.ty);
            }
            fields.push((Name::new("(captured)"), if by_value || how == Use::Kept { place.ty } else { capture.ty }));
            if how != Use::Kept && !(how == Use::Task && by_value) {
                continue;
            }
            *capture = std::mem::replace(&mut **place, node(K::Void, VOID, capture.span));
            field.ty = capture.ty;
            if how == Use::Kept {
                frame.locals[*l].binding = Binding::Taken;
            }
            if is_number {
                frame.locals[*l].ty = capture.ty;
            } else {
                let whole = std::mem::replace(&mut **field, node(K::Void, VOID, capture.span));
                **field = node(K::Borrow(whole.into(), false), frame.locals[*l].ty, capture.span);
            }
        }
        self.shapes.fields.insert(ty, fields.into());
        self.shapes.settle(ty, &self.types);
        let outer = std::mem::replace(&mut self.f, frame);
        let function = self.finish(None, params, code);
        self.f = outer;
        let function = Function { fails: self.closures[id].fails, ..function? };
        self.name_written(Of::Instance(self.closures[id].function));
        // Each captured variable was declared in this order.
        let captured: Vec<L> = (0..function.locals.len()).filter(|l| [Binding::Captured, Binding::Taken].contains(&function.locals[*l].binding)).collect();
        let used = std::mem::take(&mut self.used);
        let at = |l: L| captured.iter().position(|c| *c == l).expect("only these are noted");
        self.closures[id].parts = vec![Vec::new(); captured.len()];
        for (l, part) in used.parts {
            part.join(&mut self.closures[id].parts[at(l)]);
        }
        self.closures[id].copied = used.copied.into_iter().map(|(l, span)| (at(l), span)).collect();
        // The function around this one has to confirm it.
        self.f.followed.extend(used.needs.iter().map(|(_, need)| need.at()));
        self.closures[id].needs = numbered(used.needs, at);
        self.instances[self.closures[id].function].state = State::Done(Box::new(function));
        Ok(())
    }

    /// What `run` in `std/test.amy` needs to know about the body of a test: its code, and whether it can fail.
    pub(super) fn test_code(&mut self, passed: Ty, span: Span) -> Res<[E; 2]> {
        let (T::Ref(ty) | T::Mut(ty)) = *self.types.kind(passed) else { unreachable!("functions are passed as borrows") };
        let T::Closure(id, _) = *self.types.kind(ty) else { return err(span, "write the body of the test here, and call this function in it") };
        let Closure { function, fails, .. } = self.closures[id];
        let code = self.types.add(T::Ptr(U8));
        Ok([node(K::Code(function, false), code, span), node(K::Bool(fails), BOOL, span)])
    }

    /// Whether `base.name(...)` calls what a field holds. A method of that name goes first.
    pub(super) fn holds_function(&mut self, base: &E, name: Name) -> bool {
        let T::Struct(id, _) = *self.types.kind(base.ty) else { return false };
        if self.find_method(self.structs[id].methods.clone(), name).is_some() {
            return false;
        }
        let Ok(fields) = self.fields(base.ty) else { return false };
        fields.iter().any(|(field, ty)| *field == name && matches!(self.types.kind(self.types.payload(*ty)), T::Function(..)))
    }

    /// Calls a function that is a value.
    pub(super) fn call_value(&mut self, callee: E, args: Vec<Arg>, span: Span) -> Res<E> {
        let mut named = &callee;
        while let K::Deref(inner) | K::Member(inner, _) = &named.k {
            named = inner;
        }
        let name = match &named.k {
            K::Local(l) => Some(self.f.locals[*l].name),
            K::Field(base, i) => Some(self.fields(base.ty)?[*i].0),
            _ => None,
        };
        let shown = name.map_or("this".into(), |name| format!("`{name}`"));
        let closure = if let T::Closure(id, _) = *self.types.kind(callee.ty) { Some(&self.closures[id]) } else { None };
        let (target, fails) = closure.map_or((Callee::Kept, false), |closure| (Callee::Fn(closure.function), closure.fails));
        let Some(FnType { params, ret, .. }) = closure.map(|closure| closure.signature.clone()).or_else(|| self.signature_of(callee.ty)) else {
            if let T::Function(..) = self.types.kind(self.types.payload(callee.ty)) {
                self.require_one(&callee)?;
            }
            return err(callee.span, format!("{shown} is not a function"));
        };
        let given = args.len();
        if given != params.len() {
            return err(span, format!("{shown} {}", super::takes(params.len(), "argument", given)));
        }
        let mut function = Some(self.pass(callee, Mode::Borrow)?);
        // Nothing can change a kept function during its call, so it goes first, as written. Any other goes last: then in
        // `f(f(x))`, the inner call is over before the outer one borrows `f`.
        let mut checked = Vec::new();
        if let Callee::Kept = target {
            checked.extend(function.take());
        }
        for (arg, (ty, mode)) in args.into_iter().zip(params) {
            checked.push(match arg {
                Arg::Made(arg) => {
                    let arg = self.coerce(arg, ty)?;
                    self.pass(arg, mode)?
                }
                Arg::Written(arg) => self.argument(arg, Err(mode), ty)?,
                Arg::Default(_) | Arg::Body(_) => unreachable!("the call of a value has neither"),
            });
        }
        checked.extend(function);
        let call = node(K::Call(target, checked), ret, span);
        if fails { self.check_call(call, name.expect("only a parameter can fail")) } else { Ok(call) }
    }

    // ---- outer variables ----

    /// Runs `f` as if in the function around the current one.
    pub(super) fn outside<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let mut outer = self.f.outer.take().expect("only inside of an arrow function");
        std::mem::swap(&mut self.f, &mut outer.frame);
        let r = f(self);
        std::mem::swap(&mut self.f, &mut outer.frame);
        self.f.outer = Some(outer);
        r
    }

    pub(super) fn captures(&self) -> &[Capture] {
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
            Some((l, Local { ty: c.place_of(l, span).ty, ..c.f.locals[l] }, c.known_about(Root::Local(l)).collect::<Vec<_>>()))
        })?;
        // The function can run again after a change further down in it. One of a field shows later: see `follow.rs`.
        known.retain(|(path, tag)| *path != 0 || self.lasts(variable, *tag, span));
        let local = self.f.locals.len();
        self.f.locals.push(Local { binding: Binding::Captured, ..variable });
        self.f.outer.as_mut()?.captures.push(Capture { local, outer, changed: None, known });
        Some(local)
    }

    /// Notes that the address of `l` is taken, if that is an outer variable, also for the functions around this one.
    pub(super) fn keep_address(&mut self, l: L) {
        let Some(outer) = self.captures().iter().find(|c| c.local == l).map(|c| c.outer) else { return };
        self.f.addressed.push(l);
        self.outside(|c| c.keep_address(outer));
    }

    /// Checks that the outer variable `l` stands for may be changed, as in `require_mutable`, and notes that it is.
    pub(super) fn change_captured(&mut self, l: L, within: bool, span: Span) -> Res<()> {
        let i = self.captures().iter().position(|c| c.local == l).expect("every such local has an entry");
        let outer = self.captures()[i].outer;
        if self.f.outer.as_ref().is_some_and(|outer| outer.kept) {
            let name = self.f.locals[l].name;
            let msg = format!("this function is kept, so it cannot change `{name}`; put `{name}` in a struct with a `mut` method, or pass it as a `mut` parameter");
            return err(span, msg);
        }
        self.outside(|c| {
            let mut place = c.place_of(outer, span);
            c.require_mutable(&mut place, within)
        })?;
        self.f.outer.as_mut().unwrap().captures[i].changed.get_or_insert(span);
        Ok(())
    }
}
