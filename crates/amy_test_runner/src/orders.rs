//! Tells the process that runs tests which programs to run. That process starts before anything is compiled: then a copy
//! of this one takes little time, and files can already run while others are compiled.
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
use std::sync::atomic::{AtomicU64, Ordering};

/// One for every piece of a file, in memory that all processes share.
pub struct Orders {
    all: &'static [AtomicU64],
    pub room: Room,
}

/// What to run for a piece.
#[derive(Clone, Copy)]
pub struct Order {
    pub program: Place,
    /// Where its entry point is, counted from the start of the program.
    pub main: usize,
    /// Whether it writes to the log. A program with C functions of its own does not, so that its output stays in order with
    /// what those print.
    pub logs: bool,
}

/// How many numbers an order is. The first says what to do, and is written last.
const NUMBERS: usize = 5;

/// Nobody knows yet.
const NOTHING: u64 = 0;
/// The file is not here, so the process ends.
const STOP: u64 = 1;
/// Runs the piece, which writes to the log.
const RUN_WITH_LOG: u64 = 2;
/// Runs the piece, which writes to the pipe.
const RUN: u64 = 3;
/// The piece before has this one in it.
const GO_ON: u64 = 4;

/// The status of a process that could not run what it should.
const FAILED: i32 = 1;

impl Orders {
    /// `None` if there is no memory for them.
    pub fn new(pieces: usize) -> Option<Orders> {
        Some(Orders { all: memory::shared_numbers(pieces * NUMBERS)?, room: Room::new()? })
    }

    pub fn stop(&self, piece: usize) {
        self.all[piece * NUMBERS].store(STOP, Ordering::Release);
    }

    /// Runs this for as many pieces as there are in the range.
    pub fn run(&self, pieces: Range<usize>, Order { program, main, logs }: Order) {
        for other in pieces.clone().skip(1) {
            self.all[other * NUMBERS].store(GO_ON, Ordering::Release);
        }
        let order = &self.all[pieces.start * NUMBERS..][..NUMBERS];
        for (to, value) in order[1..].iter().zip([program.start, program.code as u64, program.size as u64, main as u64]) {
            to.store(value, Ordering::Relaxed);
        }
        order[0].store(if logs { RUN_WITH_LOG } else { RUN }, Ordering::Release);
    }

    /// Runs files, beginning with the piece `first`, up to one that is not here or does not write to the same place. Returns
    /// the status for the process. For orders that are not there yet, something comes through `news` after each new one.
    ///
    /// # Safety
    /// Only for a process that does nothing else.
    pub unsafe fn follow(&self, first: usize, logs: bool, pieces: &[Piece], paths: &[CString], mark: &str, mut news: Option<PipeReader>) -> i32 {
        let wanted = if logs { RUN_WITH_LOG } else { RUN };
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
        let mut next = first;
        while next < pieces.len() {
            while self.kind(next) == NOTHING {
                // If there is nothing to come, whoever gives orders is gone.
                if !news.as_mut().is_some_and(|news| news.read(&mut [0; 64]).is_ok_and(|count| count > 0)) {
                    return FAILED;
                }
            }
            if self.kind(next) != wanted {
                return 0;
            }
            log::write_message(logs, &format!("{mark}N\n"));
            let Piece { file, of, .. } = pieces[next];
            let mut parts = VecDeque::new();
            // The orders for the others were there before that of the first.
            for piece in (next..next + of).filter(|piece| self.kind(*piece) != GO_ON) {
                let number = |at: usize| self.all[piece * NUMBERS + at].load(Ordering::Relaxed);
                match program(Place { start: number(1), code: number(2) as usize, size: number(3) as usize }) {
                    Ok(program) => parts.push_back((program, number(4) as usize)),
                    Err(problem) => {
                        log::write_message(logs, &look::plain(&look::error(&format!("cannot run this: {problem}"))));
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
            next += of;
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
