//! What a model says: its state, what can happen to it, and what has to hold.
//!
//! A model is a file whose functions use the variables at its top level, which Amy does not allow. `lift` makes an ordinary
//! program of it: every function gets the variables it uses as `mut` parameters, and every call passes them on. All that
//! follows, checking types, translating and running, only sees that program.
use crate::facts::Facts;
use crate::machine::{Machine, Stop};
use crate::translate::Translator;
use crate::value::{is_small, target, unsupported, Members, Value};
use amy_ast::*;
use amy_ast::intern::{Map, Name, Set};
use amy_checker::Program;
use amy_common::pool::{Id, List};
use amy_common::source::{err, Diag, Res, Source, Sources, Span};
use amy_hir::types::{Ty, BOOL, T};

/// The function that says where a model may end.
const DONE: &str = "done";

const TOO_LARGE: &str = "this has a number that is too large for TLC, which computes with 32 bits";

/// What `lift` found in the source.
#[derive(Default)]
pub struct Lifted {
    /// The variables at the top level, and the statements that declare them.
    state: Vec<(Name, Span)>,
    functions: Vec<Exported>,
    /// The names of parameters, each with that of the variable that has the values it takes.
    values: Vec<(Name, Name)>,
}

struct Exported {
    name: Name,
    span: Span,
    /// The variables it uses, which are its first parameters.
    uses: Vec<usize>,
    params: Vec<(Name, Mode, Span)>,
    generic: bool,
    /// Whether it has the form of a property.
    is_question: bool,
}

impl Lifted {
    pub fn variables(&self) -> impl Iterator<Item = Name> {
        self.state.iter().map(|(name, _)| *name)
    }

    /// The exported functions that look like properties.
    pub fn questions(&self) -> impl Iterator<Item = Name> {
        self.functions.iter().filter(|f| f.is_question && f.name.text() != DONE).map(|f| f.name)
    }
}

fn plain_type(name: &'static str, span: Span) -> TyExpr {
    TyExpr { kind: TyKind::Name(Name::new(name), List::default()), span }
}

/// The function that is called, if `callee` is the name of one of these.
fn called(ast: &Ast, functions: &Map<Name, usize>, callee: Id<Expr>) -> Option<usize> {
    match ast.exprs[callee].kind {
        ExprKind::Ident(name) => functions.get(&name).copied(),
        ExprKind::Generic(callee, _) => called(ast, functions, callee),
        _ => None,
    }
}

