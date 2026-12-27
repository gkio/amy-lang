//! What other threads may use. Handing a value over and sharing it are two questions: a function that changes an
//! outer variable can move to another thread, but two threads must not run it at once. Both follow from what a type
//! is made of, so nobody has to declare them.
use super::group::Work;
use super::{Checker, Decl};
use amy_common::source::{Diag, Res, Span};
use amy_hir::types::{Ty, ARRAY, MAP, STRING, T};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Way {
    /// Another thread gets it, and this one no longer uses it.
    Moved,
    /// Several threads read it at the same time.
    Shared,
}
use Way::*;

/// What happens to a value of each type argument of `parallelMap`, of `serve`, and of the methods that start a
/// task. The types of functions come last.
const MAP_WAYS: &[Way] = &[Shared, Moved, Moved, Shared];
const SERVE_WAYS: &[Way] = &[Moved, Shared];
const TASK_WAYS: &[Way] = &[Moved, Moved, Moved, Moved];

impl Checker<'_> {
    /// Checks a call of one of these functions, once the types are known.
    pub(super) fn check_start(&mut self, decl: usize, targs: &[Ty], span: Span) -> Res<()> {
        let Decl { func, module, .. } = self.decls[decl];
        let ways = match self.work(decl) {
            Some(Work::Starts) => TASK_WAYS,
            _ if !self.modules[module].standard => return Ok(()),
            _ if func.name.text() == "parallelMap" => MAP_WAYS,
            _ if func.name.text() == "serve" => SERVE_WAYS,
            _ if func.name.text() == "atEnd" => TASK_WAYS,
            _ => return Ok(()),
        };
        // The threads that share the processors must not wait for each other's tasks: all of them could.
        let shared = ["run", "parallelMap"].contains(&func.name.text()).then(|| func.name.text());
        for (t, way) in targs.iter().zip(ways) {
            if let (Some(name), true) = (shared, self.holds(*t, &|c, t| matches!(t, T::Struct(id, _) if c.is_end(*id) || c.is_shared(*id, "Mutex")))) {
                let msg = format!("`{name}` is for work that never waits, and this gives it a mutex, a connection or an end of a channel; use `task` or `thread`");
                return Err(Diag::new(span, msg));
            }
            if let T::Closure(id, _) = *self.types.kind(*t) {
                self.check_captures(id, *t, *way, ways, span)?;
            } else if let Some(why) = self.stays(*t, *way, &mut HashSet::new()) {
                return Err(Diag::new(span, format!("{} cannot go to another thread: {why}", self.show(*t))));
            }
        }
        Ok(())
    }

    /// Checks what a function that other threads run uses from around it.
    fn check_captures(&mut self, id: usize, t: Ty, way: Way, ways: &[Way], start: Span) -> Res<()> {
        let fields = self.shapes.fields[&t].clone();
        let advice = if ways == SERVE_WAYS { "send what changes through a channel" } else { "return a value and combine the results" };
        for (i, (_, ty)) in fields.iter().enumerate() {
            let (name, changed) = self.closures[id].captured[i];
            if let (Shared, Some(change)) = (way, changed) {
                let what = match *self.types.kind(*ty) {
                    T::Mut(inner) if matches!(self.types.kind(inner), T::Closure(..)) => format!("`{name}` changes a variable, which it cannot do here"),
                    _ => format!("`{name}` cannot change here"),
                };
                let msg = format!("{what}, because several threads run this function at once; {advice}");
                return Err(Diag { note: Some((start, "they are started here")), ..Diag::new(change, msg) });
            }
            if let Some(why) = self.stays(*ty, way, &mut HashSet::new()) {
                return Err(Diag::new(start, format!("this function uses `{name}`, which cannot go to another thread: {why}")));
            }
        }
        Ok(())
    }

    /// Whether the struct `id` is one end of a channel or of a connection, which the library makes safe for this.
    fn is_end(&self, id: usize) -> bool {
        self.modules[self.structs[id].module].standard && ["Channel", "Sender", "Socket", "TlsSession"].contains(&self.structs[id].decl.name.text())
    }

    /// Whether the struct `id` is this one of the library, which lets several threads change what it has.
    fn is_shared(&self, id: usize, name: &str) -> bool {
        self.modules[self.structs[id].module].standard && self.structs[id].decl.name.text() == name
    }

    /// Whether a value of type `t` is or has such an end, so that somebody can wait until it goes away. Nobody can tell if
    /// it is or has a function that is kept.
    pub(super) fn may_have_end(&self, t: Ty) -> bool {
        self.holds(t, &|c, t| matches!(t, T::Function(..)) || matches!(t, T::Struct(id, _) if c.is_end(*id)))
    }

    /// Whether a value of type `t` is or has one that `wanted` is true for.
    fn holds(&self, t: Ty, wanted: &dyn Fn(&Checker, &T) -> bool) -> bool {
        fn search(c: &Checker, t: Ty, wanted: &dyn Fn(&Checker, &T) -> bool, seen: &mut HashSet<Ty>) -> bool {
            match c.types.kind(t) {
                kind if wanted(c, kind) => true,
                T::Struct(ARRAY | STRING | MAP, args) => args.iter().any(|arg| search(c, *arg, wanted, seen)),
                T::Struct(id, args) if c.is_shared(*id, "Mutex") => args.iter().any(|arg| search(c, *arg, wanted, seen)),
                T::Ref(inner) | T::Mut(inner) | T::Option(inner) => search(c, *inner, wanted, seen),
                T::Struct(..) | T::Fixed(..) | T::Union(..) | T::Closure(..) if seen.insert(t) => c.shapes.fields.get(&t).is_some_and(|fields| fields.iter().any(|(_, field)| search(c, *field, wanted, seen))),
                _ => false,
            }
        }
        search(self, t, wanted, &mut HashSet::new())
    }

    /// Why no other thread may use a value of type `t`, if that is so.
    fn stays(&mut self, t: Ty, way: Way, seen: &mut HashSet<(Ty, Way)>) -> Option<String> {
        if !seen.insert((t, way)) {
            return None;
        }
        match self.types.kind(t).clone() {
            T::Ptr(_) => Some("nothing checks who else uses the memory behind a `Ptr`".into()),
            T::Struct(id, _) if self.task_struct(id).is_some() => Some("a task stays in the block that made it".into()),
            // Whoever gets a borrow reads it while its owner may do so as well.
            T::Ref(inner) => self.stays(inner, Shared, seen),
            T::Mut(inner) => self.stays(inner, way, seen),
            // What goes through a channel changes hands, and a lock protects the rest of it. With a mutex, all of it does.
            T::Struct(id, args) if self.is_end(id) || self.is_shared(id, "Mutex") || self.is_shared(id, "Atomic") => args.into_iter().find_map(|arg| self.stays(arg, Moved, seen)),
            // Several threads read what it has at once, and the last one who has it drops that.
            T::Struct(id, args) if self.is_shared(id, "Cache") => args.into_iter().find_map(|arg| self.stays(arg, Shared, seen).or_else(|| self.stays(arg, Moved, seen))),
            T::Function(..) => Some("nothing shows what a function that is kept has taken with it; pass that, and write the function in there".into()),
            // These have a `Ptr`, but to memory of their own that only changes when they do.
            T::Struct(ARRAY | STRING | MAP, args) => args.into_iter().find_map(|arg| self.stays(arg, way, seen)),
            T::Closure(id, _) if way == Shared && self.closures[id].exclusive() => Some("it changes a variable".into()),
            T::Option(inner) => self.stays(inner, way, seen),
            // Of a choice, these are the members.
            T::Struct(..) | T::Fixed(..) | T::Union(..) | T::Closure(..) => {
                let fields = self.shapes.fields[&t].clone();
                fields.iter().find_map(|(name, field)| {
                    let why = self.stays(*field, way, seen)?;
                    Some(if matches!(self.types.kind(*field), T::Ptr(_)) { format!("{} has the field `{name}`, and {why}", self.show(t)) } else { why })
                })
            }
            T::ForC(..) | T::Void | T::Never | T::Null | T::Bool | T::Int { .. } | T::Float(_) | T::Enum(_) | T::Var(_) => None,
        }
    }
}
