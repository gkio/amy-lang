//! The work of the other processes: read a program the way the editor sees it, and either say what is wrong with it or
//! answer a question about it. They never run or write anything.
use super::text::{Position, Text};
use super::uri;
use amy_checker::{Kept, Kind, Loaded, Meaning, Offer};
use amy_common::source::{Diag, Source, Sources, Span};
use amy_driver::loader::{identity, Loader, Open, Stamp};
use amy_parser::lex;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone)]
pub struct Job {
    /// The program is what starts at this file.
    pub root: String,
    /// The address and the text of every file that is open.
    pub open: Vec<(String, Arc<str>)>,
    /// How many changes on the disk the editor told of so far. `None` if it does not tell.
    pub disk: Option<u64>,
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
        json!({ "root": self.root, "open": open, "disk": self.disk, "task": task, "at": at })
    }

    pub fn from_json(job: &Value) -> Option<Job> {
        let at = job["at"].as_u64()? as usize;
        let open = job["open"].as_array()?.iter().map(|file| Some((file[0].as_str()?.into(), file[1].as_str()?.into())));
        Some(Job {
            root: job["root"].as_str()?.into(),
            open: open.collect::<Option<_>>()?,
            disk: job["disk"].as_u64(),
            task: match job["task"].as_str()? {
                "check" => Task::Check,
                "hover" => Task::Hover(at),
                "definition" => Task::Definition(at),
                "completion" => Task::Completion(at),
                _ => return None,
            },
        })
    }

    /// The texts of the open files, by identity.
    fn texts(&self) -> HashMap<PathBuf, &Arc<str>> {
        self.open.iter().filter_map(|(address, text)| Some((identity(&uri::path(address)?).ok()?, text))).collect()
    }

    /// Does the job from nothing. The answer is in the form of the protocol, except that of `Check`: the files it read or
    /// missed, and for each file with mistakes a list of them.
    pub fn run(&self) -> Value {
        let Some(root) = uri::path(&self.root) else { return Value::Null };
        let mut loader = Loader::with(self.texts().into_iter().map(|(file, text)| (file, &*text.to_string().leak())).collect());
        let places = Places::new(self);
        match self.task {
            Task::Check => {
                let errors = match loader.read(&root) {
                    Ok(files) => amy_checker::check(&files.modules, files.sources, &files.entries, None).err().unwrap_or_default(),
                    Err(d) => vec![d],
                };
                places.mistakes(&errors, &loader.sources, read(&loader))
            }
            Task::Hover(at) | Task::Definition(at) => {
                let Ok(files) = loader.read_partly(&root, None) else { return Value::Null };
                places.meaning(self.task, &amy_checker::meanings(&files.modules, files.sources, at), files.sources)
            }
            Task::Completion(at) => {
                let Ok(files) = loader.read_partly(&root, Some(at)) else { return Value::Null };
                let source = files.modules.last().expect("the file itself").source;
                completion(&amy_checker::offers(&files.modules, files.sources, at), source, at)
            }
        }
    }
}

/// How many bytes of text a process reads before another one takes its place, not counting what the program imports once: the
/// next process would have to read that as well. The compiler never frees what it makes of them, which is about ten times as much.
const MAX_READ: usize = 2 << 20;

/// What a process keeps from one job to the next: all that a program imports, read and checked. So only the file that
/// is being edited is left to do. Whenever that is not enough, the job is done from nothing.
pub struct Desk {
    loader: Loader,
    kept: Kept,
    program: Option<Program>,
    read: usize,
    /// How much of that the program imports.
    imported: usize,
}

struct Program {
    path: PathBuf,
    file: PathBuf,
    /// The files that were open when the imports were read.
    open: Open,
    /// The `disk` of the last job for which the files were still the same.
    disk: Option<u64>,
    /// The addresses of the files.
    read: Value,
}

impl Desk {
    pub fn new() -> Desk {
        let mut loader = Loader::default();
        let library = loader.library().leak();
        let sources = Box::leak(Box::new(loader.sources.clone()));
        Desk { loader, kept: Kept::new(library, sources), program: None, read: 0, imported: 0 }
    }

