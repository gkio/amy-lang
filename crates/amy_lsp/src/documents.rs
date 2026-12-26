//! The files that are open, and what is known to be wrong with them. Each open file is the start of a program, which is
//! checked again whenever a file changes that it read, or would have read if it had existed.
use super::analysis::{Job, Names, Task};
use super::text::{Position, Text};
use super::uri;
use amy_driver::loader::identity;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Default)]
pub struct Documents {
    /// By `identity`, which is not always how the editor writes the address.
    open: BTreeMap<PathBuf, Document>,
    /// What the editor shows now.
    published: HashMap<PathBuf, Published>,
    /// How many changes there were so far.
    changes: u64,
    /// How many of them were on the disk, if the editor tells of those.
    pub disk: Option<u64>,
}

struct Document {
    uri: String,
    version: i64,
    text: Text,
    /// `false` after an edit that makes no sense. Until the editor sends the whole text, nobody knows what it shows.
    in_sync: bool,
    state: State,
    /// The number of the last change, here or in a file that the program reads.
    revision: u64,
    /// The answers about its names, if they are known.
    names: Option<Names>,
    /// The files that the last check read or missed.
    read: HashSet<PathBuf>,
    /// The same as it came.
    addresses: Value,
    /// What it found, by file.
    problems: Vec<Problems>,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    /// Something changed since the last check.
    Waiting,
    Checking,
    Checked,
}

struct Problems {
    file: PathBuf,
    uri: String,
    list: Vec<Value>,
}

#[derive(PartialEq)]
struct Published {
    uri: String,
    version: Option<i64>,
    list: Vec<Value>,
}

fn key(uri: &str) -> Option<PathBuf> {
    identity(&uri::path(uri)?).ok()
}

impl Document {
    fn change(&mut self, revision: u64) {
        (self.state, self.revision, self.names) = (State::Waiting, revision, None);
    }
}

impl Documents {
    pub fn open(&mut self, uri: &str, version: i64, text: &str) -> Result<(), String> {
        let file = key(uri).ok_or_else(|| format!("{uri} is not a file"))?;
        let (read, problems) = (HashSet::new(), Vec::new());
        self.open.insert(file.clone(), Document { uri: uri.into(), version, text: Text::new(text), in_sync: true, state: State::Waiting, revision: 0, names: None, read, addresses: Value::Null, problems });
        self.changed(&file);
        Ok(())
    }

    /// Makes all of the `changes` or none.
    pub fn change(&mut self, uri: &str, version: i64, changes: &[Value]) -> Result<(), String> {
        let file = key(uri).ok_or_else(|| format!("{uri} is not a file"))?;
        let document = self.open.get_mut(&file).ok_or_else(|| format!("{uri} is not open"))?;
        // Before the whole text, the state of the old one does not matter.
        let whole = changes.iter().rposition(|change| change.get("range").is_none());
        let changes = &changes[whole.unwrap_or(0)..];
        let edited = if version > document.version && (document.in_sync || whole.is_some()) {
            changes.iter().try_fold(document.text.clone(), |text, change| edit(&text, change))
        } else {
            None
        };
        document.in_sync = edited.is_some();
        let Some(text) = edited else {
            return Err(format!("the edit from version {} to {version} of {uri} makes no sense; close the file and open it again", document.version));
        };
        (document.version, document.text) = (version, text);
        self.changed(&file);
        Ok(())
    }

    /// From here on, what is on the disk counts.
    pub fn close(&mut self, uri: &str) {
        if let Some(file) = key(uri)
            && self.open.remove(&file).is_some()
        {
            self.changed(&file);
        }
    }

    /// A file changed on the disk.
    pub fn changed_on_disk(&mut self, uri: &str) {
        self.disk = self.disk.map(|changes| changes + 1);
        if let Some(file) = key(uri)
            && !self.open.contains_key(&file)
        {
            self.changed(&file);
        }
    }

    /// Any file may have changed on the disk.
    pub fn all_changed(&mut self) {
        self.changes += 1;
        self.open.values_mut().for_each(|document| document.change(self.changes));
    }

    fn changed(&mut self, file: &Path) {
        self.changes += 1;
        for (root, document) in &mut self.open {
            // Nobody knows yet what a check that is still running reads.
            if root == file || document.state == State::Checking || document.read.contains(file) {
                document.change(self.changes);
            }
        }
    }

    /// The job of answering a question about a position in an open file, with all texts as they are now.
    pub fn question(&self, uri: &str, at: Position, task: impl Fn(usize) -> Task) -> Option<Job> {
        let document = self.open.get(&key(uri)?).filter(|document| document.in_sync)?;
        Some(self.job(document, task(document.text.offset(at))))
    }

    /// The answer to such a question, if it is known by now and nothing has changed since it was asked.
    pub fn known(&self, job: &Job) -> Option<Value> {
        let document = self.open.get(&key(&job.root)?)?;
        let same = job.open.len() == self.open.len() && job.open.iter().zip(self.open.values()).all(|((_, then), now)| Arc::ptr_eq(then, &now.text.content));
        // Without news of files that change on the disk, nobody can say whether an answer is still right.
        let current = same && job.disk.is_some() && job.disk == self.disk;
        document.names.as_ref().filter(|_| current)?.answer(job.task, &document.text)
    }

