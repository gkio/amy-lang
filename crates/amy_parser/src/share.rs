//! Lets the functions of a program use the `let` variables at its top level, as `function add() { count++ }` does.
//!
//! There are no global variables behind that: each function that needs one gets it as one more parameter, and each call passes it on.
//! So the ownership pass sees all of it, and says so where somebody changes a list that others still go through.
//!
//! A function that takes others, such as a component with `children`, hands them the variables too. If it did not, the variable would
//! be borrowed by `children` while the function has it.
use amy_ast::intern::{Map, Name};
use amy_ast::{Arrow, Ast, Bind, Block, Expr, ExprKind, Func, Label, Mode, Module, Param, Part, Signature, Stmt, StmtKind, TyExpr, TyKind, TypeParam, GIVE};
use amy_ast::symbol::TYPE_OF;
use amy_common::pool::{Id, List};
use amy_common::source::{Diag, Span};
use std::collections::BTreeMap;

/// How a variable is needed.
#[derive(Clone, Copy, Default, PartialEq)]
struct How {
    /// It gets another value, so it is passed as `mut`.
    replaced: bool,
    /// Something in it may change. The checker sees by itself what functions do, but not what those do that are passed to them, so
    /// these get it as `mut` too.
    changed: bool,
}

/// The variables that something needs, by their numbers.
type Needs = BTreeMap<usize, How>;

fn add(needs: &mut Needs, more: &Needs) -> bool {
    let mut grew = false;
    for (var, how) in more {
        let known = needs.entry(*var).or_insert_with(|| {
            grew = true;
            How::default()
        });
        let both = How { replaced: known.replaced || how.replaced, changed: known.changed || how.changed };
        grew |= both != *known;
        *known = both;
    }
    grew
}

/// A function that is passed to a parameter that takes one.
#[derive(Clone, Copy)]
enum Given {
    /// It is written there.
    Written(Id<Arrow>),
    /// A parameter of the function around it, with this number.
    Param(usize),
    Func(usize),
    /// What a variable holds.
    Other,
}

enum What {
    Use(usize, How),
    /// Which function, and what is passed to those of its parameters that take one.
    Call(usize, Vec<(usize, Id<Expr>, Given)>),
    /// A function by its name, but not to call it.
    Func(usize),
    /// A call of a parameter, and one that is used in another way.
    CallParam,
    Param(usize),
}

struct Event {
    what: What,
    at: Id<Expr>,
    /// The function it is in. `None` for the top level.
    of: Option<usize>,
    /// The arrow functions around it.
    arrows: Vec<Id<Arrow>>,
    /// Variables of the top level that something else has the name of here.
    hidden: Vec<usize>,
}

struct Var {
    name: Name,
    /// Where the program declares it, which is also the place of each parameter for it.
    span: Span,
    ty: Option<TyExpr>,
}

/// `changes` says whether a method with this name can change what it is called on.
pub fn share(module: &mut Module, changes: &dyn Fn(Name) -> bool) -> Result<(), Diag> {
    let lets = module.main.iter().filter_map(|stmt| match stmt.kind {
        StmtKind::Let { bind: Bind::Let, name, ty, init } => Some((name, ty, init)),
        _ => None,
    });
    let mut vars = Vec::new();
    for (name, ty, init) in lets {
        let Expr { kind: ExprKind::Ident(name), span } = module.ast.exprs[name] else { continue };
        let ty = ty.map(|ty| module.ast.types[ty]).or_else(|| init.and_then(|init| type_of(module, init)));
        vars.push(Var { name, span, ty });
    }
    if vars.is_empty() || module.funcs.is_empty() {
        return Ok(());
    }
    let events = {
        let mut walk = Walk {
            ast: &module.ast,
            funcs: &module.funcs,
            by_name: module.funcs.iter().enumerate().filter(|(_, f)| f.body.is_some() && !f.for_c).map(|(i, f)| (f.name, i)).collect(),
            vars: vars.iter().enumerate().map(|(i, var)| (var.name, i)).collect(),
            changes,
            names: Vec::new(),
            of: None,
            arrows: Vec::new(),
            events: Vec::new(),
            top: true,
        };
        walk.stmts(&module.main);
        walk.top = false;
        for (i, func) in module.funcs.iter().enumerate() {
            let Some(body) = func.body.filter(|_| !func.for_c) else { continue };
            walk.of = Some(i);
            walk.names = func.params.iter().enumerate().map(|(i, p)| (p.name, takes_function(&module.ast, p).map(|_| i))).collect();
            walk.block(body);
        }
        walk.events
    };
    if !events.iter().any(|e| e.of.is_some() && matches!(e.what, What::Use(..))) {
        return Ok(());
    }
    let (needs, passed) = settle(&events, module.funcs.len());
    rewrite(module, &vars, &events, &needs, &passed)
}

