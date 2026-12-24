//! TLC, which searches all states of a specification: where it is, how it is called, and what it says.
use amy_driver::cache;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The one release whose answers count. Its file has not changed since 2024.
pub const VERSION: &str = "1.7.4";
const URL: &str = "https://github.com/tlaplus/tlaplus/releases/download/v1.7.4/tla2tools.jar";
const DIGEST: &str = "936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88";

/// Where TLC is, or should be.
fn place() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("AMY_TLC") {
        return Ok(path.into());
    }
    let folder = cache::folder().ok_or("there is no home directory to keep TLC in; set AMY_TLC to the path of its tla2tools.jar")?;
    Ok(folder.join("tla").join(format!("tla2tools-{VERSION}.jar")))
}

/// The file with TLC, if it is there and the right one.
pub fn jar() -> Result<PathBuf, String> {
    let path = place()?;
    let bytes = fs::read(&path).map_err(|_| {
        format!("TLC is not here yet\n`amy tla install` downloads version {VERSION} (2 MB) from github.com/tlaplus/tlaplus")
    })?;
    if digest(&bytes) != DIGEST {
        return Err(format!("{} is not TLC {VERSION}\ndelete it, and `amy tla install` gets the right one", path.display()));
    }
    Ok(path)
}

/// Downloads TLC, unless it is there.
pub fn install() -> Result<PathBuf, String> {
    if let Ok(path) = jar() {
        return Ok(path);
    }
    let path = place()?;
    let unfinished = path.with_extension(std::process::id().to_string());
    fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).map_err(|e| format!("cannot make the folder for {}: {e}", path.display()))?;
    let status = Command::new("curl").args(["-fsSL", "--retry", "3", "-o"]).arg(&unfinished).arg(URL).status();
    let result = match status {
        Err(e) => Err(format!("cannot run `curl`: {e}")),
        Ok(status) if !status.success() => Err(format!("cannot download {URL}")),
        Ok(_) => match fs::read(&unfinished) {
            Ok(bytes) if digest(&bytes) == DIGEST => fs::rename(&unfinished, &path).map_err(|e| format!("cannot write {}: {e}", path.display())),
            Ok(_) => Err(format!("what {URL} sent is not TLC {VERSION}")),
            Err(e) => Err(format!("cannot read what was downloaded: {e}")),
        },
    };
    let _ = fs::remove_file(&unfinished);
    result.map(|()| path)
}

/// How a search ended.
#[derive(Debug, PartialEq)]
pub enum End {
    /// All states were seen, and everything holds in them.
    Complete,
    /// The invariant with this name does not hold in the last state.
    Violated(String),
    Deadlock,
    /// Nobody knows, for this reason.
    Stopped(String),
}

#[derive(Debug, PartialEq)]
pub struct Search {
    pub end: End,
    /// The way to the last state: which operator led to each, and what TLC printed.
    pub states: Vec<(String, String)>,
    pub generated: u64,
    pub distinct: u64,
    pub depth: u64,
}

/// Has TLC search the specification in `folder`, for no longer than until `deadline`.
pub fn search(jar: &Path, folder: &Path, module: &str, deadline: Instant) -> Search {
    let stopped = |why: String| Search { end: End::Stopped(why), states: Vec::new(), generated: 0, distinct: 0, depth: 0 };
    let mut java = Command::new(std::env::var_os("AMY_JAVA").unwrap_or("java".into()));
    // It unpacks modules into the folder for temporary files, where others that run now would find them half written.
    java.args(["-XX:+UseSerialGC", "-Xss64m", "-Duser.language=en", "-Djava.io.tmpdir=."]);
    // From Java 19 on, the first run keeps its loaded classes in a file, and later ones start a fifth faster. Java makes a new
    // file if another version made it, or if it is not finished. Older ones ignore it.
    if let Some(folder) = cache::folder().map(|folder| folder.join("tla")).filter(|folder| fs::create_dir_all(folder).is_ok()) {
        java.args(["-XX:+IgnoreUnrecognizedVMOptions", "-XX:+AutoCreateSharedArchive"]);
        java.arg(format!("-XX:SharedArchiveFile={}", folder.join(format!("tlc-{VERSION}.jsa")).display()));
    }
    java.arg("-cp").arg(jar).arg("tlc2.TLC");
    // TLC names a folder in there after the second in which it starts, and gives up if the search before had the same.
    let _ = fs::remove_dir_all(folder.join("states"));
    // With one worker, and always the same way to tell states apart, two runs find the same.
    java.args(["-tool", "-workers", "1", "-fp", "0", "-metadir", "states", "-config", &format!("{module}.cfg"), module]);
    let mut child = match java.current_dir(folder).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(child) => child,
        Err(e) => return stopped(format!("cannot run `{}`: {e}\nTLC needs Java 8 or newer", java.get_program().display())),
    };
    let read = |mut from: Box<dyn Read + Send>| std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = from.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let said = read(Box::new(child.stdout.take().expect("it is a pipe")));
    let complained = read(Box::new(child.stderr.take().expect("it is a pipe")));
    let mut late = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if late || Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            Ok(None) => {
                late = true;
                let _ = child.kill();
            }
            Err(e) => break Err(e),
        }
    };
    let (said, complained) = (said.join().unwrap_or_default(), complained.join().unwrap_or_default());
    let mut search = understand(&said);
    if late {
        (search.end, search.states) = (End::Stopped("the time is up; `--seconds` gives it more".into()), Vec::new());
    } else if search.end == End::Complete && !status.as_ref().is_ok_and(|status| status.success()) {
        search.end = End::Stopped(format!("TLC says that it is done, but ended with {status:?}"));
    } else if let End::Stopped(why) = &mut search.end
        && why.is_empty()
    {
        *why = format!("TLC did not say how the search ended\n{}", complained.trim());
    }
    search
}