    /// Whether it should get no more jobs.
    pub fn is_full(&self) -> bool {
        self.read > MAX_READ + self.imported
    }

    /// Does the job. The answer is the same as that of `Job::run`.
    pub fn answer(&mut self, job: &Job) -> Value {
        self.try_answer(job).unwrap_or_else(|| {
            self.read += job.open.iter().map(|(_, text)| text.len()).sum::<usize>();
            job.run()
        })
    }

    /// The answer, if it takes no more than the file itself.
    pub fn try_answer(&mut self, job: &Job) -> Option<Value> {
        let partly = match job.task {
            Task::Check => None,
            Task::Hover(_) | Task::Definition(_) => Some(None),
            Task::Completion(at) => Some(Some(at)),
        };
        let entry = self.entry(job, partly)?;
        let places = Places::new(job);
        Some(match (job.task, entry) {
            (Task::Check, Ok(entry)) => {
                let errors = self.kept.check(entry)?;
                places.mistakes(&errors, &self.loader.sources, self.program.as_ref()?.read.clone())
            }
            (Task::Check, Err(d)) => places.mistakes(&[d], &self.loader.sources, self.program.as_ref()?.read.clone()),
            (_, Err(_)) => Value::Null,
            (Task::Hover(at) | Task::Definition(at), Ok(entry)) => places.meaning(job.task, &self.kept.meanings(entry, at), &self.loader.sources),
            (Task::Completion(at), Ok(entry)) => completion(&self.kept.offers(entry, at), entry.source, at),
        })
    }

    /// The answers to all questions about names in the file that the job is about.
    pub fn names(&mut self, job: &Job) -> Option<Names> {
        let entry = self.entry(job, Some(None))?.ok()?;
        let meanings = self.kept.all_meanings(entry);
        let (places, sources) = (Places::new(job), &self.loader.sources);
        let (mut names, mut all) = (Vec::new(), Vec::new());
        let (mut texts, mut definitions, mut files) = (Numbered::default(), HashMap::new(), Numbered::default());
        for meanings in meanings.chunk_by(|a, b| a.at == b.at) {
            let text = texts.number(joined(meanings));
            let declared: Vec<_> = meanings.iter().filter_map(|m| m.declared).collect();
            let [from, to] = *definitions.entry(declared).or_insert_with(|| {
                let from = all.len() as u32;
                all.extend(places.declared(meanings, sources).into_iter().map(|(file, [a, b])| [files.number(file), a.line, a.character, b.line, b.character]));
                [from, all.len() as u32]
            });
            let Span { lo, hi } = meanings[0].at;
            names.push([lo - entry.source.base, hi - entry.source.base, text, from, to]);
        }
        let files = files.values.into_iter().map(|file| places.uri(file)).collect();
        Some(Names((names, texts.values, all, files)))
    }

    /// The file that the job is about, as the rest of the program around it needs it. `None` if something else is wrong.
    fn entry(&mut self, job: &Job, partly: Option<Option<usize>>) -> Option<Result<&'static Loaded, Diag>> {
        let (path, texts) = (uri::path(&job.root)?, job.texts());
        let file = identity(&path).ok()?;
        let text: &'static str = texts.get(&file)?.to_string().leak();
        self.read += text.len();
        if let Some(mut program) = self.program.take()
            && program.path == path
            && program.file == file
            && self.is_current(&program, &texts, job.disk)
            && let Some(entry) = self.loader.entry(&path, text, partly)
        {
            program.disk = job.disk;
            self.program = Some(program);
            return Some(entry.map(|entry| &*Box::leak(Box::new(entry))));
        }
        let open: Open = texts.into_iter().filter(|(of, _)| *of != file).map(|(of, text)| (of, &*text.to_string().leak())).collect();
        let modules = self.loader.imports(&path, &file, text, open.clone()).ok()?;
        self.imported = modules.iter().map(|module| module.source.text.len()).sum();
        self.read += self.imported;
        self.kept.import(modules.leak(), Box::leak(Box::new(self.loader.sources.clone())))?;
        let entry = self.loader.entry(&path, text, partly)?;
        self.program = Some(Program { path, file, open, disk: job.disk, read: read(&self.loader) });
        Some(entry.map(|entry| &*Box::leak(Box::new(entry))))
    }

    /// Whether everything that the program imports is still what was read.
    fn is_current(&self, program: &Program, texts: &HashMap<PathBuf, &Arc<str>>, disk: Option<u64>) -> bool {
        let same_disk = disk.is_some() && disk == program.disk;
        self.loader.loads.iter().all(|(path, stamp)| {
            let file = self.loader.identity(path);
            match (program.open.get(file), texts.get(file)) {
                (Some(before), Some(now)) => **before == ***now,
                (None, None) => same_disk || Stamp::of(path) == *stamp,
                _ => false,
            }
        })
    }
}

