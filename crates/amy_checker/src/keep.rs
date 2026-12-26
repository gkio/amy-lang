//! Checks one version after another of the file that someone edits, without checking again what it imports.
//!
//! What the checker knows only grows: new types, functions and modules come after the old ones. So it can go back to
//! where only the imports were checked, and forget the rest.
use super::ask::{About, Question};
use super::*;
use amy_hir::types;

pub struct Kept {
    c: Checker<'static>,
    /// Where only the modules were checked that every program can use, and where those that this one imports were too.
    library: Mark,
    imports: Mark,
}

/// How much there was at some point.
struct Mark {
    modules: usize,
    decls: usize,
    structs: usize,
    enums: usize,
    unions: usize,
    constants: usize,
    tables: usize,
    extends: usize,
    externs: usize,
    instances: usize,
    /// Those that nobody needed yet. A constant can run one of them while compiling, which checks it with new types.
    unchecked: Vec<(usize, usize, Vec<Ty>)>,
    closures: usize,
    links: usize,
    types: types::Mark,
    /// Something new can be found out about an old type or function, so these are copies.
    shapes: Shapes,
    completed: Vec<bool>,
    signatures: Map<usize, Rc<Parameters>>,
    implied: Set<Implied>,
}

impl Kept {
    /// Starts with the modules in `EVERYWHERE`.
    pub fn new(library: &'static [Loaded], sources: &'static Sources) -> Kept {
        let mut c = Checker::new(Vec::new(), sources, Set::default());
        c.only_mistakes = true;
        let library = c.settled(library).expect("the library is right");
        Kept { imports: c.mark(), library, c }
    }

    /// Takes these for all that the program imports, dependencies first. `sources` has them and the library. Fails if
    /// there is a mistake in them.
    pub fn import(&mut self, modules: &'static [Loaded], sources: &'static Sources) -> Option<()> {
        self.c.sources = sources;
        self.c.rewind(&self.library);
        // What was implied about other versions of these files says nothing about this one.
        self.c.implied.clone_from(&self.library.implied);
        self.imports = self.c.mark();
        self.imports = self.c.settled(modules)?;
        Some(())
    }

    /// The mistakes in a program with this entry file. `None` if that depends on more than the file, because it uses
    /// something of an import in a way that changes how that has to be checked.
    pub fn check(&mut self, entry: &'static Loaded) -> Option<Vec<Diag>> {
        let mut spared = Map::default();
        let errors = loop {
            self.c.last(entry);
            match self.c.outcome(&mut spared) {
                Ok(errors) => break Some(errors),
                Err(found) if found.iter().any(|implied| !implied.is_new() && implied.span().lo < entry.source.base) => break None,
                Err(found) => {
                    self.c.rewind(&self.imports);
                    self.c.implied.extend(found);
                }
            }
        };
        self.c.rewind(&self.imports);
        self.c.implied.clone_from(&self.imports.implied);
        errors
    }

    /// What stands at `cursor` in this entry file.
    pub fn meanings(&mut self, entry: &'static Loaded, cursor: usize) -> Vec<Meaning> {
        self.ask(entry, About::Name(entry.source.base + cursor as u32), |c| c.meanings())
    }

    /// What every name in this entry file stands for, in the order of their places.
    pub fn all_meanings(&mut self, entry: &'static Loaded) -> Vec<Meaning> {
        let Source { text, base, .. } = entry.source;
        self.ask(entry, About::All(base, base + text.len() as u32), |c| c.meanings())
    }

    /// What could stand at `cursor` in this entry file.
    pub fn offers(&mut self, entry: &'static Loaded, cursor: usize) -> Vec<Offer> {
        self.ask(entry, About::Gap(entry.source.base + cursor as u32), |c| c.offers())
    }

    fn ask<R>(&mut self, entry: &'static Loaded, about: About, answer: impl FnOnce(&mut Checker) -> R) -> R {
        self.c.question = Some(Question::new(about, ask::parameters(&entry.module).leak()));
        self.c.last(entry);
        let answer = answer(&mut self.c);
        self.c.rewind(&self.imports);
        answer
    }
}

