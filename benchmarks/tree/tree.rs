use std::io::{self, BufWriter, Write};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::{env, fs, mem, process, thread};

const EXCLUDED: [&str; 8] = ["node_modules", "dist", "build", ".git", ".pnpm-store", ".worktrees", ".crush", ".turbo"];

#[derive(Default)]
struct Counts {
    folders: u64,
    files: u64,
    failed: u64,
}

/// A folder that anyone may open, and what was in it.
struct Folder {
    path: String,
    indent: String,
    parts: OnceLock<Vec<Part>>,
}

/// Some lines, and the folder whose content comes after them.
struct Part {
    text: Vec<u8>,
    folder: Option<Arc<Folder>>,
}

/// The folder that waits to be opened, and how many are not finished.
struct Queue {
    state: Mutex<(Option<Arc<Folder>>, usize)>,
    changed: Condvar,
}

/// What one worker found in the folder it opened.
struct Output<'a> {
    queue: &'a Queue,
    text: Vec<u8>,
    parts: Vec<Part>,
}

fn entries(path: &str) -> io::Result<Vec<(String, bool)>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let is_folder = entry.file_type()?.is_dir();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_folder || !EXCLUDED.contains(&name.as_str()) {
            entries.push((name, is_folder));
        }
    }
    entries.sort_unstable();
    Ok(entries)
}

/// Writes what is in one folder. `leave` may take over the folders in it, by path and indent.
fn show<W: Write>(path: &str, indent: &str, counts: &mut Counts, out: &mut W, leave: fn(&mut W, &str, &str) -> bool) {
    let entries = match entries(path) {
        Ok(entries) => entries,
        Err(e) => {
            counts.failed += 1;
            writeln!(out, "{indent}└── [cannot open {path}: {e}]").unwrap();
            return;
        }
    };
    for (i, (name, is_folder)) in entries.iter().enumerate() {
        let is_last = i == entries.len() - 1;
        writeln!(out, "{indent}{}{name}{}", if is_last { "└── " } else { "├── " }, if *is_folder { "/" } else { "" }).unwrap();
        if *is_folder {
            counts.folders += 1;
            let (path, indent) = (format!("{path}/{name}"), format!("{indent}{}", if is_last { "    " } else { "│   " }));
            if !leave(out, &path, &indent) {
                show(&path, &indent, counts, out, leave);
            }
        } else {
            counts.files += 1;
        }
    }
}

impl Write for Output<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.text.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Output<'_> {
    /// Leaves a folder to another worker, unless one is waiting to be opened already.
    fn leave(&mut self, path: &str, indent: &str) -> bool {
        let mut state = self.queue.state.lock().unwrap();
        if state.0.is_some() {
            return false;
        }
        let folder = Arc::new(Folder { path: path.into(), indent: indent.into(), parts: OnceLock::new() });
        *state = (Some(folder.clone()), state.1 + 1);
        drop(state);
        self.queue.changed.notify_one();
        self.parts.push(Part { text: mem::take(&mut self.text), folder: Some(folder) });
        true
    }
}

/// Opens folders until all are finished.
fn work(queue: &Queue) -> Counts {
    let mut counts = Counts::default();
    let mut out = Output { queue, text: Vec::new(), parts: Vec::new() };
    loop {
        let mut state = queue.changed.wait_while(queue.state.lock().unwrap(), |state| state.0.is_none() && state.1 > 0).unwrap();
        let Some(folder) = state.0.take() else { return counts };
        drop(state);
        show(&folder.path, &folder.indent, &mut counts, &mut out, Output::leave);
        out.parts.push(Part { text: mem::take(&mut out.text), folder: None });
        let _ = folder.parts.set(mem::take(&mut out.parts));
        let mut state = queue.state.lock().unwrap();
        state.1 -= 1;
        if state.1 == 0 {
            queue.changed.notify_all();
        }
    }
}

fn print_folder(folder: &Folder, out: &mut impl Write) {
    for part in folder.parts.get().unwrap() {
        out.write_all(&part.text).unwrap();
        if let Some(folder) = &part.folder {
            print_folder(folder, out);
        }
    }
}

fn show_with(workers: usize, root: String, counts: &mut Counts, out: &mut impl Write) {
    let first = Arc::new(Folder { path: root, indent: String::new(), parts: OnceLock::new() });
    let queue = Queue { state: Mutex::new((Some(first.clone()), 1)), changed: Condvar::new() };
    thread::scope(|scope| {
        let threads: Vec<_> = (0..workers).map(|_| scope.spawn(|| work(&queue))).collect();
        for thread in threads {
            let more = thread.join().unwrap();
            counts.folders += more.folders;
            counts.files += more.files;
            counts.failed += more.failed;
        }
    });
    print_folder(&first, out);
}

fn main() {
    let root = env::args().nth(1).unwrap_or_else(|| ".".into());
    let workers = env::args().nth(2).map_or(1, |n| n.parse().unwrap());
    let mut out = BufWriter::with_capacity(65536, io::stdout().lock());
    let mut counts = Counts::default();
    writeln!(out, "{root}").unwrap();
    if workers == 1 {
        show(&root, "", &mut counts, &mut out, |_, _, _| false);
    } else {
        show_with(workers, root, &mut counts, &mut out);
    }
    writeln!(out, "\n{} folders, {} files", counts.folders, counts.files).unwrap();
    out.flush().unwrap();
    if counts.failed > 0 {
        process::exit(1);
    }
}
