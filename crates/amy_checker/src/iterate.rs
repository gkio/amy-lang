//! Loops over a generator, and chains such as `xs.values().map(f).filter(g)`.
//!
//! As in Go, the body of a loop over a generator becomes a function that the generator calls with each value. It returns whether
//! it wants more, so `break` is `return false` in there. A `return` and an error are stored first, and the loop goes on with
//! them once the generator is back, which only sees that nobody wants more.
//!
//! A chain is no value. It adds its steps to the body of the loop that asks for its items, or to one that `reduce`,
//! `find` or another of the `ENDS` makes. So nothing is stored between two steps, and the functions run in the same order
//! as in JavaScript: all steps for one item, then all for the next.

use super::closure::{FnType, Use};
use super::*;
use amy_hir::Intrinsic;
use amy_hir::types::BOOL;
use call::{written, Arg, Target};

/// The methods that add a step, and those that go through all items at once.
const STEPS: [&str; 3] = ["map", "filter", "take"];
const ENDS: [&str; 6] = ["reduce", "toArray", "forEach", "find", "some", "every"];

/// In the function that is the body of a loop over a generator: what `break`, `continue` and `return` do.
#[derive(Clone)]
pub(super) struct Jump {
    /// What the function around the loop returns.
    pub ret: Ty,
    /// The variable that says how the loop was left: `RETURNED`, `FAILED`, 0, or for `further`.
    left: Name,
    /// The variables for the value of a `return`, and for an error.
    value: Option<(Name, Ty)>,
    error: Option<Name>,
    returns: bool,
    /// Which loops around the function a `break` or `continue` is about: whether to go on, and how many loops further out. The
    /// variable is `FURTHER` for the first of them.
    further: Vec<(bool, usize, Span)>,
    /// The variables that say how many items the `take`s still let through.
    takes: Vec<Name>,
}

impl Jump {
    /// Whether anything asks how the loop was left.
    fn is_told(&self) -> bool {
        self.returns || self.error.is_some() || !self.further.is_empty()
    }
}

/// The parameter of the function that is the body of a loop over a generator.
pub(super) const ITEM: &str = "(item)";

const RETURNED: i128 = 1;
const FAILED: i128 = 2;
const FURTHER: i128 = 3;

/// What a loop does with its items.
#[derive(Clone)]
pub(super) struct Plan {
    steps: Vec<Step>,
    each: Each,
    takes: Vec<Name>,
    /// Whether calls in the body need no `try` of their own.
    marked: bool,
    /// If `try` is before what the loop goes through: how many places an error could come from until then.
    tried: Option<usize>,
    span: Span,
}

#[derive(Clone)]
enum Each {
    Body(Bind, Id<Expr>, Block),
    /// Hands them on: `yield*`.
    Yield,
    Reduce(Function, Name),
    Push(Name),
    Call(Function),
    /// Ends the loop at the first item for which the function returns this, and gives the variable the same value.
    Until(Function, bool, Name),
    /// Ends the loop at the first item that passes, and keeps that item, or its place in the array that is looped over.
    Find(Function, Name),
    Place(Function, Name),
}

#[derive(Clone)]
enum Step {
    Map(Function, Span),
    Filter(Function, Span),
    Take(Name, Span),
}

/// A function that a step calls: as it is written, or in a variable that holds it. Then the variable that counts its calls.
#[derive(Clone)]
struct Function {
    written: Id<Expr>,
    kept: Option<Name>,
    count: Option<Name>,
}

/// Where the items come from.
enum Root {
    Array(E),
    Generator(Target, List<TyExpr>, List<Expr>, Span),
}

