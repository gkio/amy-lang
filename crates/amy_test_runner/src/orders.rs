//! Tells the processes that run tests which programs to run. The first one starts before anything is compiled: then a copy
//! of this one takes little time, and files can already run while others are compiled. If there is a lot to do, others help
//! it with the files that nothing outside of their program notices.
//!
//! Each process takes its files in their order. So whoever reads what they print, also in that order, never has to keep any
//! of it: a process whose log is full is ahead and waits.
use super::log;
use super::pieces::Piece;
use amy_common::look;
use amy_system::memory::{self, Code, Place, Room};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::CString;
use std::io::{PipeReader, Read};
use std::ops::Range;
use std::rc::Rc;
use std::os::unix::process::parent_id;
use std::sync::atomic::{AtomicU64, Ordering};

/// One for every piece of a file, in memory that all processes share.
pub struct Orders {
    all: &'static [AtomicU64],
    /// Whether the first process has help.
    helped: &'static AtomicU64,
    pub room: Room,
}

/// What all processes know before there are any orders.
pub struct Tests<'a> {
    pub pieces: &'a [Piece],
    pub paths: Vec<CString>,
    pub mark: String,
    /// The process that gives the orders.
    pub runner: u32,
}

/// What to run for a piece.
#[derive(Clone, Copy)]
pub struct Order {
    pub program: Place,
    /// Where its entry point is, counted from the start of the program.
    pub main: usize,
    /// Whether it can write to the log. With C functions of its own it does not, so that its output stays in order with what
    /// those print.
    pub logs: bool,
    /// Whether nothing outside of the program notices it, so that it can run next to others. It also writes to the log.
    pub inward: bool,
}

/// How far a file is.
pub enum State {
    /// Nobody knows yet.
    Unknown,
    /// It does not compile.
    Broken,
    /// It is not here, but may be in an executable.
    Elsewhere,
    /// Nobody has begun with it. `beside` says that helpers can.
    Left { beside: bool },
    /// This process has begun with it.
    Taken(usize),
}

/// How many numbers an order is. The first says what to do, and is written last. The last says which process does it.
const NUMBERS: usize = 6;
const TAKEN: usize = 5;

/// Nobody knows yet.
const NOTHING: u64 = 0;
/// The file has an executable, and nothing that could notice it runs before that has ended.
const STOP: u64 = 1;
/// Runs the piece, which writes to the log.
const RUN_WITH_LOG: u64 = 2;
/// Runs the piece, which writes to the pipe.
const RUN: u64 = 3;
/// The piece before has this one in it.
const GO_ON: u64 = 4;
/// Runs the piece, which writes to the log, next to others.
const RUN_BESIDE: u64 = 5;
/// The file does not compile, or its executable has ended.
const SKIP: u64 = 6;

/// The process that runs all files that others could notice. The numbers of its helpers come after it.
pub const FIRST: usize = 0;

/// The status of a process that could not run what it should.
const FAILED: i32 = 1;

impl Orders {
    /// `None` if there is no memory for them.
    pub fn new(pieces: usize) -> Option<Orders> {
        let (helped, all) = memory::shared_numbers(pieces * NUMBERS + 1)?.split_first()?;
        Some(Orders { all, helped, room: Room::new()? })
    }

    /// Says that a file does not run here, but has an executable.
    pub fn stop(&self, piece: usize) {
        self.all[piece * NUMBERS].store(STOP, Ordering::Release);
    }

    /// Says that a file does not run, or not any more.
    pub fn skip(&self, piece: usize) {
        self.all[piece * NUMBERS].store(SKIP, Ordering::Release);
    }

    /// Runs this for as many pieces as there are in the range.
    pub fn run(&self, pieces: Range<usize>, Order { program, main, logs, inward }: Order) {
        for other in pieces.clone().skip(1) {
            self.all[other * NUMBERS].store(GO_ON, Ordering::Release);
        }
        let order = &self.all[pieces.start * NUMBERS..][..NUMBERS];
        for (to, value) in order[1..].iter().zip([program.start, program.code as u64, program.size as u64, main as u64]) {
            to.store(value, Ordering::Relaxed);
        }
        let kind = match (inward, logs) {
            (true, _) => RUN_BESIDE,
            (_, true) => RUN_WITH_LOG,
            _ => RUN,
        };
        order[0].store(kind, Ordering::Release);
    }

    /// How far the file is that starts with this piece.
    pub fn state(&self, piece: usize) -> State {
        if let Some(process) = self.all[piece * NUMBERS + TAKEN].load(Ordering::Acquire).checked_sub(1) {
            return State::Taken(process as usize);
        }
        match self.kind(piece) {
            NOTHING => State::Unknown,
            SKIP => State::Broken,
            STOP => State::Elsewhere,
            kind => State::Left { beside: kind == RUN_BESIDE },
        }
    }

    fn take(&self, piece: usize, process: usize) -> bool {
        self.all[piece * NUMBERS + TAKEN].compare_exchange(0, process as u64 + 1, Ordering::AcqRel, Ordering::Relaxed).is_ok()
    }

    /// Whether this one may run next to others.
    pub fn is_beside(&self, piece: usize) -> bool {
        self.kind(piece) == RUN_BESIDE
    }

    /// Whether a helper could take this one.
    pub fn is_left(&self, piece: usize) -> bool {
        matches!(self.state(piece), State::Left { beside: true })
    }

