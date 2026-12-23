//! The processes that do the work, each for one job. When a job is no longer wanted, its process is killed. When the
//! compiler crashes, only that answer is missing. Starting a process takes longer than most jobs, so a few wait for theirs.
use super::analysis::Job;
use super::Event;
use serde_json::Value;
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

/// How many jobs run at once.
const MAX_RUNNING: usize = 4;

/// How many processes wait: with each key come an edit and often a question.
const IDLE: usize = 2;

/// How large an answer may be.
const MAX_ANSWER: u64 = 64 << 20;

pub struct Workers<P> {
    command: Vec<OsString>,
    limit: Duration,
    events: SyncSender<Event>,
    idle: Vec<Child>,
    running: HashMap<u64, Running<P>>,
    started: u64,
}

struct Running<P> {
    child: Child,
    purpose: P,
    until: Instant,
}

impl<P> Workers<P> {
    /// `command` starts a process that reads a job from its input until that ends, and writes the answer. One that takes
    /// longer than `limit` is overdue. Answers arrive as `Event::Done`.
    pub fn new(command: Vec<OsString>, limit: Duration, events: SyncSender<Event>) -> Self {
        Workers { command, limit, events, idle: Vec::new(), running: HashMap::new(), started: 0 }
    }

    fn spawn(&self) -> io::Result<Child> {
        Command::new(&self.command[0]).args(&self.command[1..]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()
    }

    /// Starts processes, so that the next jobs find some.
    pub fn prepare(&mut self) {
        while self.idle.len() < IDLE {
            // If it cannot start, the next job says so.
            let Ok(child) = self.spawn() else { return };
            self.idle.push(child);
        }
    }

    pub fn is_full(&self) -> bool {
        self.running.len() == MAX_RUNNING
    }

    pub fn start(&mut self, job: Job, purpose: P) -> Result<(), (P, io::Error)> {
        let ready = std::iter::from_fn(|| self.idle.pop()).find_map(|mut child| matches!(child.try_wait(), Ok(None)).then_some(child));
        let mut child = match ready.map_or_else(|| self.spawn(), Ok) {
            Ok(child) => child,
            Err(error) => return Err((purpose, error)),
        };
        let (mut stdin, stdout) = (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"));
        let (id, events) = (self.started, self.events.clone());
        self.started += 1;
        self.running.insert(id, Running { child, purpose, until: Instant::now() + self.limit });
        std::thread::spawn(move || {
            let mut answer = Vec::new();
            let done = stdin.write_all(job.to_json().to_string().as_bytes()).and_then(|()| {
                drop(stdin);
                stdout.take(MAX_ANSWER).read_to_end(&mut answer)
            });
            let answer = done.ok().and_then(|_| serde_json::from_slice(&answer).ok());
            // Without a receiver, the server has ended.
            let _ = events.send(Event::Done(id, answer));
        });
        Ok(())
    }

    /// Takes note that the job `id` is done. Returns what it was for, unless it was stopped, and how its process ended
    /// if there is no answer.
    pub fn finish(&mut self, id: u64, answer: Option<Value>) -> Option<(P, Result<Value, String>)> {
        let Running { mut child, purpose, .. } = self.running.remove(&id)?;
        let answer = answer.ok_or_else(|| {
            let _ = child.kill();
            child.wait().map_or_else(|error| error.to_string(), |status| status.to_string())
        });
        // After its answer, a process has nothing left to do.
        let _ = child.wait();
        Some((purpose, answer))
    }

    /// Kills the processes whose jobs are no longer wanted, and returns what they were for.
    pub fn stop(&mut self, unwanted: impl Fn(&P) -> bool) -> Vec<P> {
        let ids: Vec<_> = self.running.iter().filter(|(_, r)| unwanted(&r.purpose)).map(|(id, _)| *id).collect();
        ids.into_iter().map(|id| self.kill(id)).collect()
    }

    /// Kills the processes that take too long, and returns what they were for.
    pub fn stop_overdue(&mut self) -> Vec<P> {
        let now = Instant::now();
        let ids: Vec<_> = self.running.iter().filter(|(_, r)| r.until <= now).map(|(id, _)| *id).collect();
        ids.into_iter().map(|id| self.kill(id)).collect()
    }

    fn kill(&mut self, id: u64) -> P {
        let Running { mut child, purpose, .. } = self.running.remove(&id).expect("just found");
        end(&mut child);
        purpose
    }

    /// When the next process is overdue.
    pub fn deadline(&self) -> Option<Instant> {
        self.running.values().map(|r| r.until).min()
    }
}

impl<P> Drop for Workers<P> {
    fn drop(&mut self) {
        self.idle.iter_mut().chain(self.running.values_mut().map(|r| &mut r.child)).for_each(end);
    }
}

/// Fails only if the process has ended, which is what it is for.
fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}