impl<'a> Checker<'a> {
    /// The generator that `id` calls, if it does. Its receiver is checked then.
    fn root(&mut self, id: Id<Expr>) -> Res<Option<Root>> {
        let Expr { kind: ExprKind::Call(callee, args), span } = self.ast().exprs[id] else { return Ok(None) };
        let (callee, explicit) = match self.ast().exprs[callee].kind {
            ExprKind::Generic(inner, types) => (inner, types),
            _ => (callee, List::default()),
        };
        match self.ast().exprs[callee].kind {
            ExprKind::Ident(name) if self.local(name).is_none() => match self.lookup(name) {
                Some(Item::Func(decl)) if self.decls[decl].func.generator => {
                    self.look(callee);
                    Ok(Some(Root::Generator(Target { decl, targs: Vec::new(), receiver: None }, explicit, args, span)))
                }
                _ => Ok(None),
            },
            ExprKind::Member(base, name) if self.generators.contains(&name) && let Some(id) = self.struct_name(base) => {
                self.look(callee);
                let targs = self.fresh(self.structs[id].decl.tparams.len());
                let target = self.static_method(id, targs, name, self.ast().exprs[callee].span)?;
                Ok(self.decls[target.decl].func.generator.then_some(Root::Generator(target, explicit, args, span)))
            }
            ExprKind::Member(base, name) if self.generators.contains(&name) && self.group_named(base)?.is_none() => {
                let base = self.expr(base, None)?;
                let base = self.unfixed(base);
                let ty = base.ty;
                match self.find(ty, name, span)? {
                    Some((decl, _)) if self.decls[decl].func.generator => {
                        self.look(callee);
                        let at = self.ast().exprs[callee].span;
                        // The generator that arrays have does nothing but this loop.
                        if name.text() == "values" && matches!(self.types.kind(ty), T::Struct(ARRAY, _)) && args.ids().len() == 0 {
                            return Ok(Some(Root::Array(base)));
                        }
                        Ok(Some(Root::Generator(self.method(base, name, at)?, explicit, args, span)))
                    }
                    None if self.members_have(ty, name, span)? => err(span, format!("which `{name}` this is depends on what the value is; find that out with `switch` first")),
                    _ => Ok(None),
                }
            }
            _ => Ok(None),
        }
    }

    /// Whether `id` could be a call of a generator, or a chain that starts with one, as far as names tell.
    pub(super) fn may_be_lazy(&mut self, id: Id<Expr>) -> bool {
        let ExprKind::Call(callee, _) = self.ast().exprs[id].kind else { return false };
        let callee = if let ExprKind::Generic(inner, _) = self.ast().exprs[callee].kind { inner } else { callee };
        match self.ast().exprs[callee].kind {
            ExprKind::Ident(name) => self.local(name).is_none() && matches!(self.lookup(name), Some(Item::Func(decl)) if self.decls[decl].func.generator),
            ExprKind::Member(base, name) => self.generators.contains(&name) || STEPS.contains(&name.text()) && self.may_be_lazy(base),
            _ => false,
        }
    }

    /// `xs.values().reduce(...)` and the like. Nothing if `id` is a call of something else.
    pub(super) fn chain_end(&mut self, base: Id<Expr>, name: Name, args: List<Expr>, span: Span) -> Res<Option<E>> {
        let (is_end, is_step) = (ENDS.contains(&name.text()), STEPS.contains(&name.text()));
        if !(is_end || is_step) || !self.may_be_lazy(base) {
            return Ok(None);
        }
        let mut code = Vec::new();
        let Some((root, steps, takes)) = self.chain(base, &mut code)? else { return Ok(None) };
        if is_step {
            return err(span, UNUSED);
        }
        let args: Vec<_> = args.ids().collect();
        let wanted = match name.text() { "reduce" => 2, "toArray" => 0, _ => 1 };
        if args.len() != wanted {
            return err(span, format!("`{name}` {}", super::takes(wanted, "argument", args.len())));
        }
        let (each, result) = match name.text() {
            "find" => return self.find_in_chain(root, steps, takes, args[0], code, span).map(Some),
            "some" | "every" => {
                let function = self.function_of_step(args[0], 2, &mut code)?;
                let ends = name.text() == "some";
                let result = self.name_it("result", node(K::Bool(!ends), BOOL, span), &mut code);
                (Each::Until(function, ends, result), Some((result, BOOL)))
            }
            "reduce" => {
                let function = self.function_of_step(args[0], 3, &mut code)?;
                let start = self.expr(args[1], None)?;
                let ty = start.ty;
                let result = self.name_it("result", start, &mut code);
                (Each::Reduce(function, result), Some((result, ty)))
            }
            "toArray" => {
                let item = self.types.var(false);
                let ty = self.types.add(T::Struct(ARRAY, vec![item]));
                let empty = node(K::Intrinsic(Intrinsic::Zero, ty, Vec::new()), ty, span);
                let result = self.name_it("result", empty, &mut code);
                (Each::Push(result), Some((result, ty)))
            }
            _ => (Each::Call(self.function_of_step(args[0], 2, &mut code)?), None),
        };
        let code = self.go_through(root, Plan { steps, each, takes, marked: false, tried: None, span }, code)?;
        Ok(Some(match result {
            Some((name, ty)) => {
                let result = self.variable(name, span);
                node(K::Seq(code, result.into()), ty, span)
            }
            None => node(K::Seq(code, node(K::Void, VOID, span).into()), VOID, span),
        }))
    }

