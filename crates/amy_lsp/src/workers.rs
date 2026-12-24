//! The processes that do the work, one job at a time each. When the compiler crashes or takes too long, only that answer
//! is missing. Between jobs, a process keeps what it knows about its program, so the next one goes to the same.
use super::analysis::{Job, Names};
use super::Event;
use serde_json::Value;
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

/// How many jobs run at once.
const MAX_RUNNING: usize = 4;

/// How many processes there are when there is little to do: with each key come an edit and often a question.
const READY: usize = 2;

/// How long a job may still run that nobody waits for. Most are done by then, and killing a process costs what it knows.
const GRACE: Duration = Duration::from_millis(50);

pub struct Workers<P> {
    command: Vec<OsString>,
    limit: Duration,
    events: SyncSender<Event>,
    /// Those that did something last come last.
    idle: Vec<Worker>,
    running: HashMap<u64, Running<P>>,
    started: u64,
}

struct Worker {
    id: u64,
    child: Child,
    stdin: ChildStdin,
    /// The program of the last job.
    root: String,
}

struct Running<P> {
    worker: Worker,
    /// `None` when nobody waits for it any more.
    purpose: Option<P>,
    answered: bool,
    began: Instant,
    until: Instant,
}

impl<P> Running<P> {
    /// Whether nobody waits for more than a list of names.
    fn is_unneeded(&self) -> bool {
        self.answered || self.purpose.is_none()
    }
}

/// What a process says about a job, in this order.
pub enum Said {
    Answer(Value),
    /// What `Desk::names` found, and whether the process takes another job.
    Names(Option<Names>, bool),
}

impl<P: Clone> Workers<P> {
    /// `command` starts a process that reads jobs from its input, one in each line. It writes two lines for each: the
    /// answer, and then a list of the names and whether it takes another job. One that takes longer than `limit` is
    /// overdue. Each line arrives as `Event::Said`.
    pub fn new(command: Vec<OsString>, limit: Duration, events: SyncSender<Event>) -> Self {
        Workers { command, limit, events, idle: Vec::new(), running: HashMap::new(), started: 0 }
    }

