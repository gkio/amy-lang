//! The work of one process: reads a program the way the editor sees it, and either says what is wrong with it or
//! answers one question about it. It never runs, writes or keeps anything. All its memory goes when the process ends.
use super::text::{Position, Text};
use super::uri;
use crate::build::{identity, Loader, Open};
use crate::check::{self, Kind};
use crate::lex;
use crate::source::{Diag, Sources, Span};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone)]
pub struct Job {
    /// The program is what starts at this file.
    pub root: String,
    /// The address and the text of every file that is open.
    pub open: Vec<(String, Arc<str>)>,
    pub task: Task,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Task {
    Check,
    /// These are about an offset in the file.
    Hover(usize),
    Definition(usize),
    Completion(usize),
}

impl Job {
    pub fn to_json(&self) -> Value {
        let (task, at) = match self.task {
            Task::Check => ("check", 0),
            Task::Hover(at) => ("hover", at),
            Task::Definition(at) => ("definition", at),
            Task::Completion(at) => ("completion", at),
        };
        let open: Vec<_> = self.open.iter().map(|(uri, text)| json!([uri, **text])).collect();
        json!({ "root": self.root, "open": open, "task": task, "at": at })
    }

    pub fn from_json(job: &Value) -> Option<Job> {
        let at = job["at"].as_u64()? as usize;
        let open = job["open"].as_array()?.iter().map(|file| Some((file[0].as_str()?.into(), file[1].as_str()?.into())));
        Some(Job {
            root: job["root"].as_str()?.into(),
            open: open.collect::<Option<_>>()?,
            task: match job["task"].as_str()? {
                "check" => Task::Check,
                "hover" => Task::Hover(at),
                "definition" => Task::Definition(at),
                "completion" => Task::Completion(at),
                _ => return None,
            },
        })
    }

    /// Does the job. The answer is in the form of the protocol, except that of `Check`: the files it read or missed, and
    /// for each file with mistakes a list of them.
    pub fn run(&self) -> Value {
        let Some(root) = uri::path(&self.root) else { return Value::Null };
        let mut open = Open::new();
        // That of the program comes first, because two addresses can lead to one file.
        let mut addresses: Vec<_> = identity(&root).ok().map(|path| (path, &self.root)).into_iter().collect();
        for (address, text) in &self.open {
            if let Some(path) = uri::path(address).and_then(|path| identity(&path).ok()) {
                open.insert(path.clone(), text.to_string().leak());
                addresses.push((path, address));
            }
        }
        let mut loader = Loader::with(open);
        let places = Places(addresses);
        match self.task {
            Task::Check => {
                let errors = match loader.read(&root) {
                    Ok(files) => check::check(&files.modules, files.sources, &files.entries, None).err().unwrap_or_default(),
                    Err(d) => vec![d],
                };
                let mut problems: Vec<(String, Vec<Value>)> = Vec::new();
                for error in &errors {
                    let (uri, problem) = self.problem(&loader.sources, error, &places);
                    match problems.iter_mut().find(|(of, _)| *of == uri) {
                        Some((_, all)) => all.push(problem),
                        None => problems.push((uri, vec![problem])),
                    }
                }
                // In a folder that does not exist, a file has no identity yet.
                let read: Vec<_> = loader.loads.iter().map(|(path, _)| uri::exact_uri(loader.identity(path))).collect();
                json!({ "read": read, "problems": problems })
            }
            Task::Hover(at) | Task::Definition(at) => {
                let Ok(files) = loader.read_partly(&root, None) else { return Value::Null };
                let (sources, meanings) = (files.sources, check::meanings(&files.modules, files.sources, at));
                let Some(first) = meanings.first() else { return Value::Null };
                if let Task::Hover(_) = self.task {
                    let texts: Vec<_> = meanings.iter().map(|m| m.text.as_str()).collect();
                    let range = places.of(sources, first.at).map(|(_, range)| range);
                    return json!({ "contents": texts.join("\n"), "range": range });
                }
                let mut places: Vec<_> = meanings.iter().filter_map(|m| places.of(sources, m.declared?)).map(|(uri, range)| json!({ "uri": uri, "range": range })).collect();
                places.dedup();
                if places.is_empty() { Value::Null } else { Value::Array(places) }
            }
            Task::Completion(at) => {
                let Ok(files) = loader.read_partly(&root, Some(at)) else { return Value::Null };
                let offers = check::offers(&files.modules, files.sources, at);
                let source = files.modules.last().expect("the file itself").source;
                let text = Text::new(source.text);
                let word = source.text.as_bytes()[..at].iter().rev().take_while(|b| lex::is_word(**b)).count();
                let range = range(text.position(at - word), text.position(at));
                let items = offers.iter().enumerate().map(|(i, offer)| {
                    json!({
                        "label": offer.name.text(),
                        "kind": number(offer.kind),
                        "detail": offer.text,
                        // The nearest names first.
                        "sortText": format!("{i:05}"),
                        "textEdit": { "range": range, "newText": offer.name.text() },
                    })
                });
                items.collect()
            }
        }
    }

    /// A mistake, and the file to show it in.
    fn problem(&self, sources: &Sources, error: &Diag, places: &Places) -> (String, Value) {
        let start = range(Position { line: 0, character: 0 }, Position { line: 0, character: 0 });
        let ((uri, range), message) = match places.of(sources, error.span) {
            Some(at) => (at, error.msg.clone()),
            None if error.span == Span::default() => ((self.root.clone(), start), error.msg.clone()),
            // The standard library is no file that the editor could show.
            None => ((self.root.clone(), start), format!("{}: {}", sources.position(error.span), error.msg)),
        };
        let mut problem = json!({ "range": range, "severity": 1, "source": "amy", "message": message });
        if let Some((span, msg)) = error.note
            && let Some((uri, range)) = places.of(sources, span)
        {
            problem["relatedInformation"] = json!([{ "location": { "uri": uri, "range": range }, "message": msg }]);
        }
        (uri, problem)
    }
}

/// Files, each with the address that the editor has for it.
struct Places<'a>(Vec<(PathBuf, &'a String)>);

impl Places<'_> {
    /// The address and the range of a place, unless it is in the standard library.
    fn of(&self, sources: &Sources, span: Span) -> Option<(String, Value)> {
        let (path, source) = sources.source(span);
        if source.standard {
            return None;
        }
        let known = identity(path).ok().and_then(|path| self.0.iter().find(|(of, _)| *of == path));
        let uri = known.map_or_else(|| uri::uri(path), |(_, address)| address.to_string());
        let text = Text::new(source.text);
        let at = |offset: u32| text.position((offset.max(source.base) - source.base) as usize);
        Some((uri, range(at(span.lo), at(span.hi))))
    }
}

fn range(from: Position, to: Position) -> Value {
    let position = |p: Position| json!({ "line": p.line, "character": p.character });
    json!({ "start": position(from), "end": position(to) })
}

/// The number that the protocol has for a kind of name.
fn number(kind: Kind) -> u32 {
    match kind {
        Kind::Method => 2,
        Kind::Function => 3,
        Kind::Field => 5,
        Kind::Variable => 6,
        Kind::Enum => 13,
        Kind::Type => 14,
        Kind::Member => 20,
        Kind::Constant => 21,
        Kind::Struct => 22,
        Kind::Union => 8,
    }
}