    /// `find` at the end of a chain. If the items are those of an array, it lends one of them, as `find` of the array does.
    fn find_in_chain(&mut self, root: Root, steps: Vec<Step>, takes: Vec<Name>, test: Id<Expr>, mut code: Vec<E>, span: Span) -> Res<E> {
        let function = self.function_of_step(test, 2, &mut code)?;
        let plan = |each| Plan { steps: steps.clone(), each, takes, marked: false, tried: None, span };
        let array = match root {
            Root::Array(array) if !steps.iter().any(|step| matches!(step, Step::Map(..))) => array,
            root => {
                let item = self.types.var(false);
                let ty = self.types.option(item);
                let none = node(K::Intrinsic(Intrinsic::Zero, ty, Vec::new()), ty, span);
                let result = self.name_it("result", none, &mut code);
                let code = self.go_through(root, plan(Each::Find(function, result)), code)?;
                let result = self.variable(result, span);
                return Ok(node(K::Seq(code, result.into()), ty, span));
            }
        };
        let place = self.name_it("place", node(K::Int(-1), I64, span), &mut code);
        let view = self.through_array(array, &plan(Each::Place(function, place)), &mut code)?;
        let place = self.variable(place, span);
        let view = self.place_of(view, span);
        let T::Struct(ARRAY, args) = self.types.kind(view.ty).clone() else { unreachable!("only arrays are such a root") };
        let item = node(K::Index(view.into(), place.clone().into()), args[0], span);
        let item = self.pass(item, Mode::Borrow)?;
        let ty = self.types.option(item.ty);
        let missing = node(K::Bin(BinOp::Lt, place.into(), node(K::Int(0), I64, span).into()), BOOL, span);
        let found = node(K::If(missing.into(), node(K::Null, ty, span).into(), node(K::Choice(0, item.into()), ty, span).into()), ty, span);
        Ok(node(K::Seq(code, found.into()), ty, span))
    }

    /// Where the items of a chain come from, and its steps. What a step needs before the loop goes into `code`.
    #[allow(clippy::type_complexity)]
    fn chain(&mut self, id: Id<Expr>, code: &mut Vec<E>) -> Res<Option<(Root, Vec<Step>, Vec<Name>)>> {
        if let Some(root) = self.root(id)? {
            return Ok(Some((root, Vec::new(), Vec::new())));
        }
        let Expr { kind: ExprKind::Call(callee, args), span } = self.ast().exprs[id] else { return Ok(None) };
        let ExprKind::Member(base, name) = self.ast().exprs[callee].kind else { return Ok(None) };
        if !STEPS.contains(&name.text()) {
            return Ok(None);
        }
        let Some((root, mut steps, mut takes)) = self.chain(base, code)? else { return Ok(None) };
        let args: Vec<_> = args.ids().collect();
        let [arg] = args[..] else { return err(span, format!("`{name}` {}", super::takes(1, "argument", args.len()))) };
        steps.push(match name.text() {
            "map" => Step::Map(self.function_of_step(arg, 2, code)?, span),
            "filter" => Step::Filter(self.function_of_step(arg, 2, code)?, span),
            _ => {
                let count = self.value(arg, I64)?;
                let name = self.name_it("left to take", count, code);
                takes.push(name);
                Step::Take(name, span)
            }
        });
        Ok(Some((root, steps, takes)))
    }

    /// Evaluates what a step is given before the loop starts, unless it is written there. `params` is with the number of the item.
    fn function_of_step(&mut self, id: Id<Expr>, params: usize, code: &mut Vec<E>) -> Res<Function> {
        let span = self.ast().exprs[id].span;
        let (mut kept, mut counts) = (None, true);
        if self.is_function(id) {
            counts = !matches!(self.ast().exprs[id].kind, ExprKind::Arrow(arrow) if self.ast().arrows[arrow].params.len() < params);
        } else {
            let value = self.expr(id, None)?;
            if !(value.is_place() && matches!(self.ast().exprs[id].kind, ExprKind::Ident(_))) {
                let value = if value.is_place() { self.pass(value, Mode::Borrow)? } else { value };
                kept = Some(self.name_it("function", value, code));
            }
        }
        let zero = node(K::Int(0), I64, span);
        let count = if counts { Some(self.name_it("count", zero, code)) } else { None };
        Ok(Function { written: id, kept, count })
    }

    /// Declares a variable that code in the body of a loop can use too, although that may be a function of its own.
    fn name_it(&mut self, what: &str, value: E, code: &mut Vec<E>) -> Name {
        let name = Name::unique(format!("({what} {})", self.f.locals.len()));
        let (ty, span) = (value.ty, value.span);
        let binding = if self.types.is_borrow(ty) { Binding::Fixed } else { Binding::Let };
        let l = self.declare(name, ty, binding, span);
        code.push(node(K::Let(l, Some(value.into())), VOID, span));
        name
    }