    fn spawn(&mut self) -> io::Result<Worker> {
        let mut child = Command::new(&self.command[0]).args(&self.command[1..]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let (stdin, stdout) = (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"));
        let (id, events) = (self.started, self.events.clone());
        self.started += 1;
        std::thread::spawn(move || {
            let mut lines = BufReader::new(stdout).split(b'\n').map_while(Result::ok);
            // Fails at the end of the output, and without a receiver, when the server has ended.
            let mut job = || {
                let answer = serde_json::from_slice(&lines.next()?).ok()?;
                events.send(Event::Said(id, Some(Said::Answer(answer)))).ok()?;
                let (names, more): (Option<_>, _) = serde_json::from_slice(&lines.next()?).ok()?;
                events.send(Event::Said(id, Some(Said::Names(names.map(Names), more)))).ok()
            };
            while job().is_some() {}
            let _ = events.send(Event::Said(id, None));
        });
        Ok(Worker { id, child, stdin, root: String::new() })
    }

    /// Starts processes, so that the next jobs find some.
    pub fn prepare(&mut self) {
        while self.idle.len() + self.running.len() < READY {
            // If it cannot start, the next job says so.
            let Ok(worker) = self.spawn() else { return };
            self.idle.insert(0, worker);
        }
    }

    /// Whether a job for this program should wait: until there is room, or because a process that knows the program is
    /// about to be done, perhaps with the list that has the answer. Any other would have to read all of it first.
    pub fn is_busy(&self, root: &str) -> bool {
        let lists = |running: &Running<P>| running.answered && running.purpose.is_some();
        let soon = |running: &Running<P>| running.worker.root == root && (lists(running) || running.is_unneeded() && running.began.elapsed() < GRACE);
        self.running.len() == MAX_RUNNING || !self.idle.iter().any(|worker| worker.root == root) && self.running.values().any(soon)
    }

    pub fn start(&mut self, job: Job, purpose: P) -> Result<(), (P, io::Error)> {
        self.idle.retain_mut(|worker| matches!(worker.child.try_wait(), Ok(None)));
        let same = self.idle.iter().rposition(|worker| worker.root == job.root);
        let ready = same.map(|i| self.idle.remove(i)).or_else(|| self.idle.pop());
        let started = ready.map_or_else(|| self.spawn(), Ok).and_then(|mut worker| {
            worker.stdin.write_all(format!("{}\n", job.to_json()).as_bytes())?;
            Ok(worker)
        });
        let mut worker = match started {
            Ok(worker) => worker,
            Err(error) => return Err((purpose, error)),
        };
        worker.root = job.root;
        let began = Instant::now();
        self.running.insert(worker.id, Running { worker, purpose: Some(purpose), answered: false, began, until: began + self.limit });
        Ok(())
    }

    /// Takes what the process `id` said, or its end. Returns what the job was for, unless nobody waits for it, and how the
    /// process ended if there is no answer.
    pub fn hear(&mut self, id: u64, said: Option<Said>) -> Option<(P, Result<Said, String>)> {
        let running = self.running.get_mut(&id)?;
        match said {
            Some(Said::Answer(answer)) => {
                running.answered = true;
                Some((running.purpose.clone()?, Ok(Said::Answer(answer))))
            }
            Some(Said::Names(names, more)) => {
                let Running { worker, purpose, .. } = self.running.remove(&id).expect("just found");
                if more {
                    self.idle.push(worker);
                    if self.idle.len() > READY {
                        end(self.idle.remove(0).child);
                    }
                } else {
                    end(worker.child);
                }
                Some((purpose?, Ok(Said::Names(names, more))))
            }
            None => {
                let Running { mut worker, purpose, answered, .. } = self.running.remove(&id).expect("just found");
                let _ = worker.child.kill();
                let status = worker.child.wait().map_or_else(|error| error.to_string(), |status| status.to_string());
                if answered { None } else { Some((purpose?, Err(status))) }
            }
        }
    }

    /// Takes note that nobody waits for these jobs any more. Returns what those were for that have no answer yet.
    pub fn forget(&mut self, unwanted: impl Fn(&P) -> bool) -> Vec<P> {
        let unwanted = self.running.values_mut().filter(|running| running.purpose.as_ref().is_some_and(&unwanted));
        unwanted.filter_map(|running| {
            running.until = running.until.min(running.began + GRACE);
            running.purpose.take().filter(|_| !running.answered)
        }).collect()
    }

    /// Kills the processes that take too long. Returns what those were for that have no answer yet.
    pub fn stop_overdue(&mut self) -> Vec<P> {
        let now = Instant::now();
        let overdue: Vec<_> = self.running.extract_if(|_, running| running.until <= now).collect();
        overdue.into_iter().filter_map(|(_, running)| {
            end(running.worker.child);
            running.purpose.filter(|_| !running.answered)
        }).collect()
    }

    /// When the next process is overdue, or no longer worth waiting for.
    pub fn deadline(&self) -> Option<Instant> {
        let now = Instant::now();
        let soon = self.running.values().filter(|running| running.is_unneeded()).map(|running| running.began + GRACE).filter(|soon| *soon > now);
        self.running.values().map(|running| running.until).chain(soon).min()
    }
}

impl<P> Drop for Workers<P> {
    fn drop(&mut self) {
        let running = self.running.values_mut().map(|running| &mut running.worker);
        self.idle.iter_mut().chain(running).for_each(|worker| {
            let _ = worker.child.kill();
            let _ = worker.child.wait();
        });
    }
}

/// Fails only if the process has ended, which is what it is for. When it had a lot of memory, its end takes a while.
fn end(mut child: Child) {
    let _ = child.kill();
    std::thread::spawn(move || child.wait());
}
