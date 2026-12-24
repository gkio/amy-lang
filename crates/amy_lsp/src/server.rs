//! The conversation with the editor. It only decides what has to be done; other processes do it. So it always listens.
use super::analysis::{Job, Task};
use super::documents::{position, Documents};
use super::workers::{Said, Workers};
use super::{wire, Event};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::Instant;

/// How many questions wait for a process. Before there are more, the oldest gets an error.
const MAX_WAITING: usize = 64;

// The numbers that the protocol has for errors.
const PARSE_ERROR: i32 = -32700;
const INVALID_REQUEST: i32 = -32600;
const METHOD_NOT_FOUND: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;
const NOT_INITIALIZED: i32 = -32002;
const CANCELLED: i32 = -32800;
const REQUEST_FAILED: i32 = -32803;

pub struct Server<W> {
    out: W,
    phase: Phase,
    client: Client,
    documents: Documents,
    workers: Workers<Purpose>,
    waiting: VecDeque<(Value, Job)>,
}

#[derive(PartialEq)]
enum Phase {
    /// Before `initialize`,
    New,
    Running,
    /// and after `shutdown`.
    Ending,
}

/// What the editor can do.
#[derive(Default)]
struct Client {
    markdown: bool,
    related: bool,
    /// Whether it tells of files that change on the disk if it is asked to.
    watches: bool,
}

/// What a process works for.
#[derive(Clone)]
pub enum Purpose {
    /// Finding the mistakes in this revision of the program that starts at this file.
    Check(PathBuf, u64),
    /// Answering the request with this id.
    Answer(Value, Task),
}

impl<W: Write> Server<W> {
    pub fn new(out: W, workers: Workers<Purpose>) -> Self {
        Server { out, phase: Phase::New, client: Client::default(), documents: Documents::default(), workers, waiting: VecDeque::new() }
    }

    /// When to call `tick`, if nothing happens before.
    pub fn deadline(&self) -> Option<Instant> {
        self.workers.deadline()
    }

    /// Takes one event. Returns the exit code when the conversation is over. After the last event for now comes
    /// `tick`, so that only the last of many edits is checked.
    pub fn handle(&mut self, event: Event) -> io::Result<Option<u8>> {
        match event {
            Event::Message(Ok(message)) => {
                if let Some(code) = self.message(&message)? {
                    return Ok(Some(code));
                }
            }
            Event::Message(Err(error)) => self.fail(Value::Null, PARSE_ERROR, &format!("this is not JSON: {error}"))?,
            // Without `exit`, or after headers that say nothing about where the next message starts.
            Event::End(reason) => {
                if let Some(reason) = reason {
                    self.fail(Value::Null, PARSE_ERROR, &reason)?;
                }
                return Ok(Some(1));
            }
            Event::Said(id, said) => match self.workers.hear(id, said) {
                Some((purpose, Ok(Said::Answer(answer)))) => self.done(purpose, Ok(answer))?,
                Some((Purpose::Check(root, _), Ok(Said::Names(names, _)))) => self.documents.learn(&root, names),
                Some((Purpose::Answer(..), Ok(Said::Names(..)))) | None => {}
                Some((purpose, Err(status))) => self.done(purpose, Err(format!("the compiler stopped unexpectedly ({status})")))?,
            },
        }
        self.start_answers()?;
        Ok(None)
    }

    /// Stops what takes too long, and starts what can start.
    pub fn tick(&mut self) -> io::Result<()> {
        for purpose in self.workers.stop_overdue() {
            self.done(purpose, Err("the compiler took too long and was stopped".into()))?;
        }
        self.start_answers()?;
        while let Some((root, revision, job)) = self.documents.next(|root| !self.workers.is_busy(root)) {
            self.start(job, Purpose::Check(root, revision))?;
        }
        if self.phase != Phase::Ending {
            self.workers.prepare();
        }
        Ok(())
    }

    fn start_answers(&mut self) -> io::Result<()> {
        while let Some(i) = self.waiting.iter().position(|(_, job)| !self.workers.is_busy(&job.root)) {
            let (id, job) = self.waiting.remove(i).expect("just found");
            let purpose = Purpose::Answer(id, job.task);
            match self.documents.known(&job) {
                Some(answer) => self.done(purpose, Ok(answer))?,
                None => self.start(job, purpose)?,
            }
        }
        Ok(())
    }

