//! `amy test`: finds test files, compiles them, runs all of them and reports.
//!
//! Files that are compiled at the same time become one program with an entry point for each of them, so that what they
//! share is compiled once. It means the same as if each was a program of its own, and one with a mistake does
//! not keep others from running. Nothing is written to disk: `amy_native` makes machine code faster than an old
//! program can be found and loaded.
//!
//! A copy of this process runs files in order, each as soon as it is compiled. If a test ends it, another copy goes on
//! with the next file. If that takes long, more copies help with the files that cannot disturb each other. What it prints does
//! not show who ran what.
mod find;
mod log;
mod orders;
mod pieces;
mod processes;
mod report;
mod run;

use amy_checker::{reach, Entry};
use amy_codegen::Mode;
use amy_common::look;
use amy_common::stack::{STACK, on_big_stack};
use amy_driver::cache::Programs;
use amy_driver::loader::Loader;
use amy_native::Translation;
use amy_system::{heap, memory};
use find::Found;
use orders::{Order, Orders, Tests, FIRST};
use pieces::Piece;
use processes::Processes;
use report::Report;
use std::collections::BTreeSet;
use std::ffi::CString;
use std::io::{Error, PipeWriter, Write};
use std::ops::Range;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Instant;

/// Nothing was tested, because there is nothing or because the command is wrong.
const NOTHING: u8 = 2;

/// What became of a test file without an order to run it.
enum Built {
    /// An executable.
    Apart(Command),
    /// Why there is none.
    Not(String),
}

/// `alone` says that no two files run at the same time.
pub fn test(path: Option<&str>, mode: Mode, alone: bool) -> Result<ExitCode, String> {
    let start = Instant::now();
    heap::start();
    let found = find::find(path).and_then(|found| match found.is_empty() {
        true => Err(look::error(&format!("there are no tests in {}: no file there ends in `{}`", path.unwrap_or("this folder"), find::SUFFIX))),
        false => Ok(found),
    });
    let found = match found {
        Ok(found) => found,
        Err(problem) => {
            look::show(&problem);
            return Ok(NOTHING.into());
        }
    };
    run_all(&found, mode, alone, start).map_err(|e| look::error(&format!("cannot run tests: {e}")))
}

// ---- compiling ----

/// With fewer bytes than this, most of the work of a thread is what every program has.
const LITTLE: u64 = 40 << 10;
/// How much a thread takes at once, if there is that much for each.
const PORTION: u64 = 48 << 10;

/// What the threads that compile have done so far.
struct Builder<'a> {
    found: &'a [Found],
    pieces: &'a [Piece],
    mode: Mode,
    loader: Loader,
    /// For the process that runs tests, and how to wake it. Without them, all files become executables.
    orders: Option<&'a Orders>,
    wake: Option<PipeWriter>,
    /// The pieces that nobody compiles yet.
    left: Mutex<&'a [Piece]>,
    /// How many bytes each thread gets if all get the same.
    share: u64,
    files: Mutex<Vec<File>>,
    news: Condvar,
    threads: usize,
}

struct File {
    /// Its first piece.
    start: usize,
    /// How many of its pieces are not compiled yet, and the others. One that cannot be compiled is `None`.
    left: usize,
    parts: Vec<(Range<usize>, Option<Order>)>,
    built: Option<Built>,
}

/// A test file that a thread compiles, or a part of one: its number, and what the checker needs to know.
struct Unit {
    file: usize,
    entry: Entry,
}

/// The file that says how much all of them import. The parts of a single one are large enough in any case.
fn largest(found: &[Found]) -> Option<&Path> {
    let files = found.iter().filter(|file| found.len() > 1 && file.problem.is_none());
    files.max_by_key(|file| file.size).map(|file| &*file.path)
}

/// How many threads have enough to do, if all files import as much as the largest one, which `loader` has read. A small file can
/// be the test of a large program.
fn worthwhile(found: &[Found], loader: &mut Loader) -> usize {
    let Some(largest) = largest(found) else { return usize::MAX };
    let imported = loader.load(largest).map_or(0, |id| loader.size_of_imports(id));
    let all: u64 = found.iter().map(|file| file.size + imported).sum();
    all.div_ceil(LITTLE).max(1) as usize
}

fn size(pieces: &[Piece]) -> u64 {
    pieces.iter().map(|piece| piece.size).sum()
}