    fn job(&self, root: &Document, task: Task) -> Job {
        let open = self.open.values().map(|document| (document.uri.clone(), Arc::clone(&document.text.content)));
        Job { root: root.uri.clone(), open: open.collect(), disk: self.disk, task }
    }

    /// The next program to check, if one changed that is `ready`, and its revision.
    pub fn next(&mut self, ready: impl Fn(&str) -> bool) -> Option<(PathBuf, u64, Job)> {
        let (file, document) = self.open.iter().find(|(_, document)| document.state == State::Waiting && document.in_sync && ready(&document.uri))?;
        let next = (file.clone(), document.revision, self.job(document, Task::Check));
        self.open.get_mut(&next.0).expect("just found").state = State::Checking;
        Some(next)
    }

    /// Whether something changed since that revision of a program.
    pub fn is_outdated(&self, root: &Path, revision: u64) -> bool {
        self.open.get(root).is_none_or(|document| document.revision != revision)
    }

    /// Takes the answers about all names of a program that was just checked.
    pub fn learn(&mut self, root: &Path, names: Option<Names>) {
        if let Some(document) = self.open.get_mut(root) {
            document.names = names;
        }
    }

    /// Takes the answer of a check, or why there is none.
    pub fn checked(&mut self, root: &Path, answer: Result<Value, String>) {
        let Some(document) = self.open.get_mut(root) else { return };
        document.state = State::Checked;
        match answer {
            Ok(mut answer) => {
                if answer["read"] != document.addresses {
                    document.addresses = answer["read"].take();
                    document.read = document.addresses.as_array().into_iter().flatten().filter_map(|uri| uri::path(uri.as_str()?)).collect();
                }
                let problems = answer["problems"].as_array().into_iter().flatten();
                document.problems = problems.filter_map(|of| {
                    let uri = of[0].as_str()?;
                    Some(Problems { file: key(uri)?, uri: uri.into(), list: of[1].as_array()?.clone() })
                }).collect();
            }
            Err(why) => {
                let start = json!({ "line": 0, "character": 0 });
                let problem = json!({ "range": { "start": start, "end": start }, "severity": 1, "source": "amy", "message": why });
                document.problems = vec![Problems { file: root.into(), uri: document.uri.clone(), list: vec![problem] }];
            }
        }
    }

    /// The parameters of `textDocument/publishDiagnostics` for each file of which the editor shows something else than
    /// what is known. A file waits for all programs that read it, so what they found belongs to the same texts.
    pub fn news(&mut self) -> Vec<Value> {
        let found = self.open.values().flat_map(|document| &document.problems).map(|p| (&p.file, &p.uri));
        let shown = self.published.iter().map(|(file, p)| (file, &p.uri));
        // The address that the editor uses itself comes last, and so wins.
        let files: BTreeMap<PathBuf, String> = shown.chain(found).chain(self.open.iter().map(|(file, d)| (file, &d.uri))).map(|(file, uri)| (file.clone(), uri.clone())).collect();
        let mut news = Vec::new();
        for (file, uri) in files {
            let waits = |(root, document): (&PathBuf, &Document)| {
                document.state != State::Checked && (*root == file || document.read.contains(&file) || document.problems.iter().any(|p| p.file == file))
            };
            let document = self.open.get(&file);
            if self.open.iter().any(waits) || document.is_some_and(|document| !document.in_sync) {
                continue;
            }
            let (mut list, mut seen) = (Vec::new(), HashSet::new());
            for problem in self.open.values().flat_map(|d| &d.problems).filter(|p| p.file == file).flat_map(|p| &p.list) {
                if seen.insert(problem) {
                    list.push(problem.clone());
                }
            }
            let now = Published { uri, version: document.map(|document| document.version), list };
            if self.published.get(&file) == Some(&now) || document.is_none() && now.list.is_empty() && !self.published.contains_key(&file) {
                continue;
            }
            let mut params = json!({ "uri": now.uri, "diagnostics": now.list });
            if let Some(version) = now.version {
                params["version"] = version.into();
            }
            news.push(params);
            if document.is_none() && now.list.is_empty() {
                self.published.remove(&file);
            } else {
                self.published.insert(file, now);
            }
        }
        news
    }
}

/// The text after one change of the protocol: another one for a range, or for all of it.
fn edit(text: &Text, change: &Value) -> Option<Text> {
    let with = change["text"].as_str()?;
    match change.get("range") {
        Some(range) => text.edit(position(&range["start"])?, position(&range["end"])?, with),
        None => Some(Text::new(with)),
    }
}

pub fn position(position: &Value) -> Option<Position> {
    let number = |name| position[name].as_u64().and_then(|n| u32::try_from(n).ok());
    Some(Position { line: number("line")?, character: number("character")? })
}
