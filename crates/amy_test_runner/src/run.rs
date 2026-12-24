//! Runs test programs and reads what they tell. `std/test.amy` writes these messages.
use super::log::Log;
use amy_system::memory;
use std::hash::{BuildHasher, RandomState};
use std::io::{BufRead, BufReader, Error, ErrorKind, PipeReader, Read, Result};
use std::os::fd::AsFd;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::Duration;

/// The first byte of the mark that starts a message. It is hardly ever in a text, which makes the others easy to skip.
const START: u8 = 0x1e;

/// No part of a message is longer. The limit is for programs that damaged their own memory.
const LONGEST: usize = 1 << 20;

pub enum Event {
    /// What the program printed itself.
    Output(Vec<u8>),
    Begin { name: Text, place: String },
    /// A check failed. `quoted` says that it compared texts.
    Differ { place: String, quoted: bool, expected: Text, actual: Text },
    /// Work needed more than its budget: which kind of thing, how many it may need and did need, and where and in which
    /// function the first one was that is too many.
    Overspent { place: String, kind: usize, most: usize, made: usize, at: String, function: String },
    /// An error left the test.
    Threw(Text),
    Done { checks: u64 },
    /// The program reached the end of its file.
    Complete,
    /// The same process goes on with the next file. `lib.rs` writes this one.
    Next,
}

/// A text, or a part of it if it is long.
pub struct Text {
    pub shown: Vec<u8>,
    pub from: usize,
    pub length: usize,
}

/// A test program and everything it writes, errors included, in the order in which it does.
pub struct Running {
    process: Process,
    output: BufReader<Output>,
    mark: Vec<u8>,
}

enum Process {
    Command(Child),
    Copy(memory::Child),
}

/// Where the output of a program comes from.
struct Output {
    pipe: PipeReader,
    /// If there is a log, the program writes there itself, and only what C functions print comes through the pipe.
    log: Option<&'static Log>,
    printed: Vec<u8>,
    /// Whether nothing more comes through the pipe.
    ended: bool,
}

/// How long to wait for the end of a program before looking for new output.
const SHORTEST: Duration = Duration::from_millis(1);
const LONGEST_WAIT: Duration = Duration::from_millis(16);

impl Read for Output {
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize> {
        let Some(log) = self.log else { return self.pipe.read(buffer) };
        let mut wait = SHORTEST;
        loop {
            // In this order, since the last output comes right before the end.
            let ended = self.ended;
            let count = log.take(buffer);
            if count > 0 || ended {
                return Ok(count);
            }
            if memory::wait_for(self.pipe.as_fd(), wait)? {
                let mut printed = [0; 4096];
                let count = self.pipe.read(&mut printed)?;
                self.printed.extend_from_slice(&printed[..count]);
                self.ended = count == 0;
            } else {
                wait = (wait * 2).min(LONGEST_WAIT);
            }
        }
    }
}

/// The first part of every message, which no program can guess.
pub fn mark() -> String {
    format!("{}{:016x}", START as char, RandomState::new().hash_one(0))
}

impl Running {
    /// Starts an executable.
    pub fn start(mut command: Command, mark: &str) -> Result<Running> {
        let (pipe, output) = std::io::pipe()?;
        command.env("AMY_TEST", mark).stdin(Stdio::null()).stdout(output.try_clone()?).stderr(output);
        // The command holds the other end of the pipe, and has to be gone for the output to end.
        let child = command.spawn()?;
        drop(command);
        Ok(Running::new(Process::Command(child), pipe, None, mark))
    }

    /// Starts a copy of this process that calls `run`, which uses the mark in the environment. With `log`, programs in
    /// there write to it.
    ///
    /// # Safety
    /// No other thread may be running.
    pub unsafe fn copy(run: impl FnOnce() -> i32, log: bool, mark: &str) -> Result<Running> {
        let log = if log { Some(Log::start()?) } else { None };
        let (pipe, output) = std::io::pipe()?;
        // SAFETY: the caller made sure of it.
        let child = unsafe { memory::fork_and(output.as_fd(), run)? };
        Ok(Running::new(Process::Copy(child), pipe, log, mark))
    }

