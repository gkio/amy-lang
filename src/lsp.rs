//! The language server: answers an editor on standard input and output, in the Language Server Protocol 3.17.
//!
//! This process holds the open texts and the conversation, and never compiles. For everything that needs the compiler
//! it starts itself once more, with one job and all open texts, and that process ends with its answer.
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

use analysis::Job;
use serde_json::Value;
use server::Server;
use std::ffi::OsString;
use std::io::{self, BufReader, Read, Write};
use std::process::ExitCode;
use std::sync::mpsc::{sync_channel, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};
use workers::Workers;

/// How long one job can take.
const LIMIT: Duration = Duration::from_secs(10);

/// How many events wait before those who bring more have to.
const MAX_EVENTS: usize = 64;

pub enum Event {
    Message(serde_json::Result<Value>),
    /// Nothing more can be read, and why, if that is a mistake.
    End(Option<String>),
    /// The answer to a job, if there is one.
    Done(u64, Option<Value>),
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
        let next = match server.deadline() {
            Some(deadline) => queue.recv_timeout(deadline.saturating_duration_since(Instant::now())),
            None => queue.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let handled = match next {
            Ok(event) => server.handle(event),
            Err(RecvTimeoutError::Timeout) => server.tick().map(|()| None),
            Err(RecvTimeoutError::Disconnected) => unreachable!("the workers keep a sender"),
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

/// Does one job from standard input.
pub fn work() -> ExitCode {
    let mut job = Vec::new();
    // Without a job, the server has ended.
    if io::stdin().read_to_end(&mut job).is_err() || job.is_empty() {
        return ExitCode::SUCCESS;
    }
    let Some(job) = serde_json::from_slice(&job).ok().and_then(|job| Job::from_json(&job)) else {
        eprintln!("error: this is no job for `amy lsp --worker`");
        return ExitCode::FAILURE;
    };
    let answer = job.run().to_string();
    match io::stdout().write_all(answer.as_bytes()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
