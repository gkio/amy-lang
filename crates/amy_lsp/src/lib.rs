//! The language server: answers an editor on standard input and output, in the Language Server Protocol 3.17.
//!
//! This process holds the open texts and the conversation, and never compiles. For everything that needs the compiler
//! it starts itself once more. Such a process gets one job after another, each with all open texts, and keeps what it
//! knows about the files that a program imports. When it has read a lot, another one takes its place.
mod analysis;
#[cfg(test)]
mod cases;
mod documents;
mod server;
#[cfg(test)]
mod tests;
mod text;
mod uri;
mod wire;
mod workers;

use analysis::{Desk, Job, Task};
use serde_json::Value;
use server::Server;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::ExitCode;
use std::sync::mpsc::{channel, sync_channel, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};
use workers::{Said, Workers};

/// How long one job can take.
const LIMIT: Duration = Duration::from_secs(10);

/// How many events wait before those who bring more have to.
const MAX_EVENTS: usize = 64;

pub enum Event {
    Message(serde_json::Result<Value>),
    /// Nothing more can be read, and why, if that is a mistake.
    End(Option<String>),
    /// What a process said, or that there will be no more.
    Said(u64, Option<Said>),
}

pub fn serve() -> ExitCode {
    let program = match std::env::current_exe() {
        Ok(program) => program,
        Err(error) => {
            eprintln!("error: cannot find amy itself: {error}");
            return ExitCode::FAILURE;
        }
    };
    let command = vec![program.into(), "lsp".into(), "--worker".into()];
    converse(io::stdin(), io::stdout().lock(), command, LIMIT).into()
}

/// Holds a whole conversation, and returns the exit code.
fn converse(input: impl Read + Send + 'static, output: impl Write, command: Vec<OsString>, limit: Duration) -> u8 {
    let (events, queue) = sync_channel(MAX_EVENTS);
    let mut server = Server::new(output, Workers::new(command, limit, events.clone()));
    std::thread::spawn(move || listen(input, events));
    loop {
        // First all that is there: while someone types, only the last text matters.
        let handled = match queue.try_recv() {
            Ok(event) => server.handle(event),
            Err(_) => server.tick().and_then(|()| {
                let next = match server.deadline() {
                    Some(deadline) => queue.recv_timeout(deadline.saturating_duration_since(Instant::now())),
                    None => queue.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                match next {
                    Ok(event) => server.handle(event),
                    Err(RecvTimeoutError::Timeout) => Ok(None),
                    Err(RecvTimeoutError::Disconnected) => unreachable!("the workers keep a sender"),
                }
            }),
        };
        match handled {
            Ok(None) => {}
            Ok(Some(code)) => return code,
            // Nobody reads the answers any more.
            Err(_) => return 1,
        }
    }
}

fn listen(input: impl Read, events: SyncSender<Event>) {
    let mut input = BufReader::new(input);
    loop {
        let event = match wire::read(&mut input) {
            Ok(Some(message)) => Event::Message(message),
            Ok(None) => Event::End(None),
            Err(error) => Event::End(Some(error.to_string())),
        };
        let last = matches!(event, Event::End(_));
        if events.send(event).is_err() || last {
            return;
        }
    }
}

/// Does the jobs from standard input.
pub fn work() -> ExitCode {
    let (sender, jobs) = channel();
    // The server never waits for a process to read.
    std::thread::spawn(move || io::stdin().lock().lines().map_while(Result::ok).try_for_each(|job| sender.send(job)));
    let mut desk = Desk::new();
    let mut out = io::stdout().lock();
    for job in jobs {
        let Some(job) = serde_json::from_str(&job).ok().and_then(|job| Job::from_json(&job)) else {
            eprintln!("error: this is no job for `amy lsp --worker`");
            return ExitCode::FAILURE;
        };
        let answered = writeln!(out, "{}", desk.answer(&job)).and_then(|()| {
            let names = if let Task::Check = job.task { desk.names(&job) } else { None };
            writeln!(out, "{}", serde_json::to_string(&(names.map(|names| names.0), !desk.is_full()))?)
        });
        if answered.is_err() {
            return ExitCode::FAILURE;
        }
        if desk.is_full() {
            break;
        }
    }
    ExitCode::SUCCESS
}
