//! What an editor asks about a name in a program: what it is, where it was declared, or what could stand there.
//!
//! The program may be unfinished, so here a mistake is no reason to stop. What is wrong gets the type `never`, which
//! fits everywhere, and the check goes on. Nobody sees these mistakes: errors come from `check`, which stops at them.
use super::*;
use amy_common::pool::List;

/// The language itself knows this one, so it is declared nowhere.
const LENGTH: &str = "string.length: i64";

/// What a name stands for.
pub struct Meaning {
    /// Where the name is that the question was about.
    pub at: Span,
    pub text: String,
    /// Where it was declared, if the program says so somewhere.
    pub declared: Option<Span>,
}

/// A name that could stand at the cursor.
pub struct Offer {
    pub name: Name,
    pub text: String,
    pub kind: Kind,
}

/// What can follow a generator, which `iterate.rs` knows.
const CHAIN: [&str; 9] = [
    "map(change: (item: T, index: i64) => U): Generator<U>",
    "filter(test: (item: T, index: i64) => bool): Generator<T>",
    "take(count: i64): Generator<T>",
    "reduce(combine: (result: U, item: T, index: i64) => U, start: U): U",
    "toArray(): T[]",
    "forEach(visit: (item: T, index: i64) => void): void",
    "find(test: (item: T, index: i64) => bool): T | null",
    "some(test: (item: T, index: i64) => bool): bool",
    "every(test: (item: T, index: i64) => bool): bool",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Variable,
    Constant,
    Function,
    Method,
    Field,
    Struct,
    Enum,
    Union,
    Member,
    /// One that the language has by itself, such as `i64`.
    Type,
}

/// What a question is about. All places count from the start of the first module.
#[derive(Clone, Copy)]
pub(super) enum About {
    /// What stands at this place.
    Name(u32),
    /// What could stand at this place.
    Gap(u32),
    /// Every name between these two.
    All(u32, u32),
}

pub(super) struct Question<'a> {
    about: About,
    found: Vec<(Span, Found)>,
    offers: Vec<Offer>,
    /// Where the names of variables are, by where they were declared.
    places: Map<Span, Span>,
    /// A type for each name of a type parameter, for generic code that nothing uses.
    parameters: &'a [Enum],
}

#[derive(PartialEq)]
enum Found {
    /// A variable and where it was declared.
    Local(Name, Ty, Span),
    Item(Item),
    Method(usize),
    /// Something of which everything is known already.
    Known(String, Option<Span>),
}

/// What an expression that went wrong has to leave as it was.
struct Context {
    visible: usize,
    loops: Vec<Option<bool>>,
    keys: usize,
    groups: usize,
    known: Known,
    in_unsafe: bool,
    marked: bool,
    catches: usize,
    error: Option<L>,
}

/// What stands at `cursor`, a place in the text of the last module. Generic code can have several answers, one for each set of
/// types that it is used with.
pub fn meanings(modules: &[Loaded], sources: &Sources, cursor: usize) -> Vec<Meaning> {
    asked(modules, sources, About::Name, cursor, |c| c.meanings())
}

/// What could stand at `cursor`, a place in the text of the last module.
pub fn offers(modules: &[Loaded], sources: &Sources, cursor: usize) -> Vec<Offer> {
    asked(modules, sources, About::Gap, cursor, |c| c.offers())
}

fn asked<R>(modules: &[Loaded], sources: &Sources, about: fn(u32) -> About, cursor: usize, answer: impl FnOnce(&mut Checker) -> R) -> R {
    let entry = modules.last().expect("the program itself");
    let parameters = parameters(&entry.module);
    let mut c = Checker::new(modules.iter().collect(), sources, Set::default());
    c.question = Some(Question::new(about(entry.source.base + cursor as u32), &parameters));
    // Whether the program is right, and what it would run as, is not the question.
    let _ = c.run(&[Entry::whole(modules.len() - 1)], None);
    answer(&mut c)
}