/// What each function needs, and what each hands to the functions that it is given.
fn settle(events: &[Event], count: usize) -> (Vec<Needs>, Vec<Needs>) {
    let (mut needs, mut passed) = (vec![Needs::new(); count], vec![Needs::new(); count]);
    loop {
        let mut grew = false;
        // What the arrow functions that are written in a call need, by all that is in them.
        let mut within: Map<Id2, Needs> = Map::default();
        for event in events {
            let of = |passed: &[Needs]| event.of.map_or(Needs::new(), |f| passed[f].clone());
            let need = match &event.what {
                What::Use(var, how) => Needs::from([(*var, *how)]),
                What::Call(func, _) | What::Func(func) => needs[*func].clone(),
                What::CallParam | What::Param(_) => of(&passed),
            };
            if let Some(f) = event.of {
                grew |= add(&mut needs[f], &need);
            }
            for arrow in &event.arrows {
                add(within.entry(key(*arrow)).or_default(), &need);
            }
        }
        for event in events {
            let What::Call(func, given) = &event.what else { continue };
            for (_, _, given) in given {
                let need = match given {
                    Given::Written(arrow) => within.get(&key(*arrow)).cloned().unwrap_or_default(),
                    Given::Param(_) => event.of.map_or(Needs::new(), |f| passed[f].clone()),
                    Given::Func(other) => needs[*other].clone(),
                    Given::Other => Needs::new(),
                };
                let need = need.into_iter().map(|(var, how)| (var, How { replaced: how.changed, ..how })).collect();
                grew |= add(&mut passed[*func], &need);
            }
            let more = passed[*func].clone();
            grew |= add(&mut needs[*func], &more);
        }
        if !grew {
            return (needs, passed);
        }
    }
}

/// The number of an arrow function, which can be a key.
type Id2 = usize;
fn key(arrow: Id<Arrow>) -> Id2 {
    arrow.index()
}