    fn variable(&mut self, name: Name, span: Span) -> E {
        let l = self.local(name).expect("declared around this");
        self.place_of(l, span)
    }

    /// Gives a variable of `name_it` another value.
    fn set(&mut self, name: Name, value: E, span: Span) -> Res<E> {
        let mut place = self.variable(name, span);
        self.require_mutable(&mut place, false)?;
        let value = self.coerce(value, place.ty)?;
        Ok(node(K::Assign(place.into(), value.into()), VOID, span))
    }

    fn add(&mut self, op: BinOp, name: Name, span: Span) -> Res<E> {
        let mut place = self.variable(name, span);
        self.require_mutable(&mut place, false)?;
        Ok(node(K::OpAssign(op, place.into(), node(K::Int(1), I64, span).into()), VOID, span))
    }

    /// Whether every `take` still lets something through.
    fn wants_more(&mut self, takes: &[Name], span: Span) -> E {
        takes.iter().fold(node(K::Bool(true), BOOL, span), |all, name| {
            let left = node(K::Bin(BinOp::Gt, self.variable(*name, span).into(), node(K::Int(0), I64, span).into()), BOOL, span);
            if let K::Bool(true) = all.k { left } else { node(K::If(all.into(), left.into(), node(K::Bool(false), BOOL, span).into()), BOOL, span) }
        })
    }

    /// `for (const x of iter)` where that is a chain or a call of a generator. Nothing if it is something else.
    pub(super) fn for_each(&mut self, bind: Bind, name: Id<Expr>, iter: Id<Expr>, body: Block, span: Span) -> Res<Option<E>> {
        let (tried, inner) = if let ExprKind::Try(inner, None) = self.ast().exprs[iter].kind { (true, inner) } else { (false, iter) };
        let yields = matches!(self.ast().exprs[name].kind, ExprKind::Ident(name) if name.text() == GIVE);
        if !yields && !self.may_be_lazy(inner) {
            return Ok(None);
        }
        let mut code = Vec::new();
        let (marked, failing) = (self.f.marked, self.f.failing);
        self.f.marked |= tried;
        let chain = self.chain(inner, &mut code);
        self.f.marked = marked;
        let (root, steps, takes) = match chain? {
            Some(chain) => chain,
            None if yields => {
                let array = self.expr(iter, None)?;
                let array = self.unfixed(array);
                if !matches!(self.types.kind(array.ty), T::Struct(ARRAY, _)) {
                    return err(array.span, format!("`yield*` hands on the values of a generator or an array, and this is {}", self.show(array.ty)));
                }
                (Root::Array(array), Vec::new(), Vec::new())
            }
            None => return Ok(None),
        };
        if bind == Bind::Mut {
            return err(span, "a generator and a chain only lend their values; loop over the array itself to change what is in it");
        }
        let each = if yields { Each::Yield } else { Each::Body(bind, name, body) };
        let code = self.go_through(root, Plan { steps, each, takes, marked, tried: tried.then_some(failing), span }, code)?;
        Ok(Some(node(K::Block(code), VOID, span)))
    }

    /// The loop itself, after `code`, which is what its steps need.
    fn go_through(&mut self, root: Root, plan: Plan, mut code: Vec<E>) -> Res<Vec<E>> {
        match root {
            Root::Array(array) => {
                self.through_array(array, &plan, &mut code)?;
            }
            Root::Generator(target, explicit, args, at) => {
                let run = self.through_generator(target, explicit, args, at, plan, &mut code)?;
                code.push(run);
            }
        }
        Ok(code)
    }

    /// Has the arguments of a call evaluated before `code`, if that does anything that could be noticed.
    fn put_first(&mut self, args: &mut [E], code: &mut Vec<E>) {
        fn quiet(e: &E) -> bool {
            match &e.k {
                K::Int(_) | K::Float(_) | K::Bool(_) | K::Str(_) | K::Null | K::Void | K::Local(_) | K::Closure(..) | K::Intrinsic(Intrinsic::Zero, ..) => true,
                K::Field(e, _) | K::Borrow(e, _) | K::Let(_, Some(e)) => quiet(e),
                _ => false,
            }
        }
        if code.iter().all(quiet) {
            return;
        }
        let mut first = Vec::new();
        for arg in args.iter_mut().filter(|arg| !quiet(arg)) {
            let value = match &mut arg.k {
                K::Borrow(value, _) if !value.is_place() => value,
                _ => arg,
            };
            let made = std::mem::replace(value, node(K::Void, VOID, value.span));
            let binding = if self.types.is_borrow(made.ty) { Binding::Fixed } else { Binding::Let };
            *value = self.keep(made, binding, &mut first);
        }
        code.splice(0..0, first);
    }