/// Makes an ordinary program of a model.
pub fn lift(module: &mut Module) -> Res<Lifted> {
    let mut lifted = Lifted::default();
    let mut types = Vec::new();
    for stmt in &module.main {
        if let StmtKind::Unpack { bind: Bind::Let, .. } | StmtKind::Let { bind: Bind::Let, init: None, .. } = stmt.kind {
            return err(stmt.span, "every part of the state of a model needs a `let` of its own, with a value");
        }
        let StmtKind::Let { bind: Bind::Let, name, ty, init: Some(init) } = stmt.kind else { continue };
        let ExprKind::Ident(name) = module.ast.exprs[name].kind else { unreachable!("parsed as a name") };
        let is_number = |id: Id<Expr>| matches!(module.ast.exprs[id].kind, ExprKind::Int(_));
        types.push(match (ty, module.ast.exprs[init].kind) {
            (Some(ty), _) => module.ast.types[ty],
            (None, ExprKind::Int(_)) => plain_type("i64", stmt.span),
            (None, ExprKind::Unary(UnOp::Neg, n)) if is_number(n) => plain_type("i64", stmt.span),
            (None, ExprKind::Bool(_)) => plain_type("bool", stmt.span),
            _ => return err(stmt.span, format!("`{name}` is part of the state of this model, so it needs a type, as in `let stock: i64 = 1`")),
        });
        if lifted.state.iter().any(|(other, _)| *other == name) {
            return err(stmt.span, format!("`{name}` is already part of the state of this model"));
        }
        lifted.state.push((name, stmt.span));
    }
    let variables: Map<Name, usize> = lifted.state.iter().enumerate().map(|(i, (name, _))| (*name, i)).collect();
    forbid_same_names(module, &variables)?;

    // What each function uses, itself or through others.
    let functions: Map<Name, usize> = module.funcs.iter().enumerate().map(|(i, f)| (f.name, i)).collect();
    let bodies: Vec<(u32, u32)> = module.funcs.iter().map(|f| {
        let stmts = &module.ast.stmts[f.body.unwrap_or_default()];
        stmts.first().zip(stmts.last()).map_or((0, 0), |(first, last)| (first.span.lo, last.span.hi))
    }).collect();
    let mut uses = vec![vec![false; lifted.state.len()]; module.funcs.len()];
    let mut calls = Vec::new();
    for id in module.ast.exprs.ids() {
        let Expr { kind, span } = module.ast.exprs[id];
        let Some(f) = bodies.iter().position(|(lo, hi)| (*lo..*hi).contains(&span.lo)) else { continue };
        match kind {
            ExprKind::Ident(name) => if let Some(i) = variables.get(&name) {
                uses[f][*i] = true;
            },
            ExprKind::Call(callee, _) => calls.extend(called(&module.ast, &functions, callee).map(|to| (f, to))),
            _ => {}
        }
    }
    let mut news = true;
    while news {
        news = false;
        for (from, to) in &calls {
            for i in 0..lifted.state.len() {
                if uses[*to][i] && !uses[*from][i] {
                    (uses[*from][i], news) = (true, true);
                }
            }
        }
    }
    let uses: Vec<Vec<usize>> = uses.iter().map(|uses| (0..uses.len()).filter(|i| uses[*i]).collect()).collect();

    // Calls pass them on. The arguments of a call come before the call, so they are done when it copies them.
    let ast = &mut module.ast;
    for id in ast.exprs.ids() {
        let ExprKind::Call(callee, args) = ast.exprs[id].kind else { continue };
        let Some(f) = called(ast, &functions, callee).filter(|f| !uses[*f].is_empty()) else { continue };
        let span = ast.exprs[callee].span;
        let mut all = Vec::new();
        for i in &uses[f] {
            let name = lifted.state[*i].0;
            let place = ast.exprs.add(Expr { kind: ExprKind::Ident(name), span });
            all.push(Expr { kind: ExprKind::Mut(place), span });
            ast.changed.push((span.hi, name));
        }
        all.extend_from_slice(&ast.exprs[args]);
        ast.exprs[id].kind = ExprKind::Call(callee, ast.exprs.add_list(all));
    }
    ast.changed.sort_by_key(|(end, _)| *end);

    let mut domains = Vec::new();
    for (func, uses) in module.funcs.iter_mut().zip(uses) {
        let own = std::mem::take(&mut func.params);
        if func.exported {
            domains.extend(own.iter().map(|p| p.name));
            lifted.functions.push(Exported {
                name: func.name,
                span: func.span,
                params: own.iter().map(|p| (p.name, p.mode, p.span)).collect(),
                generic: !func.tparams.is_empty(),
                is_question: own.is_empty() && func.returns_value && matches!(func.ret, Some(TyExpr { kind: TyKind::Name(name, _), .. }) if name.text() == "bool"),
                uses: uses.clone(),
            });
        }
        func.params = uses.iter().map(|i| {
            let (name, span) = lifted.state[*i];
            Param { name, mode: Mode::Mut, ty: Some(types[*i]), default: None, replaced: true, span, at: span }
        }).chain(own).collect();
    }

    // A constant can only be seen from outside as what it was worked out to. A variable with the same value is there when
    // the top level is through.
    domains.sort_unstable_by_key(|name| name.text());
    domains.dedup();
    let mut copies = Vec::new();
    for stmt in &module.main {
        let StmtKind::Let { bind: Bind::Const, name, ty, init: Some(init) } = stmt.kind else { continue };
        let ExprKind::Ident(name) = module.ast.exprs[name].kind else { unreachable!("parsed as a name") };
        if domains.contains(&name) && matches!(module.ast.exprs[init].kind, ExprKind::Array(_)) {
            copies.push((name, ty, init, stmt.span));
        }
    }
    for (name, ty, init, span) in copies {
        let values = Name::unique(format!("the values of {name}"));
        lifted.values.push((name, values));
        let name = module.ast.exprs.add(Expr { kind: ExprKind::Ident(values), span });
        module.main.push(Stmt { kind: StmtKind::Let { bind: Bind::Let, name, ty, init: Some(init) }, span });
    }
    Ok(lifted)
}

/// The names that `{ x, y: [a, b] }` declares.
fn names_in(ast: &Ast, pattern: Id<Expr>) -> impl Iterator<Item = Id<Expr>> {
    let whole = ast.exprs[pattern].span;
    ast.exprs.ids().filter(move |id| matches!(ast.exprs[*id], Expr { kind: ExprKind::Ident(_), span } if whole.lo <= span.lo && span.hi <= whole.hi))
}

