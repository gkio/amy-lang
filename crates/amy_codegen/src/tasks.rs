//! Light tasks without a stack of their own.
//!
//! A task that waits has to keep its variables. On a stack, that takes at least a page, 16 KB on a Mac, and getting that page and giving
//! it back is most of the time that such a task needs. So where it can, the compiler makes a task of functions that return when they
//! have to wait, and that go on there when they are called again: `steps.rs` makes these. What they need meanwhile is in a frame of
//! exactly the size that this task can need, and whoever goes on with the task calls it on their own stack. The frame stays where it is,
//! so other tasks can borrow what is in it, as on a stack.
//!
//! That only works if nothing but this task is on the stack when it waits. So each function on the way to `park` of `threads/light` is
//! generated once more in this way, as a `flat` function. A task keeps its stack if one of them calls itself, since nobody knows how
//! large its frame would be, or if C or something else that is only known by its address could be in between.
//!
//! LLVM can make coroutines, too. But those that C++ has got wrong addresses where we tried them (llvm/llvm-project#236815), and those of
//! Swift copy the whole task for each place where it waits.
use crate::steps::Room;
use crate::{borrowed, Calls, Kept, Wanted};
use amy_ast::intern::{Map, Set};
use amy_checker::Program;
use amy_common::source::Sources;
use amy_hir::{Callee, Intrinsic, E, K};

/// Whether a function can wait.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Waits {
    #[default]
    Never,
    /// Only itself, or in functions that it calls directly.
    Plainly,
    /// Also where somebody else is on the stack, or nobody knows.
    Deeply,
}

/// How the tasks of a program wait.
#[derive(Default)]
pub(crate) struct Tasks {
    /// The function that waits, if the program has it.
    park: Option<usize>,
    waits: Map<Wanted, Waits>,
    /// What each function calls directly.
    direct: Map<usize, Vec<usize>>,
    /// What somebody wrote for a task to do, for each function that begins with one.
    works: Map<usize, usize>,
}

/// What calls a function, and whether that is a direct call.
type Callers = Map<Wanted, Vec<(Wanted, bool)>>;

impl Tasks {
    /// Looks through a program. `calls` says what goes away with a value of each type, and what a kept function can be.
    pub(crate) fn of(program: &Program, sources: &Sources, calls: &Calls, kept: &Kept) -> Tasks {
        let is_park = |id: &usize| program.names[*id] == "park" && sources.position(program.functions[*id].code.span).path == "std/threads/light.amy";
        let mut tasks = Tasks { park: (0..program.functions.len()).find(is_park), ..Tasks::default() };
        let Some(park) = tasks.park else { return tasks };
        let is_work = |id: &usize| program.names[*id] == "arrow function" || !sources.position(program.functions[*id].code.span).path.starts_with("std/");
        let ends = [program.panic, program.outside, program.report];
        let mut callers = Callers::default();
        let mut found = vec![(Wanted::Function(park), Waits::Plainly)];
        for (id, function) in program.functions.iter().enumerate().filter(|(id, _)| *id != park && !ends.contains(id)) {
            let mut look = Look { program, park, kept, direct: Vec::new(), others: Vec::new(), unknown: false };
            look.look(&function.code);
            let this = Wanted::Function(id);
            look.direct.iter().for_each(|called| callers.entry(Wanted::Function(*called)).or_default().push((this, true)));
            look.others.iter().for_each(|called| callers.entry(*called).or_default().push((this, false)));
            if look.unknown {
                found.push((this, Waits::Deeply));
            }
            if program.names[id] == "begin" {
                tasks.works.extend(look.direct.iter().find(|called| is_work(called)).map(|work| (id, *work)));
            }
            tasks.direct.insert(id, look.direct);
        }
        for (this, called) in calls.iter().filter(|(this, _)| !matches!(this, Wanted::Function(_))) {
            called.iter().for_each(|called| callers.entry(*called).or_default().push((*this, false)));
        }
        tasks.spread(found, &callers);
        let again: Vec<_> = tasks.direct.keys().copied().filter(|id| tasks.is_plain(*id) && tasks.leads_back(*id)).collect();
        tasks.spread(again.into_iter().map(|id| (Wanted::Function(id), Waits::Deeply)).collect(), &callers);
        tasks
    }

    fn spread(&mut self, mut found: Vec<(Wanted, Waits)>, callers: &Callers) {
        while let Some((this, waits)) = found.pop() {
            let known = self.waits.entry(this).or_default();
            if waits > *known {
                *known = waits;
                found.extend(callers.get(&this).into_iter().flatten().map(|(caller, direct)| (*caller, if *direct { waits } else { Waits::Deeply })));
            }
        }
    }

    pub(crate) fn waits(&self, id: usize) -> Waits {
        self.waits.get(&Wanted::Function(id)).copied().unwrap_or_default()
    }

    /// Whether a function can wait in a task without a stack.
    pub(crate) fn is_plain(&self, id: usize) -> bool {
        self.waits(id) == Waits::Plainly
    }

    /// The function to name a task after, so that reports about races and profiles say something.
    pub(crate) fn work(&self, id: usize) -> usize {
        self.works.get(&id).copied().unwrap_or(id)
    }

    pub(crate) fn is_park(&self, id: usize) -> bool {
        self.park == Some(id)
    }

