//! `source(): string { return this.text }` gives its caller a text of its own, so each call copies all of it. Most callers
//! only look at it. For those there is a second version of such a function, which returns a borrow as if it said `: ref string`.
//!
//! This is a step of its own, after the whole program was found to be right, so it can never be the reason for a mistake. It goes
//! through the ownership pass once more with functions that call others for a text, as they were before that pass. Calls
//! whose result is only looked at, or gets a name, use the version that lends. What the text is a part of can be in the way then,
//! because it changes, moves or ends too early. Such a call goes to the function as it is written, which copies.
//!
//! Nothing here decides whether that is safe. It only writes down what the program would be if somebody had written `: ref string`:
//! `return x` becomes `return &x`, a call becomes `*call`, and the ownership pass checks that as it checks any program. A name
//! that changes later cannot be one of a borrow, but a `const` text never does, or the program would have been refused. Others
//! rely on what a function changes, and on what an arrow function uses of the variables around it. Both are compared, and if the new
//! code does anything else there, the function stays as it was.
//!
//! There is a version that lends if all that the function returns belongs to parameters that it only reads, or to the program
//! itself. Nothing is lent where raw pointers are used, since nobody can tell there how long a text is needed. Nor is it in a
//! function that starts tasks or handles errors: that is where a text would have to outlive most, and little is gained. The
//! library says `ref string` itself where that matters.
use super::*;

/// How often a function is tried, each time without the calls that were in the way.
const TRIES: usize = 6;

/// How many functions in a row can lend a text because the next one does.
const MOST_PASSED_ON: usize = 100;

/// Texts up to this length need no memory of their own.
const SHORT: usize = 23;

/// A function as it was before the ownership pass.
pub(super) struct Written {
    decl: Option<usize>,
    params: Vec<L>,
    ret: Ty,
    locals: Vec<Local>,
    code: E,
    /// What the ownership pass needs to know about its frame.
    failing: usize,
    followed: Set<Span>,
    /// What it uses of the variables around it, which the function there relies on.
    used: Used,
}

/// Which function that is: an instance, or one of those that run.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Of {
    Instance(usize),
    Main(usize),
}

/// The versions that lend their texts.
#[derive(Default)]
pub(super) struct Lenders {
    /// The function that `finish` was last done with, if this has anything to do with it.
    pub last: Option<Written>,
    pub written: Vec<(Of, Rc<Written>)>,
    /// For each instance asked for so far, its other version if there is one.
    of: Map<usize, Option<usize>>,
    /// All of those versions.
    all: Set<usize>,
    /// How many functions wait until it is known whether the next one lends.
    waiting: usize,
}

/// Whether some `return` in the body of a function gives a text that is put together there, which can be seen before anything is
/// checked. Then all that call it do not have to be kept for the case that it lends its text.
fn makes_text(ast: &Ast, body: Block) -> bool {
    body.ids().any(|stmt| match ast.stmts[stmt].kind {
        StmtKind::Return(Some(value)) => matches!(ast.exprs[value].kind, ExprKind::Template(_) | ExprKind::Binary(..)),
        StmtKind::If(_, a, b) => makes_text(ast, a) || makes_text(ast, b),
        _ => false,
    })
}

