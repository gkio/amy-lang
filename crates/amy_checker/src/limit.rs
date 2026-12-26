//! Interfaces: what a type has to have to be used for `T` in `<T extends Shape>`. As in Go, no type says that it does.
//!
//! A function that only has such type parameters is checked where it is written, with a type for each of them that has the
//! methods of its interface and nothing else. It is still compiled for each type it is used with.

use super::*;

impl<'a> Checker<'a> {
    /// Whether it is a method of an interface, which has no body.
    pub(super) fn is_abstract(&self, decl: usize) -> bool {
        matches!(self.decls[decl].owner, Owner::Struct(id) if self.structs[id].decl.interface)
    }

    /// The interface that a type parameter written in `module` has to extend.
    fn interface(&self, param: &TypeParam, module: usize) -> Option<usize> {
        let (name, _) = param.limit?;
        let everywhere = || self.scopes.iter().take(EVERYWHERE.len()).find_map(|scope| scope.get(&name).filter(|n| n.exported));
        match self.scopes[module].get(&name).or_else(everywhere)?.item {
            Item::Struct(id) if self.structs[id].decl.interface => Some(id),
            _ => None,
        }
    }

    /// Reports what stands after an `extends` of the function and is no interface.
    pub(super) fn check_limits(&mut self, decl: usize) {
        let Decl { func, owner, module, .. } = self.decls[decl];
        for param in self.written_tparams(owner, func) {
            if let (Some((name, at)), None) = (param.limit, self.interface(param, module)) {
                self.errors.push(Diag::new(at, format!("`{name}` is not an interface, as in `interface {name} {{ area(): f64 }}`")));
            }
        }
    }

    /// The interfaces that the type parameters of a function extend, if it can be checked where it is written: all of them do.
    // ponytail: one that takes a function is only checked for the types it is used with. A kept function could stand for any, but
    // that cannot go to other threads, for example, where one that is passed can.
    pub(super) fn limits(&self, decl: usize) -> Option<Vec<usize>> {
        let Decl { func, owner, module, lends } = self.decls[decl];
        if lends || func.body.is_none() || self.modules[module].standard || func.params.iter().any(|p| p.takes_function()) {
            return None;
        }
        let limits: Option<Vec<_>> = self.written_tparams(owner, func).map(|param| self.interface(param, module)).collect();
        limits.filter(|limits| !limits.is_empty())
    }

    /// Checks the functions that `limits` is about, for any type that they could be used with. Nothing of that is part of the
    /// program.
    pub(super) fn definitions(&mut self) {
        let (first, spared) = (self.instances.len(), self.spared.len());
        for decl in 0..self.decls.len() {
            let Some(limits) = self.limits(decl) else { continue };
            // The argument tells apart two parameters that extend the same interface.
            let mut apart = VOID;
            let types = limits.into_iter().map(|id| {
                apart = self.types.add(T::Ptr(apart));
                self.types.add(T::Struct(id, vec![apart]))
            });
            let types = types.collect();
            self.instance(decl, types, Span::default());
        }
        self.functions(&mut first.clone());
        self.spared[spared..].iter_mut().for_each(|text| text.to = None);
        self.instances.truncate(first);
        self.lenders.written.retain(|(of, _)| !matches!(of, Of::Instance(id) if *id >= first));
        self.instance_ids.retain(|_, id| *id < first);
        self.works.retain(|id, _| *id < first);
        self.recursive.retain(|id| *id < first);
        self.shapes.drops.retain(|_, id| *id < first);
    }

    /// The signature of a method of an interface.
    pub(super) fn abstract_signature(&mut self, decl: usize) -> Res<Rc<Parameters>> {
        // Nobody passes a function here, so nothing stands for its type.
        self.signature(decl, &vec![VOID; self.tparams(decl).len()])
    }

    /// Checks that `t` has what `param` needs.
    pub(super) fn require_methods(&mut self, param: &TypeParam, module: usize, t: Ty, span: Span) -> Res<()> {
        let Some(id) = self.interface(param, module) else { return Ok(()) };
        for wanted in self.structs[id].methods.clone() {
            if let Some(problem) = self.differs(t, wanted, span)? {
                let interface = self.structs[id].decl.name;
                return err(span, format!("{} cannot be the `{}` that extends `{interface}`: {problem}", self.show(t), param.name));
            }
        }
        Ok(())
    }

    /// Why a call of `wanted`, a method of an interface, would not work with a `t`.
    fn differs(&mut self, t: Ty, wanted: usize, span: Span) -> Res<Option<String>> {
        let want = self.decls[wanted].func;
        let name = want.name;
        // What stands in for a method does not count.
        let found = self.find(t, name, span)?.filter(|(decl, _)| self.decls[*decl].func.name == name);
        let Some((decl, mut targs)) = found else {
            if self.types.is_union(t) {
                for (_, member) in self.fields(t)?.iter() {
                    if let Some(problem) = self.differs(*member, wanted, span)? {
                        return Ok(Some(format!("it can be {}, and {problem}", self.show(*member))));
                    }
                }
                return Ok(None);
            }
            return Ok(Some(format!("it has no method `{}`", self.method_head(wanted))));
        };
        let func = self.decls[decl].func;
        let other = Some(format!("its `{}` is not `{}`", self.method_head(decl), self.method_head(wanted)));
        if self.is_static(decl) || !func.tparams.is_empty() || func.params.len() != want.params.len() {
            return Ok(other);
        }
        targs.resize(self.tparams(decl).len(), VOID);
        let (has, needs) = (self.signature(decl, &targs)?, self.abstract_signature(wanted)?);
        let ret = match has.ret {
            Some(ret) => ret,
            None => self.inferred_return(decl, &targs, span)?,
        };
        let same = |c: &mut Self, a: Ty, b: Ty| c.types.resolve(a) == c.types.resolve(b);
        let mut fits = has.functions.len() == needs.functions.len() && (ret == NEVER || same(self, ret, needs.ret.expect("an interface says it")));
        for (a, b) in has.types.iter().zip(&needs.types).skip(1) {
            fits &= same(self, *a, *b);
        }
        for (a, b) in has.functions.iter().zip(&needs.functions) {
            fits &= a.params.len() == b.params.len() && same(self, a.ret, b.ret) && a.error.is_some() == b.error.is_some();
            for (a, b) in a.params.iter().zip(&b.params) {
                fits &= same(self, a.0, b.0) && a.1 == b.1;
            }
        }
        if !fits {
            return Ok(other);
        }
        if self.can_fail(decl, &targs) && !want.fails {
            return Ok(Some(format!("its `{name}` can fail; if that is right, add `throws` to the interface")));
        }
        for (i, (p, w)) in func.params.iter().zip(&want.params).enumerate() {
            let of = if i == 0 { t } else { needs.types[i] };
            // What only looks at `this` can also be called where it could be changed or taken over.
            if self.mode(p, of) != w.mode && !(i == 0 && self.mode(p, of) == Mode::Borrow) {
                let (does, how) = match self.mode(p, of) {
                    Mode::Borrow => ("only looks at", ""),
                    Mode::Mut => ("changes", "mut "),
                    Mode::Own => ("takes over", "own "),
                };
                let (what, word) = if i == 0 { ("what it is called on".into(), name) } else { (format!("`{}`", p.name), w.name) };
                return Ok(Some(format!("its `{name}` {does} {what}; if that is right, write `{how}{word}` in the interface")));
            }
        }
        Ok(None)
    }
}