/// The names of all type parameters in a module, each as a type of its own.
pub(super) fn parameters(module: &Module) -> Vec<Enum> {
    let Module { funcs, structs, extends, .. } = module;
    let methods = structs.iter().flat_map(|s| &s.methods).chain(extends.iter().flat_map(|e| &e.methods));
    let names = funcs.iter().chain(methods).flat_map(|f| &f.tparams).chain(structs.iter().flat_map(|s| &s.tparams)).chain(extends.iter().flat_map(|e| &e.tparams));
    let names: Set<_> = names.map(|p| p.name).collect();
    names.into_iter().map(|name| Enum { name, members: Vec::new(), exported: false, span: Span::default() }).collect()
}

impl<'a> Question<'a> {
    pub fn new(about: About, parameters: &'a [Enum]) -> Self {
        Question { about, found: Vec::new(), offers: Vec::new(), places: Map::default(), parameters }
    }
}

impl Checker<'_> {
    // ---- the answer ----

    /// What was found, in the order of the places. One place can have several meanings.
    pub(super) fn meanings(&mut self) -> Vec<Meaning> {
        let Question { mut found, places, .. } = self.question.take().expect("only called with one");
        found.sort_by_key(|(at, _)| (at.lo, at.hi));
        // Many expressions are checked more than once.
        found.dedup();
        let mut meanings = Vec::<Meaning>::new();
        for (at, found) in found {
            if let Some((text, declared)) = self.describe(found)
                && !meanings.iter().rev().take_while(|m| m.at == at).any(|m| m.text == text)
            {
                let declared = declared.map(|span| places.get(&span).copied().unwrap_or(span));
                meanings.push(Meaning { at, text, declared });
            }
        }
        meanings
    }

    pub(super) fn offers(&mut self) -> Vec<Offer> {
        self.question.take().expect("only called with one").offers
    }

    // ---- going on after a mistake ----

    /// While a question is answered, a mistake only counts as reported, and `instead` takes the place of what is wrong.
    pub(super) fn go_on<R>(&mut self, result: Res<R>, instead: R) -> Res<R> {
        match result {
            Err(d) if self.question.is_some() => {
                self.errors.push(d);
                Ok(instead)
            }
            result => result,
        }
    }

    /// Reports a mistake that does not keep the rest from making sense.
    pub(super) fn mistake(&mut self, span: Span, msg: impl Into<String>) -> Res<()> {
        self.go_on(err(span, msg), ())
    }

    /// Runs `f`. If that fails while a question is answered, nothing is left of what it began.
    fn anyway(&mut self, f: impl FnOnce(&mut Self) -> Res<E>) -> Option<E> {
        let frame = &self.f;
        let before = Context {
            visible: frame.visible.len(),
            loops: frame.loops.clone(),
            keys: frame.keys.len(),
            groups: frame.groups.len(),
            known: frame.known.clone(),
            in_unsafe: frame.in_unsafe,
            marked: frame.marked,
            catches: frame.catches,
            error: frame.error,
        };
        match f(self) {
            Ok(e) => Some(e),
            Err(d) => {
                self.errors.push(d);
                self.f.visible.truncate(before.visible);
                self.f.keys.truncate(before.keys);
                self.f.groups.truncate(before.groups);
                (self.f.loops, self.f.known) = (before.loops, before.known);
                (self.f.in_unsafe, self.f.marked) = (before.in_unsafe, before.marked);
                (self.f.catches, self.f.error) = (before.catches, before.error);
                None
            }
        }
    }

    /// Checks a statement. One that is wrong is left out while a question is answered.
    pub(super) fn statement(&mut self, span: Span, check: impl FnOnce(&mut Self) -> Res<E>) -> Res<E> {
        if self.question.is_none() {
            return check(self);
        }
        Ok(self.anyway(check).unwrap_or_else(|| node(K::Void, VOID, span)))
    }

    /// Checks an expression while a question is answered.
    pub(super) fn expr_anyway(&mut self, id: Id<Expr>, hint: Option<Ty>) -> E {
        let Expr { kind, span } = self.ast().exprs[id];
        self.look(id);
        self.f.seen.insert(span);
        if let Some(e) = self.anyway(|c| c.expr_kind(id, hint)) {
            return e;
        }
        // The question may be about a part that the check did not get to.
        for part in self.operands(kind) {
            if !self.f.seen.contains(&self.ast().exprs[part].span) {
                self.expr_anyway(part, None);
            }
        }
        node(K::Void, NEVER, span)
    }

    fn operands(&self, kind: ExprKind) -> Vec<Id<Expr>> {
        let ast = self.ast();
        match kind {
            ExprKind::Unary(_, a) | ExprKind::Cast(a, _) | ExprKind::Is(a, _) | ExprKind::Member(a, _) | ExprKind::Generic(a, _) | ExprKind::Mut(a) | ExprKind::Named(_, a) | ExprKind::Try(a, None) => vec![a],
            ExprKind::Binary(_, a, b) | ExprKind::Logic(_, a, b) | ExprKind::Assign(_, a, b) | ExprKind::Index(a, b) | ExprKind::Try(a, Some(b)) => vec![a, b],
            ExprKind::Cond(a, b, c) => vec![a, b, c],
            ExprKind::Template(list) | ExprKind::Array(list) | ExprKind::New(_, list) => list.ids().collect(),
            ExprKind::Object(fields) => ast.fields[fields].iter().map(|(_, value)| *value).collect(),
            // The name of a function is no value.
            ExprKind::Call(callee, args) => match ast.exprs[callee].kind {
                ExprKind::Member(base, _) => std::iter::once(base).chain(args.ids()).collect(),
                _ => args.ids().collect(),
            },
            // Without the call, nothing says what the parameters of an arrow function are.
            ExprKind::Arrow(_) | ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bytes(_) | ExprKind::Bool(_) | ExprKind::Null | ExprKind::This | ExprKind::Ident(_) | ExprKind::Missing => Vec::new(),
        }
    }

    /// A loop over something that is no array or map: `error` says so. The body can still be asked about.
    pub(super) fn loop_anyway<R>(&mut self, error: Res<R>, names: &[Id<Expr>], body: Block, span: Span) -> Res<E> {
        let error = error.err().expect("only called with an error");
        if self.question.is_none() {
            return Err(error);
        }
        self.errors.push(error);
        for name in names {
            self.declare_anyway(*name);
        }
        self.f.loops.push(Some(false));
        self.block(body, span)?;
        self.f.loops.pop();
        Ok(node(K::Void, VOID, span))
    }

    /// Declares a name, or those in a pattern, for which there is no value because of an error.
    pub(super) fn declare_anyway(&mut self, pattern: Id<Expr>) {
        match self.ast().exprs[pattern].kind {
            ExprKind::Object(fields) => self.ast().fields[fields].iter().for_each(|(_, part)| self.declare_anyway(*part)),
            ExprKind::Array(parts) => parts.ids().for_each(|part| self.declare_anyway(part)),
            _ => {
                let (name, at) = self.declared(pattern);
                let local = self.declare(name, NEVER, Binding::Const, at);
                self.introduce(local, at);
            }
        }
    }

    // ---- finding the name in question ----

    fn is_about(&self, at: Span) -> bool {
        self.question.as_ref().is_some_and(|q| match q.about {
            // A name that is missing has a place without text.
            About::Name(cursor) => at.lo < at.hi && (at.lo..=at.hi).contains(&cursor),
            About::Gap(cursor) => (at.lo..=at.hi).contains(&cursor),
            About::All(from, to) => from <= at.lo && at.lo < at.hi && at.hi <= to,
        })
    }

    fn is_open(&self) -> bool {
        self.question.as_ref().is_some_and(|q| matches!(q.about, About::Gap(_)))
    }

    fn is_about_all(&self) -> bool {
        self.question.as_ref().is_some_and(|q| matches!(q.about, About::All(..)))
    }

    fn answer(&mut self, at: Span, found: Found) {
        self.question.as_mut().expect("only called with one").found.push((at, found));
    }

    fn offer(&mut self, offers: Vec<Offer>) {
        let question = self.question.as_mut().expect("only called with one");
        // Generic code comes by once for each set of types.
        if question.offers.is_empty() {
            let mut seen = Set::default();
            question.offers = offers.into_iter().filter(|o| !o.name.text().is_empty() && seen.insert(o.name)).collect();
        }
    }

    /// Answers the question if it is about `id`, a name or a member.
    pub(super) fn look(&mut self, id: Id<Expr>) {
        let Expr { kind, span } = self.ast().exprs[id];
        if !self.is_about(span) {
            return;
        }
        match kind {
            ExprKind::Ident(name) => self.look_at(name, span),
            ExprKind::This => self.look_at(Name::new("this"), span),
            ExprKind::Member(base, name) => {
                let at = Span { lo: span.hi - name.text().len() as u32, ..span };
                if self.is_about(at) {
                    if self.is_open() {
                        self.offer_members(base);
                    // That checks `base`, which can be long and have members itself.
                    } else if self.f.looked.insert(at) {
                        self.look_at_member(base, name, at);
                    }
                }
                // The name of a type or a group is no value, so nothing else would look at it.
                if self.is_about_all() || !self.is_about(at) {
                    self.look(base);
                }
            }
            _ => {}
        }
    }

    fn look_at(&mut self, name: Name, at: Span) {
        // What the program has no name for, such as what `yield` calls.
        if !self.is_about(at) || name.text().starts_with('(') {
            return;
        }
        if self.is_open() {
            let offers = self.in_scope();
            return self.offer(offers);
        }
        if let Some(l) = self.local(name) {
            let found = Found::Local(name, self.place_of(l, at).ty, self.f.locals[l].span);
            self.answer(at, found);
        } else if let Some(item) = self.lookup(name).or_else(|| self.declare_made(name).map(Item::Const)) {
            self.answer(at, Found::Item(item));
        }
    }

    fn look_at_member(&mut self, base: Id<Expr>, name: Name, at: Span) {
        if let Some(id) = self.enum_name(base) {
            let declared = self.enums[id];
            if let Some(i) = declared.members.iter().position(|(member, _)| *member == name) {
                self.answer(at, Found::Known(format!("{}.{name} = {i}", declared.name), Some(declared.members[i].1)));
            }
            return;
        }
        if let Some(id) = self.struct_name(base) {
            if let Some(decl) = self.find_method(self.structs[id].methods.clone(), name) {
                self.answer(at, Found::Method(decl));
            }
            return;
        }
        let Ok(base) = self.expr(base, None) else { return };
        if self.types.payload(base.ty) == STR && name.text() == "length" {
            return self.answer(at, Found::Known(LENGTH.into(), None));
        }
        let fields = self.fields(base.ty).unwrap_or(Arc::new([]));
        if let Some(i) = fields.iter().position(|(field, _)| *field == name)
            && let T::Struct(id, _) = *self.types.kind(base.ty)
        {
            let text = format!("{}.{name}: {}", self.show(base.ty), self.show(fields[i].1));
            return self.answer(at, Found::Known(text, Some(self.structs[id].decl.fields[i].span)));
        }
        if let Ok(target) = self.method(base, name, at) {
            self.answer(at, Found::Method(target.decl));
        }
    }

    /// Answers the question if it is about the name of a type.
    pub(super) fn look_at_type(&mut self, t: TyExpr) {
        let TyKind::Name(name, _) = t.kind else { return };
        let at = Span { hi: t.span.lo + name.text().len() as u32, ..t.span };
        if !self.is_about(at) {
            return;
        }
        if self.is_open() {
            let mut offers: Vec<_> = self.items_in_scope().into_iter().filter(|o| matches!(o.kind, Kind::Struct | Kind::Enum | Kind::Union)).collect();
            let own = self.targs.iter().map(|(name, _)| *name).filter(|name| name.text() != FUNCTION);
            let known = own.chain(Types::named().map(|(name, _)| name));
            offers.extend(known.map(|name| Offer { name, text: name.to_string(), kind: Kind::Type }));
            self.offer(offers);
        } else if !self.targs.iter().any(|(param, _)| *param == name)
            && let Some(item @ (Item::Struct(_) | Item::Enum(_) | Item::Union(_))) = self.lookup(name)
        {
            self.answer(at, Found::Item(item));
        }
    }

    /// Generic code that nothing uses has no types yet. For a question, each type parameter becomes a type of its own, of
    /// which nothing is known but the name.
    pub(super) fn look_at_unused(&mut self) {
        let Some(question) = &self.question else { return };
        let (first, parameters) = (self.enums.len(), question.parameters);
        self.enums.extend(parameters);
        let used: Set<_> = self.instance_ids.keys().map(|(decl, _)| *decl).collect();
        for decl in 0..self.decls.len() {
            let Decl { func, module, .. } = self.decls[decl];
            if module != self.module || func.body.is_none() || used.contains(&decl) || self.limits(decl).is_some() {
                continue;
            }
            // What takes a function is generic as well. Nothing is known of that function.
            let types = self.tparams(decl).into_iter().map(|name| match parameters.iter().position(|p| p.name == name) {
                Some(i) => self.types.add(T::Enum(first + i)),
                None => NEVER,
            });
            let types = types.collect();
            self.instance(decl, types, Span::default());
        }
    }

    /// Notes where the name of a local is, and answers the question if it is about that.
    pub(super) fn introduce(&mut self, l: L, at: Span) {
        let Local { name, span, .. } = self.f.locals[l];
        let Some(question) = &mut self.question else { return };
        question.places.insert(span, at);
        if !matches!(question.about, About::Gap(_)) {
            self.look_at(name, at);
        }
    }

    /// Answers the question if it is about a name in a declaration outside of functions.
    pub(super) fn look_at_declarations(&mut self) {
        if self.question.is_none() {
            return;
        }
        let module: &Loaded = self.modules[self.module];
        for (import, from) in module.module.imports.iter().zip(&module.imports) {
            for (name, at) in &import.names {
                if !self.is_about(*at) {
                    continue;
                }
                if self.is_open() {
                    let mut names: Vec<_> = self.scopes[*from].iter().filter(|(_, named)| named.exported).map(|(name, named)| (*name, named.item)).collect();
                    names.sort_by_key(|(name, _)| name.text());
                    let offers = names.into_iter().map(|(name, item)| self.offer_item(name, item)).collect();
                    return self.offer(offers);
                }
                self.look_at(*name, *at);
            }
        }
        if self.is_open() {
            return;
        }
        let mut found = Vec::new();
        for (id, constant) in self.constants.iter().enumerate() {
            found.push((constant.at, Found::Item(Item::Const(id))));
        }
        for (id, decl) in self.decls.iter().enumerate() {
            found.push((decl.func.span, Found::Method(id)));
        }
        for (id, Group { decl, module, .. }) in self.structs.iter().enumerate() {
            found.push((decl.span, Found::Item(Item::Struct(id))));
            for field in decl.fields.iter().filter(|field| !decl.interface && self.is_about(field.span)) {
                let text = format!("{}.{}: {}", self.struct_as_written(id), field.name, written(&self.modules[*module].module.ast, field.ty));
                found.push((field.span, Found::Known(text, Some(field.span))));
            }
        }
        for (id, (decl, _)) in self.unions.iter().enumerate() {
            found.push((decl.span, Found::Item(Item::Union(id))));
        }
        for (id, decl) in self.enums.iter().enumerate() {
            found.push((decl.span, Found::Item(Item::Enum(id))));
            for (i, (name, at)) in decl.members.iter().enumerate().filter(|(_, (_, at))| self.is_about(*at)) {
                found.push((*at, Found::Known(format!("{}.{name} = {i}", decl.name), Some(*at))));
            }
        }
        found.retain(|(at, _)| self.is_about(*at));
        self.question.as_mut().expect("there is one").found.extend(found);
    }

    // ---- names that could stand there ----

    /// Innermost first, so that a name that hides another comes before it.
    fn in_scope(&self) -> Vec<Offer> {
        let mut offers = Vec::new();
        let mut frame = Some(&self.f);
        while let Some(f) = frame {
            for local in f.visible.iter().rev().map(|l| &f.locals[*l]).filter(|local| !local.name.text().starts_with('(')) {
                let ty = match *self.types.kind(local.ty) {
                    T::Ref(inner) | T::Mut(inner) => inner,
                    _ => local.ty,
                };
                offers.push(Offer { name: local.name, text: format!("{}: {}", local.name, self.show(ty)), kind: Kind::Variable });
            }
            frame = f.outer.as_ref().map(|outer| outer.frame());
        }
        offers.extend(self.items_in_scope());
        offers
    }

    /// All that the module declares and imports, and what is there without that.
    fn items_in_scope(&self) -> Vec<Offer> {
        let core = self.scopes[0].iter().filter(|(_, named)| named.exported);
        let mut items: Vec<_> = self.scopes[self.module].iter().chain(core).map(|(name, named)| (*name, named.item)).collect();
        // Only so that the order does not change from one time to the next. The names of the module still come first.
        let own = self.scopes[self.module].len();
        items[..own].sort_by_key(|(name, _)| name.text());
        items[own..].sort_by_key(|(name, _)| name.text());
        items.into_iter().map(|(name, item)| self.offer_item(name, item)).collect()
    }

    fn offer_item(&self, name: Name, item: Item) -> Offer {
        let (text, kind) = match item {
            Item::Func(decl) => (self.head(decl), Kind::Function),
            Item::Struct(id) => (self.struct_head(id), Kind::Struct),
            Item::Enum(_) => (format!("enum {name}"), Kind::Enum),
            Item::Union(id) => (self.union_as_written(id), Kind::Union),
            Item::Const(_) => (format!("const {name}"), Kind::Constant),
        };
        Offer { name, text, kind }
    }

    /// Offers what can stand after `base` and a dot.
    fn offer_members(&mut self, base: Id<Expr>) {
        let offers = if let Some(id) = self.enum_name(base) {
            let e = self.enums[id];
            e.members.iter().enumerate().map(|(i, (name, _))| Offer { name: *name, text: format!("{}.{name} = {i}", e.name), kind: Kind::Member }).collect()
        } else if let Some(id) = self.struct_name(base) {
            self.methods(self.structs[id].methods.clone(), self.structs[id].module, true)
        } else if self.may_be_lazy(base) {
            CHAIN.iter().map(|text| Offer { name: Name::new(&text[..text.find('(').expect("all are methods")]), text: format!("Generator<T>.{text}"), kind: Kind::Method }).collect()
        } else {
            let Ok(base) = self.expr(base, None) else { return };
            self.members(self.types.payload(base.ty))
        };
        self.offer(offers);
    }

    /// What to add to "there is no `name` in a value of type `ty`", from the same list that an editor offers.
    pub(super) fn meant(&mut self, ty: Ty, name: Name) -> String {
        // What the library asks of a type, as `print` does with `format`, is no name that the program wrote.
        if self.modules[self.module].standard {
            return String::new();
        }
        if name.text() == "shift" && matches!(self.types.kind(ty), T::Struct(ARRAY, _)) {
            return "; it would move all other items, so count up the index of the first one instead, or write `remove(0)` if there are few".into();
        }
        let mut names: Vec<String> = self.members(ty).into_iter().map(|offer| offer.name.to_string()).filter(|other| !other.starts_with('_')).collect();
        // It says so itself that a function cannot be copied.
        if matches!(self.types.kind(ty), T::Function(..)) {
            names.retain(|other| other != "clone");
        }
        super::did_you_mean(name.text(), names)
    }

    fn members(&mut self, ty: Ty) -> Vec<Offer> {
        if ty == NEVER {
            return Vec::new();
        }
        let mut offers = Vec::new();
        if ty == STR {
            offers.push(Offer { name: Name::new("length"), text: LENGTH.into(), kind: Kind::Field });
        }
        for (name, field) in self.fields(ty).iter().flat_map(|fields| fields.iter()) {
            if self.home(ty).is_some_and(|home| self.can_see(*name, home)) && !self.types.is_abstract(ty) {
                offers.push(Offer { name: *name, text: format!("{}.{name}: {}", self.show(ty), self.show(*field)), kind: Kind::Field });
            }
        }
        if let T::Struct(id, _) = *self.types.kind(ty) {
            offers.extend(self.methods(self.structs[id].methods.clone(), self.structs[id].module, false));
        }
        // What all types of a union have can be called on it.
        if self.types.is_union(ty)
            && let Some((_, first)) = self.fields(ty).ok().and_then(|members| members.first().copied())
        {
            let shared = self.members(first).into_iter().filter(|offer| offer.kind == Kind::Method);
            offers.extend(shared.filter(|offer| self.members_have(ty, offer.name, Span::default()).unwrap_or(false)).collect::<Vec<_>>());
        }
        // As in `method`.
        let ty = if matches!(self.types.kind(ty), T::Enum(_)) || self.types.is_int_var(ty) { I64 } else { ty };
        for i in 0..self.extends.len() {
            let before = self.types.snapshot();
            if self.extended(i, ty).is_ok_and(|targs| targs.is_some()) {
                offers.extend(self.methods(self.extends[i].methods.clone(), self.extends[i].module, false));
            }
            self.types.rollback(before);
        }
        offers
    }

    /// The methods that a program can call here, on a value or on the type.
    fn methods(&self, methods: Range<usize>, module: usize, on_type: bool) -> Vec<Offer> {
        let usable = |decl: &usize| {
            let name = self.decls[*decl].func.name;
            self.is_static(*decl) == on_type && name.text() != "drop" && self.can_see(name, module)
        };
        methods.filter(usable).map(|decl| Offer { name: self.decls[decl].func.name, text: self.head(decl), kind: Kind::Method }).collect()
    }

    fn can_see(&self, name: Name, module: usize) -> bool {
        self.require_visible(name, module, Span::default()).is_ok()
    }

    // ---- putting it in words ----

    /// What was found, and where that was declared. Nothing if it has no type because of a mistake.
    fn describe(&mut self, found: Found) -> Option<(String, Option<Span>)> {
        Some(match found {
            Found::Local(name, ty, declared) => {
                let ty = self.types.resolve(ty);
                if ty == NEVER {
                    return None;
                }
                (format!("{name}: {}", self.show(ty)), Some(declared))
            }
            Found::Known(text, declared) => (text, declared),
            Found::Item(Item::Func(decl)) | Found::Method(decl) => (self.head(decl), Some(self.decls[decl].func.span)),
            Found::Item(Item::Struct(id)) => (self.struct_head(id), Some(self.structs[id].decl.span)),
            Found::Item(Item::Enum(id)) => (format!("enum {}", self.enums[id].name), Some(self.enums[id].span)),
            Found::Item(Item::Union(id)) => (self.union_as_written(id), Some(self.unions[id].0.span)),
            Found::Item(Item::Const(id)) => {
                let Constant { name, at, runs, table, .. } = self.constants[id];
                if runs && table.is_none() {
                    self.table(id).ok()?;
                }
                let ty = match self.constants[id].table {
                    Some((ty, _)) if runs => ty,
                    _ => self.constant(id).ok()?.ty,
                };
                let ty = self.types.resolve(ty);
                (format!("{name}: {}", self.show(ty)), Some(at))
            }
        })
    }

    fn struct_as_written(&self, id: usize) -> String {
        let decl = self.structs[id].decl;
        format!("{}{}", decl.name, params_as_written(&decl.tparams))
    }

    fn struct_head(&self, id: usize) -> String {
        let decl = self.structs[id].decl;
        format!("{} {}", if decl.interface { "interface" } else if decl.borrows { "ref struct" } else if decl.for_c { "extern struct" } else { "struct" }, self.struct_as_written(id))
    }

    fn union_as_written(&self, id: usize) -> String {
        let (decl, module) = self.unions[id];
        let ast = &self.modules[module].module.ast;
        let members: Vec<_> = decl.members.iter().map(|member| written(ast, *member)).collect();
        format!("type {}{} = {}", decl.name, params_as_written(&decl.tparams), members.join(" | "))
    }

    /// A function or method as it was declared, without its body. If it does not say what it returns, that is added.
    fn head(&self, decl: usize) -> String {
        let Decl { func, module, owner, .. } = self.decls[decl];
        let ast = &self.modules[module].module.ast;
        let mode = |mode| match mode {
            Mode::Borrow => "",
            Mode::Mut => "mut ",
            Mode::Own => "own ",
        };
        let this = func.params.first().filter(|p| p.ty.is_none());
        let place = match owner {
            Owner::None if func.body.is_none() => "extern function ".into(),
            Owner::None if func.generator => "function* ".into(),
            Owner::None => "function ".into(),
            Owner::Struct(id) => format!("{}.", self.struct_as_written(id)),
            Owner::Extend(e) => format!("{}.", written(ast, e.target)),
        };
        let how = match (this, owner) {
            (Some(this), _) => mode(this.mode),
            (None, Owner::None) => "",
            (None, _) => "static ",
        };
        let given = func.params.len() - usize::from(func.generator);
        let params = func.params[..given].iter().filter_map(|p| {
            let default = p.default.map_or(String::new(), |id| format!(" = {}", literal(ast, id)));
            Some(format!("{}{}: {}{default}", mode(p.mode), p.name, written(ast, p.ty?)))
        });
        let params = params.chain(func.variadic.then(|| "...".into())).collect::<Vec<_>>().join(", ");
        let yielded = func.params.last().filter(|_| func.generator).and_then(|give| give.ty).map(|ty| {
            let TyKind::Fn(signature) = ty.kind else { unreachable!("the parser made it one") };
            format!("Generator<{}>", written(ast, ast.types[ast.signatures[signature].params][0]))
        });
        let ret = yielded.or_else(|| func.ret.map(|t| written(ast, t))).or_else(|| if func.returns_value { self.found_return(decl) } else { Some("void".into()) });
        let ret = ret.map_or(String::new(), |ret| format!(": {ret}"));
        let throws = match func.error {
            Some(error) => format!(" throws {error}"),
            None if func.fails => " throws".into(),
            None => String::new(),
        };
        format!("{how}{place}{}{}({params}){ret}{throws}", func.name, params_as_written(&func.tparams))
    }

    /// The same for a method, without the type that has it.
    pub(super) fn method_head(&self, decl: usize) -> String {
        let (head, name) = (self.head(decl), self.decls[decl].func.name);
        let Some((before, after)) = head.split_once(&format!(".{name}")) else { return head };
        let how = ["mut ", "own ", "static "].into_iter().find(|how| before.starts_with(how)).unwrap_or("");
        format!("{how}{name}{after}")
    }

    /// What a function returns that does not say it, if that was found out.
    fn found_return(&self, decl: usize) -> Option<String> {
        let first = if self.tparams(decl).is_empty() {
            *self.instance_ids.get(&(decl, Vec::new()))?
        } else {
            self.instance_ids.iter().filter(|((of, _), _)| *of == decl).map(|(_, id)| *id).min()?
        };
        let State::Done(function) = &self.instances[first].state else { return None };
        (function.ret != NEVER && !self.types.has_vars(function.ret)).then(|| self.show(function.ret))
    }
}