impl<'a> Builder<'a> {
    fn new(found: &'a [Found], pieces: &'a [Piece], processors: usize, mode: Mode, mut loader: Loader, orders: Option<&'a Orders>, wake: Option<PipeWriter>) -> Builder<'a> {
        let threads = processors.min(pieces.len()).min(worthwhile(found, &mut loader));
        let starts = pieces.iter().enumerate().filter(|(_, piece)| piece.part == 0);
        let files = starts.map(|(start, piece)| File { start, left: piece.of, parts: Vec::new(), built: None }).collect();
        Builder {
            found,
            pieces,
            mode,
            loader,
            orders,
            wake,
            left: Mutex::new(pieces),
            share: size(pieces) / threads as u64 + 1,
            files: Mutex::new(files),
            news: Condvar::new(),
            threads,
        }
    }

    fn files(&self) -> MutexGuard<'_, Vec<File>> {
        self.files.lock().expect("no thread panics")
    }

    /// Compiles files as long as there are any.
    fn work(&self) {
        let mut loader = self.loader.clone();
        loop {
            let pieces = self.take();
            if pieces.is_empty() {
                // Freeing it takes long, and the memory is not needed for anything else.
                return std::mem::forget(loader);
            }
            let mut units = Vec::new();
            for pieces in pieces.chunk_by(|a, b| a.file == b.file) {
                let Piece { file, part, of, .. } = pieces[0];
                let part = part..part + pieces.len();
                if pieces.len() == of {
                    match self.load(&mut loader, file) {
                        Ok(id) => units.push(Unit { file, entry: Entry::whole(id) }),
                        Err(problem) => self.done(file, Built::Not(problem)),
                    }
                    continue;
                }
                let mut entry = Entry { file: 0, from: part.start, to: part.end, of };
                match loader.load_without(&self.found[file].path, |text| pieces::others(text, &entry.starts(text.len()))) {
                    Ok(id) => {
                        entry.file = id;
                        units.push(Unit { file, entry });
                    }
                    Err(_) => self.part(&mut loader, file, part, None),
                }
            }
            let files: Vec<usize> = units.iter().map(|unit| unit.entry.file).collect();
            for units in together(&loader, units) {
                self.compile(&mut loader, &units);
            }
            files.into_iter().for_each(|file| loader.forget(file));
        }
    }

    fn load(&self, loader: &mut Loader, file: usize) -> Result<usize, String> {
        let Found { path, problem, .. } = &self.found[file];
        problem.clone().map_or_else(|| loader.load(path), Err)
    }