/// Inside of functions, the name of a variable of the state means that variable and nothing else.
fn forbid_same_names(module: &Module, variables: &Map<Name, usize>) -> Res<()> {
    let ast = &module.ast;
    let mut names = Vec::new();
    for id in ast.stmts.ids() {
        match ast.stmts[id].kind {
            StmtKind::Let { name, .. } | StmtKind::ForOf { name, .. } | StmtKind::ForIn { name, .. } | StmtKind::Try { name: Some(name), .. } => names.push(name),
            StmtKind::Unpack { pattern, .. } => names.extend(names_in(ast, pattern)),
            _ => {}
        }
    }
    for id in ast.parts.ids() {
        if let Label::Name(name) | Label::Value(name) = ast.parts[id].label {
            names.push(name);
        }
    }
    let mut found: Vec<(Name, Span)> = names.into_iter().filter_map(|id| match ast.exprs[id] {
        Expr { kind: ExprKind::Ident(name), span } => Some((name, span)),
        _ => None,
    }).collect();
    let arrows = ast.arrows.ids().flat_map(|id| ast.arrows[id].params.iter());
    found.extend(module.funcs.iter().flat_map(|f| f.params.iter()).chain(arrows).map(|p| (p.name, p.at)));
    match found.into_iter().find(|(name, _)| variables.contains_key(name)) {
        Some((name, span)) => err(span, format!("`{name}` is part of the state of this model; use another name here")),
        None => Ok(()),
    }
}

pub struct Variable {
    pub name: Name,
    pub ty: Ty,
    pub start: Value,
}

/// A parameter of an action, with all values it takes.
pub struct Domain {
    pub name: Name,
    pub ty: Ty,
    pub values: Vec<Value>,
}

pub struct Action {
    pub name: Name,
    pub function: usize,
    /// The variables that it gets first.
    pub uses: Vec<usize>,
    pub params: Vec<Domain>,
}

impl Action {
    /// How many different calls there are.
    pub fn calls(&self) -> usize {
        self.params.iter().map(|param| param.values.len()).product()
    }

    /// The arguments of one of them. The last one changes fastest.
    pub fn args(&self, mut number: usize) -> Vec<Value> {
        let mut args: Vec<Value> = self.params.iter().rev().map(|param| {
            let value = param.values[number % param.values.len()].clone();
            number /= param.values.len();
            value
        }).collect();
        args.reverse();
        args
    }
}

/// A function that says whether something holds.
pub struct Rule {
    pub name: Name,
    pub function: usize,
    pub uses: Vec<usize>,
    pub span: Span,
}

pub struct Model {
    pub state: Vec<Variable>,
    pub actions: Vec<Action>,
    pub rules: Vec<Rule>,
    pub done: Option<Rule>,
    pub facts: Facts,
}