    fn require_failure(&mut self, plan: &Plan) -> Res<()> {
        if plan.tried == Some(self.f.failing) && self.targs.is_empty() {
            self.mistake(plan.span, "only the body of this loop can fail, and not what it goes through; remove the `try` before that")?;
        }
        Ok(())
    }

    /// Adds the loop to `code`, and returns the variable that borrows the array.
    fn through_array(&mut self, mut array: E, plan: &Plan, code: &mut Vec<E>) -> Res<L> {
        let span = plan.span;
        self.require_failure(plan)?;
        self.forget_changed(span);
        let before = self.f.known.clone();
        let T::Struct(ARRAY, args) = self.types.kind(array.ty).clone() else { unreachable!("only arrays are such a root") };
        if !array.is_place() {
            self.put_first(std::slice::from_mut(&mut array), code);
        }
        if !array.is_place() {
            array = self.keep(array, Binding::Let, code);
        }
        let view = self.borrow(array, false);
        let K::Local(view) = self.keep(view, Binding::Fixed, code).k else { unreachable!() };
        let K::Local(at) = self.keep(node(K::Int(0), I64, span), Binding::Let, code).k else { unreachable!() };
        let counter = || Box::new(node(K::Local(at), I64, span));
        let length = node(K::Field(self.place_of(view, span).into(), 1), I64, span);
        let test = node(K::Bin(BinOp::Lt, counter(), length.into()), BOOL, span);
        let test = if plan.takes.is_empty() {
            test
        } else {
            node(K::If(test.into(), self.wants_more(&plan.takes, span).into(), node(K::Bool(false), BOOL, span).into()), BOOL, span)
        };
        let step = node(K::OpAssign(BinOp::Add, counter(), node(K::Int(1), I64, span).into()), VOID, span);
        self.f.loops.push(Some(false));
        let item = node(K::Index(self.place_of(view, span).into(), counter()), args[0], span);
        let round = self.scoped(|c| c.round(plan, item))?;
        self.f.loops.pop();
        self.f.known = before;
        code.push(node(K::Loop { cond: test.into(), step: step.into(), body: round.into() }, VOID, span));
        Ok(view)
    }

    fn through_generator(&mut self, target: Target, explicit: List<TyExpr>, args: List<Expr>, at: Span, plan: Plan, first: &mut Vec<E>) -> Res<E> {
        let (span, takes) = (plan.span, plan.takes.clone());
        let plan = Rc::new(plan);
        let mut args = written(args);
        let passes_on = matches!(plan.each, Each::Yield) && plan.steps.is_empty();
        args.push(Arg::Body(plan.clone()));
        let marked = self.f.marked;
        self.f.marked |= plan.tried.is_some();
        self.jumped = None;
        let call = self.apply(target, explicit, args, None, at);
        self.f.marked = marked;
        let mut call = call?;
        if let K::Call(_, args) = &mut call.k {
            self.put_first(args, first);
        }
        self.require_failure(&plan)?;
        if passes_on {
            let stop = node(K::Un(UnOp::Not, call.into()), BOOL, span);
            let leave = self.leave_function(Some(node(K::Bool(false), BOOL, span)), usize::MAX, span)?;
            return Ok(node(K::If(stop.into(), leave.into(), node(K::Void, VOID, span).into()), VOID, span));
        }
        let jump = self.jumped.take();
        let mut code = Vec::new();
        let mut run = call;
        if !takes.is_empty() {
            let any = self.wants_more(&takes, span);
            run = node(K::If(any.into(), node(K::Block(vec![run]), VOID, span).into(), node(K::Void, VOID, span).into()), VOID, span);
        }
        let Some(jump) = jump.filter(Jump::is_told) else { return Ok(run) };
        // The body found these in the function around it, where they are declared before the loop.
        let left = self.local(jump.left).expect("declared by the body");
        code.push(node(K::Let(left, Some(node(K::Int(0), I64, span).into())), VOID, span));
        let mut value = None;
        if let Some((name, ty)) = jump.value {
            let l = self.local(name).expect("declared by the body");
            let held = self.f.locals[l].ty;
            let none = self.coerce(node(K::Null, NULL, span), held)?;
            code.push(node(K::Let(l, Some(none.into())), VOID, span));
            let place = node(K::Local(l), held, span);
            value = Some(if held == ty { place } else { node(K::Member(place.into(), 0), ty, span) });
        }
        let mut error = None;
        if let Some(name) = jump.error {
            let l = self.local(name).expect("declared by the body");
            let ty = self.f.locals[l].ty;
            let none = node(K::Intrinsic(Intrinsic::Zero, ty, Vec::new()), ty, span);
            code.push(node(K::Let(l, Some(none.into())), VOID, span));
            error = Some(node(K::Local(l), ty, span));
        }
        code.push(run);
        let mut leave_if = |how, leave: E| {
            let test = node(K::Bin(BinOp::Eq, node(K::Local(left), I64, span).into(), node(K::Int(how), I64, span).into()), BOOL, span);
            code.push(node(K::If(test.into(), leave.into(), node(K::Void, VOID, span).into()), VOID, span));
        };
        if jump.returns {
            leave_if(RETURNED, self.leave_function(value, usize::MAX, span)?);
        }
        if let Some(error) = error {
            let (l, leave) = self.leave(span)?;
            leave_if(FAILED, node(K::Block(vec![node(K::Let(l, Some(error.into())), VOID, span), leave]), NEVER, span));
        }
        for (way, (go_on, further, at)) in (FURTHER..).zip(jump.further) {
            leave_if(way, self.leave_loop(go_on, further, at)?);
        }
        Ok(node(K::Block(code), VOID, span))
    }