    /// The next pieces for a thread. Most are of one size, since a thread needs memory for the largest, and what every program has is
    /// compiled again for each. Of very many, the first are larger.
    fn take(&self) -> &'a [Piece] {
        let mut left = self.left.lock().expect("no thread panics");
        let enough = (size(&left) / (4 * self.threads as u64)).max(self.share.min(PORTION));
        let (mut count, mut taken) = (0, 0);
        while count < left.len() && taken < enough {
            taken += left[count].size;
            count += 1;
        }
        let (pieces, others) = left.split_at(count);
        *left = others;
        pieces
    }

    fn done(&self, file: usize, built: Built) {
        let mut files = self.files();
        if let Some(orders) = self.orders {
            match built {
                Built::Apart(_) => orders.stop(files[file].start),
                Built::Not(_) => orders.skip(files[file].start),
            }
        }
        files[file].built = Some(built);
        drop(files);
        self.news.notify_all();
        self.tell();
    }

    /// Wakes the first process that runs tests, after an order.
    fn tell(&self) {
        // If nobody reads this any more, nobody has to wake up.
        let _ = self.wake.as_ref().map(|mut wake| wake.write_all(&[0]));
    }

    /// Notes what became of a part of a file. Whoever has the last one decides about the file: it runs in parts if all of them
    /// can. Otherwise it is compiled as a whole, which also finds out what is wrong with it.
    fn part(&self, loader: &mut Loader, number: usize, part: Range<usize>, order: Option<Order>) {
        let mut files = self.files();
        let file = &mut files[number];
        file.left -= part.len();
        file.parts.push((part, order));
        if file.left > 0 {
            return;
        }
        let start = file.start;
        let mut parts = std::mem::take(&mut file.parts);
        drop(files);
        // The first one last, since the file starts to run with that.
        parts.sort_by_key(|(part, _)| std::cmp::Reverse(part.start));
        let all = |is: fn(Order) -> bool| parts.iter().all(|(_, order)| order.is_some_and(is));
        let (logs, inward) = (all(|order| order.logs), all(|order| order.inward));
        let orders: Option<Vec<_>> = parts.into_iter().map(|(part, order)| Some((part, order?))).collect();
        match (orders, self.orders) {
            (Some(parts), Some(orders)) => {
                parts.into_iter().for_each(|(part, order)| orders.run(start + part.start..start + part.end, Order { logs, inward, ..order }));
                self.tell();
            }
            _ => match self.load(loader, number) {
                Ok(id) => self.compile(loader, &[Unit { file: number, entry: Entry::whole(id) }]),
                Err(problem) => self.done(number, Built::Not(problem)),
            },
        }
    }

    /// Waits until a file is compiled.
    fn wait(&self, file: usize) -> Built {
        let mut files = self.news.wait_while(self.files(), |files| files[file].built.is_none()).expect("no thread panics");
        files[file].built.take().expect("it was waited for")
    }

    /// Compiles files as one program, or on their own if that does not work.
    fn compile(&self, loader: &mut Loader, units: &[Unit]) {
        let Some(orders) = self.orders else {
            return units.iter().for_each(|unit| self.apart(loader, unit));
        };
        let entries: Vec<Entry> = units.iter().map(|unit| unit.entry.clone()).collect();
        let checked = loader.files(&entries, true).and_then(|files| Ok((files.check()?, files.sources)));
        let problem = match checked {
            Ok((program, sources)) => {
                let logs = !program.externs.iter().any(|function| function.noticeable);
                let replaced = [&orders::FUNCTIONS[..], &[("write", log::write as *const ()), ("writev", log::write_all as *const ())]].concat();
                // Nobody asks if there is only one file.
                let inward = if self.found.len() > 1 { reach::inward(&program) } else { vec![false; units.len()] };
                let mut translation = Translation::default();
                let generated = amy_codegen::generate_for_memory(&program, sources, self.mode, amy_native::is_known, |ir| translation.add(ir));
                let made = generated.map(|generated| amy_native::place(translation, &generated, &replaced, &orders.room));
                if self.left.lock().expect("no thread panics").is_empty() {
                    // As above.
                    std::mem::forget(program);
                }
                match made {
                    Some(Ok(program)) => {
                        let order = |number: usize| Order { program: program.place, main: program.mains[number], logs, inward: inward[number] };
                        let (whole, parts): (Vec<_>, Vec<_>) = units.iter().enumerate().partition(|(_, unit)| unit.entry.is_whole());
                        for (number, unit) in &whole {
                            let start = self.files()[unit.file].start;
                            orders.run(start..start + self.pieces[start].of, order(*number));
                        }
                        self.tell();
                        for (number, Unit { file, entry }) in parts {
                            self.part(loader, *file, entry.from..entry.to, Some(order(number)));
                        }
                        return;
                    }
                    // Something that only `clang` can do.
                    _ => None,
                }
            }
            Err(problem) => Some(problem),
        };
        match (units, problem) {
            ([Unit { file, entry }], _) if !entry.is_whole() => self.part(loader, *file, entry.from..entry.to, None),
            ([unit], Some(problem)) => self.done(unit.file, Built::Not(problem)),
            ([unit], None) => self.apart(loader, unit),
            _ => {
                let (some, others) = units.split_at(units.len() / 2);
                self.compile(loader, some);
                self.compile(loader, others);
            }
        }
    }

    /// Makes an executable of a file.
    fn apart(&self, loader: &mut Loader, unit: &Unit) {
        let program = loader.files(std::slice::from_ref(&unit.entry), true).and_then(|files| {
            let ir = amy_codegen::generate(&files.check()?, files.sources, self.mode);
            Programs::new(self.mode)?.program(&ir)
        });
        self.done(unit.file, program.map_or_else(Built::Not, Built::Apart));
    }
}

