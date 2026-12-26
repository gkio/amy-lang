//! AmyRm in apps/rm: its own tests, and what must never happen to files that nobody named.
//!
//! All of this happens below one new folder of `mktemp -d`, the state folder of the program too. `AMYRM_SEED` repeats a random
//! tree, `AMYRM_ROUNDS` makes more of them, and `AMYRM_SECONDS` lets the race go on for longer.
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

fn app() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/rm")
}

fn number(name: &str, otherwise: u64) -> u64 {
    std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(otherwise)
}

/// The program, and two that stop at a wrong access to memory, or if two threads use the same without a lock. Each is built once.
const PROGRAMS: [(&str, &[&str]); 3] = [("amyrm", &[]), ("amyrm-sanitized", &["--sanitize"]), ("amyrm-races", &["--sanitize=thread"])];

fn build(which: usize) -> &'static Path {
    static BUILT: [OnceLock<PathBuf>; 3] = [const { OnceLock::new() }; 3];
    BUILT[which].get_or_init(|| {
        let (name, flags) = PROGRAMS[which];
        let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
        let output = amy.arg("build").args(flags).arg(app().join("main.amy")).arg("-o").arg(&program).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        program
    })
}

fn program() -> &'static Path {
    build(0)
}

/// A new folder with `outside`, which nobody names. It is deleted at the end, also after a failure.
struct Place(PathBuf);

impl Place {
    fn new() -> Place {
        let output = Command::new("mktemp").arg("-d").output().unwrap();
        assert!(output.status.success());
        let path = PathBuf::from(String::from_utf8(output.stdout).unwrap().trim_end()).canonicalize().unwrap();
        fs::write(path.join("made-by-the-tests-of-amyrm"), "").unwrap();
        fs::create_dir_all(path.join("outside/sub/deep")).unwrap();
        // The program takes it from the root user only if it is there and theirs.
        fs::create_dir(path.join("state")).unwrap();
        for name in ["gold", "sub/file0", "sub/file1", "sub/deep/file0"] {
            fs::write(path.join("outside").join(name), format!("treasure {name}")).unwrap();
        }
        Place(path)
    }

    fn command(&self, words: &[&OsStr]) -> Command {
        self.command_of(program(), words)
    }

    /// With a home folder around everything here, the list of users is not asked. macOS would keep that in memory, which looks like a mistake.
    fn command_of(&self, program: &Path, words: &[&OsStr]) -> Command {
        let mut command = Command::new(program);
        command.args(words).current_dir(&self.0).env("HOME", &self.0).env("XDG_STATE_HOME", self.0.join("state")).env_remove("AMY_WORKERS");
        command.stdin(Stdio::null());
        command
    }

    fn run(&self, words: &[&str]) -> Output {
        self.command(&words.iter().map(OsStr::new).collect::<Vec<_>>()).output().unwrap()
    }