/// The addresses of all files that were read or missed.
fn read(loader: &Loader) -> Value {
    // In a folder that does not exist, a file has no identity yet.
    loader.loads.iter().map(|(path, _)| uri::exact_uri(loader.identity(path))).collect()
}

/// Values without repetitions, by number.
struct Numbered<T> {
    numbers: HashMap<T, u32>,
    values: Vec<T>,
}

impl<T> Default for Numbered<T> {
    fn default() -> Self {
        Numbered { numbers: HashMap::new(), values: Vec::new() }
    }
}

impl<T: Clone + std::hash::Hash + Eq> Numbered<T> {
    fn number(&mut self, value: T) -> u32 {
        *self.numbers.entry(value).or_insert_with_key(|value| {
            self.values.push(value.clone());
            self.values.len() as u32 - 1
        })
    }
}

/// For each name in a file, in order: where it starts and ends, the number of its text, and which of the places it was
/// declared at. Then the texts, those places (the number of a file, and two positions), and the addresses of the files.
pub type Lists = (Vec<[u32; 5]>, Vec<String>, Vec<[u32; 5]>, Vec<String>);

/// The answers to all questions about names in one file.
pub struct Names(pub Lists);

impl Names {
    /// What `Job::run` would answer. `None` if the question is not about a name.
    pub fn answer(&self, task: Task, text: &Text) -> Option<Value> {
        let (Task::Hover(at) | Task::Definition(at)) = task else { return None };
        let (names, texts, places, files) = &self.0;
        let before = names.partition_point(|[lo, ..]| *lo as usize <= at);
        let Some([lo, hi, meaning, from, to]) = before.checked_sub(1).map(|i| names[i].map(|n| n as usize)).filter(|[_, hi, ..]| at <= *hi) else {
            return Some(Value::Null);
        };
        if let Task::Hover(_) = task {
            return Some(json!({ "contents": texts[meaning], "range": range([text.position(lo), text.position(hi)]) }));
        }
        let place = |[file, line, character, end, last]: &[u32; 5]| {
            let ends = [Position { line: *line, character: *character }, Position { line: *end, character: *last }];
            json!({ "uri": files[*file as usize], "range": range(ends) })
        };
        Some(if from == to { Value::Null } else { places[from..to].iter().map(place).collect() })
    }
}

/// Where the things are that an answer is about.
struct Places<'a> {
    job: &'a Job,
    /// The open files, each with the address that the editor has for it. That of the program comes first, because two
    /// addresses can lead to one file.
    addresses: Vec<(PathBuf, &'a String)>,
    /// The address and the text of each file so far, by where it starts.
    files: RefCell<HashMap<u32, (String, Text)>>,
}

impl<'a> Places<'a> {
    fn new(job: &'a Job) -> Self {
        let addresses = std::iter::once(&job.root).chain(job.open.iter().map(|(address, _)| address));
        let addresses = addresses.filter_map(|address| Some((identity(&uri::path(address)?).ok()?, address))).collect();
        Places { job, addresses, files: RefCell::default() }
    }

    fn address(&self, path: &Path) -> String {
        let known = identity(path).ok().and_then(|path| self.addresses.iter().find(|(of, _)| *of == path));
        known.map_or_else(|| uri::uri(path), |(_, address)| address.to_string())
    }