fn rewrite(module: &mut Module, vars: &[Var], events: &[Event], needs: &[Needs], passed: &[Needs]) -> Result<(), Diag> {
    // Taken before anything is added to them.
    let before: Vec<Vec<Param>> = module.funcs.iter().map(|f| f.params.iter().map(copied).collect()).collect();
    for event in events {
        let span = module.ast.exprs[event.at].span;
        let need = match &event.what {
            What::Use(..) => continue,
            What::Call(func, _) | What::Func(func) => &needs[*func],
            What::CallParam | What::Param(_) => event.of.map_or(&needs[0], |f| &passed[f]),
        };
        if let Some(var) = need.keys().find(|var| event.hidden.contains(var)) {
            let name = vars[*var].name;
            return Err(Diag::new(span, format!("this uses the variable `{name}` of the top level, but another `{name}` hides it here; give one of them another name")));
        }
        let signature = |ast: &Ast, param: usize| event.of.and_then(|f| takes_function(ast, &before[f][param]));
        match &event.what {
            What::Use(..) => {}
            What::Call(func, given) => {
                for (param, arg, given) in given {
                    let to = &passed[*func];
                    let (from, params) = match given {
                        Given::Written(arrow) => {
                            let more: Vec<Param> = to.iter().map(|(var, how)| hidden(&vars[*var], *how, None)).collect();
                            module.ast.arrows[*arrow].params.splice(0..0, more);
                            continue;
                        }
                        Given::Param(own) => (event.of.map_or(Needs::new(), |f| passed[f].clone()), signature(&module.ast, *own)),
                        Given::Func(other) => (needs[*other].clone(), None),
                        Given::Other => (Needs::new(), None),
                    };
                    if to.is_empty() && from.is_empty() || matches!(given, Given::Param(_)) && *to == from {
                        continue;
                    }
                    let params = match given {
                        Given::Func(other) => Shape::Of(before[*other].iter().map(copied).collect(), module.funcs[*other].returns_value || module.funcs[*other].ret.is_some()),
                        _ => Shape::Type(params.or_else(|| takes_function(&module.ast, &before[*func][*param])).expect("it takes a function")),
                    };
                    wrap(&mut module.ast, vars, *arg, params, Some(to), &from);
                }
                pass(&mut module.ast, vars, event.at, &needs[*func]);
            }
            What::Func(func) if !needs[*func].is_empty() => {
                let shape = Shape::Of(before[*func].iter().map(copied).collect(), module.funcs[*func].returns_value || module.funcs[*func].ret.is_some());
                wrap(&mut module.ast, vars, event.at, shape, None, &needs[*func]);
            }
            What::CallParam => pass(&mut module.ast, vars, event.at, need),
            What::Param(own) if !need.is_empty() => {
                let shape = Shape::Type(signature(&module.ast, *own).expect("it takes a function"));
                wrap(&mut module.ast, vars, event.at, shape, None, &need.clone());
            }
            What::Func(_) | What::Param(_) => {}
        }
    }
    for (i, func) in module.funcs.iter_mut().enumerate() {
        if needs[i].is_empty() {
            continue;
        }
        // The type of one that nobody wrote down is whatever it gets.
        let mut types: Map<usize, TyExpr> = Map::default();
        for var in needs[i].keys() {
            let ty = vars[*var].ty.unwrap_or_else(|| {
                let name = Name::unique(format!("{TYPE_OF}{}", vars[*var].name));
                func.tparams.push(TypeParam { name, limit: None });
                TyExpr { kind: TyKind::Name(name, List::default()), span: func.span }
            });
            types.insert(*var, ty);
        }
        if !passed[i].is_empty() {
            for param in &mut func.params {
                let Some(signature) = takes_function(&module.ast, param) else { continue };
                let mut params: Vec<TyExpr> = passed[i].iter().map(|(var, how)| {
                    let ty = types[var];
                    if how.replaced { TyExpr { kind: TyKind::Mut(module.ast.types.add(ty)), span: ty.span } } else { ty }
                }).collect();
                let old = &module.ast.signatures[signature];
                let (ret, error) = (old.ret, old.error);
                params.extend_from_slice(&module.ast.types[old.params]);
                let new = Signature { params: module.ast.types.add_list(params), ret, error };
                let new = TyKind::Fn(module.ast.signatures.add(new));
                let ty = param.ty.as_mut().expect("it says what it takes");
                ty.kind = match ty.kind {
                    TyKind::Null(_) => TyKind::Null(module.ast.types.add(TyExpr { kind: new, span: ty.span })),
                    _ => new,
                };
            }
        }
        let more: Vec<Param> = needs[i].iter().map(|(var, how)| hidden(&vars[*var], *how, Some(types[var]))).collect();
        func.shared = more.len();
        func.params.splice(0..0, more);
    }
    module.ast.changed.sort_by_key(|(end, _)| *end);
    Ok(())
}