impl Model {
    /// Finds out what the exported functions of a checked model are, and what its top level makes of the variables.
    pub fn of(program: &Program, sources: &Sources, source: Source, lifted: &Lifted, members: &Members) -> Res<Model> {
        let instance = |f: &Exported| {
            let is_here = |id: usize| {
                let function = &program.functions[id];
                let first = function.params.first().map(|l| function.locals[*l].span).or_else(|| function.code.first_span());
                first.is_some_and(|span| source.contains(span) && !sources.is_standard(span))
            };
            let mut named = (0..program.names.len()).filter(|id| program.names[*id] == f.name.text());
            named.find(|id| is_here(*id)).ok_or_else(|| Diag::new(f.span, format!("`{}` does nothing", f.name)))
        };
        let functions: Vec<(&Exported, usize)> = lifted.functions.iter().map(|f| {
            if f.generic {
                return err(f.span, format!("`{}` has type parameters, and a model cannot try all types", f.name));
            }
            Ok((f, instance(f)?))
        }).collect::<Res<_>>()?;
        let facts = Facts::of(program, sources, &functions.iter().map(|(_, id)| *id).collect::<Vec<_>>());

        let main = &program.mains[0];
        for (name, span) in &lifted.state {
            let local = main.locals.iter().find(|local| local.name == *name && local.span == *span);
            if let Some(what) = local.and_then(|local| unsupported(program, local.ty)) {
                return err(*span, format!("the state of a model cannot have {what}"));
            }
        }
        let values = Machine::new(program, sources).top_level(&main.code, main.locals.len()).map_err(|stop| match *stop {
            Stop::Refused(diag) => diag,
            Stop::Panic(span, what) => Diag::new(span, format!("the model cannot start: {what}")),
            Stop::Return(_) | Stop::Break(_) | Stop::Continue(_) => unreachable!("the parser refuses them here"),
        })?;
        let variable = |name: Name, span: Option<Span>| {
            let l = main.locals.iter().position(|local| local.name == name && span.is_none_or(|span| local.span == span))?;
            Some((main.locals[l].ty, values[l].clone()?))
        };
        let mut model = Model { state: Vec::new(), actions: Vec::new(), rules: Vec::new(), done: None, facts };
        for (name, span) in &lifted.state {
            let (ty, start) = variable(*name, Some(*span)).ok_or_else(|| Diag::new(*span, format!("`{name}` has no value when the model starts")))?;
            if !is_small(&start) {
                return err(*span, TOO_LARGE);
            }
            model.state.push(Variable { name: *name, ty, start });
        }
        for (f, function) in functions {
            let Exported { name, span, uses, params, .. } = f;
            let changes = (0..uses.len()).any(|i| model.facts.writes(function)[i]);
            let answers = program.functions[function].ret == BOOL;
            let rule = || Rule { name: *name, function, uses: uses.clone(), span: *span };
            match (changes, answers && params.is_empty()) {
                (true, _) | (_, false) if name.text() == DONE => {
                    return err(*span, "`done` says whether the model may end here: it has no parameters, returns a `bool` and changes nothing");
                }
                (false, true) if name.text() == DONE => model.done = Some(rule()),
                (false, true) => model.rules.push(rule()),
                (true, true) => {
                    return err(*span, format!("`{name}` changes the state and returns a `bool`, so it could be an action or a property; an action returns nothing"));
                }
                (true, false) => {
                    let mut action = Action { name: *name, function, uses: uses.clone(), params: Vec::new() };
                    for (i, (name, mode, span)) in params.iter().enumerate() {
                        let local = &program.functions[function].locals[program.functions[function].params[uses.len() + i]];
                        if *mode == Mode::Mut {
                            return err(*span, format!("nobody sees what an action does to its parameter `{name}`; leave out `mut`"));
                        }
                        let ty = target(program, local.ty);
                        let listed = lifted.values.iter().find(|(param, _)| param == name);
                        let given = listed.and_then(|(_, values)| variable(*values, None)).or_else(|| variable(*name, None));
                        let values = match given {
                            Some((_, Value::Array(values))) => values,
                            _ => by_type(program, members, ty).ok_or_else(|| {
                                let ty = program.types.show(ty, &|_| "its type".into());
                                Diag::new(*span, format!("this model does not say which values `{name}` can have\nlist them at the top level, as in `const {name}: {ty}[] = [...]`"))
                            })?,
                        };
                        let mut different: Vec<Value> = Vec::new();
                        for value in values {
                            if !fits(program, &value, ty) {
                                return err(*span, format!("not all values that the model lists for `{name}` have its type"));
                            }
                            if !is_small(&value) {
                                return err(*span, TOO_LARGE);
                            }
                            if !different.contains(&value) {
                                different.push(value);
                            }
                        }
                        if different.is_empty() {
                            return err(*span, format!("the model lists no values for `{name}`, so this action could never happen"));
                        }
                        action.params.push(Domain { name: *name, ty, values: different });
                    }
                    model.actions.push(action);
                }
                (false, false) => {
                    // It can want to change something in a way that no model can have.
                    Translator::new(program, sources, &model.facts, Set::default()).operator(function)?;
                    return err(*span, format!("`{name}` is neither an action, which changes the state, nor a property, which returns a `bool` and has no parameters"));
                }
            }
        }
        Ok(model)
    }

    pub fn start(&self) -> Vec<Value> {
        self.state.iter().map(|variable| variable.start.clone()).collect()
    }
}

/// All values of a type, if it has few.
fn by_type(program: &Program, members: &Members, ty: Ty) -> Option<Vec<Value>> {
    match *program.types.kind(ty) {
        T::Bool => Some(vec![Value::Bool(false), Value::Bool(true)]),
        T::Enum(id) => Some((0..members[id].len() as i128).map(Value::Int).collect()),
        T::Option(inner) => by_type(program, members, inner).map(|values| std::iter::once(Value::Null).chain(values).collect()),
        _ => None,
    }
}

/// Whether a value from a list, which can be one of a wider type, is one of this type.
fn fits(program: &Program, value: &Value, ty: Ty) -> bool {
    match (value, program.types.kind(ty)) {
        (Value::Null, T::Option(_)) => true,
        (value, T::Option(inner)) => fits(program, value, *inner),
        (Value::Int(n), T::Int { .. }) => {
            let (low, high) = program.types.int_range(ty);
            (low..=high).contains(n)
        }
        (Value::Int(_), T::Enum(_)) | (Value::Bool(_), T::Bool) => true,
        (Value::Array(items), T::Struct(amy_hir::types::ARRAY, args)) => items.iter().all(|item| fits(program, item, args[0])),
        (Value::Struct(values), T::Struct(..)) => {
            let fields = &program.shapes.fields[&ty];
            values.len() == fields.len() && values.iter().zip(fields.iter()).all(|(value, (_, ty))| fits(program, value, *ty))
        }
        _ => false,
    }
}
