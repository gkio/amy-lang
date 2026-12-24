//! Keeps recordings, each in a folder of its own next to the programs that `amy run` keeps.
use super::recording::Recording;
use super::{Failure, Kind, collect};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How many runs are kept, and how many bytes of them. The oldest go first.
pub const KEPT: usize = 100;
const KEPT_BYTES: u64 = 1 << 30;

const REPORT: &str = "report.json";
/// What the program printed, next to the report.
pub const OUTPUT: &str = "stdout";

/// A new folder for a run of `program`, and its name.
pub fn create(program: &str) -> Result<(String, PathBuf), Failure> {
    let runs = collect::folder("runs")?;
    forget_old(&runs);
    let stem = Path::new(program).file_stem().unwrap_or_default().to_string_lossy();
    let stem: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).take(24).collect();
    let stem = Some(stem.trim_matches('-')).filter(|stem| !stem.is_empty()).unwrap_or("run");
    // One more than the largest there is, so that names are short and say what came first.
    let last = names(&runs).iter().filter_map(|name| name.strip_prefix(stem)?.strip_prefix('-')?.parse::<u32>().ok()).max().unwrap_or(0);
    for number in last + 1..last + 100 {
        let name = format!("{stem}-{number}");
        match fs::create_dir(runs.join(&name)) {
            Ok(()) => return Ok((name.clone(), runs.join(name))),
            // Another one was faster.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(Failure::tool(format!("cannot create {}: {e}", runs.join(name).display()))),
        }
    }
    Err(Failure::tool("too many runs start at the same time"))
}

pub fn save(folder: &Path, recording: &Recording) -> Result<(), Failure> {
    let unfinished = folder.join("unfinished");
    let written = fs::write(&unfinished, recording.to_json().to_string()).and_then(|()| fs::rename(&unfinished, folder.join(REPORT)));
    written.map_err(|e| Failure::tool(format!("cannot write the report: {e}")))
}

/// The recording of a run, and its folder. `latest` is the one that was last written.
pub fn load(run: &str) -> Result<(Recording, PathBuf), Failure> {
    let runs = collect::folder("runs")?;
    let known = by_age(&runs);
    let name = if run == "latest" { known.first().map_or("", |(name, _)| name) } else { run };
    // A name is not a path.
    if !known.iter().any(|(known, _)| known == name) {
        let names: Vec<&str> = known.iter().take(5).map(|(name, _)| &**name).collect();
        let hint = if names.is_empty() { "there are no runs yet; start with `run FILE.amy`".into() } else { format!("the last ones are {}; `show` lists more", names.join(", ")) };
        return Err(Failure { kind: Kind::Usage, message: format!("there is no run {run:?}"), hint });
    }
    let folder = runs.join(name);
    Ok((read(&folder.join(REPORT), name)?, folder))
}

/// The recording of a run, or the one that `export` wrote to a file whose name ends in `.json`. No run has a name like
/// that.
pub fn load_or_read(run: &str) -> Result<Recording, Failure> {
    if !run.ends_with(".json") {
        return load(run).map(|(recording, _)| recording);
    }
    let mut recording = read(Path::new(run), run)?;
    recording.info["run"] = run.into();
    Ok(recording)
}

fn read(path: &Path, name: &str) -> Result<Recording, Failure> {
    let damaged = || Failure { kind: Kind::Tool, message: format!("the report of {name} is damaged or was made by another version"), hint: "run the program again".into() };
    let text = fs::read(path).map_err(|e| Failure::tool(format!("cannot read the report of {name}: {e}")))?;
    let recording = serde_json::from_slice::<Value>(&text).ok().filter(|all| all["schema"] == super::help::SCHEMA).and_then(Recording::from_json);
    recording.ok_or_else(damaged)
}

fn names(runs: &Path) -> Vec<String> {
    fs::read_dir(runs).into_iter().flatten().flatten().filter_map(|entry| entry.file_name().into_string().ok()).collect()
}

/// The names of all complete runs, the newest first, with their age.
pub fn by_age(runs: &Path) -> Vec<(String, SystemTime)> {
    let time = |name: &String| runs.join(name).join(REPORT).metadata().and_then(|data| data.modified()).ok();
    let mut all: Vec<(String, SystemTime)> = names(runs).into_iter().filter_map(|name| time(&name).map(|time| (name, time))).collect();
    all.sort_by(|a, b| (b.1, &b.0).cmp(&(a.1, &a.0)));
    all
}

/// A run that has no report after two days was interrupted: no timeout is longer than one.
const ABANDONED: Duration = Duration::from_secs(2 * 86400);

fn forget_old(runs: &Path) {
    for name in names(runs) {
        let folder = runs.join(name);
        let age = folder.metadata().and_then(|data| data.modified()).ok().and_then(|time| time.elapsed().ok());
        if !folder.join(REPORT).exists() && age.is_some_and(|age| age > ABANDONED) {
            let _ = fs::remove_dir_all(folder);
        }
    }
    let mut bytes = 0;
    for (i, (name, _)) in by_age(runs).into_iter().enumerate() {
        let folder = runs.join(name);
        bytes += fs::read_dir(&folder).into_iter().flatten().flatten().filter_map(|file| file.metadata().ok()).map(|data| data.len()).sum::<u64>();
        if i + 1 >= KEPT || bytes > KEPT_BYTES {
            let _ = fs::remove_dir_all(folder);
        }
    }
}