    fn plain(&self, id: usize) -> impl Iterator<Item = usize> {
        self.direct.get(&id).into_iter().flatten().copied().filter(|called| self.is_plain(*called))
    }

    /// Whether a function that waits plainly can call itself.
    fn leads_back(&self, id: usize) -> bool {
        let (mut next, mut seen) = (vec![id], Set::default());
        while let Some(at) = next.pop() {
            for called in self.plain(at) {
                if called == id {
                    return true;
                }
                if seen.insert(called) {
                    next.push(called);
                }
            }
        }
        false
    }

    /// Whether a task can do without a stack that runs this function. Without `park`, nobody asks.
    pub(crate) fn fits(&self, id: usize) -> bool {
        self.park.is_some() && self.waits(id) != Waits::Deeply
    }

    /// What a function calls that can wait, and that has a frame below its own.
    pub(crate) fn below(&self, id: usize) -> impl Iterator<Item = usize> {
        self.plain(id).filter(|called| !self.is_park(*called))
    }
}

struct Look<'p> {
    program: &'p Program,
    park: usize,
    kept: &'p Kept,
    direct: Vec<usize>,
    others: Vec<Wanted>,
    unknown: bool,
}

impl Look<'_> {
    fn look(&mut self, e: &E) {
        match &e.k {
            K::Call(Callee::Fn(id), _) => self.direct.push(*id),
            K::Call(Callee::Kept, args) => {
                let ty = borrowed(self.program, args[0].ty);
                match self.kept.contains_key(&ty) {
                    true => self.others.push(Wanted::Any(ty)),
                    false => self.unknown = true,
                }
            }
            K::Call(Callee::Extern(id), args) => match self.program.externs[*id].name.text() {
                // `amy_sleepLightly` lets a task wait from wherever it is.
                "amy_call" | "amy_sleepLightly" => self.unknown = true,
                "amy_onStack" => self.unknown = true,
                "amy_park" => self.direct.push(self.park),
                "amy_rarely" => match args[0].k {
                    K::Code(id, _) => self.direct.push(id),
                    _ => self.unknown = true,
                },
                _ => {}
            },
            // What needs a stack is not even generated without one.
            K::If(cond, _, other) if matches!(cond.k, K::Intrinsic(Intrinsic::Stack, ..)) => return self.look(other),
            // Runs on this thread, maybe while a function of C waits for it. What `__code` is for runs on another stack, or by `amy_call`.
            K::Code(id, false) | K::ForC(id, _) => self.others.push(Wanted::Function(*id)),
            K::Table(id) => {
                let table: &E = &self.program.tables[*id];
                self.table(table);
            }
            K::Drop(place) | K::Replace(place, _) => self.others.push(Wanted::Drop(place.ty)),
            _ => {}
        }
        e.each(&mut |child| self.look(child));
    }

    /// Whoever has a table can call what is in it.
    fn table(&mut self, e: &E) {
        if let K::Code(id, _) = e.k {
            self.others.push(Wanted::Function(id));
        }
        e.each(&mut |child| self.table(child));
    }
}

/// What runs a task, from its beginning and after each wait. While it waits, `at` says where its frame is, and otherwise that is null.
/// The frame begins with this function, for `GO_ON`.
pub(crate) fn definition(symbol: &str, body: &str, room: Option<Room>, [new, free]: [&str; 2], attributes: &str) -> String {
    let head = format!("\ndefine internal void {symbol}(ptr %at, ptr %task, ptr %captured) {attributes}");
    let Some(room) = room else {
        // It never waits.
        return format!("{head} {{\nentry:\n  call void {body}(ptr %task, ptr %captured)\n  ret void\n}}\n");
    };
    // Blocks begin at a multiple of 8. If that is not enough, there is room to begin later.
    let whole = room.size + if room.align > 8 { 24 } else { 8 };
    let begin = match room.align {
        0..=8 => "getelementptr inbounds i8, ptr %block, i64 8".to_string(),
        align => format!("call ptr @llvm.ptrmask.p0.i64(ptr %late, i64 -{align})"),
    };
    format!(
        "{head} {{
entry:
  %old = load ptr, ptr %at
  %begins = icmp eq ptr %old, null
  br i1 %begins, label %begin, label %run
begin:
  %new = call ptr {new}(i64 {whole})
  store ptr {symbol}, ptr %new
  store ptr %new, ptr %at
  br label %run
run:
  %block = phi ptr [ %old, %entry ], [ %new, %begin ]
  %late = getelementptr inbounds i8, ptr %block, i64 23
  %frame = {begin}
  br i1 %begins, label %clear, label %go
clear:
  store i32 0, ptr %frame
  br label %go
go:
  call void {body}(ptr %frame, ptr %task, ptr %captured)
  %state = load i32, ptr %frame
  %over = icmp eq i32 %state, 0
  br i1 %over, label %over.yes, label %over.no
over.yes:
  store ptr null, ptr %at
  call void {free}(ptr %block, i64 {whole})
  ret void
over.no:
  ret void
}}
"
    )
}

/// For frames that need more than others.
pub(crate) const MASK: &str = "declare ptr @llvm.ptrmask.p0.i64(ptr, i64)\n";

/// For `amy profile`, which puts its own instructions there: before a wait and after it, and then which task that was.
pub const PARKS: &str = " ; parks";
pub const PARKED: &str = " ; parked";
