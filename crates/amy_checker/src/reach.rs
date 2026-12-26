//! Which files of a program `amy test` can run next to others: those that nothing outside of their program notices, and that
//! notice nothing there. That depends only on the functions of C that they can reach.
//!
//! It errs on the safe side. A function whose address is taken counts as called, a value that somebody uses as freed, and a
//! function of C that is not named here as one that files could disturb each other with.
use crate::facts::INWARD;
use crate::{Program, MEMORY};
use amy_ast::intern::{Map, Set};
use amy_hir::types::{Ty, T};
use amy_hir::{Callee, Function, E, K, SPECIAL_NAMES};

/// What the library calls besides memory and numbers when a program prints, fails, ends, or runs tests. Each one is named here, so
/// that no file runs next to others because somebody gave the library a new function of C. In doubt it is missing, which only costs
/// time: threads, since they use all processors by themselves, whatever asks for the time, and fonts. `getenv` is here, since
/// nothing here changes the environment.
const HARMLESS: [&str; 28] = [
    "_exit", "amy_add", "amy_argument", "amy_call", "amy_calls", "amy_cleanUp", "amy_counts", "amy_failure", "amy_frame", "amy_letWait", "amy_onStack", "amy_output", "amy_places", "amy_tell",
    "amy_program", "amy_rest", "amy_settings", "amy_share", "amy_shared", "amy_spent", "amy_try", "amy_units", "amy_window", "exit", "getenv",
    "isatty", "pthread_self", "write",
];

/// Whether nobody outside of the program notices what a function of C does, and that notices nothing there. `mathematics` says that
/// it only takes and returns fractions. On macOS, the system checks this too: see `shut_in` in `amy_system`.
pub(crate) fn is_inward(standard: bool, mathematics: bool, name: &str) -> bool {
    standard && (mathematics || HARMLESS.contains(&name)) || MEMORY.contains(&name) || SPECIAL_NAMES.contains(&name) || INWARD.contains(&name)
}

/// What code can lead to.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Step {
    Function(usize),
    Table(usize),
    /// A value of this type goes away.
    Drop(Ty),
}

/// Whether that holds for all that a file can reach, for each file that the program runs.
pub fn inward(program: &Program) -> Vec<bool> {
    // Where each step leads that was looked at, or `None` if that is outside, and those that no way outside begins with.
    let (mut known, mut inward) = (Map::default(), Set::default());
    let mut is_inward = |main| {
        let mut next = Look::at(program, main)?;
        let mut seen = Set::default();
        while let Some(step) = next.pop() {
            if !inward.contains(&step) && seen.insert(step) {
                next.extend_from_slice(known.entry(step).or_insert_with(|| after(program, step)).as_ref()?);
            }
        }
        inward.extend(seen);
        Some(())
    };
    program.mains.iter().map(|main| is_inward(main).is_some()).collect()
}

/// What a step leads to, or `None` if that is outside.
fn after(program: &Program, step: Step) -> Option<Vec<Step>> {
    match step {
        Step::Function(id) => Look::at(program, &program.functions[id]),
        Step::Table(id) => {
            let mut look = Look { program, steps: Vec::new(), outside: false };
            look.look(&program.tables[id]);
            look.end()
        }
        Step::Drop(ty) => {
            let mut look = Look { program, steps: Vec::new(), outside: false };
            look.steps.extend(program.shapes.drops.get(&ty).map(|id| Step::Function(*id)));
            program.shapes.fields.get(&ty).into_iter().flat_map(|fields| fields.iter()).for_each(|(_, field)| look.drop(*field));
            if let T::Fixed(item, _) = program.types.kind(ty) {
                look.drop(*item);
            }
            look.end()
        }
    }
}

struct Look<'p> {
    program: &'p Program,
    steps: Vec<Step>,
    outside: bool,
}

impl Look<'_> {
    fn at(program: &Program, function: &Function) -> Option<Vec<Step>> {
        let mut look = Look { program, steps: Vec::new(), outside: false };
        function.locals.iter().for_each(|local| look.drop(local.ty));
        look.look(&function.code);
        look.end()
    }

    fn end(self) -> Option<Vec<Step>> {
        (!self.outside).then_some(self.steps)
    }

    fn look(&mut self, e: &E) {
        self.drop(e.ty);
        match &e.k {
            // Whoever gets a function calls it at some time. What a kept one took with it is in its closure.
            K::Call(Callee::Fn(id), _) | K::Code(id, _) | K::ForC(id, _) | K::Keep(id, _) => self.steps.push(Step::Function(*id)),
            K::Call(Callee::Extern(id), _) => {
                self.outside |= !self.program.externs[*id].inward;
            }
            K::Table(id) => self.steps.push(Step::Table(*id)),
            K::Intrinsic(_, ty, _) => self.drop(*ty),
            _ => {}
        }
        e.each(&mut |child| self.look(child));
    }

    fn drop(&mut self, ty: Ty) {
        if self.program.shapes.needs_drop(ty) {
            self.steps.push(Step::Drop(ty));
        }
    }
}