    /// The body of a loop as the function that a generator calls.
    pub(super) fn body_function(&mut self, plan: &Plan, wanted: FnType) -> Res<E> {
        if matches!(plan.each, Each::Yield) && plan.steps.is_empty() {
            // The same function, as one around it would be a new type in every round of a generator that calls itself.
            let give = self.variable(Name::new(GIVE), plan.span);
            // While a question about a generator that nothing uses is answered, there is no body.
            let T::Closure(id, _) = *self.types.kind(give.ty) else { return Ok(give) };
            let (given, expected) = (self.closures[id].signature.params[0].0, wanted.params[0].0);
            if !self.types.unify(given, expected) {
                return err(plan.span, format!("this yields {}, and not {}", self.show(expected), self.show(given)));
            }
            return Ok(give);
        }
        let ret = self.f.jump.as_ref().map_or(self.f.ret, |jump| jump.ret);
        let left = Name::unique(format!("(left {})", self.f.locals.len()));
        let jump = Jump { ret, left, value: None, error: None, returns: false, further: Vec::new(), takes: plan.takes.clone() };
        self.closure_of(plan.span, wanted, &mut |c, signature| {
            c.f.jump = Some(jump.clone());
            c.f.marked = plan.marked;
            let (ty, mode) = signature.params[0];
            let item = c.declare_passed(Name::new(ITEM), ty, mode, plan.span);
            let place = c.place_of(item, plan.span);
            let round = c.scoped(|c| c.round(plan, place))?;
            let mut code = vec![round];
            if code[0].ty != NEVER {
                code.push(c.next_round(plan.span)?);
            }
            Ok((vec![item], node(K::Block(code), NEVER, plan.span)))
        })
    }

    /// Goes on with the next item.
    fn next_round(&mut self, span: Span) -> Res<E> {
        if !self.f.loops.is_empty() {
            return Ok(node(K::Continue(0), NEVER, span));
        }
        self.jump(true, span)
    }

    /// Needs no other item.
    fn last_round(&mut self, span: Span) -> Res<E> {
        match self.f.loops.last_mut() {
            Some(left) => *left = Some(true),
            None => return self.jump(false, span),
        }
        Ok(node(K::Break(0), NEVER, span))
    }

    /// `break` or `continue` of a loop whose body is a function.
    pub(super) fn jump(&mut self, go_on: bool, span: Span) -> Res<E> {
        let takes = self.f.jump.as_ref().expect("this is the body of a loop").takes.clone();
        let more = if go_on { self.wants_more(&takes, span) } else { node(K::Bool(false), BOOL, span) };
        if self.f.groups.is_empty() {
            return Ok(node(K::Return(Some(more.into())), NEVER, span));
        }
        self.return_from_groups(Some(more), usize::MAX, span)
    }

    /// The same for a loop that is `further` out than that one, which gets to it once the generator is back.
    pub(super) fn jump_further(&mut self, go_on: bool, further: usize, span: Span) -> Res<E> {
        let Some(further) = further.checked_sub(1) else { return self.jump(go_on, span) };
        self.declare_left(span);
        let jump = self.f.jump.as_mut().expect("this is the body of a loop");
        let known = jump.further.iter().position(|(on, out, _)| (*on, *out) == (go_on, further));
        let way = known.unwrap_or(jump.further.len());
        if known.is_none() {
            jump.further.push((go_on, further, span));
        }
        let left = jump.left;
        let code = vec![self.set(left, node(K::Int(FURTHER + way as i128), I64, span), span)?, self.jump(false, span)?];
        Ok(node(K::Block(code), NEVER, span))
    }

