//! What functions do that both the translation and the model have to know: which of their parameters they change, and
//! whether they can panic.
use amy_ast::BinOp;
use amy_ast::intern::{Map, Set};
use amy_checker::Program;
use amy_common::source::Sources;
use amy_hir::{Callee, Function, E, K, L};
use amy_hir::types::T;
use crate::value::item;

/// The methods of arrays that work on memory. A sequence of TLA+ does the same.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Builtin {
    Empty,
    Push,
    Pop,
    Clear,
    Reserve,
    /// Where the first block of items begins that has what is looked for. A model looks at one item after the other.
    Block,
}

pub fn builtin(program: &Program, sources: &Sources, id: usize) -> Option<Builtin> {
    let found = match program.names[id].as_str() {
        "Array.new" | "Array.withRoom" => Builtin::Empty,
        "Array.push" => Builtin::Push,
        "Array.pop" => Builtin::Pop,
        "Array.clear" => Builtin::Clear,
        "Array.reserve" => Builtin::Reserve,
        "blockWith" | "sameBlocks" => Builtin::Block,
        _ => return None,
    };
    program.functions[id].code.first_span().is_some_and(|span| sources.is_standard(span)).then_some(found)
}

/// The array whose items the library reads through their address, as in `this._items[i]`, or `base` itself.
pub fn array_of<'a>(program: &Program, base: &'a E) -> &'a E {
    match &base.k {
        K::Field(array, 0) if item(program, array.ty).is_some() => array,
        _ => base,
    }
}

/// The variable that a place is in.
pub fn root(place: &E) -> Option<L> {
    match &place.k {
        K::Local(l) => Some(*l),
        K::Field(base, _) | K::Index(base, _) | K::Member(base, _) | K::Deref(base) | K::Borrow(base, _) | K::Seq(_, base) => root(base),
        _ => None,
    }
}

pub struct Facts {
    /// Every function that can be called, with what it changes of its parameters.
    writes: Map<usize, Vec<bool>>,
    panics: Set<usize>,
    /// In the order in which they were found.
    pub functions: Vec<usize>,
}

impl Facts {
    /// Looks at these functions and all that they call.
    pub fn of(program: &Program, sources: &Sources, roots: &[usize]) -> Facts {
        let mut facts = Facts { writes: Map::default(), panics: Set::default(), functions: Vec::new() };
        let mut found = roots.to_vec();
        while let Some(id) = found.pop() {
            if facts.writes.contains_key(&id) {
                continue;
            }
            let mut writes = vec![false; program.functions[id].params.len()];
            match builtin(program, sources, id) {
                Some(kind) => {
                    if matches!(kind, Builtin::Push | Builtin::Pop | Builtin::Clear) {
                        writes[0] = true;
                    }
                }
                None if id == program.panic => {
                    facts.panics.insert(id);
                }
                None => {
                    facts.functions.push(id);
                    called(&program.functions[id].code, &mut |id| found.push(id));
                }
            }
            facts.writes.insert(id, writes);
        }
        // What a function does can follow from what those do that it calls, which can be itself.
        let mut news = true;
        while news {
            news = false;
            for id in facts.functions.clone() {
                let function = &program.functions[id];
                let mut writes = facts.writes[&id].clone();
                facts.changed(&function.code, &mut Map::default(), &mut |l| {
                    if let Some(i) = function.params.iter().position(|p| *p == l) {
                        // Without `mut`, only the function's own copy changes.
                        writes[i] |= matches!(program.types.kind(function.locals[l].ty), T::Mut(_));
                    }
                });
                if writes != facts.writes[&id] {
                    facts.writes.insert(id, writes);
                    news = true;
                }
                if !facts.panics(id) && facts.can_panic(program, function, &function.code) {
                    facts.panics.insert(id);
                    news = true;
                }
            }
        }
        facts
    }

    pub fn writes(&self, id: usize) -> &[bool] {
        &self.writes[&id]
    }

    pub fn panics(&self, id: usize) -> bool {
        self.panics.contains(&id)
    }

    /// Calls `f` with every variable that something in `e` changes. `names` says which variables are other names for a place
    /// in which one.
    pub fn changed(&self, e: &E, names: &mut Map<L, L>, f: &mut dyn FnMut(L)) {
        let owner = |names: &Map<L, L>, place: &E| root(place).map(|l| names.get(&l).copied().unwrap_or(l));
        match &e.k {
            K::Let(l, Some(init)) if is_exclusive(init) => {
                if let Some(owner) = owner(names, init) {
                    names.insert(*l, owner);
                }
            }
            K::Assign(place, _) | K::Replace(place, _) | K::OpAssign(_, place, _) => owner(names, place).into_iter().for_each(&mut *f),
            K::Call(Callee::Fn(id), args) => {
                let written = args.iter().zip(&self.writes[id]).filter(|(_, written)| **written);
                written.filter_map(|(arg, _)| owner(names, arg)).for_each(&mut *f);
            }
            _ => {}
        }
        e.each(&mut |part| self.changed(part, names, f));
    }

    fn can_panic(&self, program: &Program, function: &Function, e: &E) -> bool {
        if let K::Loop { cond, body, .. } = &e.k
            && item_of_loop(function, cond, body).is_some()
            && let K::Block(code) = &body.k
        {
            return code[1..].iter().any(|part| self.can_panic(program, function, part));
        }
        let mut can = match &e.k {
            K::Index(..) => true,
            K::Bin(BinOp::Div | BinOp::Rem, _, by) | K::OpAssign(BinOp::Div | BinOp::Rem, _, by) => !matches!(by.k, K::Int(n) if n != 0),
            K::Call(Callee::Fn(id), _) => *id == program.panic || self.panics(*id),
            _ => false,
        };
        e.each(&mut |part| can |= self.can_panic(program, function, part));
        can
    }
}

/// Whether `e` is another name for a place, through which that can be changed.
pub fn is_exclusive(e: &E) -> bool {
    match &e.k {
        K::Borrow(_, exclusive) => *exclusive,
        K::Seq(_, value) => is_exclusive(value),
        _ => false,
    }
}

/// The `items[at]` that a round of `for (const item of items)` begins with. It is always there: `at` starts at 0 and is compared
/// with the length right before that, and the program can change neither of the two, since they have no names.
pub fn item_of_loop<'a>(function: &Function, cond: &E, body: &'a E) -> Option<&'a E> {
    let hidden = |e: &E| root(e).filter(|l| function.locals[*l].name.text() == "(hidden)");
    let K::Block(code) = &body.k else { return None };
    let K::Let(_, Some(item)) = &code.first()?.k else { return None };
    let (K::Index(items, at), K::Bin(BinOp::Lt, tested, length)) = (&item.k, &cond.k) else { return None };
    let K::Field(measured, 1) = &length.k else { return None };
    (hidden(at)? == hidden(tested)? && hidden(items)? == hidden(measured)?).then_some(item)
}

fn called(e: &E, f: &mut dyn FnMut(usize)) {
    if let K::Call(Callee::Fn(id), _) = &e.k {
        f(*id);
    }
    e.each(&mut |part| called(part, f));
}