/// Sorts files into groups that can be one program. All files of a program see the methods that any of them adds to
/// types, and none of them can be imported by another.
fn together(loader: &Loader, units: Vec<Unit>) -> Vec<Vec<Unit>> {
    #[derive(Default)]
    struct Group {
        extending: BTreeSet<usize>,
        imported: BTreeSet<usize>,
        entries: BTreeSet<usize>,
        units: Vec<Unit>,
    }
    let mut groups: Vec<Group> = Vec::new();
    for unit in units {
        let id = unit.entry.file;
        let mut imported = loader.reached([id]);
        let extending: BTreeSet<usize> = imported.iter().copied().filter(|file| loader.extends(*file)).collect();
        imported.remove(&id);
        let fits = |group: &Group| group.extending == extending && !group.imported.contains(&id) && imported.iter().all(|file| !group.entries.contains(file));
        let at = groups.iter().position(fits).unwrap_or(groups.len());
        if at == groups.len() {
            groups.push(Group { extending, ..Group::default() });
        }
        groups[at].imported.extend(imported);
        groups[at].entries.insert(id);
        groups[at].units.push(unit);
    }
    groups.into_iter().map(|group| group.units).collect()
}

// ---- running ----

/// Compiles all files, runs them in order and reports.
fn run_all(found: &[Found], mode: Mode, alone: bool, start: Instant) -> std::io::Result<ExitCode> {
    let mark = run::mark();
    // SAFETY: this is still the only thread, so nothing reads the environment meanwhile.
    unsafe { std::env::set_var("AMY_TEST", &mark) };
    let paths: Vec<CString> = found.iter().map(|file| CString::new(file.path.as_os_str().as_bytes()).expect("a path has no zeros")).collect();
    // Each thread would start a clang for its part, and that takes longer than all else.
    let processors = processors(found);
    let pieces = pieces::divide(found, if mode.checks() { 1 } else { processors });
    let orders = if mode.checks() { None } else { Orders::new(pieces.len()) };
    let tests = Tests { pieces: &pieces, paths, mark, runner: std::process::id() };
    // Each process has so much of the memory for itself.
    const SHARE: u64 = 2 << 30;
    let most = if alone { 1 } else { processors.min((memory::size() / SHARE) as usize) };
    let mut processes = Processes::new(found, &tests, orders.as_ref(), most);
    let mut wake = None;
    if orders.is_some() {
        let (news, waker) = std::io::pipe()?;
        wake = Some(waker);
        // Tests may call it, so both processes need it at the same address.
        memory::open_mathematics();
        // Only the compiler has `wake`, so that the pipe ends with the compiler.
        // SAFETY: this is still the only thread.
        unsafe { processes.start(FIRST, 0, Some(news), || wake = None)? };
    }
    let loader = on_big_stack(|| {
        let loader = Loader::for_tests(largest(found));
        heap::leave();
        loader
    });
    let builder = Builder::new(found, &pieces, processors, mode, loader.map_err(Error::other)?, orders.as_ref(), wake);
    std::thread::scope(|scope| {
        // It ends with this, so that nothing goes on if something fails here.
        let mut processes = processes;
        let work = || {
            builder.work();
        };
        let start_thread = |_| std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, work);
        processes.threads = (0..builder.threads).map(start_thread).collect::<Result<_, _>>()?;
        let mut report = Report::new(found.len() > 1);
        (0..found.len()).try_for_each(|file| processes.report(file, &builder, &mut report))?;
        processes.end(&mut report)?;
        report.finish(start.elapsed()).map(ExitCode::from)
    })
}

/// How many threads to use. If other programs wait for a processor already, threads mostly wait as well, and only a lot of
/// work gets done sooner with more of them.
fn processors(found: &[Found]) -> usize {
    const MUCH: u64 = 256 << 10;
    let all = memory::processors();
    let work = found.iter().map(|file| file.size).sum::<u64>() / MUCH;
    // Only Linux tells.
    let crowded = std::fs::read_to_string("/proc/pressure/cpu").is_ok_and(|pressure| is_crowded(&pressure));
    if crowded { all.min(1 + work as usize) } else { all }
}

/// Whether programs had to wait for a processor in more than a tenth of the last ten seconds.
fn is_crowded(pressure: &str) -> bool {
    const TENTH: f64 = 10.0;
    let share = pressure.strip_prefix("some avg10=").and_then(|rest| rest.split(' ').next());
    share.and_then(|share| share.parse::<f64>().ok()).is_some_and(|share| share > TENTH)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_crowded_computer_says_so() {
        assert!(super::is_crowded("some avg10=45.47 avg60=46.62 avg300=52.45 total=17291234405\nfull avg10=0.00"));
        assert!(!super::is_crowded("some avg10=2.12 avg60=5.06 avg300=4.53 total=151233811\n"));
        assert!(!super::is_crowded("something else"));
    }
}