    /// Leaves the function with `value`, after the groups of tasks that are not among the first `done`. In the body of a loop over a
    /// generator, that is the function around the loop.
    pub(super) fn leave_function(&mut self, value: Option<E>, done: usize, span: Span) -> Res<E> {
        let Some(jump) = self.f.jump.clone() else {
            if self.f.groups.is_empty() {
                return Ok(node(K::Return(value.map(Box::new)), NEVER, span));
            }
            return self.return_from_groups(value, done, span);
        };
        let mut code = Vec::new();
        self.declare_left(span);
        self.f.jump.as_mut().expect("it was there").returns = true;
        match value {
            Some(value) if value.ty == VOID || value.ty == NEVER => code.push(value),
            Some(value) => {
                let ty = self.types.resolve(jump.ret);
                if self.types.borrows(ty) {
                    return err(span, "the body of a loop over a generator cannot return a borrow; keep it in a variable and return it after the loop");
                }
                let held = if self.types.nullable(ty).is_some() { ty } else { self.types.option(ty) };
                let name = match jump.value {
                    Some((name, _)) => name,
                    None => {
                        let name = Name::unique(format!("(value of {})", jump.left));
                        self.outside(|c| c.declare(name, held, Binding::Let, span));
                        self.f.jump.as_mut().expect("it was there").value = Some((name, ty));
                        name
                    }
                };
                code.push(self.set(name, value, span)?);
            }
            None => {}
        }
        code.push(self.set(jump.left, node(K::Int(RETURNED), I64, span), span)?);
        code.push(self.jump(false, span)?);
        Ok(node(K::Block(code), NEVER, span))
    }

    /// Leaves the body of a loop over a generator with the error in `l`.
    pub(super) fn throw_after_loop(&mut self, l: L, span: Span) -> Res<E> {
        self.declare_left(span);
        let (left, ty) = (self.f.jump.as_ref().expect("this is such a body").left, self.f.locals[l].ty);
        let name = match self.f.jump.as_ref().and_then(|jump| jump.error) {
            Some(name) => name,
            None => {
                let name = Name::unique(format!("(error of {left})"));
                self.outside(|c| c.declare(name, ty, Binding::Let, span));
                self.f.jump.as_mut().expect("it was there").error = Some(name);
                name
            }
        };
        let code = vec![
            self.set(name, node(K::Local(l), ty, span), span)?,
            self.set(left, node(K::Int(FAILED), I64, span), span)?,
            node(K::Return(Some(node(K::Bool(false), BOOL, span).into())), NEVER, span),
        ];
        Ok(node(K::Block(code), NEVER, span))
    }

    /// Declares the variable that says how the loop was left, for the first way out of the body.
    fn declare_left(&mut self, span: Span) {
        let jump = self.f.jump.as_ref().expect("this is such a body");
        if !jump.is_told() {
            let left = jump.left;
            self.outside(|c| c.declare(left, I64, Binding::Let, span));
        }
    }