/// The parameter for a variable.
fn hidden(var: &Var, how: How, ty: Option<TyExpr>) -> Param {
    let mode = if how.replaced { Mode::Mut } else { Mode::Borrow };
    Param { name: var.name, mode, ty, default: None, replaced: mode == Mode::Mut, span: var.span, at: var.span }
}

fn copied(p: &Param) -> Param {
    Param { name: p.name, mode: p.mode, ty: p.ty, default: p.default, replaced: p.replaced, span: p.span, at: p.at }
}

/// The variables as arguments.
fn arguments(ast: &mut Ast, vars: &[Var], needs: &Needs, span: Span) -> Vec<Expr> {
    needs.iter().map(|(var, how)| {
        let name = Expr { kind: ExprKind::Ident(vars[*var].name), span };
        if !how.replaced {
            return name;
        }
        ast.changed.push((span.hi, vars[*var].name));
        Expr { kind: ExprKind::Mut(ast.exprs.add(name)), span }
    }).collect()
}

/// Adds the variables to a call.
fn pass(ast: &mut Ast, vars: &[Var], call: Id<Expr>, needs: &Needs) {
    if needs.is_empty() {
        return;
    }
    let Expr { kind: ExprKind::Call(callee, args), .. } = ast.exprs[call] else { unreachable!("it is a call") };
    let mut all = arguments(ast, vars, needs, ast.exprs[callee].span);
    all.extend_from_slice(&ast.exprs[args]);
    let args = ast.exprs.add_list(all);
    ast.exprs[call].kind = ExprKind::Call(callee, args);
}

/// What the function takes that something is made one of.
enum Shape {
    Type(Id<Signature>),
    /// The parameters of a function, and whether it returns something.
    Of(Vec<Param>, bool),
}

/// Makes `(count, x) => add(count, x)` out of `add`. `gets` is what it is given, if whoever calls it hands that on, and `needs` what `add` takes.
fn wrap(ast: &mut Ast, vars: &[Var], at: Id<Expr>, shape: Shape, gets: Option<&Needs>, needs: &Needs) {
    let Expr { kind, span } = ast.exprs[at];
    let callee = ast.exprs.add(Expr { kind, span });
    let mut params: Vec<Param> = gets.into_iter().flatten().map(|(var, how)| hidden(&vars[*var], *how, None)).collect();
    let mut args = arguments(ast, vars, needs, span);
    let (modes, returns) = match shape {
        Shape::Type(signature) => {
            let Signature { params, ret, .. } = &ast.signatures[signature];
            let mode = |ty: &TyExpr| match ty.kind {
                TyKind::Mut(_) => (Mode::Mut, None),
                TyKind::Own(_) => (Mode::Own, None),
                _ => (Mode::Borrow, None),
            };
            let nothing = matches!(ast.types[*ret].kind, TyKind::Name(name, _) if name.text() == "void");
            (ast.types[*params].iter().map(mode).collect::<Vec<_>>(), !nothing)
        }
        Shape::Of(params, returns) => (params.iter().map(|p| (p.mode, p.ty)).collect(), returns),
    };
    for (i, (mode, ty)) in modes.into_iter().enumerate() {
        let name = Name::unique(format!("argument {}", i + 1));
        params.push(Param { name, mode, ty, default: None, replaced: mode == Mode::Mut, span, at: span });
        let arg = Expr { kind: ExprKind::Ident(name), span };
        args.push(if mode == Mode::Mut { Expr { kind: ExprKind::Mut(ast.exprs.add(arg)), span } } else { arg });
    }
    let args = ast.exprs.add_list(args);
    let call = ast.exprs.add(Expr { kind: ExprKind::Call(callee, args), span });
    let kind = if returns { StmtKind::Return(Some(call)) } else { StmtKind::Expr(call) };
    let body = ast.stmts.add_list(vec![Stmt { kind, span }]);
    let arrow = ast.arrows.add(Arrow { params, ret: None, body, returns_value: returns, follows: false });
    ast.exprs[at].kind = ExprKind::Arrow(arrow);
}