    /// Whether this one writes to the log.
    pub fn logs(&self, piece: usize) -> bool {
        self.kind(piece) != RUN
    }

    /// From now on, the first process has help. Only for when all orders are there.
    pub fn help(&self) {
        self.helped.store(1, Ordering::Release);
    }

    pub fn is_helped(&self) -> bool {
        self.helped.load(Ordering::Acquire) != 0
    }

    /// Has the first process run a file again, now without help. Only for when no process is left.
    pub fn again(&self, piece: usize) {
        self.helped.store(0, Ordering::Release);
        self.all[piece * NUMBERS + TAKEN].store(0, Ordering::Release);
    }

    /// Runs files that nobody has taken, beginning with the piece `next`, and helpers only those that run next to others. Returns
    /// the status for the process. For orders that are not there yet, something comes through `news` after each new one. Without
    /// that, it ends in front of a file with an executable.
    ///
    /// # Safety
    /// Only for a process that does nothing else.
    pub unsafe fn follow(&self, process: usize, mut next: usize, tests: &Tests, mut news: Option<PipeReader>) -> i32 {
        let Tests { pieces, paths, mark, runner } = tests;
        let mut programs: Vec<(u64, Rc<Code>)> = Vec::new();
        let mut program = |place: Place| match programs.iter().find(|(start, _)| *start == place.start) {
            Some((_, program)) => Ok(program.clone()),
            None => {
                // SAFETY: the order comes after the program is complete, and this process did not use it before.
                let program = Rc::new(unsafe { place.ready()? });
                programs.push((place.start, program.clone()));
                Ok::<_, std::io::Error>(program)
            }
        };
        // The last piece that only the first process can run. Until it is there, that leaves all others to its helpers.
        let mut last = None;
        while next < pieces.len() {
            while let kind @ (NOTHING | STOP) = self.kind(next) && (kind == NOTHING || process == FIRST) {
                // If there is nothing to come, whoever gives orders is gone.
                if !news.as_mut().is_some_and(|news| news.read(&mut [0; 64]).is_ok_and(|count| count > 0)) {
                    return if kind == STOP { 0 } else { FAILED };
                }
            }
            let (start, &Piece { file, of, .. }) = (next, &pieces[next]);
            next += of;
            let kind = self.kind(start);
            let is_mine = match kind {
                RUN_BESIDE if process != FIRST || !self.is_helped() => true,
                RUN_BESIDE => {
                    let is_for_me = |piece: &usize| matches!(self.kind(*piece), RUN | RUN_WITH_LOG | STOP);
                    Some(start) > *last.get_or_insert_with(|| (start..pieces.len()).rfind(is_for_me))
                }
                _ => process == FIRST && kind != SKIP,
            };
            if !is_mine || !self.take(start, process) {
                continue;
            }
            // Nobody wants to know any more.
            if parent_id() != *runner {
                return FAILED;
            }
            log::use_log(kind != RUN);
            let mut parts = VecDeque::new();
            // The orders for the others were there before that of the first.
            for piece in (start..next).filter(|piece| self.kind(*piece) != GO_ON) {
                let number = |at: usize| self.all[piece * NUMBERS + at].load(Ordering::Relaxed);
                match program(Place { start: number(1), code: number(2) as usize, size: number(3) as usize }) {
                    Ok(program) => parts.push_back((program, number(4) as usize)),
                    Err(problem) => {
                        log::write_message(&look::plain(&look::error(&format!("cannot run this: {problem}"))));
                        return FAILED;
                    }
                }
            }
            let (program, main) = parts.pop_front().expect("every file has a first piece");
            RUNNING.set(File { path: paths[file].clone(), parts, values: Vec::new() });
            // SAFETY: the code generator made the code, and `main` in `amy_codegen` has the type that this expects.
            let status = unsafe { program.run(main, std::slice::from_ref(&paths[file])) };
            if status != 0 {
                return status;
            }
            log::write_message(&format!("{mark}N\n"));
        }
        0
    }

    /// What to do for a piece. If there is an order, all of it can be read after this.
    fn kind(&self, piece: usize) -> u64 {
        self.all[piece * NUMBERS].load(Ordering::Acquire)
    }
}

// ---- what the first part of a file calls ----

/// The file that runs.
#[derive(Default)]
struct File {
    path: CString,
    /// The programs that go on where the first one ends.
    parts: VecDeque<(Rc<Code>, usize)>,
    /// Where the values at its top level are.
    values: Vec<*const u8>,
}

thread_local! {
    static RUNNING: RefCell<File> = RefCell::default();
}

/// What programs call here. `std/test.amy` says what these are for.
pub const FUNCTIONS: [(&str, *const ()); 3] = [("amy_share", share as *const ()), ("amy_shared", shared as *const ()), ("amy_rest", rest as *const ())];

extern "C" fn share(value: *const u8) {
    RUNNING.with_borrow_mut(|file| file.values.push(value));
}

extern "C" fn shared(number: i64) -> *const u8 {
    RUNNING.with_borrow(|file| file.values[number as usize])
}

extern "C" fn rest() {
    while let Some((program, main)) = RUNNING.with_borrow_mut(|file| file.parts.pop_front()) {
        let path = RUNNING.with_borrow(|file| file.path.clone());
        // SAFETY: as for the first part, which also has the values that this one uses, and keeps them until it goes on.
        let status = unsafe { program.run(main, &[path]) };
        if status != 0 {
            std::process::exit(status);
        }
    }
}
