//! Groups of tasks. What a task borrows has to stay until the task is over, so a group ends before anything that its
//! block declared goes away. On every way out of the block, this calls the method of the group that waits for the
//! tasks. `own` then knows from those calls how long the tasks use what they borrow.
use super::{node, Checker, Implied, Item, Owner};
use amy_ast::{Expr, ExprKind, TyExpr, TyKind};
use amy_ast::intern::Name;
use amy_common::pool::Id;
use amy_common::source::{err, Res, Span};
use amy_hir::{Binding, Intrinsic, E, K, L};
use amy_hir::types::{Ty, BOOL, NEVER, T, VOID};

/// A group whose block is not over yet.
#[derive(Clone, Copy)]
pub(super) struct Group {
    local: L,
    /// The call that made it.
    span: Span,
    /// Whether a task that can fail was started so far.
    fails: bool,
    /// Whether something further up leaves its block, at a time when it could not fail yet.
    left: bool,
    /// How many `try` with a handler, and how many loops, are around it.
    catches: usize,
    pub loops: usize,
}

/// What a method of the standard library means for the borrows of a task.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Work {
    /// The second argument goes on running with everything it borrows,
    Starts,
    /// until this returns,
    Joins,
    /// or this, for all tasks of the group.
    Ends,
}

impl Checker<'_> {
    /// What a call of the function `decl` does to tasks, if anything.
    pub(super) fn work(&self, decl: usize) -> Option<Work> {
        let Owner::Struct(id) = self.decls[decl].owner else { return None };
        match (self.task_struct(id)?, self.decls[decl].func.name.text()) {
            ("Group", "run" | "thread" | "task") => Some(Work::Starts),
            ("Group", "_end" | "_join" | "_fail") => Some(Work::Ends),
            ("Task", "join") => Some(Work::Joins),
            _ => None,
        }
    }

    /// The name of a struct that programs can only use as the variable of a block.
    pub(super) fn task_struct(&self, id: usize) -> Option<&'static str> {
        let name = self.structs[id].decl.name.text();
        (self.modules[self.structs[id].module].standard && ["Group", "Task"].contains(&name)).then_some(name)
    }

    pub(super) fn is_group(&self, t: Ty) -> bool {
        matches!(self.types.kind(t), T::Struct(id, _) if self.task_struct(*id) == Some("Group"))
    }

    /// Checks that the program may write the type of the struct `id` here. Values of these two stay in their block.
    pub(super) fn require_writable(&self, id: usize, span: Span) -> Res<()> {
        match self.task_struct(id) {
            Some(name) if !self.modules[self.module].standard => {
                let use_ = if name == "Group" { "; make one with `const group = new Group()`" } else { ", which can join it or leave that to the group" };
                err(span, format!("a {} stays in the block that made it{use_}", name.to_lowercase()))
            }
            _ => Ok(()),
        }
    }

    /// Whether an expression is `new Group()`.
    pub(super) fn makes_group(&self, id: Id<Expr>) -> bool {
        let ExprKind::New(ty, _) = self.ast().exprs[id].kind else { return false };
        let TyExpr { kind: TyKind::Name(name, _), .. } = self.ast().types[ty] else { return false };
        matches!(self.lookup(name), Some(Item::Struct(id)) if self.task_struct(id) == Some("Group"))
    }

    /// `const group = new Group()`
    pub(super) fn open_group(&mut self, name: Id<Expr>, init: Id<Expr>, span: Span) -> Res<E> {
        let Expr { kind: ExprKind::New(ty, args), span: made } = self.ast().exprs[init] else { unreachable!("`makes_group` is true") };
        let named = self.ast().types[ty];
        self.look_at_type(named);
        let TyKind::Name(group, _) = named.kind else { unreachable!("`makes_group` is true") };
        if args.ids().next().is_some() {
            return err(made, "`new Group()` takes no arguments");
        }
        let Some(Item::Struct(id)) = self.lookup(group) else { unreachable!("`makes_group` is true") };
        // What the group knows about its tasks is in the frame of this function, which outlives them.
        let ty = self.types.add(T::Struct(id, Vec::new()));
        let pointer = self.fields(ty)?[0].1;
        let T::Ptr(state) = *self.types.kind(pointer) else { unreachable!("a group is a pointer") };
        let address = self.place_for(state, pointer, made);
        let value = self.call_static(id, Vec::new(), "new", vec![address], made)?;
        let (name, at) = self.declared(name);
        let local = self.declare(name, value.ty, Binding::Const, span);
        self.introduce(local, at);
        self.f.groups.push(Group { local, span: made, fails: false, left: false, catches: self.f.catches, loops: self.f.loops.len() });
        Ok(node(K::Let(local, Some(value.into())), VOID, span))
    }

    /// The address of a new variable that the program does not see. Nothing is in it yet.
    fn place_for(&mut self, ty: Ty, pointer: Ty, span: Span) -> E {
        let place = self.declare(Name::new("(hidden)"), ty, Binding::Let, span);
        node(K::Intrinsic(Intrinsic::Address, ty, vec![node(K::Local(place), ty, span)]), pointer, span)
    }

    /// The local that `id` names, if that is a group.
    pub(super) fn group_named(&mut self, id: Id<Expr>) -> Res<Option<L>> {
        let Expr { kind: ExprKind::Ident(name), span } = self.ast().exprs[id] else { return Ok(None) };
        let Some(l) = self.local(name).filter(|l| self.is_group(self.f.locals[*l].ty)) else { return Ok(None) };
        if self.f.locals[l].binding == Binding::Captured {
            return err(span, format!("only the function that makes `{name}` can use it, because its tasks end there; make another group in here"));
        }
        Ok(Some(l))
    }

    /// Checks that `l` is not a group, which is only good for calling its methods.
    pub(super) fn require_no_group(&self, l: L, span: Span) -> Res<()> {
        if self.is_group(self.f.locals[l].ty) {
            return err(span, format!("`{}` stays in its block; it can only start tasks and cancel them there", self.f.locals[l].name));
        }
        Ok(())
    }

    /// Checks what the program calls on a group. The call has been checked like any other.
    pub(super) fn group_called(&mut self, l: L, call: &mut E, name: Name) -> Res<()> {
        let i = self.f.groups.iter().position(|g| g.local == l).expect("it is only visible in its block");
        let group = self.f.groups[i];
        let fails = matches!(call.k, K::Check(..));
        // A task that starts at most once while the group is open can be in the frame of this function.
        if name.text() == "run" && self.f.loops[group.loops..].iter().all(Option::is_none) {
            let made = match &mut call.k {
                K::Check(made, ..) => &mut made.k,
                made => made,
            };
            let K::Call(_, args) = made else { unreachable!("a method was called") };
            let place = args.last_mut().expect("`run` has a parameter for this");
            if let (K::Null, T::Ptr(block)) = (&place.k, self.types.kind(place.ty)) {
                *place = self.place_for(*block, place.ty, place.span);
            }
        }
        if !fails {
            return Ok(());
        }
        if group.catches != self.f.catches {
            let what = if ["cancel", "limit"].contains(&name.text()) { "this makes" } else { "if this task fails, it makes" };
            return err(call.span, format!("{what} the whole group fail where its block ends, not here; put the `catch` around that block"));
        }
        self.f.groups[i].fails = true;
        // A way out further up may come after this in another round of a loop.
        if group.left {
            self.imply(Implied::Fails(group.span));
        }
        Ok(())
    }

    /// Ends the groups after the first `outer`, innermost first. Those after the first `done` have come to the end of
    /// their blocks, and the program leaves the others early.
    pub(super) fn end_groups(&mut self, outer: usize, done: usize, span: Span) -> Res<Vec<E>> {
        let mut open = self.f.groups.clone();
        let mut code = Vec::new();
        for (i, group) in open.iter_mut().enumerate().skip(outer).rev() {
            // An error of this one is a matter for those around it.
            self.f.groups.truncate(i);
            code.push(self.end_group(*group, i < done, span)?);
            group.left |= !group.fails;
        }
        self.f.groups = open;
        Ok(code)
    }

    fn end_group(&mut self, group: Group, early: bool, span: Span) -> Res<E> {
        let span = if early { span } else { group.span };
        // In a function that only fails if one it was given does, `run` was checked for that.
        let may_fail = group.fails || early && self.implied.contains(&Implied::Fails(group.span));
        let fails = may_fail && (self.f.fails || group.catches > 0);
        if fails && group.catches != self.f.catches {
            return err(span, "this would end the group inside of a `try` that is in its block, which then gets the errors of the tasks; leave the `try` first");
        }
        let name = if fails { "_end" } else { "_join" };
        self.on_group(group, name, node(K::Bool(early), BOOL, span), span)
    }

    /// Calls a method that programs cannot.
    fn on_group(&mut self, group: Group, method: &'static str, arg: E, span: Span) -> Res<E> {
        let ty = self.f.locals[group.local].ty;
        let T::Struct(id, _) = *self.types.kind(ty) else { unreachable!("a group is a struct") };
        let marked = std::mem::replace(&mut self.f.marked, true);
        let home = self.structs[id].module;
        let call = self.within(home, Vec::new(), |c| c.call_method(node(K::Local(group.local), ty, span), method, vec![arg], span));
        self.f.marked = marked;
        call
    }

    /// Ends the groups that an error leaves, which can replace it by one that came before.
    pub(super) fn fail_groups(&mut self, error: L, span: Span) -> Res<Vec<E>> {
        let ty = self.f.locals[error].ty;
        let (open, catches) = (self.f.groups.clone(), self.f.catches);
        let mut code = Vec::new();
        for group in open.iter().rev().filter(|g| g.catches == catches) {
            let first = self.on_group(*group, "_fail", node(K::Local(error), ty, span), span)?;
            code.push(node(K::Assign(node(K::Local(error), ty, span).into(), first.into()), VOID, span));
        }
        Ok(code)
    }

    /// `return` with groups around it, of which those after the first `done` have come to the end of their blocks.
    pub(super) fn return_from_groups(&mut self, value: Option<E>, done: usize, span: Span) -> Res<E> {
        let mut code = Vec::new();
        let value = match value {
            // Tasks may still use a variable, but no longer once they are over.
            Some(value) if is_variable(&value) => Some(value),
            Some(value) if value.ty == VOID || value.ty == NEVER => {
                code.push(value);
                None
            }
            Some(value) => Some(self.keep(value, Binding::Let, &mut code)),
            None => None,
        };
        code.extend(self.end_groups(0, done, span)?);
        code.push(node(K::Return(value.map(Box::new)), NEVER, span));
        Ok(node(K::Block(code), NEVER, span))
    }
}

/// Whether evaluating `e` does nothing but find a variable, or a part of one.
fn is_variable(e: &E) -> bool {
    match &e.k {
        K::Local(_) | K::Int(_) => true,
        K::Field(base, _) | K::Member(base, _) | K::Deref(base) | K::Borrow(base, _) => is_variable(base),
        K::Index(base, i) => is_variable(base) && is_variable(i),
        _ => false,
    }
}