impl Checker<'static> {
    /// Checks modules that are not the file to run, and returns the mark after them. Fails if something is wrong.
    fn settled(&mut self, modules: &'static [Loaded]) -> Option<Mark> {
        let before = self.mark();
        // A file has its place before those that it imports, but comes after them here.
        let (first, base) = (self.modules.len(), modules.iter().map(|m| m.source.base).min().unwrap_or(0));
        let mut spared = Map::default();
        loop {
            self.modules.extend(modules);
            self.declare_items(first, &[]);
            if first == 0 {
                self.needed();
            }
            self.uncertain_functions(before.instances);
            match self.outcome(&mut spared) {
                Ok(errors) if errors.is_empty() => return Some(self.mark()),
                Err(found) if found.iter().all(|implied| implied.is_new() || implied.span().lo >= base) => {
                    self.rewind(&before);
                    self.implied.extend(found);
                }
                _ => {
                    self.rewind(&before);
                    return None;
                }
            }
        }
    }

    /// Checks the instances from `next` on, but not what is known to be right: the functions of the standard library, of
    /// which only those matter that do not declare what they return.
    fn uncertain_functions(&mut self, mut next: usize) {
        while next < self.instances.len() && self.endless.is_none() {
            if let State::Unchecked(decl, _) = self.instances[next].state {
                let Decl { func, module, .. } = self.decls[decl];
                let declared = func.ret.is_some() || !func.returns_value;
                if !(declared && self.modules[module].standard && self.tparams(decl).is_empty()) {
                    self.function(next);
                }
            }
            next += 1;
        }
    }

    /// Checks `entry` as the file to run, after all modules so far. It is not among the `sources`, from which only a program
    /// that runs takes texts.
    fn last(&mut self, entry: &'static Loaded) {
        let (first, next) = (self.modules.len(), self.instances.len());
        self.modules.push(entry);
        let entries = [Entry::whole(first)];
        self.declare_items(first, &entries);
        self.entries(&entries, None, next);
    }

    fn mark(&self) -> Mark {
        Mark {
            modules: self.modules.len(),
            decls: self.decls.len(),
            structs: self.structs.len(),
            enums: self.enums.len(),
            unions: self.unions.len(),
            constants: self.constants.len(),
            tables: self.tables.len(),
            extends: self.extends.len(),
            externs: self.externs.len(),
            instances: self.instances.len(),
            unchecked: (self.instances.iter().enumerate())
                .filter_map(|(id, instance)| if let State::Unchecked(decl, targs) = &instance.state { Some((id, *decl, targs.clone())) } else { None })
                .collect(),
            closures: self.closures.len(),
            links: self.links.len(),
            types: self.types.mark(),
            shapes: self.shapes.clone(),
            completed: self.completed.clone(),
            signatures: self.signatures.clone(),
            implied: self.implied.clone(),
        }
    }

    /// Goes back to `mark`. Only what is implied stays, for the next attempt.
    fn rewind(&mut self, mark: &Mark) {
        self.modules.truncate(mark.modules);
        self.scopes.truncate(mark.modules);
        self.decls.truncate(mark.decls);
        self.lending.retain(|_, id| *id < mark.decls);
        self.structs.truncate(mark.structs);
        self.types.ref_structs.retain(|id| *id < mark.structs);
        self.types.interfaces.retain(|id| *id < mark.structs);
        self.enums.truncate(mark.enums);
        self.unions.truncate(mark.unions);
        self.constants.truncate(mark.constants);
        // Their types can be newer than the mark.
        self.uses.clear();
        self.values.clear();
        self.tables.truncate(mark.tables);
        self.extends.truncate(mark.extends);
        self.externs.truncate(mark.externs);
        self.extern_ids.retain(|_, id| *id < mark.externs);
        self.instances.truncate(mark.instances);
        for (id, decl, targs) in &mark.unchecked {
            self.instances[*id].state = State::Unchecked(*decl, targs.clone());
        }
        self.instance_ids.retain(|_, id| *id < mark.instances);
        self.works.retain(|id, _| *id < mark.instances);
        self.closures.truncate(mark.closures);
        self.links.truncate(mark.links);
        self.types.rewind(&mark.types);
        self.shapes.clone_from(&mark.shapes);
        self.completed.clone_from(&mark.completed);
        self.signatures.clone_from(&mark.signatures);
        (self.f, self.user, self.module) = (Frame::new(VOID), Span::default(), 0);
        (self.endless, self.question, self.prepare, self.spend) = (None, None, None, None);
        self.errors.clear();
        self.targs.clear();
        self.found.clear();
    }
}

impl Implied {
    pub(super) fn span(&self) -> Span {
        let (Implied::Changed(span) | Implied::Lent(span) | Implied::Copied(span) | Implied::Taken(span) | Implied::Table(span) | Implied::Fails(span) | Implied::Unsure(span, _)) = *self;
        span
    }

    /// Whether nothing that was checked before can depend on it. The version of a function that lends its result is only
    /// checked for those who ask for it.
    fn is_new(&self) -> bool {
        matches!(self, Implied::Lent(_))
    }
}