    fn start(&mut self, job: Job, purpose: Purpose) -> io::Result<()> {
        match self.workers.start(job, purpose) {
            Ok(()) => Ok(()),
            Err((purpose, error)) => self.done(purpose, Err(format!("cannot start the compiler: {error}"))),
        }
    }

    fn done(&mut self, purpose: Purpose, answer: Result<Value, String>) -> io::Result<()> {
        match purpose {
            Purpose::Check(root, _) => {
                self.documents.checked(&root, answer);
                self.publish()
            }
            Purpose::Answer(id, task) => match answer {
                Ok(mut answer) => {
                    if let (Task::Hover(_), Some(text)) = (task, answer["contents"].as_str()) {
                        let markdown = self.client.markdown;
                        let value = if markdown { format!("```amy\n{text}\n```") } else { text.into() };
                        answer["contents"] = json!({ "kind": if markdown { "markdown" } else { "plaintext" }, "value": value });
                    }
                    self.reply(id, answer)
                }
                Err(why) => self.fail(id, REQUEST_FAILED, &why),
            },
        }
    }

    // ---- messages ----

    fn message(&mut self, message: &Value) -> io::Result<Option<u8>> {
        let (id, params) = (message.get("id"), &message["params"]);
        let valid = id.is_none_or(|id| id.is_string() || id.is_i64());
        match (message["method"].as_str(), id) {
            (Some(method), Some(id)) if valid => self.request(id.clone(), method, params)?,
            (Some("exit"), None) => return Ok(Some((self.phase != Phase::Ending) as u8)),
            (Some(method), None) if self.phase == Phase::Running => self.notification(method, params)?,
            (Some(_), None) => {}
            // The answer to `client/registerCapability`.
            (None, Some(_)) if valid && (message.get("result").is_some() || message.get("error").is_some()) => {}
            _ => self.fail(Value::Null, INVALID_REQUEST, "this is neither a request, nor a notification, nor a response")?,
        }
        Ok(None)
    }

    fn request(&mut self, id: Value, method: &str, params: &Value) -> io::Result<()> {
        match (&self.phase, method) {
            (Phase::New, "initialize") => {
                self.initialize(params);
                self.reply(id, capabilities())
            }
            (Phase::New, _) => self.fail(id, NOT_INITIALIZED, "`initialize` comes first"),
            (Phase::Ending, _) | (_, "initialize") => self.fail(id, INVALID_REQUEST, &format!("`{method}` cannot come now")),
            (_, "shutdown") => {
                self.phase = Phase::Ending;
                self.workers.forget(|_| true).into_iter().try_for_each(|purpose| self.done(purpose, Err("the server is shutting down".into())))?;
                for (id, _) in std::mem::take(&mut self.waiting) {
                    self.fail(id, REQUEST_FAILED, "the server is shutting down")?;
                }
                self.documents = Documents::default();
                self.reply(id, Value::Null)
            }
            (_, "textDocument/hover") => self.question(id, params, Task::Hover),
            (_, "textDocument/definition") => self.question(id, params, Task::Definition),
            (_, "textDocument/completion") => self.question(id, params, Task::Completion),
            _ => self.fail(id, METHOD_NOT_FOUND, &format!("there is no `{method}` here")),
        }
    }

    fn initialize(&mut self, params: &Value) {
        let of = |path: &str| params["capabilities"].pointer(path).cloned().unwrap_or_default();
        self.client = Client {
            markdown: of("/textDocument/hover/contentFormat").as_array().is_some_and(|formats| formats.contains(&"markdown".into())),
            related: of("/textDocument/publishDiagnostics/relatedInformation") == true,
            watches: of("/workspace/didChangeWatchedFiles/dynamicRegistration") == true,
        };
        self.documents.disk = self.client.watches.then_some(0);
        self.phase = Phase::Running;
    }

    fn question(&mut self, id: Value, params: &Value, task: fn(usize) -> Task) -> io::Result<()> {
        let (Some(uri), Some(at)) = (params["textDocument"]["uri"].as_str(), position(&params["position"])) else {
            return self.fail(id, INVALID_PARAMS, "a file and a position are missing");
        };
        let Some(job) = self.documents.question(uri, at, task) else {
            return self.fail(id, REQUEST_FAILED, &format!("{uri} is not open, or an edit of it got lost"));
        };
        if let Some(answer) = self.documents.known(&job) {
            return self.done(Purpose::Answer(id, job.task), Ok(answer));
        }
        self.waiting.push_back((id, job));
        if self.waiting.len() > MAX_WAITING
            && let Some((id, _)) = self.waiting.pop_front()
        {
            self.fail(id, REQUEST_FAILED, "too many requests wait for an answer")?;
        }
        Ok(())
    }