/// Reads what TLC prints with `-tool`: messages with numbers, each between two lines.
fn understand(said: &str) -> Search {
    let mut search = Search { end: End::Stopped(String::new()), states: Vec::new(), generated: 0, distinct: 0, depth: 0 };
    let (mut errors, mut done, mut starts) = (Vec::new(), false, 0);
    for message in said.split("@!@!@STARTMSG ").skip(1) {
        let Some((head, rest)) = message.split_once(" @!@!@\n") else { continue };
        let text = rest.split("@!@!@ENDMSG").next().unwrap_or("").trim_end();
        let (code, severity) = head.split_once(':').unwrap_or((head, "0"));
        let invariant = || text.strip_prefix("Invariant ").and_then(|text| text.split(' ').next()).unwrap_or("").to_string();
        match code {
            "2107" => {
                search.end = End::Violated(invariant());
                search.states = vec![(String::new(), text.split_once('\n').map_or("", |(_, state)| state).into())];
            }
            "2110" => search.end = End::Violated(invariant()),
            "2114" => search.end = End::Deadlock,
            "2190" => starts = number(text.strip_prefix("Finished computing initial states: ").unwrap_or("")),
            "2193" => done = true,
            "2194" => search.depth = number(text.strip_prefix("The depth of the complete state graph search is ").unwrap_or("")),
            "2199" | "2200" => {
                let mut parts = text.rsplit_once(": ").map_or(text, |(_, rest)| rest).split(", ");
                search.generated = number(parts.next().unwrap_or(""));
                search.distinct = parts.find(|part| part.contains("distinct states found")).map_or(0, number);
            }
            // `2: <do_send line 20, col 3 to line 21, col 49 of module Model>`, and what the variables are.
            "2217" => {
                let (first, state) = text.split_once('\n').unwrap_or((text, ""));
                let by = first.split_once('<').map_or("", |(_, by)| by);
                let by = if by.starts_with("Initial") { "" } else { by.split([' ', '(', '>']).next().unwrap_or("") };
                search.states.push((by.into(), state.into()));
            }
            // What leads to an error, and that one follows, says nothing about it.
            "2111" | "2121" | "2103" | "2219" => {}
            _ if severity == "1" || code == "2178" => errors.push(text),
            _ => {}
        }
    }
    let why = errors.join("\n");
    if why.contains("Overflow when computing") {
        search.end = End::Stopped(format!("a number got too large for TLC, which computes with 32 bits\n{why}"));
    } else if why.contains("unsigned integer went below 0") {
        search.end = End::Stopped("an unsigned integer went below 0, and wraps around to a number that is too large for TLC".into());
    } else if why.contains("StackOverflowError") {
        search.end = End::Stopped("a loop or a recursive call has too many rounds for TLC, or no end".into());
    } else if !why.is_empty() {
        search.end = End::Stopped(why);
    } else if done && starts == 0 {
        search.end = End::Stopped("there is no state to start from".into());
    } else if done {
        search.end = End::Complete;
    }
    search
}

/// The number at the start of a text, which can have commas in it.
fn number(text: &str) -> u64 {
    let digits: String = text.chars().take_while(|c| c.is_ascii_digit() || *c == ',').filter(|c| *c != ',').collect();
    digits.parse().unwrap_or(0)
}