    /// The file, by where it starts, and the ends of a place, unless it is in the standard library.
    fn place(&self, sources: &Sources, span: Span) -> Option<(u32, [Position; 2])> {
        let (path, source) = sources.source(span);
        if source.standard {
            return None;
        }
        let mut files = self.files.borrow_mut();
        let (_, text) = files.entry(source.base).or_insert_with(|| (self.address(path), Text::new(source.text)));
        Some((source.base, [span.lo, span.hi].map(|offset| text.position((offset.max(source.base) - source.base) as usize))))
    }

    /// The address of a file that `place` found.
    fn uri(&self, file: u32) -> String {
        self.files.borrow()[&file].0.clone()
    }

    /// The address and the range of a place, unless it is in the standard library.
    fn of(&self, sources: &Sources, span: Span) -> Option<(String, Value)> {
        self.place(sources, span).map(|(file, ends)| (self.uri(file), range(ends)))
    }

    /// Where a name was declared.
    fn declared(&self, meanings: &[Meaning], sources: &Sources) -> Vec<(u32, [Position; 2])> {
        let mut places: Vec<_> = meanings.iter().filter_map(|m| self.place(sources, m.declared?)).collect();
        places.dedup();
        places
    }

    /// The answer to `Check`.
    fn mistakes(&self, errors: &[Diag], sources: &Sources, read: Value) -> Value {
        let mut problems: Vec<(String, Vec<Value>)> = Vec::new();
        for error in errors {
            let (uri, problem) = self.problem(sources, error);
            match problems.iter_mut().find(|(of, _)| *of == uri) {
                Some((_, all)) => all.push(problem),
                None => problems.push((uri, vec![problem])),
            }
        }
        json!({ "read": read, "problems": problems })
    }

    /// A mistake, and the file to show it in.
    fn problem(&self, sources: &Sources, error: &Diag) -> (String, Value) {
        let root = || self.job.root.clone();
        let start = range([Position { line: 0, character: 0 }; 2]);
        let ((uri, range), message) = match self.of(sources, error.span) {
            Some(at) => (at, error.msg.clone()),
            None if error.span == Span::default() => ((root(), start), error.msg.clone()),
            // The standard library is no file that the editor could show.
            None => ((root(), start), format!("{}: {}", sources.position(error.span), error.msg)),
        };
        let mut problem = json!({ "range": range, "severity": 1, "source": "amy", "message": message });
        if let Some((span, msg)) = error.note
            && let Some((uri, range)) = self.of(sources, span)
        {
            problem["relatedInformation"] = json!([{ "location": { "uri": uri, "range": range }, "message": msg }]);
        }
        (uri, problem)
    }

    /// The answer to a question about a name.
    fn meaning(&self, task: Task, meanings: &[Meaning], sources: &Sources) -> Value {
        let Some(first) = meanings.first() else { return Value::Null };
        if let Task::Hover(_) = task {
            let range = self.of(sources, first.at).map(|(_, range)| range);
            return json!({ "contents": joined(meanings), "range": range });
        }
        let places = self.declared(meanings, sources);
        let places = places.into_iter().map(|(file, ends)| json!({ "uri": self.uri(file), "range": range(ends) }));
        if places.len() == 0 { Value::Null } else { places.collect() }
    }
}

/// All that a name can mean, one in each line.
fn joined(meanings: &[Meaning]) -> String {
    meanings.iter().map(|m| m.text.as_str()).collect::<Vec<_>>().join("\n")
}

/// The names that could stand at the end of the word before `at`.
fn completion(offers: &[Offer], source: Source, at: usize) -> Value {
    let text = Text::new(source.text);
    let word = source.text.as_bytes()[..at].iter().rev().take_while(|b| lex::is_word(**b)).count();
    let range = range([text.position(at - word), text.position(at)]);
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

fn range(ends: [Position; 2]) -> Value {
    let [start, end] = ends.map(|p| json!({ "line": p.line, "character": p.character }));
    json!({ "start": start, "end": end })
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
