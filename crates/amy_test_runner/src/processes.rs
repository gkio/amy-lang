//! The processes that run test files, and what they say, in the order of the files.
//!
//! The first one starts right away and runs everything in order. If that takes long, it gets helpers for the files that nothing
//! outside of their program notices, one for each fast processor. All others still run one after another.
use super::find::Found;
use super::log::Log;
use super::orders::{Orders, State, Tests, FIRST};
use super::report::Report;
use super::run::{nonsense, Event, Running, LONGEST_WAIT, SHORTEST};
use super::{Builder, Built};
use amy_system::memory;
use std::io::{Error, PipeReader, PipeWriter, Read, Result};
use std::thread::ScopedJoinHandle;
use std::time::{Duration, Instant};

/// Most tests are over sooner than helpers could start.
const LONG: Duration = Duration::from_millis(5);

pub struct Processes<'a, 'scope> {
    found: &'a [Found],
    tests: &'a Tests<'a>,
    /// Without them, each file has an executable.
    orders: Option<&'a Orders>,
    /// For each file, its first piece.
    starts: Vec<usize>,
    /// The last one is for executables.
    running: Vec<Option<Running>>,
    logs: Vec<Option<&'static Log>>,
    /// Closes when this process ends, however that happens. Helpers end then too, also in the middle of a test.
    alive: Option<(PipeReader, PipeWriter)>,
    /// Those that compile. A copy of this process has only this thread, and others could be holding a lock that would never
    /// open there. So there are no copies before they are done.
    pub threads: Vec<ScopedJoinHandle<'scope, ()>>,
    done: Option<Instant>,
    /// Whether the first process has or had help, and whether no file is left for more.
    helped: bool,
    enough: bool,
}

