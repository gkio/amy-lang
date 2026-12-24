//! Parts of a file with tests, each a program of its own, so that several threads can compile the file.
use super::{Checker, Entry, Loaded, Local, Res, node};
use amy_ast::{Bind, Mode, Stmt, StmtKind};
use amy_common::source::{Span, err};
use amy_hir::{E, Intrinsic, K};
use amy_hir::types::{BOOL, I64, T, U8, VOID};

impl Checker<'_> {
    /// Some of the statements at the top level of a file with tests. The values that all of them can use are made by the first
    /// part, which has the others run before it frees them. An error can also mean that the file has to stay in one piece.
    pub(super) fn part_of_file(&mut self, entry: &Entry, statements: &[&Stmt], tests: usize) -> Res<Vec<E>> {
        // What has to be done before the program ends would only be done for the part that a test ends.
        let cleans_up = |loaded: &&Loaded| self.sources.path(loaded.source) == "std/cleanup/registry.amy";
        if let (Some(_), Some(first)) = (self.modules.iter().copied().find(cleans_up), statements.first()) {
            return self.in_one_piece(first.span);
        }
        let is_let = |stmt: &&Stmt| matches!(stmt.kind, StmtKind::Let { .. });
        let (values, statements) = statements.split_at(statements.iter().take_while(|stmt| is_let(stmt)).count());
        let first = entry.from == 0;
        let (mut code, mut shared) = (Vec::new(), Vec::new());
        for (number, stmt) in (0..).zip(values) {
            let let_ = self.stmt_node(**stmt)?;
            let span = stmt.span;
            let (StmtKind::Let { bind: Bind::Const, .. }, K::Let(l, Some(init))) = (&stmt.kind, &let_.k) else { return self.in_one_piece(span) };
            let (l, is_place) = (*l, init.is_place());
            let Local { name, ty, binding, .. } = self.f.locals[l];
            // If it is a part of another value, a test could change that.
            if is_place || self.types.is_borrow(ty) {
                return self.in_one_piece(span);
            }
            if first {
                code.push(let_);
                shared.push((l, ty));
                continue;
            }
            // What makes the value was only needed for its type.
            code.push(node(K::If(node(K::Bool(false), BOOL, span).into(), node(K::Block(vec![let_]), VOID, span).into(), node(K::Block(Vec::new()), VOID, span).into()), VOID, span));
            let pointer = self.types.add(T::Ptr(ty));
            let start = self.tell(tests, "shared", vec![ty], vec![node(K::Int(number), I64, span)], pointer);
            let place = node(K::Index(start.into(), node(K::Int(0), I64, span).into()), ty, span);
            let by_value = self.passed(ty, Mode::Borrow) == ty;
            let value = if by_value { place } else { self.borrow(place, false) };
            let local = self.declare(name, value.ty, binding, span);
            code.push(node(K::Let(local, Some(value.into())), VOID, span));
        }
        // Anything else could end the file, or make something that later statements use.
        if let Some(other) = statements.iter().find(|stmt| !matches!(stmt.kind, StmtKind::Expr(_))) {
            return self.in_one_piece(other.span);
        }
        let source = self.modules[entry.file].source;
        let own = entry.starts(source.text.len());
        for stmt in statements.iter().filter(|stmt| own.contains(&((stmt.span.lo - source.base) as usize))) {
            code.push(self.stmt_node(**stmt)?);
        }
        if first {
            let bytes = self.types.add(T::Ptr(U8));
            for (l, ty) in shared {
                let pointer = self.types.add(T::Ptr(ty));
                let address = node(K::Intrinsic(Intrinsic::Address, ty, vec![node(K::Local(l), ty, Span::default())]), pointer, Span::default());
                code.push(self.tell(tests, "share", Vec::new(), vec![node(K::Cast(address.into()), bytes, Span::default())], VOID));
            }
            code.push(self.tell(tests, "rest", Vec::new(), Vec::new(), VOID));
        }
        Ok(code)
    }

    fn in_one_piece<R>(&self, span: Span) -> Res<R> {
        err(span, "this file has to stay in one piece")
    }
}
