//! Which files `amy test` runs.
use amy_common::look;
use amy_system::memory;
use std::fs;
use std::io::Error;
use std::path::{Component, Path, PathBuf};

/// Test files in folders end like this. A file that is asked for by name only has to be an Amy file.
pub const SUFFIX: &str = ".test.amy";

/// Folders that hold what others wrote or what tools made. Hidden ones are skipped as well.
const SKIPPED: [&str; 2] = ["target", "node_modules"];

/// Something to test, or a place where tests could be that cannot be read.
pub struct Found {
    pub path: PathBuf,
    /// How many bytes it has.
    pub size: u64,
    pub problem: Option<String>,
}

/// Finds the test files at `path`, or in the current folder, in the order of their paths.
pub fn find(path: Option<&str>) -> Result<Vec<Found>, String> {
    let given = Path::new(path.unwrap_or("."));
    let data = fs::metadata(given).map_err(|e| look::error(&format!("cannot test {}: {e}", given.display())))?;
    // Without `./` in front, which only makes messages longer.
    let short: PathBuf = given.components().filter(|part| *part != Component::CurDir).collect();
    if data.is_dir() {
        let mut found = Vec::new();
        search(&short, &mut found);
        found.sort_by(|a, b| a.path.cmp(&b.path));
        measure(&mut found);
        return Ok(found);
    }
    if !data.is_file() || given.extension().is_none_or(|extension| extension != "amy") {
        return Err(look::error(&format!("cannot test {}: it is neither a folder nor an Amy file", given.display())));
    }
    Ok(vec![Found { path: short, size: data.len(), problem: None }])
}

fn search(folder: &Path, found: &mut Vec<Found>) {
    let entries = match fs::read_dir(if folder.as_os_str().is_empty() { Path::new(".") } else { folder }) {
        Ok(entries) => entries,
        Err(e) => return found.push(unreadable(folder, e)),
    };
    let mut folders = Vec::new();
    for entry in entries {
        let (entry, kind) = match entry.and_then(|entry| entry.file_type().map(|kind| (entry, kind))) {
            Ok(both) => both,
            Err(e) => {
                found.push(unreadable(folder, e));
                continue;
            }
        };
        let (path, name) = (folder.join(entry.file_name()), entry.file_name());
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        if kind.is_dir() {
            if !SKIPPED.contains(&&*name) {
                folders.push(path);
            }
        } else if name.ends_with(SUFFIX) {
            // A link is as good as the file it leads to, but links to folders can lead in circles.
            let target = if kind.is_file() { None } else { fs::metadata(&path).ok() };
            match target {
                Some(data) if data.is_dir() => {}
                Some(data) if !data.is_file() => found.push(unreadable(&path, Error::other("it is not a file"))),
                // What is wrong with a link to nowhere shows when it is read.
                _ => found.push(Found { path, size: 0, problem: None }),
            }
        }
    }
    for folder in folders {
        search(&folder, found);
    }
}

fn unreadable(path: &Path, e: Error) -> Found {
    Found { path: path.into(), size: 0, problem: Some(look::error(&format!("cannot read {}: {e}", path.display()))) }
}

/// Finds out how large the files are. Those that are gone are 0.
fn measure(found: &mut [Found]) {
    /// Starting a thread takes as long as asking about this many files.
    const WORTHWHILE: usize = 200;
    let share = found.len().div_ceil(memory::processors()).max(WORTHWHILE);
    let measure = |files: &mut [Found]| files.iter_mut().for_each(|file| file.size = fs::metadata(&file.path).map_or(0, |data| data.len()));
    std::thread::scope(|scope| {
        let mut shares = found.chunks_mut(share);
        let own = shares.next();
        let others: Vec<_> = shares.map(|share| scope.spawn(move || measure(share))).collect();
        own.into_iter().for_each(measure);
        // Not only done but gone, since this process is copied next.
        others.into_iter().for_each(|other| other.join().expect("it only asks for sizes"));
    });
}
