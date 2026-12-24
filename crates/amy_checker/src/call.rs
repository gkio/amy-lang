//! Calls: finding the callee, solving its type arguments, passing its arguments.
use super::fail::CANNOT_FAIL;
use super::{node, Checker, Decl, Item, Owner};
use amy_ast::*;
use amy_ast::intern::Name;
use amy_common::pool::{Id, List};
use amy_common::source::{err, Res, Span};
use amy_hir::{Binding, Callee, Intrinsic, E, K};
use amy_hir::types::{Ty, BOOL, I64, STR, T, U8, VOID};

/// What a call expression turned out to name.
pub(super) struct Target {
    pub decl: usize,
    /// Type arguments known so far: those of the struct or `extend` the function belongs to.
    pub targs: Vec<Ty>,
    pub receiver: Option<E>,
}

/// An argument as written, or one the compiler supplies.
pub(super) enum Arg {
    Written(Id<Expr>),
    Made(E),
    /// The default of a parameter, in the module that declares it.
    Default(Id<Expr>),
}

impl Checker<'_> {
    pub(super) fn call(&mut self, callee: Id<Expr>, args: List<Expr>, hint: Option<Ty>, span: Span) -> Res<E> {
        let (callee, explicit) = match self.ast().exprs[callee].kind {
            ExprKind::Generic(inner, types) => (inner, types),
            _ => (callee, List::default()),
        };
        self.look(callee);
        let Expr { kind, span: at } = self.ast().exprs[callee];
        if let ExprKind::Ident(name) = kind
            && let Some(l) = self.local(name)
        {
            let function = self.known_place(l, None, at)?;
            return self.call_value(function, args, span);
        }
        let target = match kind {
            ExprKind::Ident(name) => match self.lookup(name) {
                Some(Item::Func(decl)) => {
                    if let [only] = args.ids().collect::<Vec<_>>()[..]
                        && let ExprKind::Template(parts) = self.ast().exprs[only].kind
                        && decl == self.core_function("print")
                    {
                        return self.print_template(parts, span);
                    }
                    Target { decl, targs: Vec::new(), receiver: None }
                }
                None if name.text().starts_with("__") => return self.intrinsic(name, explicit, args, hint, span),
                _ => return err(at, format!("`{name}` is not a function")),
            },
            ExprKind::Member(base, name) => match self.struct_name(base) {
                Some(id) => {
                    let targs = self.fresh(self.structs[id].decl.tparams.len());
                    self.static_method(id, targs, name, at)?
                }
                None => {
                    if let Some(l) = self.group_named(base)? {
                        let target = self.method(self.place_of(l, at), name, at)?;
                        let mut call = self.apply(target, explicit, written(args), hint, span)?;
                        self.group_called(l, &mut call, name)?;
                        return Ok(call);
                    }
                    let base = self.expr(base, None)?;
                    if self.holds_function(&base, name) {
                        let function = self.field(base, name, at)?;
                        return self.call_value(function, args, span);
                    }
                    self.method(base, name, at)?
                }
            },
            _ => {
                let function = self.expr(callee, None)?;
                return self.call_value(function, args, span);
            }
        };
        self.apply(target, explicit, written(args), hint, span)
    }

    /// Calls a method of `base` that the language itself relies on.
    pub(super) fn call_method(&mut self, base: E, name: &'static str, args: Vec<E>, span: Span) -> Res<E> {
        let target = self.method(base, Name::new(name), span)?;
        self.apply(target, List::default(), args.into_iter().map(Arg::Made).collect(), None, span)
    }

    pub(super) fn call_static(&mut self, id: usize, targs: Vec<Ty>, name: &'static str, args: Vec<E>, span: Span) -> Res<E> {
        let target = self.static_method(id, targs, Name::new(name), span)?;
        self.apply(target, List::default(), args.into_iter().map(Arg::Made).collect(), None, span)
    }

    /// Calls a function of the core library.
    pub(super) fn call_core(&mut self, name: &'static str, args: Vec<E>, span: Span) -> Res<E> {
        let target = Target { decl: self.core_function(name), targs: Vec::new(), receiver: None };
        self.apply(target, List::default(), args.into_iter().map(Arg::Made).collect(), None, span)
    }

    /// Prints a template without making a text of it first.
    fn print_template(&mut self, parts: List<Expr>, span: Span) -> Res<E> {
        let parts = parts.ids().map(|part| self.expr(part, None)).collect::<Res<Vec<_>>>()?;
        let mut code = Vec::new();
        // The library writes these itself. That can neither fail nor print anything else, so once all have their values,
        // they can go right behind the lines before.
        if parts.iter().all(|part| matches!(self.types.kind(part.ty), T::Bool | T::Int { .. } | T::Float(_)) || part.ty == STR || self.types.is_int_var(part.ty)) {
            let mut writes = Vec::new();
            for part in parts {
                let part = if let K::Str(_) = part.k { part } else { self.keep(part, Binding::Const, &mut code) };
                writes.push(self.call_core("printPart", vec![part], span)?);
            }
            code.extend(writes);
            code.push(self.call_core("endLine", Vec::new(), span)?);
            return Ok(node(K::Seq(code, node(K::Void, VOID, span).into()), VOID, span));
        }
        let line = self.call_core("takeLine", Vec::new(), span)?;
        let line = self.keep(line, Binding::Let, &mut code);
        let line = node(K::Seq(code, line.into()), STR, span);
        let line = parts.into_iter().try_fold(line, |line, part| self.concat(line, part, span))?;
        let K::Seq(mut code, line) = line.k else { unreachable!("it started as one") };
        let printed = self.call_core("printLine", vec![*line], span)?;
        code.push(printed);
        Ok(node(K::Seq(code, node(K::Void, VOID, span).into()), VOID, span))
    }

    fn intrinsic(&mut self, name: Name, targs: List<TyExpr>, args: List<Expr>, hint: Option<Ty>, span: Span) -> Res<E> {
        use Intrinsic::*;
        if name.text() == "__parts" && self.modules[self.module].standard {
            return self.parts(span);
        }
        let (kind, wants_type, wants) = match name.text() {
            "__size" => (Size, true, 0),
            "__needsDrop" => (NeedsDrop, true, 0),
            "__zero" => (Zero, false, 0),
            "__read" => (Read, false, 1),
            "__write" => (Write, false, 2),
            "__drop" => (Drop, false, 1),
            "__address" => (Address, false, 1),
            "__view" | "__text" => (Address, false, 2),
            "__noInline" => (NoInline, false, 0),
            "__threaded" => (Threaded, false, 0),
            "__code" => (Code, false, 1),
            "__codeHere" => (CodeHere, false, 1),
            _ => return err(span, format!("`{name}` is not a function")),
        };
        if !matches!(kind, Size | NeedsDrop | NoInline | Threaded) && !self.in_unsafe() {
            return err(span, format!("`{name}` is unchecked; call it inside `unsafe {{ }}`"));
        }
        if let ("__view" | "__text", [items, length]) = (name.text(), &args.ids().collect::<Vec<_>>()[..]) {
            let (items, length) = (self.expr(*items, None)?, self.value(*length, I64)?);
            let T::Ptr(item) = *self.types.kind(items.ty) else {
                return err(items.span, format!("expected a pointer, found {}", self.show(items.ty)));
            };
            let ty = if name.text() == "__text" { STR } else { self.types.array(item) };
            let view = node(K::View(items.into(), length.into()), self.types.add(T::Ref(ty)), span);
            return Ok(node(K::Deref(view.into()), ty, span));
        }
        if let (Size, None, [place]) = (kind, targs.ids().next(), &args.ids().collect::<Vec<_>>()[..]) {
            // The type of a function has no name.
            let ty = self.expr(*place, None)?.ty;
            return Ok(node(K::Intrinsic(Size, ty, Vec::new()), I64, span));
        }
        if targs.ids().len() != wants_type as usize || args.ids().len() != wants {
            return err(span, format!("`{name}` takes {} type arguments and {wants} arguments", wants_type as usize));
        }
        if let Some(ty) = targs.ids().next() {
            let ty = self.ty(self.ast().types[ty])?;
            return Ok(node(K::Intrinsic(kind, ty, Vec::new()), if kind == Size { I64 } else { BOOL }, span));
        }
        if let NoInline | Zero = kind {
            let ty = if kind == Zero { hint.unwrap_or(VOID) } else { VOID };
            return Ok(node(K::Intrinsic(kind, ty, Vec::new()), ty, span));
        }
        if kind == Threaded {
            return Ok(node(K::Intrinsic(Threaded, BOOL, Vec::new()), BOOL, span));
        }
        if kind == Threaded {
            return Ok(node(K::Intrinsic(Threaded, BOOL, Vec::new()), BOOL, span));
        }
        let mut args = args.ids();
        if let Code | CodeHere = kind {
            let call = self.expr(args.next().unwrap(), None)?;
            if !matches!(call.k, K::Call(Callee::Pending { .. }, _)) {
                return err(call.span, format!("`{name}` needs a call of a function that cannot fail"));
            }
            let ty = self.types.add(T::Ptr(U8));
            return Ok(node(K::Intrinsic(kind, ty, vec![call]), ty, span));
        }
        let place = self.expr(args.next().unwrap(), None)?;
        if !place.is_place() {
            return err(place.span, format!("`{name}` needs a place in memory"));
        }
        let held = place.ty;
        let mut checked = vec![place];
        if let Some(value) = args.next() {
            checked.push(self.value(value, held)?);
        }
        let ty = match kind {
            Read => held,
            Address => self.types.add(T::Ptr(held)),
            _ => VOID,
        };
        Ok(node(K::Intrinsic(kind, held, checked), ty, span))
    }

    /// `new Point(1, 2)` calls the static method `new` of `Point`.
    pub(super) fn construct(&mut self, id: Id<Expr>, hint: Option<Ty>) -> Res<E> {
        if self.makes_group(id) {
            return err(self.ast().exprs[id].span, "a group needs a block to end with; give it a name there: `const group = new Group()`");
        }
        let Expr { kind: ExprKind::New(ty, args), span } = self.ast().exprs[id] else { unreachable!("only called for `new`") };
        let named = self.ast().types[ty];
        let ty = match (named.kind, hint.map(|t| (t, self.types.kind(t)))) {
            // `new Map()` where a `Map<string, i64>` is wanted.
            (TyKind::Name(name, args), Some((wanted, T::Struct(id, _))))
                if args.ids().next().is_none() && self.lookup(name) == Some(Item::Struct(*id)) =>
            {
                self.look_at_type(named);
                wanted
            }
            _ => self.ty(named)?,
        };
        let T::Struct(id, targs) = self.types.kind(ty).clone() else {
            return err(span, format!("`new` needs a struct, not {}", self.show(ty)));
        };
        let target = self.static_method(id, targs, Name::new("new"), span)?;
        self.apply(target, List::default(), written(args), None, span)
    }

    fn static_method(&self, id: usize, targs: Vec<Ty>, name: Name, at: Span) -> Res<Target> {
        let owner = self.structs[id].decl.name;
        match self.find_method(self.structs[id].methods.clone(), name) {
            Some(decl) if self.is_static(decl) => {
                self.require_visible(name, self.decls[decl].module, at)?;
                Ok(Target { decl, targs, receiver: None })
            }
            Some(_) => err(at, format!("`{name}` needs a {owner} value to act on")),
            None => err(at, format!("{owner} has no static method `{name}`")),
        }
    }

    pub(super) fn method(&mut self, mut base: E, name: Name, at: Span) -> Res<Target> {
        // As in TypeScript, an enum has the methods of a number, and prints as one. `inspect` shows the name instead.
        if matches!(self.types.kind(base.ty), T::Enum(_)) && !name.text().starts_with("_show") {
            base = node(K::Cast(base.into()), I64, at);
        }
        // Otherwise the first `extend` of any integer type would decide what a literal is.
        if self.types.is_int_var(base.ty) {
            self.types.unify(base.ty, I64);
        }
        let mut found = None;
        if let T::Struct(id, targs) = self.types.kind(base.ty).clone() {
            found = self.find_method(self.structs[id].methods.clone(), name).map(|decl| (decl, targs));
        }
        // A private method does not hide one with the same name that can be called here.
        let private = found.take_if(|(decl, _)| self.require_visible(name, self.decls[*decl].module, at).is_err());
        for i in 0..self.extends.len() {
            if found.is_some() {
                break;
            }
            let (extend, module) = (self.extends[i].decl, self.extends[i].module);
            let Some(decl) = self.find_method(self.extends[i].methods.clone(), name) else { continue };
            let before = self.types.snapshot();
            let targs = self.fresh(extend.tparams.len());
            let env = extend.tparams.iter().copied().zip(targs.iter().copied()).collect();
            let target = self.within(module, env, |c| c.ty(extend.target))?;
            if self.types.unify(target, base.ty) {
                found = Some((decl, targs));
            } else {
                self.types.rollback(before);
            }
        }
        match found.or(private) {
            Some((decl, _)) if self.is_static(decl) => err(at, format!("`{name}` is static; call it on the type")),
            Some(_) if name.text() == "drop" => err(at, "`drop` runs by itself when the value's owner goes away"),
            Some((decl, targs)) => {
                self.require_visible(name, self.decls[decl].module, at)?;
                // Where a function can do this, the call says `mut`, and nothing that was known holds any more.
                let this = &self.decls[decl].func.params[0];
                if this.mode == Mode::Mut && this.replaced && self.types.is_union(self.present(base.ty)) {
                    let ty = self.show(base.ty);
                    return err(at, format!("`{name}` replaces `this`, which no method of `{ty}` can; use a function with a `mut` parameter"));
                }
                Ok(Target { decl, targs, receiver: Some(base) })
            }
            None => match base.k {
                // The union has it, and not the member that this is known to be.
                K::Member(whole, _) if self.types.is_union(whole.ty) => self.method(*whole, name, at),
                _ => {
                    self.require_one(&base)?;
                    err(at, format!("{} has no method `{name}`", self.show(base.ty)))
                }
            },
        }
    }

    pub(super) fn find_method(&self, mut methods: std::ops::Range<usize>, name: Name) -> Option<usize> {
        methods.find(|m| self.decls[*m].func.name == name)
    }

    pub(super) fn is_static(&self, decl: usize) -> bool {
        self.decls[decl].func.params.first().is_none_or(|p| p.ty.is_some())
    }

    fn fresh(&mut self, n: usize) -> Vec<Ty> {
        (0..n).map(|_| self.types.var(false)).collect()
    }

    /// The struct named by `id`, as in `Point.origin()`, unless a local hides it.
    pub(super) fn struct_name(&mut self, id: Id<Expr>) -> Option<usize> {
        match self.ast().exprs[id].kind {
            ExprKind::Ident(name) if self.local(name).is_none() => match self.lookup(name) {
                Some(Item::Struct(id)) => Some(id),
                _ => None,
            },
            _ => None,
        }
    }

    /// The enum named by `id`, as in `Color.Red`, unless a local hides it.
    pub(super) fn enum_name(&mut self, id: Id<Expr>) -> Option<usize> {
        match self.ast().exprs[id].kind {
            ExprKind::Ident(name) if self.local(name).is_none() => match self.lookup(name) {
                Some(Item::Enum(id)) => Some(id),
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) fn apply(&mut self, target: Target, explicit: List<TyExpr>, mut args: Vec<Arg>, hint: Option<Ty>, span: Span) -> Res<E> {
        let Target { decl: id, mut targs, receiver } = target;
        let Decl { func, module, .. } = self.decls[id];
        let ast = &self.modules[module].module.ast;
        // The mathematics of the standard library cannot do any harm.
        let checked_by_hand = |c: &Self| c.extern_ids.get(&id).is_some_and(|at| c.externs[*at].pure);
        if func.body.is_none() && !self.in_unsafe() && !checked_by_hand(self) {
            return err(span, format!("`{}` is an extern function; call it inside `unsafe {{ }}`", func.name));
        }
        let explicit = explicit.ids().map(|t| self.ty(self.ast().types[t])).collect::<Res<Vec<_>>>()?;
        match (explicit.len(), func.tparams.len()) {
            (0, n) => targs.extend(self.fresh(n)),
            (given, n) if given == n => targs.extend(explicit),
            (given, n) => return err(span, format!("`{}` takes {n} type arguments, but {given} were given", func.name)),
        }
        // The types of functions are filled in once the other arguments are known.
        let hidden = targs.len();
        targs.resize(hidden + func.params.iter().filter(|p| p.takes_function()).count(), VOID);
        let signature = self.signature(id, &targs)?;
        if let (Some(ret), Some(hint)) = (signature.ret, hint) {
            // The context may settle type arguments that no parameter mentions.
            let before = self.types.snapshot();
            let ret = if let T::Ref(inner) = *self.types.kind(ret) { inner } else { ret };
            let part = if self.types.nullable(ret).is_some() { hint } else { self.types.payload(hint) };
            // A plain `T` where `U | null` is wanted could be either `U` or all of it, and a member where a union is.
            let unclear = (part != hint || self.types.is_union(part)) && matches!(self.types.kind(ret), T::Var(_));
            if unclear || !self.types.unify(ret, part) {
                self.types.rollback(before);
            }
        }
        let mut params = func.params.iter().zip(signature.types.iter().copied());
        let mut checked = Vec::new();
        if let Some(receiver) = receiver {
            let (this, _) = params.next().unwrap();
            checked.push(self.pass_to(this, receiver)?);
        }
        self.place_block(func, checked.len(), &mut args)?;
        // The places of calls come last, and the compiler fills them in.
        let is_place = |p: &Param| p.default.is_some_and(|value| matches!(ast.exprs[value].kind, ExprKind::Ident(_)));
        let (most, given) = (params.clone().filter(|(p, _)| !is_place(p)).count(), args.len());
        let defaults = func.params.iter().filter_map(|p| p.default);
        let least = params.len() - defaults.clone().count();
        if given < least || given > most && !func.variadic {
            let want = if func.variadic { format!("at least {least}") } else if least == most { most.to_string() } else { format!("{least} to {most}") };
            return err(span, format!("`{}` takes {want} arguments, but {given} were given", func.name));
        }
        let rest = args.split_off(given.min(most));
        let args = args.into_iter().chain(defaults.skip(given.min(most) - least).map(Arg::Default));
        let mut functions = Vec::new();
        for (arg, (param, ty)) in args.zip(params) {
            if functions.len() < signature.functions.len() && func.params[checked.len()].takes_function() {
                functions.push((checked.len(), arg));
                checked.push(node(K::Void, VOID, span));
                continue;
            }
            checked.push(match arg {
                Arg::Written(arg) => self.argument(arg, Ok(param), ty)?,
                Arg::Made(arg) => {
                    let arg = self.coerce(arg, ty)?;
                    self.pass_to(param, arg)?
                }
                Arg::Default(_) if is_place(param) => {
                    let place = Name::unique(self.sources.place(span));
                    self.pass_to(param, node(K::Str(place), STR, span))?
                }
                // It sees none of the variables here, which only a function could ask for.
                Arg::Default(value) if matches!(ast.exprs[value].kind, ExprKind::Arrow(_)) => {
                    self.apart(self.decls[id].module, |c| c.value(value, ty))?
                }
                Arg::Default(value) => {
                    let value = self.within(self.decls[id].module, Vec::new(), |c| c.value(value, ty))?;
                    self.pass_to(param, value)?
                }
            });
        }
        for (i, ((at, arg), wanted)) in functions.into_iter().zip(signature.functions.iter().cloned()).enumerate() {
            let function = match arg {
                Arg::Written(arg) => self.function_argument(arg, wanted)?,
                Arg::Default(arrow) => self.apart(self.decls[id].module, |c| c.function_argument(arrow, wanted))?,
                Arg::Made(_) => return err(span, format!("`{}` takes a function, so it can only be called; call it in a new function: `x => ...`", func.name)),
            };
            targs[hidden + i] = function.ty;
            checked[at] = self.pass(function, Mode::Borrow)?;
        }
        for arg in rest {
            let Arg::Written(arg) = arg else { unreachable!("the compiler makes no such calls") };
            checked.push(self.extra_argument(arg)?);
        }
        let ret = match signature.ret {
            Some(ret) => self.without_borrowed_number(ret),
            None => self.inferred_return(id, &targs, span)?,
        };
        let fails = self.can_fail(id, &targs);
        let callee = match func.body {
            None => Callee::Extern(self.extern_ids[&id]),
            Some(_) => Callee::Pending { decl: id, targs },
        };
        let mut call = node(K::Call(callee, checked), ret, span);
        // Reported where it is declared. Only methods run without being called, so functions may have these names.
        let reported = !matches!(self.decls[id].owner, Owner::None) && CANNOT_FAIL.contains(&func.name.text());
        if fails && !reported {
            call = self.check_call(call, func.name)?;
        }
        // A returned borrow stands for the place it borrows.
        Ok(match *self.types.kind(ret) {
            T::Ref(inner) => node(K::Deref(call.into()), inner, span),
            _ => call,
        })
    }

    /// Moves a block that was written after the call to where the function wants it: `row({ gap: 4 }) { ... }` is
    /// `row(() => { ... }, { gap: 4 })`. `before` says how many arguments are there already.
    fn place_block(&self, func: &Func, before: usize, args: &mut Vec<Arg>) -> Res<()> {
        let Some(Arg::Written(last)) = args.last() else { return Ok(()) };
        let Expr { kind: ExprKind::Arrow(arrow), span } = self.ast().exprs[*last] else { return Ok(()) };
        if !self.ast().arrows[arrow].follows {
            return Ok(());
        }
        let takes = |p: &Param| matches!(p.ty, Some(TyExpr { kind: TyKind::Fn(..), .. }));
        match func.params[before..].iter().position(takes) {
            Some(at) if at < args.len() => {
                let block = args.pop().expect("it was the last");
                args.insert(at, block);
                Ok(())
            }
            Some(at) => err(span, format!("`{}` needs {at} argument{} before this block", func.name, if at == 1 { "" } else { "s" })),
            None => err(span, format!("`{}` takes no function, so no block can follow it", func.name)),
        }
    }

    /// Checks a written argument for a parameter. For a function that is a value, all that is known of that is its mode.
    pub(super) fn argument(&mut self, id: Id<Expr>, param: Result<&Param, Mode>, want: Ty) -> Res<E> {
        let (id, marked) = match self.ast().exprs[id].kind {
            ExprKind::Mut(place) => (place, true),
            _ => (id, false),
        };
        if marked {
            self.require_variable(id)?;
        }
        if let T::ForC(types, null) = self.types.kind(want).clone() {
            return self.pass_to_c(id, want, types, null);
        }
        let span = self.ast().exprs[id].span;
        let e = self.expr(id, Some(want))?;
        if param.map_or_else(|mode| mode, |p| self.mode(p, e.ty)) != Mode::Mut {
            if marked {
                return err(span, "this parameter is not `mut`");
            }
            let e = self.coerce(e, want)?;
            return match param {
                Ok(p) => self.pass_to(p, e),
                Err(mode) => self.pass(e, mode),
            };
        }
        // In JavaScript, a function can change what is in an object, but nothing else its caller would notice.
        let unlike = |p: &Param| p.mode == Mode::Mut && (p.replaced || !self.is_object(e.ty));
        if !marked && param.map_or(true, unlike) {
            return err(span, "the function changes this argument; pass it as `mut`");
        }
        // Writes go through to the caller, so the type must match exactly, without widening.
        if !self.types.unify(e.ty, want) {
            return err(span, format!("expected {}, found {}", self.show(want), self.show(e.ty)));
        }
        // What was made for this call is nobody else's.
        if marked || e.is_place() || self.chooses(&e) {
            self.require_mutable(&e, !marked)?;
        }
        Ok(if marked { self.borrow(e, true) } else { self.lend(e, true) })
    }

    /// Borrows `e` for a function that was not given it as `mut`. That cannot replace a union, so what is known holds.
    fn lend(&mut self, e: E, exclusive: bool) -> E {
        let known = self.types.is_union(e.ty).then(|| self.f.known.clone());
        let e = self.borrow(e, exclusive);
        self.f.known = known.unwrap_or_else(|| std::mem::take(&mut self.f.known));
        e
    }

    fn pass_to(&mut self, param: &Param, e: E) -> Res<E> {
        self.link(param.span, &e);
        let mode = self.mode(param, e.ty);
        self.pass(e, mode)
    }

    pub(super) fn pass(&mut self, e: E, mode: Mode) -> Res<E> {
        let ty = self.passed(e.ty, mode);
        let exclusive = matches!(self.types.kind(ty), T::Mut(_));
        // Both can change without being replaced, and one made for this call is nobody else's.
        let within = self.is_object(e.ty) || matches!(self.types.kind(e.ty), T::Closure(..));
        let new = within && !e.is_place() && !self.chooses(&e);
        if exclusive && !new {
            self.require_mutable(&e, within)?;
        }
        Ok(if ty == e.ty { e } else { self.lend(e, exclusive) })
    }
}

fn written(args: List<Expr>) -> Vec<Arg> {
    args.ids().map(Arg::Written).collect()
}