    /// What is below a folder, with the bytes of files, their rights, and where links lead.
    fn content(&self, name: &str) -> BTreeMap<PathBuf, (u32, Vec<u8>)> {
        fn add(path: &Path, all: &mut BTreeMap<PathBuf, (u32, Vec<u8>)>) {
            let info = fs::symlink_metadata(path).unwrap();
            let bytes = if info.is_file() {
                fs::read(path).unwrap()
            } else if info.is_symlink() {
                fs::read_link(path).unwrap().into_os_string().into_vec()
            } else {
                Vec::new()
            };
            all.insert(path.to_path_buf(), (info.mode(), bytes));
            if info.is_dir() {
                for entry in fs::read_dir(path).unwrap() {
                    add(&entry.unwrap().path(), all);
                }
            }
        }
        let mut all = BTreeMap::new();
        add(&self.0.join(name), &mut all);
        all
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(&self.0).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    fn records(&self) -> usize {
        fs::read_dir(self.0.join("state/amyrm/deleting")).map_or(0, Iterator::count)
    }

    fn wait_for_locks(&self) {
        let start = Instant::now();
        for record in fs::read_dir(self.0.join("state/amyrm/deleting")).into_iter().flatten().map(Result::unwrap) {
            while File::open(record.path()).is_ok_and(|file| file.try_lock().is_err()) {
                assert!(start.elapsed() < Duration::from_secs(60), "{:?} stays locked", record.path());
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// Waits until the background has nothing left to do.
    fn settle(&self) {
        let start = Instant::now();
        while self.records() > 0 || self.names().iter().any(|name| name.starts_with(".amyrm-")) {
            assert!(start.elapsed() < Duration::from_secs(60), "never done: {:?}, {} records", self.names(), self.records());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The record of one folder that is about to be renamed.
    fn record(&self, id: &str, folder: &str, inode: u64) {
        let info = fs::metadata(&self.0).unwrap();
        fs::create_dir_all(self.0.join("state/amyrm/deleting")).unwrap();
        let text = format!("amyrm 1\0{}\0{}\0{}\0{}\0{}\0{}\0", 1, 1, info.dev(), inode, self.0.display(), folder);
        fs::write(self.0.join("state/amyrm/deleting").join(id), text).unwrap();
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        // Only what `new` has made, by its mark.
        if self.0.components().count() > 2 && self.0.join("made-by-the-tests-of-amyrm").is_file() {
            Command::new("chmod").args(["-R", "u+rwx"]).arg(&self.0).stderr(Stdio::null()).status().unwrap();
            Command::new("/bin/rm").arg("-rf").arg(&self.0).status().unwrap();
        }
    }
}

/// Gives back the rights of all folders in one, and leaves files alone: some are also in `outside`, under another name.
fn unlock(folder: &Path) {
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).unwrap();
    for entry in fs::read_dir(folder).unwrap().map(Result::unwrap) {
        if entry.file_type().unwrap().is_dir() {
            unlock(&entry.path());
        }
    }
}

/// Tells threads to stop, also if the test fails while they run. It would wait for them for ever.
struct Stop<'a>(&'a AtomicBool);

impl Drop for Stop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit
    }
}

fn seed() -> u64 {
    number("AMYRM_SEED", SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos() as u64)
}

fn random_name(random: &mut Random, index: u64) -> OsString {
    let name = match random.below(12) {
        0 => format!("two\nlines {index}"),
        1 => format!("-rf{index}"),
        2 => format!("...{index}"),
        3 => format!("{index} * ? \x1b[31m\t\\ \"'"),
        4 => format!("日本語é{index}"),
        5 => format!("{index}{}", "x".repeat(240)),
        // Linux takes any bytes, and macOS only UTF-8.
        6 if cfg!(target_os = "linux") => return OsString::from_vec([&[0xff, 0xfe, b'a'][..], index.to_string().as_bytes()].concat()),
        _ => format!("name{index}"),
    };
    name.into()
}

fn make_pipe(path: &Path) {
    unsafe extern "C" {
        fn mkfifo(path: *const std::ffi::c_char, mode: std::ffi::c_uint) -> std::ffi::c_int;
    }
    let name = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: the name ends with a zero byte and lives until the call is over.
    assert_eq!(unsafe { mkfifo(name.as_ptr(), 0o600) }, 0);
}

/// Fills a folder. Returns the folders without rights that have something in them.
fn fill(random: &mut Random, folder: &Path, outside: &Path, levels: u64, locked: &mut Vec<PathBuf>) {
    let is_large = random.below(20) == 0;
    let count = random.below(if is_large { 3000 } else { 14 });
    for index in 0..count {
        let name = random_name(random, index);
        // Several long names in each other would be more than a path may have, and here all are made by their paths.
        let is_too_long = folder.as_os_str().len() + name.len() > 700;
        let path = folder.join(if is_too_long { format!("name{index}").into() } else { name });
        match random.below(14) {
            0 => symlink(outside, &path).unwrap(),
            1 => symlink(outside.join("gold"), &path).unwrap(),
            2 => symlink("nowhere", &path).unwrap(),
            3 => fs::hard_link(outside.join("gold"), &path).unwrap(),
            4 => make_pipe(&path),
            5..8 if levels > 0 && !is_large => {
                fs::create_dir(&path).unwrap();
                fill(random, &path, outside, levels - 1, locked);
                if random.below(12) == 0 {
                    let rights = [0o000, 0o555, 0o333, 0o111][random.below(4) as usize];
                    if fs::read_dir(&path).unwrap().next().is_some() {
                        locked.push(path.clone());
                    }
                    fs::set_permissions(&path, fs::Permissions::from_mode(rights)).unwrap();
                }
            }
            _ => fs::write(&path, vec![b'x'; random.below(3000) as usize]).unwrap(),
        }
    }
}

/// A folder that contains one that contains one, so deep that no path leads to the last one.
fn make_deep(place: &Place, name: &str, depth: usize) {
    let (top, inside) = (place.0.join(name), place.0.join("being-made"));
    fs::create_dir(&top).unwrap();
    for level in 0..depth {
        fs::rename(&top, &inside).unwrap();
        fs::create_dir(&top).unwrap();
        fs::rename(&inside, top.join("folder-in-a-folder")).unwrap();
        if level % 3 == 0 {
            fs::write(top.join("file"), "x").unwrap();
            fs::create_dir(top.join("beside")).unwrap();
        }
    }
}

#[test]
fn own_tests() {
    let output = Command::new(env!("CARGO_BIN_EXE_amy")).arg("test").arg(app()).output().unwrap();
    assert!(output.status.success(), "{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}

/// All that was named is gone or reported, and all else is the same.
#[test]
fn random_trees() {
    let first = seed();
    for seed in first..first + number("AMYRM_ROUNDS", 6) {
        eprintln!("AMYRM_SEED={seed}");
        let random = &mut Random(seed);
        let place = Place::new();
        let before = place.content("outside");
        let (tree, mut locked) = (place.0.join("tree"), Vec::new());
        fs::create_dir(&tree).unwrap();
        fill(random, &tree, &place.0.join("outside"), 5, &mut locked);
        let waits = random.below(2) == 0;
        let words = if waits { ["--wait", "tree"] } else { ["-rf", "tree"] };
        let output = place.command_of(build((seed - first) as usize % 3), &words.map(OsStr::new)).output().unwrap();
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(!said.contains('\x1b') && said.lines().all(|line| line.starts_with("amyrm: ")), "{said:?}");
        // A small tree is deleted at once, and then all is known.
        if waits || !said.is_empty() {
            assert_eq!(tree.exists(), output.status.code() == Some(1), "{said}");
            assert_eq!(tree.exists(), !said.is_empty());
            // The root user may look into all of them.
            assert!(!tree.exists() || !locked.is_empty(), "{said}");
        } else {
            assert!(!tree.exists() && output.status.success(), "{said}");
            let start = Instant::now();
            // What could not be deleted is told by the next start, once, and stays where that says.
            while place.records() > 0 && start.elapsed() < Duration::from_secs(60) {
                std::thread::sleep(Duration::from_millis(10));
                let next = place.run(&["--buried"]);
                if !next.stderr.is_empty() {
                    let said = String::from_utf8_lossy(&next.stderr).into_owned();
                    assert!(!locked.is_empty() && said.contains("an earlier command could not delete") && said.contains("/.amyrm-"), "{said}");
                }
            }
            assert!(place.run(&["--buried"]).stderr.is_empty());
            let rest = place.names().into_iter().find(|name| name.starts_with(".amyrm-"));
            assert!(rest.is_none() || !locked.is_empty());
            if let Some(rest) = rest {
                fs::rename(place.0.join(rest), &tree).unwrap();
            }
        }
        // With the rights back, nothing holds.
        if tree.exists() {
            unlock(&tree);
            let output = place.run(&["--wait", "tree"]);
            assert!(output.status.success() && !tree.exists(), "{}", String::from_utf8_lossy(&output.stderr));
        }
        let after = place.content("outside");
        for (path, old) in &before {
            assert!(after.get(path) == Some(old), "{path:?} was {old:?} and is {:?}", after.get(path));
        }
        assert_eq!(after.len(), before.len());
    }
}

/// Deeper than any path may be, and with fewer open files than there are levels.
#[test]
fn deep_trees() {
    let place = Place::new();
    for (name, limit) in [("deep", 10240), ("deeper", 100), ("deepest", 40)] {
        make_deep(&place, name, 2000);
        let script = format!("ulimit -n {limit} 2>/dev/null; ulimit -H -n {limit} 2>/dev/null; exec \"$0\" --wait {name}");
        let output = Command::new("sh").arg("-c").arg(script).arg(program()).current_dir(&place.0).env("XDG_STATE_HOME", place.0.join("state")).output().unwrap();
        assert!(output.status.success() && !place.0.join(name).exists(), "{name}: {}", String::from_utf8_lossy(&output.stderr));
    }
}

/// Somebody swaps a folder for a link to a treasure and back, as fast as possible, while it is deleted.
#[test]
fn swapped_links() {
    let place = Place::new();
    let before = place.content("outside");
    program();
    let start = Instant::now();
    // To see that this finds the mistake: with a program that opens whole paths, the treasure is gone after a few rounds.
    let other = std::env::var_os("AMYRM_OTHER");
    let mut rounds = 0;
    while rounds < 3 || start.elapsed() < Duration::from_secs(number("AMYRM_SECONDS", 3)) {
        rounds += 1;
        // The same names as in the treasure, so that whoever comes there through a link finds something to delete.
        let tree = place.0.join(format!("amyrm-floor-{rounds}"));
        for index in 0..40 {
            let deep = tree.join(format!("{index}/victim/sub/deep"));
            fs::create_dir_all(&deep).unwrap();
            for file in 0..6 {
                fs::write(deep.join(format!("file{file}")), "x").unwrap();
                fs::write(deep.join(format!("../file{file}")), "x").unwrap();
            }
        }
        fs::write(tree.join(".amyrm-floor"), "").unwrap();
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let _stop = Stop(&done);
            for thread in 0..2 {
                let (tree, done, outside) = (&tree, &done, place.0.join("outside"));
                scope.spawn(move || {
                    let mut index = thread * 20;
                    while !done.load(Ordering::Relaxed) {
                        index = (index + 1) % 40;
                        let folder = tree.join(index.to_string());
                        let (victim, aside) = (folder.join("victim"), folder.join("aside"));
                        if fs::rename(&victim, &aside).is_ok() {
                            let _ = symlink(&outside, &victim);
                            std::thread::yield_now();
                            let _ = fs::remove_file(&victim);
                            let _ = fs::rename(&aside, &victim);
                        }
                    }
                });
            }
            match &other {
                Some(program) => drop(Command::new(program).arg("delete").arg(&tree).arg("4").output().unwrap()),
                None => drop(place.command(&[OsStr::new("--wait"), tree.as_os_str()]).output().unwrap()),
            }
        });
        assert!(place.content("outside") == before, "the treasure is damaged after {rounds} rounds");
        let output = place.command(&[OsStr::new("--wait"), OsStr::new("-f"), tree.as_os_str()]).output().unwrap();
        assert!(other.is_some() || !tree.exists(), "{}", String::from_utf8_lossy(&output.stderr));
    }
    eprintln!("{rounds} rounds");
}

/// Killed at any moment, in front or behind: the next start ends what was begun.
#[test]
fn killed() {
    let seed = seed();
    eprintln!("AMYRM_SEED={seed}");
    let random = &mut Random(seed);
    let place = Place::new();
    let before = place.content("outside");
    for round in 0..number("AMYRM_ROUNDS", 6) * 4 {
        let name = format!("tree{round}");
        for folder in 0..20 {
            let folder = place.0.join(&name).join(folder.to_string());
            fs::create_dir_all(&folder).unwrap();
            symlink("../../outside", folder.join("link")).unwrap();
            for file in 0..20 {
                fs::write(folder.join(file.to_string()), "x").unwrap();
            }
        }
        let mut child = place.command(&[OsStr::new(&name)]).stderr(Stdio::null()).spawn().unwrap();
        std::thread::sleep(Duration::from_micros(random.below(25_000)));
        let _ = child.kill();
        child.wait().unwrap();
        if random.below(2) == 0 {
            // The one behind has the same words. The state folder in its environment is not looked at, but the name is new for each test.
            let mine = format!("{} {name}$", program().display());
            Command::new("pkill").args(["-9", "-f", &mine]).status().unwrap();
            // The system lets go of its locks a moment later, and the next start leaves alone what somebody seems to work on.
            place.wait_for_locks();
        }
        assert!(place.run(&["--buried"]).status.success());
        place.settle();
        assert!(place.content("outside") == before);
    }
}

/// What a crash can leave on the disk, put there by hand. Only what is in a record, has its name and is the same folder may go.
#[test]
fn left_by_a_crash() {
    let place = Place::new();
    let id = |digit: &str| digit.repeat(32);
    let make = |name: &str| {
        fs::create_dir(place.0.join(name)).unwrap();
        for file in 0..30 {
            fs::write(place.0.join(name).join(file.to_string()), "x").unwrap();
        }
        fs::metadata(place.0.join(name)).unwrap().ino()
    };
    // After the record and before the rename.
    let inode = make("not-renamed");
    place.record(&id("1"), "not-renamed", inode);
    // After the rename.
    let renamed = format!(".amyrm-{}-0", id("2"));
    let inode = make(&renamed);
    place.record(&id("2"), "renamed", inode);
    // The right name, but another folder.
    let other = format!(".amyrm-{}-0", id("3"));
    let inode = make(&other);
    place.record(&id("3"), "other", inode + 1);
    // The right name, and no record.
    let stranger = format!(".amyrm-{}-0", id("4"));
    make(&stranger);
    // Before anything was written, and something else.
    fs::write(place.0.join("state/amyrm/deleting").join(id("5")), "").unwrap();
    fs::write(place.0.join("state/amyrm/deleting").join(id("6")), "amyrm 1\x001\x009999999\x00").unwrap();
    assert!(place.run(&["--buried"]).status.success());
    let start = Instant::now();
    while place.records() > 0 && start.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(place.records(), 0);
    assert!(!place.0.join(renamed).exists());
    for name in ["not-renamed", &other, &stranger] {
        assert_eq!(fs::read_dir(place.0.join(name)).unwrap().count(), 30, "{name}");
    }
}

#[test]
fn bury_and_undo() {
    let place = Place::new();
    fs::create_dir(place.0.join("folder")).unwrap();
    fs::write(place.0.join("folder/file"), "old").unwrap();
    fs::write(place.0.join("two\nlines"), "text").unwrap();
    fs::create_dir(place.0.join("held")).unwrap();
    fs::set_permissions(place.0.join("held"), fs::Permissions::from_mode(0o555)).unwrap();
    let before = place.content("folder");
    let ok = |words: &[&str]| {
        let output = place.run(words);
        assert!(output.status.success(), "{words:?}: {}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap()
    };
    ok(&["--bury", "folder", "two\nlines", "held"]);
    assert!(!place.0.join("folder").exists() && !place.0.join("held").exists());
    let listed = ok(&["--buried"]);
    assert!(listed.lines().count() == 3 && listed.contains("/two\\nlines\n"), "{listed}");
    // What has the name by now stays as it is.
    fs::write(place.0.join("folder"), "new").unwrap();
    let said = ok(&["--undo"]);
    assert!(said.contains("folder.restored, since folder is there again"), "{said}");
    assert_eq!(fs::read(place.0.join("folder")).unwrap(), b"new");
    assert_eq!(fs::read(place.0.join("folder.restored/file")).unwrap(), b"old");
    assert_eq!(fs::read(place.0.join("two\nlines")).unwrap(), b"text");
    assert_eq!(fs::metadata(place.0.join("held")).unwrap().mode() & 0o777, 0o555);
    assert_eq!(before.len(), place.content("folder.restored").len());
    assert_eq!(place.run(&["--undo"]).status.code(), Some(1));
    // One step for each command, the newest first.
    ok(&["--bury", "folder"]);
    ok(&["--bury", "folder.restored"]);
    ok(&["--undo"]);
    assert!(place.0.join("folder.restored").exists() && !place.0.join("folder").exists());
    // What nobody can reach now, as on a disk that is not there, stays noted. This cannot leave its folder, so that one can be closed.
    fs::create_dir_all(place.0.join("away/held")).unwrap();
    fs::set_permissions(place.0.join("away/held"), fs::Permissions::from_mode(0o555)).unwrap();
    ok(&["--bury", "away/held"]);
    fs::set_permissions(place.0.join("away"), fs::Permissions::from_mode(0o000)).unwrap();
    assert!(ok(&["--buried"]).contains("away/held  (cannot be reached now)"));
    let undone = place.run(&["--undo"]);
    let closed = place.run(&["-f", "away/other"]);
    fs::set_permissions(place.0.join("away"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(undone.status.code(), Some(1));
    // Without the right to look, nobody knows whether it is gone.
    assert_eq!(closed.status.code(), Some(2));
    ok(&["--undo"]);
    assert!(place.0.join("away/held").exists());
    ok(&["--bury", "away"]);
    ok(&["--empty", "--wait"]);
    assert_eq!(ok(&["--buried"]), "");
    assert_eq!(fs::read_dir(place.0.join("state/amyrm/things")).unwrap().count(), 0);
    // What is noted there would be buried too.
    assert_eq!(place.run(&["--bury", "state"]).status.code(), Some(2));
    for file in 0..100 {
        fs::write(place.0.join("state").join(file.to_string()), "x").unwrap();
    }
    ok(&["state"]);
    assert!(place.names().iter().all(|name| name != "state" && !name.starts_with(".amyrm-")));
}

/// The words of the command, and that one refused path keeps all others.
#[test]
fn command_line() {
    let place = Place::new();
    fs::write(place.0.join("-x"), "").unwrap();
    fs::write(place.0.join("file"), "").unwrap();
    for words in [&["-i", "file"][..], &["file", "--undo"], &["file", "outside/."], &["file", ""], &["file", "--bury", "--empty"], &[]] {
        let output = place.run(words);
        assert_eq!(output.status.code(), Some(2), "{words:?}");
        assert!(place.0.join("file").exists() && !output.stderr.is_empty());
    }
    assert_eq!(place.run(&["none", "file"]).status.code(), Some(1));
    assert!(!place.0.join("file").exists());
    for words in [&["-f", "none"][..], &["-rf"], &["--", "-x"]] {
        assert!(place.run(words).status.success(), "{words:?}");
    }
    assert!(!place.0.join("-x").exists());
}