    fn new(process: Process, pipe: PipeReader, log: Option<&'static Log>, mark: &str) -> Running {
        let output = Output { pipe, log, printed: Vec::new(), ended: false };
        Running { process, output: BufReader::with_capacity(1 << 16, output), mark: mark.into() }
    }

    /// Whether `next` may have to wait for the program.
    pub fn waits(&self) -> bool {
        self.output.buffer().is_empty()
    }

    /// What happens next, or `None` when the program has ended. Fails if a message makes no sense.
    pub fn next(&mut self) -> Result<Option<Event>> {
        let bytes = self.output.fill_buf()?;
        if bytes.is_empty() {
            let printed = std::mem::take(&mut self.output.get_mut().printed);
            return Ok(if printed.is_empty() { None } else { Some(Event::Output(printed)) });
        }
        let own = bytes.iter().position(|b| *b == START).unwrap_or(bytes.len());
        if own > 0 {
            let printed = bytes[..own].to_vec();
            self.output.consume(own);
            return Ok(Some(Event::Output(printed)));
        }
        for at in 0..self.mark.len() {
            if self.output.fill_buf()?.first() != Some(&self.mark[at]) {
                return Ok(Some(Event::Output(self.mark[..at].to_vec())));
            }
            self.output.consume(1);
        }
        let event = match self.byte()? {
            b'T' => Event::Begin { name: self.text(0)?, place: self.words()? },
            kind @ (b'S' | b'V') => {
                let (place, from) = (self.words()?, self.number()?);
                Event::Differ { place, quoted: kind == b'S', expected: self.text(from)?, actual: self.text(from)? }
            }
            b'B' => Event::Overspent { place: self.words()?, kind: self.number()?, most: self.number()?, made: self.number()?, at: self.words()?, function: self.words()? },
            b'E' => Event::Threw(self.text(0)?),
            b'D' => Event::Done { checks: self.number()? as u64 },
            b'C' => Event::Complete,
            b'N' => Event::Next,
            _ => return Err(nonsense()),
        };
        if self.byte()? == b'\n' { Ok(Some(event)) } else { Err(nonsense()) }
    }

    /// Waits for the program to end.
    pub fn end(mut self) -> Result<ExitStatus> {
        match &mut self.process {
            Process::Command(child) => child.wait(),
            Process::Copy(child) => child.wait(),
        }
    }

    pub fn kill(&mut self) {
        match &mut self.process {
            // It may have ended already.
            Process::Command(child) => drop(child.kill()),
            Process::Copy(child) => child.kill(),
        }
    }

    fn byte(&mut self) -> Result<u8> {
        let mut byte = [0];
        self.output.read_exact(&mut byte)?;
        Ok(byte[0])
    }

    /// The next part of a message, which comes after its length.
    fn part(&mut self) -> Result<Vec<u8>> {
        let mut length = 0;
        loop {
            match self.byte()? {
                b':' => break,
                digit @ b'0'..=b'9' if length <= LONGEST => length = length * 10 + usize::from(digit - b'0'),
                _ => return Err(nonsense()),
            }
        }
        if length > LONGEST {
            return Err(nonsense());
        }
        let mut part = vec![0; length];
        self.output.read_exact(&mut part)?;
        Ok(part)
    }

    fn words(&mut self) -> Result<String> {
        self.part().map(|part| String::from_utf8_lossy(&part).into_owned())
    }

    fn number(&mut self) -> Result<usize> {
        self.words()?.parse().map_err(|_| nonsense())
    }

    fn text(&mut self, from: usize) -> Result<Text> {
        Ok(Text { length: self.number()?, shown: self.part()?, from })
    }
}

pub fn nonsense() -> Error {
    Error::new(ErrorKind::InvalidData, "its messages were damaged")
}