/// SHA-256, in hexadecimal digits.
fn digest(bytes: &[u8]) -> String {
    /// The first 32 bits after the point of a root of `n`, which is a prime.
    fn root(n: u64, power: i32) -> u32 {
        // The largest number whose power is no more than `n`, both shifted by 32 bits.
        let (mut low, mut high) = (0_u128, 1_u128 << 40);
        while high - low > 1 {
            let middle = (low + high) / 2;
            // Cubes of 40 bits have 120.
            if middle.pow(power as u32) <= u128::from(n) << (32 * power) { low = middle } else { high = middle }
        }
        low as u32
    }
    let primes: Vec<u64> = (2..312).filter(|n| (2..*n).all(|by| n % by != 0)).collect();
    let keys: Vec<u32> = primes.iter().map(|n| root(*n, 3)).collect();
    let mut hash: Vec<u32> = primes[..8].iter().map(|n| root(*n, 2)).collect();
    let mut padded = bytes.to_vec();
    padded.push(0x80);
    padded.resize((bytes.len() + 9).next_multiple_of(64) - 8, 0);
    padded.extend((bytes.len() as u64 * 8).to_be_bytes());
    for block in padded.as_chunks::<64>().0 {
        let mut words: Vec<u32> = block.as_chunks::<4>().0.iter().map(|word| u32::from_be_bytes(*word)).collect();
        for i in 16..64 {
            let (a, b) = (words[i - 15], words[i - 2]);
            let a = a.rotate_right(7) ^ a.rotate_right(18) ^ (a >> 3);
            let b = b.rotate_right(17) ^ b.rotate_right(19) ^ (b >> 10);
            words.push(words[i - 16].wrapping_add(a).wrapping_add(words[i - 7]).wrapping_add(b));
        }
        let mut now: [u32; 8] = hash[..].try_into().expect("eight words");
        for (word, key) in words.iter().zip(&keys) {
            let [a, b, c, d, e, f, g, h] = now;
            let first = h.wrapping_add(e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25)).wrapping_add((e & f) ^ (!e & g)).wrapping_add(*key).wrapping_add(*word);
            let second = (a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22)).wrapping_add((a & b) ^ (a & c) ^ (b & c));
            now = [first.wrapping_add(second), a, b, c, d.wrapping_add(first), e, f, g];
        }
        for (total, word) in hash.iter_mut().zip(now) {
            *total = total.wrapping_add(word);
        }
    }
    hash.iter().map(|word| format!("{word:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digests_are_right() {
        assert_eq!(digest(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(digest(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(digest(&[b'a'; 119]), "31eba51c313a5c08226adf18d4a359cfdfd8d2e816b13f4af952f7ea6584dcfb");
    }

    fn message(code: &str, text: &str) -> String {
        format!("@!@!@STARTMSG {code} @!@!@\n{text}\n@!@!@ENDMSG {code} @!@!@\n")
    }

    /// Nothing but a finished search from at least one state is a pass.
    #[test]
    fn only_a_finished_search_is_complete() {
        let start = message("2190:0", "Finished computing initial states: 1 distinct state generated at 2026-12-24.");
        let none = message("2190:0", "Finished computing initial states: 0 distinct states generated at 2026-12-24.");
        let done = message("2193:0", "Model checking completed. No error has been found.");
        assert_eq!(understand(&(start.clone() + &done)).end, End::Complete);
        for said in ["".into(), start.clone(), none + &done, start.clone() + &message("2178:0", "Overflow when computing 1+2147483647") + &done, start + &message("9999:1", "What is this?") + &done] {
            assert!(matches!(understand(&said).end, End::Stopped(_)), "{said}");
        }
    }

    #[test]
    fn finds_the_way_to_a_violation() {
        let said = message("2110:1", "Invariant holds_x is violated.") + &message("2217:4", "1: <Initial predicate>\n/\\ x = 1\n")
            + &message("2217:4", "2: <do_send line 1, col 2 to line 3, col 4 of module Model>\nx = -1\n") + &message("2199:0", "7 states generated, 6 distinct states found, 2 states left on queue.");
        let search = understand(&said);
        assert_eq!(search.end, End::Violated("holds_x".into()));
        assert_eq!(search.states, [("".into(), "/\\ x = 1".into()), ("do_send".into(), "x = -1".into())]);
        assert_eq!((search.generated, search.distinct), (7, 6));
    }
}