impl<'a> Processes<'a, '_> {
    pub fn new(found: &'a [Found], tests: &'a Tests<'a>, orders: Option<&'a Orders>, most: usize) -> Self {
        let starts = tests.pieces.iter().enumerate().filter(|(_, piece)| piece.part == 0).map(|(start, _)| start).collect();
        let most = if orders.is_some() { most.clamp(1, found.len()) } else { 1 };
        Processes { found, tests, orders, starts, running: (0..=most).map(|_| None).collect(), logs: vec![None; most], alive: None, threads: Vec::new(), done: None, helped: false, enough: most == 1 }
    }

    /// Starts one that runs what is left from `file` on.
    ///
    /// # Safety
    /// No other thread may be running.
    pub unsafe fn start(&mut self, process: usize, file: usize, news: Option<PipeReader>, before: impl FnOnce()) -> Result<()> {
        let orders = self.orders.expect("only these run in copies");
        let log = match self.logs[process] {
            Some(log) => log,
            None => Log::new()?,
        };
        self.logs[process] = Some(log);
        let run = || {
            before();
            // Only the process that this is a copy of may have the other end.
            if let Some((mut end, _)) = self.alive.take().map(|(end, other)| (end, drop(other))) && process != FIRST {
                std::thread::spawn(move || {
                    let _ = end.read(&mut [0]);
                    memory::exit_now(1)
                });
            }
            // SAFETY: this is a new process.
            unsafe { orders.follow(process, self.starts[file], self.tests, news) }
        };
        // SAFETY: the caller made sure of it.
        let running = unsafe { Running::copy(run, log, &self.tests.mark)? };
        self.running[process] = Some(running);
        Ok(())
    }

    /// Has a file run, if that has not happened yet, and reports what comes of it.
    pub fn report(&mut self, file: usize, builder: &Builder, report: &mut Report) -> Result<()> {
        let piece = self.starts[file];
        let state = |orders: Option<&Orders>| orders.map_or(State::Elsewhere, |orders| orders.state(piece));
        let (mut wait, mut begun) = (SHORTEST, false);
        loop {
            match state(self.orders) {
                State::Taken(process) => {
                    let logs = self.orders.is_some_and(|orders| orders.logs(piece));
                    self.running(process).use_log(logs);
                    return self.read(process, file, report);
                }
                State::Broken | State::Elsewhere => break,
                // The first one may be ahead already.
                State::Left { beside: true } if self.helped => {
                    std::thread::sleep(SHORTEST);
                    self.help(file, report)?;
                }
                now @ (State::Left { .. } | State::Unknown) => match (&mut self.running[FIRST], now) {
                    (Some(first), _) => {
                        report.flush()?;
                        let heard = first.hears(wait)?;
                        wait = (wait * 2).min(LONGEST_WAIT);
                        if heard && matches!(state(self.orders), State::Left { .. } | State::Unknown) {
                            self.drain(FIRST, report)?;
                        }
                        self.help(file, report)?;
                    }
                    (None, State::Unknown) => self.join(),
                    (None, _) if begun => return Err(Error::other("a copy of this process ended at once")),
                    (None, _) => {
                        begun = true;
                        self.join();
                        report.flush()?;
                        // SAFETY: all others have ended.
                        unsafe { self.start(FIRST, file, None, || {})? };
                    }
                },
            }
        }
        match builder.wait(file) {
            Built::Not(problem) => report.not_compiled(&self.found[file].path, &problem),
            Built::Apart(command) => {
                // The first process waits in front of this file, so that no two run at the same time that could notice each other.
                let last = self.running.len() - 1;
                self.running[last] = Some(Running::start(command, &self.tests.mark)?);
                self.read(last, file, report)?;
                if let Some(orders) = self.orders {
                    orders.skip(piece);
                    builder.tell();
                }
                Ok(())
            }
        }
    }

    /// Starts helpers if it is worth it.
    fn help(&mut self, file: usize, report: &mut Report) -> Result<()> {
        let Some(orders) = self.orders.filter(|_| !self.enough && self.threads.iter().all(|thread| thread.is_finished())) else { return Ok(()) };
        if self.done.get_or_insert_with(Instant::now).elapsed() < LONG {
            return Ok(());
        }
        let missing: Vec<usize> = (FIRST + 1..self.logs.len()).filter(|process| self.running[*process].is_none()).collect();
        if missing.is_empty() {
            return Ok(());
        }
        let left = self.starts[file..].iter().filter(|piece| orders.is_left(**piece)).take(missing.len()).count();
        if left == 0 {
            self.enough = true;
            return Ok(());
        }
        self.join();
        report.flush()?;
        if self.alive.is_none() {
            self.alive = Some(std::io::pipe()?);
        }
        self.helped = true;
        orders.help();
        // SAFETY: all other threads have ended.
        missing.into_iter().take(left).try_for_each(|process| unsafe { self.start(process, file, None, || {}) })
    }

    fn join(&mut self) {
        for thread in self.threads.drain(..) {
            thread.join().unwrap_or_else(|p| std::panic::resume_unwind(p));
        }
    }

    /// Reports what a process says until a file is over.
    fn read(&mut self, process: usize, file: usize, report: &mut Report) -> Result<()> {
        let path = &self.found[file].path;
        // Whether it got to the end of the file, and why nothing more it says can be trusted.
        let (mut complete, mut damaged) = (false, None);
        loop {
            let mut wait = SHORTEST;
            while self.running(process).waits() {
                report.flush()?;
                let heard = self.running(process).hears(wait)?;
                self.help(file, report)?;
                if heard {
                    break;
                }
                wait = (wait * 2).min(LONGEST_WAIT);
            }
            let event = match self.running(process).next() {
                Ok(None) => break,
                Ok(Some(event)) => event,
                Err(e) => {
                    damaged = Some(e);
                    break self.running(process).kill();
                }
            };
            match event {
                Event::Output(bytes) => report.output(&bytes)?,
                Event::Over if complete => return Ok(()),
                event if complete || matches!(event, Event::Over) => {
                    damaged = Some(nonsense());
                    break self.running(process).kill();
                }
                Event::Begin { name, place } => report.begin(&name, &place)?,
                Event::Differ { place, quoted, expected, actual } => report.differ(&place, quoted, &expected, &actual)?,
                Event::Overspent { place, kind, most, made, at, function } => report.overspent(&place, kind, most, made, &at, &function)?,
                Event::Threw(message) => report.threw(&message)?,
                Event::Done { checks } => report.done(path, checks)?,
                Event::Complete => {
                    complete = true;
                    report.complete(path)?;
                }
                Event::Over => unreachable!("handled above"),
            }
        }
        let status = self.running(process).end()?;
        self.running[process] = None;
        if !complete || damaged.is_some() || !status.success() {
            let why = damaged.map_or(status.to_string(), |e| e.to_string());
            report.stopped(path, complete, &why)?;
        }
        Ok(())
    }

    fn running(&mut self, process: usize) -> &mut Running {
        self.running[process].as_mut().expect("it has begun with a file, and nobody has heard its end")
    }

    /// Passes on what a process prints between two files, or notices its end.
    fn drain(&mut self, process: usize, report: &mut Report) -> Result<()> {
        let Some(running) = &mut self.running[process] else { return Ok(()) };
        match running.next() {
            Ok(Some(Event::Output(bytes))) => return report.output(&bytes),
            Ok(None) => {}
            Ok(Some(_)) | Err(_) => running.kill(),
        }
        running.end()?;
        self.running[process] = None;
        Ok(())
    }

    /// Waits for all of them, after the last file.
    pub fn end(&mut self, report: &mut Report) -> Result<()> {
        for process in 0..self.running.len() {
            while self.running[process].is_some() {
                self.drain(process, report)?;
            }
        }
        Ok(())
    }
}

/// Nobody reads what they say any more if the report could not be printed.
impl Drop for Processes<'_, '_> {
    fn drop(&mut self) {
        self.running.iter_mut().flatten().for_each(Running::kill);
    }
}