    /// What happens to one item.
    fn round(&mut self, plan: &Plan, mut item: E) -> Res<E> {
        let mut code = Vec::new();
        for step in &plan.steps {
            match step {
                Step::Map(function, span) => {
                    let ret = self.types.var(false);
                    item = self.call_step(function, Vec::new(), item, ret, *span, &mut code)?;
                    if self.types.head(item.ty) == VOID {
                        return err(*span, "this function returns nothing, so there is nothing to go on with");
                    }
                }
                Step::Filter(function, span) => {
                    item = self.lasting(item, &mut code);
                    let test = self.call_step(function, Vec::new(), item.clone(), BOOL, *span, &mut code)?;
                    let skip = self.next_round(*span)?;
                    let fails = node(K::Un(UnOp::Not, test.into()), BOOL, *span);
                    code.push(node(K::If(fails.into(), skip.into(), node(K::Void, VOID, *span).into()), VOID, *span));
                }
                Step::Take(left, span) => {
                    // What is not kept yet has to be known before the last one is counted.
                    item = self.lasting(item, &mut code);
                    code.push(self.add(BinOp::Sub, *left, *span)?);
                }
            }
        }
        let span = plan.span;
        match &plan.each {
            Each::Body(bind, name, body) => {
                let binding = self.binding(*bind, *name, item.ty, item, self.ast().exprs[*name].span)?;
                code.push(binding);
                code.push(self.block(*body, span)?);
            }
            Each::Yield => {
                let give = self.variable(Name::new(GIVE), span);
                let more = self.call_value(give, vec![Arg::Made(item)], span)?;
                let stop = node(K::Un(UnOp::Not, more.into()), BOOL, span);
                let leave = self.leave_function(Some(node(K::Bool(false), BOOL, span)), usize::MAX, span)?;
                code.push(node(K::If(stop.into(), leave.into(), node(K::Void, VOID, span).into()), VOID, span));
            }
            Each::Reduce(function, result) => {
                let so_far = self.variable(*result, span);
                let ty = so_far.ty;
                let next = self.call_step(function, vec![so_far], item, ty, span, &mut code)?;
                code.push(self.set(*result, next, span)?);
            }
            Each::Push(result) => {
                let array = self.variable(*result, span);
                code.push(self.within(0, Vec::new(), |c| c.call_method(array, "push", vec![item], span))?);
            }
            Each::Call(function) => {
                let ret = VOID;
                let call = self.call_step(function, Vec::new(), item, ret, span, &mut code)?;
                code.push(call);
            }
            Each::Until(function, ends, result) => {
                let test = self.call_step(function, Vec::new(), item, BOOL, span, &mut code)?;
                let test = if *ends { test } else { node(K::Un(UnOp::Not, test.into()), BOOL, span) };
                code.push(self.end_with(test, *result, node(K::Bool(*ends), BOOL, span), span)?);
            }
            Each::Find(function, result) | Each::Place(function, result) => {
                item = self.lasting(item, &mut code);
                let test = self.call_step(function, Vec::new(), item.clone(), BOOL, span, &mut code)?;
                let found = match (&plan.each, item.k) {
                    (Each::Place(..), K::Index(_, at)) => *at,
                    (_, k) => E { k, ..item },
                };
                code.push(self.end_with(test, *result, found, span)?);
            }
        }
        let ty = if code.last().is_some_and(|last| last.ty == NEVER) { NEVER } else { VOID };
        Ok(node(K::Block(code), ty, span))
    }

    /// If `test` holds, gives the variable `result` a value and ends the loop.
    fn end_with(&mut self, test: E, result: Name, value: E, span: Span) -> Res<E> {
        let ends = vec![self.set(result, value, span)?, self.last_round(span)?];
        Ok(node(K::If(test.into(), node(K::Block(ends), NEVER, span).into(), node(K::Void, VOID, span).into()), VOID, span))
    }

    /// The item as something that can be used more than once.
    fn lasting(&mut self, item: E, code: &mut Vec<E>) -> E {
        if item.is_place() { item } else { self.keep(item, Binding::Let, code) }
    }

    /// Calls the function of a step with an item and its number.
    fn call_step(&mut self, function: &Function, mut args: Vec<E>, item: E, ret: Ty, span: Span, code: &mut Vec<E>) -> Res<E> {
        args.push(item);
        args.push(match function.count {
            Some(count) => self.variable(count, span),
            None => node(K::Int(0), I64, span),
        });
        let params = args.iter().map(|arg| (arg.ty, Mode::Borrow)).collect();
        let wanted = FnType { params, ret, error: None, how: Use::Any };
        let callee = match function.kept {
            Some(name) => {
                let value = self.variable(name, span);
                self.fitting(value, function.written, wanted)?
            }
            None => self.function_argument(function.written, wanted)?,
        };
        let callee = if callee.is_place() { callee } else { self.keep(callee, Binding::Const, code) };
        let result = self.call_value(callee, args.into_iter().map(Arg::Made).collect(), span)?;
        let Some(count) = function.count else { return Ok(result) };
        // The number goes up after the call, whose result has to be kept until then.
        if result.ty == VOID || result.ty == NEVER {
            code.push(result);
            code.push(self.add(BinOp::Add, count, span)?);
            return Ok(node(K::Void, VOID, span));
        }
        let result = self.keep(result, Binding::Let, code);
        code.push(self.add(BinOp::Add, count, span)?);
        Ok(result)
    }
}

/// What to say of a method that a chain does not have.
pub(super) fn no_step(name: Name) -> String {
    format!("a chain has no `{name}`; it goes on with `map`, `filter` or `take`, and ends in a `for (const x of ...)` or with {HOW_TO_END}")
}

const HOW_TO_END: &str = "`toArray()`, `reduce(...)`, `find(...)`, `some(...)`, `every(...)` or `forEach(...)`";
pub(super) const UNUSED: &str = "a generator and a chain only run when something asks for their values; use a `for (const x of ...)`, or end it with `toArray()`, `reduce(...)`, `find(...)`, `some(...)`, `every(...)` or `forEach(...)`";