/// The type of a variable, if its value shows it. That is only for shorter names in messages: any type works.
fn type_of(module: &Module, init: Id<Expr>) -> Option<TyExpr> {
    let Expr { kind, span } = module.ast.exprs[init];
    let named = |name: &'static str| Some(TyExpr { kind: TyKind::Name(Name::new(name), List::default()), span });
    match kind {
        ExprKind::Int(_) => named("i64"),
        ExprKind::Float(_) => named("f64"),
        ExprKind::Str(_) | ExprKind::Template(_) => named("string"),
        ExprKind::Bool(_) => named("bool"),
        ExprKind::Unary(_, a) => type_of(module, a),
        _ => None,
    }
}

/// The type of the functions that a parameter takes. What a loop does with the values of a generator is not one of them.
fn takes_function(ast: &Ast, p: &Param) -> Option<Id<Signature>> {
    match p.ty?.kind {
        TyKind::Fn(signature) if p.name.text() != GIVE => Some(signature),
        TyKind::Null(inner) if let TyKind::Fn(signature) = ast.types[inner].kind => Some(signature),
        _ => None,
    }
}

/// Finds out what every name stands for.
struct Walk<'a> {
    ast: &'a Ast,
    funcs: &'a [Func],
    by_name: Map<Name, usize>,
    vars: Map<Name, usize>,
    changes: &'a dyn Fn(Name) -> bool,
    /// What is declared around here, and the number of the parameter if it is one that takes a function.
    names: Vec<(Name, Option<usize>)>,
    of: Option<usize>,
    arrows: Vec<Id<Arrow>>,
    events: Vec<Event>,
    /// Whether this is not in a block, so that what is declared is for all.
    top: bool,
}

enum Means {
    Var(usize),
    Func(usize),
    Param(usize),
    Other,
}