impl Checker<'_> {
    /// Keeps a function as it is written, if it could lend its text or uses one that another function could.
    pub(super) fn note_written(&mut self, decl: Option<usize>, params: &[L], ret: Ty, locals: &[Local], code: &E) {
        // Another attempt follows if something new is implied.
        let wanted = !self.only_mistakes && self.found.is_empty() && self.errors.is_empty();
        let lends = ret == STR && decl.is_some_and(|decl| self.may_lend(decl));
        self.lenders.last = (wanted && (lends || self.asks_for_text(code)) && !self.is_raw(code)).then(|| Written {
            decl,
            params: params.to_vec(),
            ret,
            locals: locals.to_vec(),
            code: code.clone(),
            failing: self.f.failing,
            followed: self.f.followed.clone(),
            used: Used::default(),
        });
    }

    /// Says which function the last one is, right after the ownership pass.
    pub(super) fn name_written(&mut self, of: Of) {
        if let Some(written) = self.lenders.last.take() {
            let used = self.used.clone();
            self.lenders.written.push((of, Written { used, ..written }.into()));
        }
    }

    /// Calls versions of functions that lend their text wherever that is enough. The program is right.
    pub(super) fn lend_texts(&mut self, mains: &mut [Function]) {
        let mut next = self.instances.len();
        for (of, written) in self.lenders.written.clone() {
            let Some((locals, code)) = self.asks_lender(&written.code).then(|| self.own_lent(&written, false)).flatten() else { continue };
            let before = match of {
                Of::Main(i) => &mains[i],
                Of::Instance(id) => match &self.instances[id].state {
                    State::Done(function) => function,
                    _ => unreachable!("the program is right"),
                },
            };
            let after = Function { params: before.params.clone(), locals, code, ..*before };
            // Its callers rely on what it leaves alone.
            if !self.changes_no_more(before, &after) {
                continue;
            }
            match of {
                Of::Main(i) => mains[i] = after,
                Of::Instance(id) => self.instances[id].state = State::Done(after.into()),
            }
        }
        // Copies of texts, if there were none so far.
        self.functions(&mut next);
    }

    /// Takes a function through the ownership pass with calls that lend their texts, and as the version that lends its own if it
    /// `returns` a borrow. `None` if there is nothing to gain, or if that does not work.
    fn own_lent(&mut self, written: &Written, returns: bool) -> Option<(Vec<Local>, E)> {
        // What has to be a copy here. In the function as it is written, it has a text of its own already.
        let mut copied = Vec::new();
        let mut done = None;
        for _ in 0..TRIES {
            let (mut code, mut names) = (written.code.clone(), Vec::new());
            let found = self.use_lenders(&mut code, &written.locals, returns, false, &mut names);
            if !found && !returns {
                break;
            }
            self.f = Frame { failing: written.failing, followed: written.followed.clone(), ..Frame::new(VOID) };
            let owned = self.own(written.decl, &written.params, written.locals.clone(), &mut code);
            // All functions are done, so what they change is known.
            self.settle_spared(&mut Map::default());
            let mut more: Vec<Implied> = self.found.drain().collect();
            if more.is_empty() {
                if let Ok(locals) = owned {
                    done = (self.used == written.used).then_some((locals, code));
                    break;
                }
                // Perhaps it works if only calls whose result has no name lend it.
                more.extend(names.into_iter().map(Implied::Copied));
            }
            if more.is_empty() || !more.iter().all(|implied| matches!(implied, Implied::Copied(_) | Implied::Taken(_))) {
                break;
            }
            self.implied.extend(more.iter().copied());
            copied.extend(more);
        }
        for implied in copied {
            self.implied.remove(&implied);
        }
        done
    }

    /// The version of a function that lends the text it returns, if there can be one.
    fn lender(&mut self, id: usize) -> Option<usize> {
        if let Some(known) = self.lenders.of.get(&id) {
            return *known;
        }
        // One that returns what it gets from itself does not lend.
        self.lenders.of.insert(id, None);
        let (_, written) = self.lenders.written.iter().find(|(of, _)| *of == Of::Instance(id))?.clone();
        if written.ret != STR || !written.decl.is_some_and(|decl| self.may_lend(decl)) || self.lenders.waiting == MOST_PASSED_ON {
            return None;
        }
        self.lenders.waiting += 1;
        let (mut lent, mut parts) = (written.params.clone(), false);
        // While the text is in use, nobody could look at what the function got to change.
        let changes = written.params.iter().any(|l| matches!(self.types.kind(written.locals[*l].ty), T::Mut(_)));
        let lends = !changes && self.returns_lent(&written.code, &written.locals, &mut lent, &mut parts) && parts;
        if lends {
            self.asks_lender(&written.code);
        }
        self.lenders.waiting -= 1;
        let (locals, code) = lends.then(|| self.own_lent(&written, true)).flatten()?;
        let Instance { name, user, decl, depth, by, .. } = &self.instances[id];
        let ret = self.types.add(T::Ref(STR));
        let state = State::Done(Box::new(Function { params: written.params.clone(), ret, locals, code, fails: false, repeats: false }));
        let version = Instance { name: name.clone(), user: *user, state, decl: *decl, depth: *depth, by: *by };
        let new = self.instances.len();
        self.instances.push(version);
        self.lenders.of.insert(id, Some(new));
        self.lenders.all.insert(new);
        Some(new)
    }

    /// Whether this is the version of another function that lends its text.
    pub(super) fn is_lender(&self, id: usize) -> bool {
        self.lenders.all.contains(&id)
    }

    /// Whether what a function says about itself allows a version that lends its text.
    fn may_lend(&self, decl: usize) -> bool {
        let Decl { func, module, lends, .. } = self.decls[decl];
        let ast = &self.modules[module].module.ast;
        !(lends || func.fails || func.generator || self.modules[module].standard || func.params.iter().any(|p| p.mode == Mode::Mut)) && func.body.is_some_and(|body| !makes_text(ast, body))
    }

    /// Whether something in `e` calls a function for a text that it may lend.
    fn asks_for_text(&self, e: &E) -> bool {
        let mut found = matches!(e.k, K::Call(Callee::Fn(id), _) if e.ty == STR && self.instances[id].decl.is_some_and(|decl| self.may_lend(decl)));
        e.each(&mut |child| found = found || self.asks_for_text(child));
        found
    }

    /// Whether something in `e` calls a function that lends its text. Finds that out for all that are called.
    fn asks_lender(&mut self, e: &E) -> bool {
        let mut found = matches!(e.k, K::Call(Callee::Fn(id), _) if e.ty == STR && self.lender(id).is_some());
        e.each(&mut |child| found |= self.asks_lender(child));
        found
    }

    /// Whether raw pointers or functions of C are used in `e`, tasks are started, or errors are handled, which is done with pointers.
    fn is_raw(&self, e: &E) -> bool {
        let starts_tasks = matches!(e.k, K::Call(Callee::Fn(id), _) if self.works.contains_key(&id));
        let mut raw = starts_tasks || matches!(self.types.kind(e.ty), T::Ptr(_)) || matches!(e.k, K::Call(Callee::Extern(_), _));
        e.each(&mut |child| raw = raw || self.is_raw(child));
        raw
    }

    /// Whether every `return` in `e` gives a part of something in `lent`, to which this adds each name for one. Sets `parts`
    /// if one of them is more than a text that stands there. The ownership pass makes sure of it.
    fn returns_lent(&mut self, e: &E, locals: &[Local], lent: &mut Vec<L>, parts: &mut bool) -> bool {
        if let K::Return(Some(value)) = &e.k {
            *parts |= !matches!(value.k, K::Str(_));
            return self.is_lent(value, lent);
        }
        if let K::Let(l, Some(init)) = &e.k
            && let Binding::Const | Binding::Fixed = locals[*l].binding
            && self.is_lent(init, lent)
        {
            lent.push(*l);
        }
        let mut all = true;
        e.each(&mut |child| all = all && self.returns_lent(child, locals, lent, parts));
        all
    }

    fn is_lent(&mut self, e: &E, lent: &mut Vec<L>) -> bool {
        match &e.k {
            // A longer one would have to be copied where somebody keeps the result, and is not when it is returned.
            K::Str(text) => text.text().len() <= SHORT,
            K::Table(_) => true,
            K::Local(l) => lent.contains(l),
            K::Index(array, _) if matches!(self.types.kind(array.ty), T::Ptr(_)) => false,
            K::Field(whole, _) | K::Index(whole, _) | K::Member(whole, _) | K::Deref(whole) | K::Choice(_, whole) | K::Borrow(whole, false) => self.is_lent(whole, lent),
            K::If(_, a, b) => self.is_lent(a, lent) && self.is_lent(b, lent),
            // `a ?? b`
            K::Seq(code, result) => {
                let named = code.iter().all(|stmt| {
                    let K::Let(l, Some(init)) = &stmt.k else { return false };
                    let part = self.is_lent(init, lent);
                    lent.push(*l);
                    part
                });
                named && self.is_lent(result, lent)
            }
            K::Call(Callee::Fn(id), args) => {
                let of_core = self.instances[*id].decl.is_some_and(|decl| self.decls[decl].module == 0);
                let lends = if e.ty == STR { self.lender(*id).is_some() } else { of_core && self.types.borrows(e.ty) };
                lends && args.iter().any(|arg| self.types.borrows(arg.ty)) && args.iter().all(|arg| !self.types.borrows(arg.ty) || self.is_lent(arg, lent))
            }
            _ => e.ty == NEVER,
        }
    }

    /// Whether `e` can be borrowed without a new value that has to be kept, once its calls lend their texts.
    fn can_borrow(&self, e: &E) -> bool {
        match &e.k {
            K::If(_, a, b) => self.can_borrow(a) && self.can_borrow(b),
            K::Seq(_, result) => self.can_borrow(result),
            K::Call(Callee::Fn(id), _) => e.ty == STR && self.version(*id).is_some() && !self.implied.contains(&Implied::Copied(e.span)),
            K::Str(_) => true,
            _ => e.is_place() || e.ty == NEVER,
        }
    }

    /// The version of a function that lends its text, if it is known by now that there is one.
    fn version(&self, id: usize) -> Option<usize> {
        self.lenders.of.get(&id).copied().flatten()
    }

    /// Calls the versions that lend their texts in `e`, wherever the text is only `read`. Returns whether there is such a call,
    /// and adds each `const` that holds the result of one to `names`. If the function `returns` a borrow, so does each `return`.
    fn use_lenders(&mut self, e: &mut E, locals: &[Local], returns: bool, read: bool, names: &mut Vec<Span>) -> bool {
        let (read, span) = (read && self.can_borrow(e), e.span);
        let mut found = false;
        match &mut e.k {
            K::Call(callee, args) => {
                args.iter_mut().for_each(|arg| found |= self.use_lenders(arg, locals, returns, false, names));
                if read
                    && let Callee::Fn(id) = callee
                    && let Some(version) = self.version(*id)
                {
                    (*id, e.ty, found) = (version, self.types.add(T::Ref(STR)), true);
                    let call = std::mem::replace(e, node(K::Void, STR, span));
                    e.k = K::Deref(call.into());
                }
            }
            K::Let(l, Some(init)) => {
                let Local { ty, binding, span, .. } = locals[*l];
                let borrows = ty == STR && binding == Binding::Const && !self.implied.contains(&Implied::Copied(span));
                found = self.use_lenders(init, locals, returns, borrows, names);
                if found && borrows {
                    names.push(span);
                }
            }
            K::Return(Some(value)) if returns && value.ty == STR => {
                found = self.use_lenders(value, locals, returns, true, names);
                let (ty, span) = (self.types.add(T::Ref(STR)), value.span);
                let text = std::mem::replace(&mut **value, node(K::Void, STR, span));
                **value = node(K::Borrow(text.into(), false), ty, span);
            }
            K::If(cond, a, b) => {
                found = self.use_lenders(cond, locals, returns, false, names);
                found |= self.use_lenders(a, locals, returns, read, names);
                found |= self.use_lenders(b, locals, returns, read, names);
            }
            K::Seq(code, result) => {
                code.iter_mut().for_each(|stmt| found |= self.use_lenders(stmt, locals, returns, false, names));
                found |= self.use_lenders(result, locals, returns, read, names);
            }
            _ => {
                let mut read = matches!(e.k, K::Borrow(_, false) | K::Field(..) | K::Index(..) | K::Member(..) | K::Deref(_) | K::IsMember(..));
                // The index comes after the array that it is for.
                e.each_mut(&mut |child| found |= self.use_lenders(child, locals, returns, std::mem::take(&mut read), names));
            }
        }
        found
    }
}