fn params_as_written(params: &[TypeParam]) -> String {
    let names: Vec<_> = params.iter().map(|p| p.limit.map_or(p.name.to_string(), |(limit, _)| format!("{} extends {limit}", p.name))).collect();
    if names.is_empty() { String::new() } else { format!("<{}>", names.join(", ")) }
}

/// A type the way the program writes it.
fn written(ast: &Ast, t: TyExpr) -> String {
    let list = |types: List<TyExpr>| ast.types[types].iter().map(|t| written(ast, *t)).collect::<Vec<_>>().join(", ");
    let inner = |id: Id<TyExpr>| written(ast, ast.types[id]);
    match t.kind {
        TyKind::Name(name, args) if args.ids().next().is_none() => name.to_string(),
        TyKind::Name(name, args) => format!("{name}<{}>", list(args)),
        TyKind::Tuple(parts) => format!("[{}]", parts.ids().map(inner).collect::<Vec<_>>().join(", ")),
        TyKind::Array(item) if matches!(ast.types[item].kind, TyKind::Null(_)) => format!("({})[]", inner(item)),
        TyKind::Array(item) => format!("{}[]", inner(item)),
        TyKind::Fixed(item, length) if matches!(ast.types[item].kind, TyKind::Null(_)) => format!("({})[{length}]", inner(item)),
        TyKind::Fixed(item, length) => format!("{}[{length}]", inner(item)),
        TyKind::Null(value) => format!("{} | null", inner(value)),
        TyKind::Ref(target) => format!("ref {}", inner(target)),
        TyKind::Own(value) => format!("own {}", inner(value)),
        TyKind::Mut(value) => format!("mut {}", inner(value)),
        TyKind::ForC(id, true) => format!("({}) | null", written(ast, TyExpr { kind: TyKind::Fn(id), ..t })),
        TyKind::Fn(id) | TyKind::ForC(id, false) => {
            let Signature { params, ret, error } = ast.signatures[id];
            let throws = error.map_or(String::new(), |error| format!(" throws {error}"));
            format!("({}) => {}{throws}", list(params), inner(ret))
        }
    }
}

/// The default of a parameter.
fn literal(ast: &Ast, id: Id<Expr>) -> String {
    match ast.exprs[id].kind {
        ExprKind::Int(n) => n.to_string(),
        ExprKind::Float(n) => n.to_string(),
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Null => "null".into(),
        ExprKind::Str(text) => format!("{:?}", text.text()),
        ExprKind::Unary(_, a) => format!("-{}", literal(ast, a)),
        _ => "...".into(),
    }
}