    fn notification(&mut self, method: &str, params: &Value) -> io::Result<()> {
        let document = &params["textDocument"];
        let (uri, version) = (document["uri"].as_str().unwrap_or_default(), document["version"].as_i64());
        let result = match method {
            "initialized" => return self.watch_files(),
            "$/cancelRequest" => return self.cancel(&params["id"]),
            "textDocument/didOpen" => match (version, document["text"].as_str()) {
                (Some(version), Some(text)) => self.documents.open(uri, version, text),
                _ => Err("`didOpen` came without a version or a text".into()),
            },
            "textDocument/didChange" => match (version, params["contentChanges"].as_array()) {
                (Some(version), Some(changes)) => self.documents.change(uri, version, changes),
                _ => Err("`didChange` came without a version or changes".into()),
            },
            "textDocument/didClose" => {
                self.documents.close(uri);
                Ok(())
            }
            "textDocument/didSave" if !self.client.watches => {
                self.documents.all_changed();
                Ok(())
            }
            "workspace/didChangeWatchedFiles" => {
                params["changes"].as_array().into_iter().flatten().filter_map(|change| change["uri"].as_str()).for_each(|uri| self.documents.changed_on_disk(uri));
                Ok(())
            }
            _ => return Ok(()),
        };
        // Whoever starts again takes the new texts.
        self.workers.forget(|purpose| matches!(purpose, Purpose::Check(root, revision) if self.documents.is_outdated(root, *revision)));
        if let Err(why) = result {
            self.notify("window/logMessage", json!({ "type": 1, "message": why }))?;
        }
        self.publish()
    }

    fn watch_files(&mut self) -> io::Result<()> {
        if !self.client.watches {
            return Ok(());
        }
        let files = json!({ "watchers": [{ "globPattern": "**/*.amy" }] });
        let registrations = json!([{ "id": "files", "method": "workspace/didChangeWatchedFiles", "registerOptions": files }]);
        self.send(json!({ "id": "files", "method": "client/registerCapability", "params": { "registrations": registrations } }))
    }

    fn cancel(&mut self, id: &Value) -> io::Result<()> {
        let before = self.waiting.len();
        self.waiting.retain(|(waiting, _)| waiting != id);
        let stopped = self.workers.forget(|purpose| matches!(purpose, Purpose::Answer(running, _) if running == id));
        // What is not here has its answer already.
        if self.waiting.len() < before || !stopped.is_empty() {
            self.fail(id.clone(), CANCELLED, "cancelled")?;
        }
        Ok(())
    }

    // ---- what goes out ----

    fn publish(&mut self) -> io::Result<()> {
        for mut params in self.documents.news() {
            if !self.client.related {
                let list = params["diagnostics"].as_array_mut().expect("a list");
                list.iter_mut().filter_map(Value::as_object_mut).for_each(|problem| drop(problem.remove("relatedInformation")));
            }
            self.notify("textDocument/publishDiagnostics", params)?;
        }
        Ok(())
    }

    fn reply(&mut self, id: Value, result: Value) -> io::Result<()> {
        self.send(json!({ "id": id, "result": result }))
    }

    fn fail(&mut self, id: Value, code: i32, message: &str) -> io::Result<()> {
        self.send(json!({ "id": id, "error": { "code": code, "message": message } }))
    }

    fn notify(&mut self, method: &str, params: Value) -> io::Result<()> {
        self.send(json!({ "method": method, "params": params }))
    }

    fn send(&mut self, mut message: Value) -> io::Result<()> {
        message["jsonrpc"] = "2.0".into();
        wire::write(&mut self.out, &message)
    }
}

fn capabilities() -> Value {
    json!({
        "capabilities": {
            "positionEncoding": "utf-16",
            // Changes come one by one, each with its range.
            "textDocumentSync": { "openClose": true, "change": 2, "save": true },
            "hoverProvider": true,
            "definitionProvider": true,
            "completionProvider": { "triggerCharacters": ["."] },
        },
        "serverInfo": { "name": "amy", "version": env!("CARGO_PKG_VERSION") },
    })
}