impl Walk<'_> {
    fn means(&self, name: Name) -> Means {
        if let Some((_, param)) = self.names.iter().rev().find(|(other, _)| *other == name) {
            return param.map_or(Means::Other, Means::Param);
        }
        match (self.vars.get(&name), self.by_name.get(&name)) {
            (Some(var), _) => Means::Var(*var),
            (_, Some(func)) => Means::Func(*func),
            _ => Means::Other,
        }
    }

    fn note(&mut self, at: Id<Expr>, what: What) {
        let hidden = self.vars.iter().filter(|(name, _)| self.names.iter().any(|(other, _)| other == *name)).map(|(_, var)| *var).collect();
        self.events.push(Event { what, at, of: self.of, arrows: self.arrows.clone(), hidden });
    }

    fn declare(&mut self, name: Id<Expr>) {
        match self.ast.exprs[name].kind {
            ExprKind::Ident(name) => self.names.push((name, None)),
            ExprKind::Object(fields) => self.ast.fields[fields].iter().for_each(|(_, part)| self.declare(*part)),
            ExprKind::Array(parts) => parts.ids().for_each(|part| self.declare(part)),
            _ => {}
        }
    }

    fn apart(&mut self, walk: impl FnOnce(&mut Self)) {
        let (count, top) = (self.names.len(), std::mem::replace(&mut self.top, false));
        walk(self);
        self.names.truncate(count);
        self.top = top;
    }

    fn block(&mut self, block: Block) {
        let ast = self.ast;
        self.apart(|w| w.stmts(&ast.stmts[block]));
    }

    fn stmts(&mut self, stmts: &[Stmt]) {
        stmts.iter().for_each(|stmt| self.stmt(stmt));
    }

    fn stmt(&mut self, stmt: &Stmt) {
        let ast = self.ast;
        match stmt.kind {
            StmtKind::Let { bind, name, init, .. } => {
                if let Some(init) = init {
                    self.value(init, bind == Bind::Mut);
                }
                let shared = self.top && bind == Bind::Let;
                if !shared {
                    self.declare(name);
                }
            }
            StmtKind::Unpack { bind, pattern, init, .. } => {
                self.value(init, bind == Bind::Mut);
                self.declare(pattern);
            }
            StmtKind::Expr(e) | StmtKind::Throw(e) | StmtKind::Return(Some(e)) => self.expr(e),
            StmtKind::Return(None) | StmtKind::Break(_) | StmtKind::Continue(_) => {}
            StmtKind::If(cond, then, other) => {
                self.expr(cond);
                self.block(then);
                self.block(other);
            }
            StmtKind::While(cond, body) => {
                self.expr(cond);
                self.block(body);
            }
            StmtKind::For { init, cond, step, body } => self.apart(|w| {
                init.into_iter().for_each(|init| w.stmt(&ast.stmts[init]));
                cond.into_iter().chain(step).for_each(|e| w.expr(e));
                w.block(body);
            }),
            StmtKind::ForOf { bind, name, iter, body } => {
                self.value(iter, bind == Bind::Mut);
                self.apart(|w| {
                    w.declare(name);
                    w.block(body);
                });
            }
            StmtKind::ForIn { name, object, body } => {
                self.expr(object);
                self.apart(|w| {
                    w.declare(name);
                    w.block(body);
                });
            }
            StmtKind::Switch(value, arms) => {
                self.expr(value);
                for arm in &ast.arms[arms] {
                    self.apart(|w| {
                        for case in &arm.cases {
                            w.label(case.label, false);
                            case.guard.into_iter().for_each(|guard| w.expr(guard));
                        }
                        w.block(arm.body);
                    });
                }
            }
            StmtKind::Try { body, name, handler } => {
                self.block(body);
                self.apart(|w| {
                    name.into_iter().for_each(|name| w.declare(name));
                    w.block(handler);
                });
            }
            StmtKind::Block(body) | StmtKind::Unsafe(body) => self.block(body),
        }
    }

    fn label(&mut self, label: Label, is_part: bool) {
        let ast = self.ast;
        let mut parts = |parts: List<Part>| ast.parts[parts].iter().for_each(|part| self.label(part.label, true));
        match label {
            Label::Type(_) => {}
            Label::Of(_, all, _) | Label::Object(all, _) | Label::Tuple(all, _) => parts(all),
            Label::Name(name) => self.declare(name),
            Label::Value(name) if is_part && matches!(ast.exprs[name].kind, ExprKind::Ident(_)) => self.declare(name),
            Label::Value(value) => self.expr(value),
        }
    }

    /// The variable of the top level that a place is in, and whether it is all of it.
    fn root(&self, place: Id<Expr>) -> Option<(usize, bool)> {
        match self.ast.exprs[place].kind {
            ExprKind::Ident(name) => match self.means(name) {
                Means::Var(var) => Some((var, true)),
                _ => None,
            },
            ExprKind::Member(of, _) | ExprKind::Index(of, _) => self.root(of).map(|(var, _)| (var, false)),
            _ => None,
        }
    }

    /// Something that may be changed, also through a name of its own.
    fn value(&mut self, place: Id<Expr>, changes: bool) {
        if changes && let Some((var, _)) = self.root(place) {
            self.note(place, What::Use(var, How { replaced: false, changed: true }));
        }
        self.expr(place);
    }

    fn change(&mut self, place: Id<Expr>) {
        if let Some((var, all)) = self.root(place) {
            self.note(place, What::Use(var, How { replaced: all, changed: true }));
        }
    }

    fn expr(&mut self, at: Id<Expr>) {
        let ast = self.ast;
        match ast.exprs[at].kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bytes(_) | ExprKind::Bool(_) | ExprKind::Null | ExprKind::This | ExprKind::Missing => {}
            ExprKind::Ident(name) => match self.means(name) {
                Means::Var(var) => self.note(at, What::Use(var, How::default())),
                Means::Func(func) => self.note(at, What::Func(func)),
                Means::Param(param) => self.note(at, What::Param(param)),
                Means::Other => {}
            },
            ExprKind::Template(parts) | ExprKind::Array(parts) | ExprKind::New(_, parts) => parts.ids().for_each(|part| self.expr(part)),
            ExprKind::Object(fields) => ast.fields[fields].iter().for_each(|(_, value)| self.expr(*value)),
            ExprKind::Arrow(arrow) => self.apart(|w| {
                w.arrows.push(arrow);
                w.names.extend(ast.arrows[arrow].params.iter().map(|p| (p.name, None)));
                w.block(ast.arrows[arrow].body);
                w.arrows.pop();
            }),
            ExprKind::Unary(_, a) | ExprKind::Cast(a, _) | ExprKind::Is(a, _) | ExprKind::Member(a, _) | ExprKind::Generic(a, _) | ExprKind::Named(_, a) => self.expr(a),
            ExprKind::Binary(_, a, b) | ExprKind::Logic(_, a, b) | ExprKind::Index(a, b) => [a, b].into_iter().for_each(|e| self.expr(e)),
            ExprKind::Assign(_, a, b) => {
                self.change(a);
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Cond(a, b, c) => [a, b, c].into_iter().for_each(|e| self.expr(e)),
            ExprKind::Mut(a) => {
                self.change(a);
                self.expr(a);
            }
            ExprKind::Try(a, b) => [Some(a), b].into_iter().flatten().for_each(|e| self.expr(e)),
            ExprKind::Call(callee, args) => self.call(at, callee, args),
        }
    }

    fn call(&mut self, at: Id<Expr>, callee: Id<Expr>, args: List<Expr>) {
        let ast = self.ast;
        let name = match ast.exprs[callee].kind {
            ExprKind::Generic(inner, _) => ast.exprs[inner].kind,
            kind => kind,
        };
        if let ExprKind::Ident(name) = name {
            match self.means(name) {
                Means::Func(func) => return self.call_of(at, func, args),
                Means::Param(_) => {
                    self.note(at, What::CallParam);
                    return self.args(args);
                }
                _ => {}
            }
        }
        match name {
            ExprKind::Member(of, method) if (self.changes)(method) => self.value(of, true),
            _ => self.expr(callee),
        }
        self.args(args);
    }

    /// A function may change what it gets, unless it is a number or a text.
    fn args(&mut self, args: List<Expr>) {
        for arg in args.ids() {
            let place = if let ExprKind::Named(_, value) = self.ast.exprs[arg].kind { value } else { arg };
            self.value(place, true);
        }
    }

    fn call_of(&mut self, at: Id<Expr>, func: usize, args: List<Expr>) {
        let ast = self.ast;
        let params = &self.funcs[func].params;
        let mut given = Vec::new();
        for (i, arg) in args.ids().enumerate() {
            let (param, value) = match ast.exprs[arg].kind {
                ExprKind::Named(name, value) => (params.iter().position(|p| p.name == name), value),
                ExprKind::Arrow(arrow) if ast.arrows[arrow].follows => (params.iter().position(|p| takes_function(ast, p).is_some()), arg),
                _ => (Some(i).filter(|i| *i < params.len()), arg),
            };
            let Some(param) = param.filter(|param| takes_function(ast, &params[*param]).is_some()) else {
                self.value(value, true);
                continue;
            };
            let kind = match ast.exprs[value].kind {
                ExprKind::Null => continue,
                ExprKind::Arrow(arrow) => Given::Written(arrow),
                ExprKind::Ident(name) => match self.means(name) {
                    Means::Param(own) => Given::Param(own),
                    Means::Func(other) => Given::Func(other),
                    _ => Given::Other,
                },
                _ => Given::Other,
            };
            if matches!(kind, Given::Written(_) | Given::Other) {
                self.expr(value);
            }
            given.push((param, value, kind));
        }
        self.note(at, What::Call(func, given));
    }
}
