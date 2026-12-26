//! Calls: finding the callee, solving its type arguments, passing its arguments.
use super::fail::CANNOT_FAIL;
use super::{node, Checker, Decl, Group, Item, Owner, COUNTS};
use std::rc::Rc;
use amy_ast::*;
use amy_hir::{Binding, Callee, Intrinsic, Pending, E, K};
use amy_ast::intern::Name;
use amy_common::pool::{Id, List};
use amy_common::source::{err, Res, Span};
use amy_hir::types::{ARRAY, Ty, BOOL, I64, NEVER, STR, T, TUPLE, U8, VOID};

/// What a call expression turned out to name.
pub(super) struct Target {
    pub decl: usize,
    /// Type arguments known so far: those of the struct or `extend` the function belongs to.
    pub targs: Vec<Ty>,
    pub receiver: Option<E>,
}

/// What the standard library calls when a function gets this many arguments instead. A default would have every other call ask
/// whether it was given, and what the end of a text is depends on the text.
const WITH_OTHER_COUNT: [(&str, usize, &str); 3] = [("slice", 1, "_sliceFrom"), ("toString", 1, "_toStringWith"), ("parseInt", 2, "parseIntWith")];

/// An argument as written, or one the compiler supplies.
pub(super) enum Arg {
    Written(Id<Expr>),
    Made(E),
    /// The default of a parameter, in the module that declares it.
    Default(Id<Expr>),
    /// The body of the loop over a generator.
    Body(Rc<super::iterate::Plan>),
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
            return self.call_value(function, written(args), span);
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
                None if let Some(module) = super::library_module(name.text()) => {
                    return err(at, format!("`{name}` is not defined; it is in the library: `import {{ {name} }} from \"{module}\"`"));
                }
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
                    if let Some(result) = self.chain_end(base, name, args, span)? {
                        return Ok(result);
                    }
                    let map = base;
                    let mut base = match self.expr(base, None) {
                        // It is a chain, and a chain has no such method.
                        Err(mut unused) if unused.msg == super::iterate::UNUSED => {
                            unused.msg = super::iterate::no_step(name);
                            return Err(unused);
                        }
                        base => base?,
                    };
                    if base.ty == STR
                        && name.text() == "push"
                        && let [only] = args.ids().collect::<Vec<_>>()[..]
                        && !matches!(self.ast().exprs[only].kind, ExprKind::Str(_))
                        && let Some(parts) = self.text_parts(only)
                    {
                        self.require_mutable(&mut base, true)?;
                        return self.append_parts(base, parts, Vec::new(), span);
                    }
                    if name.text() == "set" && let Some(update) = self.update(&base, map, args, at, span)? {
                        return Ok(update);
                    }
                    if self.holds_function(&base, name) {
                        let function = self.field(base, name, at)?;
                        let function = self.known_field(function, None)?;
                        return self.call_value(function, written(args), span);
                    }
                    if self.members_have(base.ty, name, at)? {
                        return self.call_members(base, name, at, span, &mut |c, target| c.apply(target, explicit, written(args), hint, span));
                    }
                    self.method(base, name, at)?
                }
            },
            _ => {
                let function = self.expr(callee, None)?;
                return self.call_value(function, written(args), span);
            }
        };
        self.apply(target, explicit, written(args), hint, span)
    }

    /// Calls a method of `base` that the language itself relies on.
    pub(super) fn call_method(&mut self, base: E, name: &'static str, args: Vec<E>, span: Span) -> Res<E> {
        let name = Name::new(name);
        if args.iter().all(|arg| matches!(arg.k, K::Local(_))) && self.members_have(base.ty, name, span)? {
            return self.call_members(base, name, span, span, &mut |c, target| {
                let args = args.iter().map(|arg| if let K::Local(l) = arg.k { Arg::Made(node(K::Local(l), arg.ty, arg.span)) } else { unreachable!() });
                c.apply(target, List::default(), args.collect(), None, span)
            });
        }
        let target = self.method(base, name, span)?;
        self.apply(target, List::default(), args.into_iter().map(Arg::Made).collect(), None, span)
    }

    /// Whether `ty` is a union without a method `name` of its own, whose members all have one.
    pub(super) fn members_have(&mut self, ty: Ty, name: Name, at: Span) -> Res<bool> {
        if !self.types.is_union(ty) || self.find(ty, name, at)?.is_some() {
            return Ok(false);
        }
        for (_, member) in self.fields(ty)?.iter() {
            if self.find(*member, name, at)?.is_none() && !self.members_have(*member, name, at)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// What the methods that `members_have` found do with the union: one that changes it is enough.
    fn members_mode(&mut self, union: Ty, name: Name, at: Span) -> Res<Mode> {
        let mut most = Mode::Borrow;
        for (_, member) in self.fields(union)?.iter() {
            let mode = match self.find(*member, name, at)? {
                Some((decl, _)) => {
                    let func = self.decls[decl].func;
                    self.mode(&func.params[0], *member)
                }
                None => self.members_mode(*member, name, at)?,
            };
            if mode == Mode::Own && !self.types.is_int(*member) {
                return err(at, format!("`{name}` takes over what it is called on, so this has to be one of the types; find out which with `switch` first"));
            }
            if mode == Mode::Mut {
                most = mode;
            }
        }
        Ok(most)
    }

    /// Calls the method of whichever member the union `base` is. `call` runs once for each of them, and so checks the
    /// arguments again each time. In the program, only one of these calls happens.
    fn call_members(&mut self, mut base: E, name: Name, at: Span, span: Span, call: &mut dyn FnMut(&mut Self, Target) -> Res<E>) -> Res<E> {
        let mut code = Vec::new();
        let union = base.ty;
        if !base.is_place() {
            base = self.keep(base, Binding::Let, &mut code);
        }
        let changes = self.members_mode(union, name, at)? == Mode::Mut;
        if changes {
            self.require_mutable(&mut base, true)?;
        }
        let view = self.borrow(base, changes);
        let K::Local(l) = self.keep(view, Binding::Fixed, &mut code).k else { unreachable!() };
        let before = self.f.known.clone();
        let mut ret = None;
        let result = self.by_member(l, at, &mut |c, _, member| {
            c.f.known = before.clone();
            let ty = member.ty;
            let made = if c.members_have(ty, name, at)? {
                c.call_members(member, name, at, span, call)?
            } else {
                let target = c.method(member, name, at)?;
                call(c, target)?
            };
            let (first, _) = *ret.get_or_insert((made.ty, ty));
            if first == NEVER || made.ty == NEVER || c.types.unify(first, made.ty) {
                return Ok(made);
            }
            let [one, other, a, b] = [made.ty, first, ty, ret.expect("set above").1].map(|t| c.show(t));
            err(at, format!("`{name}` gives {one} for {a} and {other} for {b}, so it cannot be called on both at once"))
        })?;
        self.f.known = before;
        self.forget_changed(span);
        let ty = ret.map_or(VOID, |(ty, _)| ty);
        Ok(if code.is_empty() { result } else { node(K::Seq(code, result.into()), ty, span) })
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
        let parts = self.exprs(parts.ids())?;
        let mut code = Vec::new();
        // Once all have their values, they can go right behind the lines before.
        if parts.iter().all(|part| self.is_plain_part(part)) {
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
        if let "__same" | "__hash" | "__keep" = name.text()
            && self.modules[self.module].standard
        {
            return self.of_whole(name.text(), args, span);
        }
        if let ("__order", Some(ty), true) = (name.text(), targs.ids().next(), self.modules[self.module].standard) {
            let ty = self.ty(self.ast().types[ty])?;
            if !self.types.is_signed(ty) && !matches!(self.types.kind(ty), T::Struct(..)) || self.types.is_abstract(ty) {
                let ty = self.show(ty);
                return err(span, format!("`compare` returns a {ty} here, which is never below 0; return an i64, as in `a as i64 - b as i64`"));
            }
            return Ok(node(K::Void, VOID, span));
        }
        let (kind, wants_type, wants) = match name.text() {
            "__size" => (Size, true, 0),
            "__needsDrop" => (NeedsDrop, true, 0),
            "__zero" => (Zero, false, 0),
            "__uninit" => (Uninit, false, 0),
            "__read" => (Read, false, 1),
            "__write" => (Write, false, 2),
            "__drop" => (Drop, false, 1),
            "__forget" => (Forget, false, 1),
            "__address" => (Address, false, 1),
            "__view" | "__text" => (Address, false, 2),
            "__noInline" => (NoInline, false, 0),
            "__rare" => (Rare, false, 0),
            "__apart" => (Apart, false, 0),
            "__inline" => (Inline, false, 0),
            "__threaded" => (Threaded, false, 0),
            "__hasStack" => (Stack, false, 0),
            "__code" => (Code, false, 1),
            "__codeHere" => (CodeHere, false, 1),
            "__flat" => (Flat, false, 1),
            _ => return err(span, format!("`{name}` is not a function")),
        };
        if !matches!(kind, Size | NeedsDrop | NoInline | Rare | Apart | Inline | Threaded | Stack) && !self.in_unsafe() {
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
        if let NoInline | Rare | Apart | Inline | Zero | Uninit = kind {
            let ty = if let Zero | Uninit = kind { hint.unwrap_or(VOID) } else { VOID };
            if kind == Uninit && !matches!(self.types.kind(ty), T::Fixed(..)) {
                return err(span, "`__uninit` only makes arrays of a fixed length, as in `let bytes: u8[4096] = __uninit()`");
            }
            return Ok(node(K::Intrinsic(kind, ty, Vec::new()), ty, span));
        }
        if let Threaded | Stack = kind {
            return Ok(node(K::Intrinsic(kind, BOOL, Vec::new()), BOOL, span));
        }
        let mut args = args.ids();
        if let Code | CodeHere | Flat = kind {
            let call = self.expr(args.next().unwrap(), None)?;
            if !matches!(call.k, K::Call(Callee::Pending(_), _)) {
                return err(call.span, format!("`{name}` needs a call of a function that cannot fail"));
            }
            let ty = self.types.add(T::Ptr(U8));
            return Ok(node(K::Intrinsic(kind, ty, vec![call]), ty, span));
        }
        let place = self.expr(args.next().unwrap(), None)?;
        if !place.is_place() {
            return err(place.span, format!("`{name}` needs a place in memory"));
        }
        if kind == Forget && !matches!(place.k, K::Local(_)) {
            return err(place.span, "`__forget` needs a variable");
        }
        let held = place.ty;
        if let (Address, K::Local(l)) = (kind, &place.k) {
            self.keep_address(*l);
        }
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
            // `new Mutex(1)`: its arguments say the rest.
            (TyKind::Name(name, given), _)
                if given.ids().next().is_none() && args.ids().next().is_some() && let Some(Item::Struct(id)) = self.lookup(name) && !self.structs[id].decl.tparams.is_empty() =>
            {
                self.look_at_type(named);
                let targs = self.structs[id].decl.tparams.iter().map(|_| self.types.var(false)).collect();
                self.types.add(T::Struct(id, targs))
            }
            _ => self.ty(named)?,
        };
        let T::Struct(id, targs) = self.types.kind(ty).clone() else {
            return err(span, format!("`new` needs a struct, not {}", self.show(ty)));
        };
        let target = self.static_method(id, targs, Name::new("new"), span)?;
        self.apply(target, List::default(), written(args), None, span)
    }

    pub(super) fn static_method(&self, id: usize, targs: Vec<Ty>, name: Name, at: Span) -> Res<Target> {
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

    /// The method `name` of a type, and the type arguments of what it is declared in. An enum has those of a number.
    pub(super) fn find(&mut self, ty: Ty, name: Name, at: Span) -> Res<Option<(usize, Vec<Ty>)>> {
        let ty = if self.is_number(ty, name)? { I64 } else { self.types.head(ty) };
        let mut found = None;
        if let T::Struct(id, mut targs) = self.types.kind(ty).clone() {
            // The argument of an interface only tells two parameters apart.
            targs.truncate(self.structs[id].decl.tparams.len());
            found = self.find_method(self.structs[id].methods.clone(), name).map(|decl| (decl, targs));
        }
        // A private method does not hide one with the same name that can be called here.
        let mut private = found.take_if(|(decl, _)| self.require_visible(name, self.decls[*decl].module, at).is_err());
        for i in 0..self.extends.len() {
            if found.is_some() {
                break;
            }
            let Some(decl) = self.find_method(self.extends[i].methods.clone(), name) else { continue };
            let before = self.types.snapshot();
            if let Some(targs) = self.extended(i, ty)? {
                if self.require_visible(name, self.decls[decl].module, at).is_ok() {
                    found = Some((decl, targs));
                } else {
                    private.get_or_insert((decl, targs));
                }
            } else {
                self.types.rollback(before);
            }
        }
        // As `inspect` shows it. A tuple and a union have a `format` that asks what they are made of.
        let shown = match self.types.kind(ty) {
            T::Struct(id, _) => *id != TUPLE && !self.types.borrows(ty),
            T::Function(..) | T::Closure(..) | T::Ptr(_) => true,
            _ => false,
        };
        if shown && found.is_none() && private.is_none() && name.text() == "format" {
            let inspected = self.find(ty, Name::new("_formatShown"), at)?;
            self.needs_inspector |= inspected.is_none();
            return Ok(inspected);
        }
        Ok(found.or(private))
    }

    /// Whether `ty` is an enum whose method `name` is that of a number, as neither the library nor an `extend` of the enum has one.
    fn is_number(&mut self, ty: Ty, name: Name) -> Res<bool> {
        if !matches!(self.types.kind(ty), T::Enum(_)) || is_for_enums(name) {
            return Ok(false);
        }
        for i in 0..self.extends.len() {
            let Group { decl, ref methods, .. } = self.extends[i];
            if decl.tparams.is_empty() && self.find_method(methods.clone(), name).is_some() && self.extended(i, ty)?.is_some() {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The type arguments with which an `extend` is for `ty`, if it is.
    pub(super) fn extended(&mut self, i: usize, ty: Ty) -> Res<Option<Vec<Ty>>> {
        let (extend, module) = (self.extends[i].decl, self.extends[i].module);
        let targs = match extend.tparams.as_slice() {
            // Only the standard library can say this.
            [only] if only.name.text() == "Integer" && self.modules[module].standard => vec![self.types.var(true)],
            all => self.fresh(all.len()),
        };
        let env = extend.tparams.iter().map(|p| p.name).zip(targs.iter().copied()).collect();
        let target = self.within(module, env, |c| c.ty(extend.target))?;
        self.types.for_methods = true;
        let fits = self.types.unify(target, ty);
        self.types.for_methods = false;
        Ok(fits.then_some(targs))
    }

    pub(super) fn method(&mut self, mut base: E, mut name: Name, at: Span) -> Res<Target> {
        // A map keeps what it was given, and not what stands in for it.
        let itself = matches!(name.text(), "_keep" | "_told");
        if self.is_number(base.ty, name)? {
            base = node(K::Cast(base.into()), I64, at);
        }
        let fixed = matches!(self.types.kind(base.ty), T::Fixed(..));
        if !itself {
            base = self.unfixed(base);
        }
        // A tuple is written like an array, and not like the struct that it is.
        let asked = name;
        if let T::Struct(TUPLE, _) = self.types.kind(base.ty) {
            name = match name.text() {
                "format" if self.find(base.ty, name, at)?.is_none() => Name::new("_formatTuple"),
                "_writeJson" => Name::new("_writeTuple"),
                "_readJson" => Name::new("_readTuple"),
                _ => name,
            };
        }
        // Otherwise the first `extend` of any integer type would decide what a literal is.
        if self.types.is_int_var(base.ty) {
            self.types.unify(base.ty, I64);
        }
        match self.find(base.ty, name, at)? {
            Some((decl, _)) if self.is_static(decl) => err(at, format!("`{name}` is static; call it on the type")),
            Some(_) if name.text() == "drop" => err(at, "`drop` runs by itself when the value's owner goes away"),
            Some((decl, _)) if fixed && self.decls[decl].func.params[0].mode == Mode::Mut => {
                err(at, format!("an array of a fixed length has no `{name}`: nothing can be added to it or taken away; give its items new values, as in `xs[0] = 1`"))
            }
            Some((decl, targs)) => {
                self.require_visible(asked, self.decls[decl].module, at)?;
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
                    if self.types.is_union(base.ty) {
                        let (mut some, mut without) = (false, None);
                        for (_, member) in self.fields(base.ty)?.iter() {
                            let has = self.find(*member, name, at)?.is_some() || self.members_have(*member, name, at)?;
                            some |= has;
                            without = without.or((!has).then_some(*member));
                        }
                        if let (true, Some(member)) = (some, without) {
                            return err(at, format!("{} has no method `{name}`, so this has to be one of the others; find out with `switch` or `instanceof` first", self.show(member)));
                        }
                    }
                    self.require_one(&base)?;
                    // A whole number is an `i64` if nothing said anything else.
                    let ty = self.types.resolve(base.ty);
                    let meant = self.meant(ty, name);
                    err(at, format!("{} has no method `{name}`{meant}", self.show(ty)))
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

    pub(super) fn fresh(&mut self, n: usize) -> Vec<Ty> {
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

    /// The function for this many arguments, see `WITH_OTHER_COUNT`.
    fn for_count(&mut self, target: Target, given: usize, at: Span) -> Res<Target> {
        let Decl { func, module, .. } = self.decls[target.decl];
        let other = WITH_OTHER_COUNT.iter().find(|(name, count, _)| *count == given && *name == func.name.text());
        let Some((.., other)) = other.filter(|_| self.modules[module].standard) else { return Ok(target) };
        let Some(ty) = target.receiver.as_ref().map(|receiver| receiver.ty) else {
            return Ok(Target { decl: self.function_of(module, other), ..target });
        };
        Ok(match self.find(ty, Name::new(other), at)? {
            Some((decl, targs)) => Target { decl, targs, ..target },
            None => target,
        })
    }

    pub(super) fn apply(&mut self, target: Target, explicit: List<TyExpr>, mut args: Vec<Arg>, hint: Option<Ty>, span: Span) -> Res<E> {
        let Target { decl: id, mut targs, receiver } = self.for_count(target, args.len(), span)?;
        let Decl { func, module, .. } = self.decls[id];
        let ast = &self.modules[module].module.ast;
        // The mathematics of the standard library cannot do any harm.
        let checked_by_hand = |c: &Self| c.extern_ids.get(&id).is_some_and(|at| c.externs[*at].pure);
        if func.body.is_none() && !self.is_abstract(id) && !self.in_unsafe() && !checked_by_hand(self) {
            return err(span, format!("`{}` is an extern function; call it inside `unsafe {{ }}`", func.name));
        }
        if func.generator && !matches!(args.last(), Some(Arg::Body(_))) {
            return err(span, super::iterate::UNUSED);
        }
        let explicit = explicit.ids().map(|t| self.ty(self.ast().types[t])).collect::<Res<Vec<_>>>()?;
        if let Some(t) = explicit.iter().find(|t| self.types.borrows(**t)) {
            return err(span, self.only_borrows(*t));
        }
        match (explicit.len(), func.tparams.len()) {
            (0, n) => targs.extend(self.fresh(n)),
            (given, n) if given == n => targs.extend(explicit),
            (given, n) => return err(span, format!("`{}` {}", func.name, super::takes(n, "type argument", given))),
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
        // It comes after all defaults, so it does not count.
        let body = if func.generator { params.next_back().and(args.pop()) } else { None };
        // Most calls stay in the program until all of it is compiled, so they get no room to spare.
        let mut checked = Vec::with_capacity(signature.types.len().max(args.len()));
        if let Some(receiver) = receiver {
            let (this, _) = params.next().unwrap();
            checked.push(self.pass_to(this, receiver)?);
        }
        if args.iter().any(|arg| matches!(arg, Arg::Written(arg) if matches!(self.ast().exprs[*arg].kind, ExprKind::Named(..)))) {
            args = self.by_name(func, ast, checked.len(), args, self.modules[self.decls[id].module].standard, span)?;
        }
        self.place_block(func, checked.len(), &mut args)?;
        // The places of calls come last, and the compiler fills them in.
        let is_place = |p: &Param| p.default.is_some_and(|value| matches!(ast.exprs[value].kind, ExprKind::Ident(name) if name.text() == amy_ast::symbol::CALLER));
        let (most, given) = (params.clone().filter(|(p, _)| !is_place(p)).count(), args.len());
        let defaults = func.params.iter().filter_map(|p| p.default);
        let least = params.len() - defaults.clone().count();
        if given < least || given > most && !func.variadic {
            let other = WITH_OTHER_COUNT.iter().find(|(name, count, _)| *count != given && *name == func.name.text());
            let (least, most) = match other.filter(|_| self.modules[module].standard) {
                Some((_, count, _)) => (least.min(*count), most.max(*count)),
                None => (least, most),
            };
            let (least, most, given) = (least - func.shared, most - func.shared, given - func.shared);
            let want = if func.variadic { format!("at least {least}") } else if least == most { most.to_string() } else { format!("{least} to {most}") };
            return err(span, format!("`{}` {}", func.name, super::takes(want, "argument", given)));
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
                Arg::Body(_) => unreachable!("taken before"),
                Arg::Default(value) => {
                    // It is written where the function is, so a constant in it is one of that file, and no variable here.
                    let here = std::mem::take(&mut self.f.visible);
                    let value = self.within(self.decls[id].module, Vec::new(), |c| c.value(value, ty));
                    self.f.visible = here;
                    self.pass_to(param, value?)?
                }
            });
        }
        if let Some(body) = body {
            functions.push((checked.len(), body));
            checked.push(node(K::Void, VOID, span));
        }
        for (i, ((at, arg), wanted)) in functions.into_iter().zip(signature.functions.iter().cloned()).enumerate() {
            let function = match arg {
                Arg::Written(arg) => {
                    let known = self.closures.len();
                    let function = self.function_argument(arg, wanted)?;
                    if func.name.text() == "sort" && self.modules[self.decls[id].module].standard && self.closures.len() > known {
                        self.compare_differences();
                    }
                    function
                }
                Arg::Default(arrow) => self.apart(self.decls[id].module, |c| c.function_argument(arrow, wanted))?,
                Arg::Body(plan) => self.body_function(&plan, wanted)?,
                Arg::Made(_) => return err(span, format!("`{}` takes a function, so it can only be called; call it in a new function: `x => ...`", func.name)),
            };
            targs[hidden + i] = function.ty;
            checked[at] = self.pass(function, Mode::Borrow)?;
        }
        for arg in rest {
            let Arg::Written(arg) = arg else { unreachable!("the compiler makes no such calls") };
            checked.push(self.extra_argument(arg)?);
        }
        // Only what has a budget calls this.
        if self.spend.is_none() && func.name.text() == COUNTS && self.modules[self.decls[id].module].standard {
            let spend = self.function_of(self.decls[id].module, "spend");
            self.spend = Some(self.instance(spend, Vec::new(), Span::default()));
        }
        let ret = match signature.ret {
            Some(ret) => self.without_borrowed_number(ret),
            None => self.inferred_return(id, &targs, span)?,
        };
        let fails = self.can_fail(id, &targs);
        let callee = match func.body {
            None if !self.is_abstract(id) => Callee::Extern(self.extern_ids[&id]),
            _ => Callee::Pending(Pending { decl: id, targs }.into()),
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

    /// Puts arguments that say which parameter they are for in the order of those. `before` says how many are there already.
    fn by_name(&self, func: &Func, defaults: &Ast, before: usize, args: Vec<Arg>, is_tag: bool, span: Span) -> Res<Vec<Arg>> {
        let ast = self.ast();
        let (named, mut sorted): (Vec<_>, Vec<_>) = args.into_iter().partition(|arg| matches!(arg, Arg::Written(arg) if matches!(ast.exprs[*arg].kind, ExprKind::Named(..))));
        let mut named: Vec<_> = named.into_iter().map(|arg| {
            let Arg::Written(arg) = arg else { unreachable!("only these have names") };
            let ExprKind::Named(name, value) = ast.exprs[arg].kind else { unreachable!("just asked") };
            (name, value, ast.exprs[arg].span)
        }).collect();
        for param in &func.params[(before + sorted.len()).min(func.params.len())..] {
            if let Some(at) = named.iter().position(|(name, ..)| *name == param.name) {
                sorted.push(Arg::Written(named.remove(at).1));
            } else if let Some(value) = param.default {
                if !matches!(defaults.exprs[value].kind, ExprKind::Ident(name) if name.text() == amy_ast::symbol::CALLER) {
                    sorted.push(Arg::Default(value));
                }
            } else {
                return err(span, format!("`{}` needs `{}`", func.name, param.name));
            }
        }
        match named.first() {
            // The program did not write the function, but a tag.
            Some((name, _, at)) if is_tag => err(*at, format!("there is no attribute `{}` here", name.text().replace('_', "-"))),
            Some((name, _, at)) => err(*at, format!("`{}` has no `{name}`", func.name)),
            None => Ok(sorted),
        }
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
            Some(at) => {
                let block = args.pop().expect("it was the last");
                let ahead = &func.params[before..before + at];
                // What was left out before the block has its default.
                for (i, param) in ahead.iter().enumerate().skip(args.len()) {
                    let Some(value) = param.default else {
                        let needed = i + ahead[i..].iter().filter(|p| p.default.is_none()).count();
                        return err(span, format!("`{}` needs {needed} argument{} before this block", func.name, if needed == 1 { "" } else { "s" }));
                    };
                    args.push(Arg::Default(value));
                }
                args.insert(at, block);
                Ok(())
            }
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
        let mut e = self.expr(id, Some(want))?;
        let mode = param.map_or_else(|mode| mode, |p| self.mode(p, e.ty));
        if mode != Mode::Mut {
            if marked {
                return err(span, "this parameter is not `mut`");
            }
            let e = if matches!(self.types.kind(want), T::Struct(ARRAY, _)) && mode == Mode::Borrow { self.unfixed(e) } else { e };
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
            self.require_mutable(&mut e, !marked)?;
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

    pub(super) fn pass(&mut self, mut e: E, mode: Mode) -> Res<E> {
        let ty = self.passed(e.ty, mode);
        let exclusive = matches!(self.types.kind(ty), T::Mut(_));
        // Both can change without being replaced, and one made for this call is nobody else's.
        let within = self.is_object(e.ty) || matches!(self.types.kind(e.ty), T::Closure(..));
        let new = within && !e.is_place() && !self.chooses(&e);
        if exclusive && !new {
            self.require_mutable(&mut e, within)?;
        }
        Ok(if ty == e.ty { e } else { self.lend(e, exclusive) })
    }
}

pub(super) fn written(args: List<Expr>) -> Vec<Arg> {
    args.ids().map(Arg::Written).collect()
}

/// As in TypeScript, an enum has the methods of a number, and prints as one. `inspect` shows the name instead, and a map and a
/// test want the enum itself.
fn is_for_enums(name: Name) -> bool {
    matches!(name.text(), "_keep" | "_told") || name.text().starts_with("_show")
}
