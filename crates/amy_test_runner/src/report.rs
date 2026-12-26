//! What `amy test` prints. It keeps nothing of a test after the test, but for the lines that may turn out to be too many.
use super::run::{Text, nonsense};
use amy_common::look;
use std::fmt::Write as _;
use std::io::{BufWriter, IsTerminal, Result, Stdout, Write, stdout};
use std::path::Path;
use std::time::Duration;

/// If more tests than this pass, their names are not worth reading.
const LISTED: usize = 20;

/// How many failed checks are shown of one test. The others often have the same cause.
const SHOWN: usize = 5;

const GREEN: &str = "\x1b[32m";
const RED: &str = "\x1b[31m";
const BOLD: &str = "\x1b[1m";
const MUTED: &str = "\x1b[2m";

pub struct Report {
    out: BufWriter<Stdout>,
    color: bool,
    /// Whether there are several files, so that names need theirs.
    several: bool,
    /// The names of tests that passed, as long as they are few. `None` once they are too many.
    passes: Option<Vec<String>>,
    listed: usize,
    /// The tests that are running: one, or more if a test starts another.
    running: Vec<Running>,
    /// How many tests the current file has had.
    tests: usize,
    counts: Counts,
    /// Whether what was printed last is about the running test.
    open: bool,
    /// Whether what was printed last ended its line, and whether it was an empty one.
    at_start: bool,
    spaced: bool,
}

struct Running {
    name: String,
    place: String,
    failures: usize,
}

#[derive(Clone, Copy, Default)]
pub struct Counts {
    passed: usize,
    failed: usize,
    not_compiled: usize,
    incomplete: usize,
    empty: usize,
}

impl Counts {
    /// How much went wrong while something ran.
    pub fn bad(self) -> usize {
        self.failed + self.incomplete
    }
}

impl Report {
    pub fn new(several: bool) -> Report {
        let empty = |name| std::env::var_os(name).is_none_or(|value| value.is_empty());
        let able = std::env::var_os("TERM").is_some_and(|terminal| terminal != "dumb");
        let color = stdout().is_terminal() && empty("NO_COLOR") && able;
        Report {
            out: BufWriter::new(stdout()),
            color,
            several,
            passes: Some(Vec::new()),
            listed: 0,
            running: Vec::new(),
            tests: 0,
            counts: Counts::default(),
            open: false,
            at_start: true,
            spaced: true,
        }
    }

    // ---- what happened ----

    /// Passes on what a program printed itself.
    pub fn output(&mut self, bytes: &[u8]) -> Result<()> {
        self.list_passes()?;
        self.out.write_all(bytes)?;
        (self.open, self.at_start, self.spaced) = (false, bytes.ends_with(b"\n"), false);
        Ok(())
    }

    pub fn begin(&mut self, name: &Text, place: &str) -> Result<()> {
        let more = if name.shown.len() < name.length { " …" } else { "" };
        let place = place.rsplit_once('\n').map_or(place, |(place, _)| place);
        self.running.push(Running { name: harmless(&name.shown) + more, place: harmless(place.as_bytes()), failures: 0 });
        self.tests += 1;
        self.open = false;
        Ok(())
    }

    /// `place` is where the check is, and below it how it is written.
    pub fn differ(&mut self, place: &str, quoted: bool, expected: &Text, actual: &Text) -> Result<()> {
        if !self.fails()? {
            return Ok(());
        }
        let check = self.check(place);
        let [expected, actual] = [expected, actual].map(|text| self.value(text, quoted));
        self.print(&format!("{check}    Expected   {expected}\n    Actual     {actual}\n\n"))
    }

    /// The limits of a budget, by their numbers in `std/test.amy`.
    pub fn overspent(&mut self, place: &str, kind: usize, most: usize, made: usize, at: &str, function: &str) -> Result<()> {
        let [one, many] = *[["allocation", "allocations"], ["copy", "copies"]].get(kind).ok_or_else(nonsense)?;
        if !self.fails()? {
            return Ok(());
        }
        let check = self.check(place);
        let count = |n: usize| format!("{n} {}", if n == 1 { one } else { many });
        let limit = if most == 0 { format!("no {many}") } else { format!("at most {}", count(most)) };
        let over = if at.is_empty() { "nowhere in the program's own files".into() } else { format!("{} in {}", harmless(at.as_bytes()), harmless(function.as_bytes())) };
        self.print(&format!("{check}    Expected   {limit}\n    Actual     {}\n    Exceeded   {over}\n\n", count(made)))
    }

    pub fn threw(&mut self, message: &Text) -> Result<()> {
        if !self.fails()? {
            return Ok(());
        }
        let more = if message.shown.len() < message.length { " …" } else { "" };
        self.explain(&format!("An error left the test: {}{more}", harmless(&message.shown)))
    }

    pub fn done(&mut self, file: &Path, checks: u64) -> Result<()> {
        let failures = self.running.last().map_or(0, |test| test.failures);
        if failures == 0 && checks == 0 {
            self.fails()?;
            self.explain("It checked nothing")?;
        } else if failures > SHOWN {
            self.print(&format!("    and {} more\n\n", failures - SHOWN))?;
        }
        let test = self.running.pop().ok_or_else(nonsense)?;
        self.open = false;
        if test.failures > 0 {
            self.counts.failed += 1;
            return Ok(());
        }
        self.counts.passed += 1;
        let of = if self.several { self.paint(MUTED, &format!("{} › ", shown(file))) } else { String::new() };
        let line = format!("  {} {of}{}\n", self.paint(GREEN, "✔"), test.name);
        if let Some(passes) = &mut self.passes {
            passes.push(line);
            self.listed += 1;
            if self.listed > LISTED {
                self.passes = None;
            }
        }
        Ok(())
    }

    /// The program got to the end of `file`.
    pub fn complete(&mut self, file: &Path) -> Result<()> {
        if !self.running.is_empty() {
            return Err(nonsense());
        }
        if self.tests == 0 {
            self.counts.empty += 1;
            self.about(file, "It has no tests")?;
        }
        self.tests = 0;
        Ok(())
    }

    /// The program ended when it should not have. `complete` says that this was after the end of `file`.
    pub fn stopped(&mut self, file: &Path, complete: bool, why: &str) -> Result<()> {
        while !self.running.is_empty() {
            self.fails()?;
            self.explain(&format!("The program ended here, {why}"))?;
            self.running.pop();
            self.open = false;
            self.counts.failed += 1;
        }
        self.tests = 0;
        self.counts.incomplete += 1;
        let what = if complete { "Its program failed after the last test" } else { "The rest of the file did not run" };
        self.about(file, &format!("{what}, {why}"))
    }

    /// `problem` is what the compiler says, which goes where it goes for other programs.
    pub fn not_compiled(&mut self, file: &Path, problem: &str) -> Result<()> {
        self.counts.not_compiled += 1;
        self.about(file, "It does not compile")?;
        self.out.flush()?;
        look::show(&format!("{problem}\n"));
        Ok(())
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// Takes back what a file added to the counts, since alone, all its tests pass.
    pub fn passes_alone(&mut self, file: &Path, before: Counts, after: Counts, passed: usize) -> Result<()> {
        self.counts.passed = self.counts.passed + passed + before.passed - after.passed;
        self.counts.failed -= after.failed - before.failed;
        self.counts.incomplete -= after.incomplete - before.incomplete;
        self.about(file, "It failed next to other files, but passes alone, so it counts as passed. Unless the computer had no memory left,\n    this is a mistake of `amy test`: please report it. `amy test --one-by-one` runs no files at the same time")
    }

    /// Ends the report. Returns the status of `amy test`.
    pub fn finish(mut self, took: Duration) -> Result<u8> {
        self.list_passes()?;
        let Counts { passed, failed, not_compiled, incomplete, empty } = self.counts;
        let mut line = format!("  {}", self.paint(GREEN, &format!("{passed} passed")));
        let files = |count: usize| if count == 1 { "file" } else { "files" };
        for (count, what) in [
            (failed, "failed".to_string()),
            (not_compiled, format!("{} not compiled", files(not_compiled))),
            (incomplete, format!("{} incomplete", files(incomplete))),
            (empty, format!("{} without tests", files(empty))),
        ] {
            if count > 0 {
                write!(line, "   {}", self.paint(RED, &format!("{count} {what}"))).expect("a text has room");
            }
        }
        let total = passed + failed;
        let took = if took.as_secs() > 0 { format!("{:.2} s", took.as_secs_f64()) } else { format!("{} ms", took.as_millis()) };
        write!(line, "   {total} total   {}", self.paint(MUTED, &took)).expect("a text has room");
        let space = if self.spaced { "" } else { "\n" };
        self.print(&format!("{space}{line}\n"))?;
        self.out.flush()?;
        Ok(match failed + not_compiled + incomplete + empty {
            _ if total + not_compiled + incomplete == 0 => 2,
            0 => 0,
            _ => 1,
        })
    }

    pub fn flush(&mut self) -> Result<()> {
        self.out.flush()
    }

    // ---- printing ----

    /// Notes that the running test fails, and names it unless that was just done. Returns whether to say why. If no test
    /// is running, whatever failed must not be lost.
    fn fails(&mut self) -> Result<bool> {
        let test = self.running.last_mut().ok_or_else(nonsense)?;
        test.failures += 1;
        if test.failures > SHOWN {
            return Ok(false);
        }
        if !self.open {
            let name = test.name.clone();
            self.list_passes()?;
            let line = format!("  {} {}\n", self.paint(RED, "✖"), self.paint(BOLD, &name));
            self.print(&line)?;
            self.open = true;
        }
        Ok(true)
    }

    /// Where a check is, and below it how it is written.
    fn check(&self, place: &str) -> String {
        let (place, code) = place.rsplit_once('\n').unwrap_or((place, ""));
        format!("    {}\n    {}\n\n", self.paint(MUTED, &harmless(place.as_bytes())), harmless(code.as_bytes()))
    }

    /// Says something about the running test as a whole.
    fn explain(&mut self, what: &str) -> Result<()> {
        let place = self.running.last().map_or(String::new(), |test| self.paint(MUTED, &test.place));
        self.print(&format!("    {place}\n    {what}\n\n"))
    }

    fn about(&mut self, file: &Path, what: &str) -> Result<()> {
        self.list_passes()?;
        self.open = false;
        let line = format!("  {} {}\n    {what}\n\n", self.paint(RED, "✖"), self.paint(BOLD, &shown(file)));
        self.print(&line)
    }

    fn list_passes(&mut self) -> Result<()> {
        let lines = self.passes.as_mut().map(std::mem::take).unwrap_or_default();
        if lines.is_empty() { Ok(()) } else { self.print(&lines.concat()) }
    }

    /// Prints whole lines.
    fn print(&mut self, lines: &str) -> Result<()> {
        if !self.at_start {
            self.out.write_all(b"\n")?;
        }
        (self.at_start, self.spaced) = (true, lines.ends_with("\n\n"));
        self.out.write_all(lines.as_bytes())
    }

    fn paint(&self, style: &str, text: &str) -> String {
        if self.color { format!("{style}{text}\x1b[0m") } else { text.into() }
    }

    /// A value, and how much of it is missing.
    fn value(&self, text: &Text, quoted: bool) -> String {
        let shown = if quoted { quote(&text.shown) } else { harmless(&text.shown) };
        let before = if text.from > 0 { "… " } else { "" };
        if text.shown.len() == text.length {
            return shown;
        }
        let after = if text.from + text.shown.len() < text.length { " …" } else { "" };
        let length = self.paint(MUTED, &format!("({} bytes)", text.length));
        format!("{before}{shown}{after} {length}")
    }
}

fn shown(path: &Path) -> String {
    harmless(path.as_os_str().as_encoded_bytes())
}

/// Text as it is, except for what would do something to a terminal or could not be seen.
fn harmless(text: &[u8]) -> String {
    let changes = |c: char| c != '\t' && c.is_control() || matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    escape(text, |valid, out| {
        for c in valid.chars() {
            if changes(c) { out.extend(c.escape_debug()) } else { out.push(c) }
        }
    })
}

/// Text in quotes, with everything escaped that cannot be seen.
fn quote(text: &[u8]) -> String {
    let inside = escape(text, |valid, out| {
        let quoted = format!("{valid:?}");
        out.push_str(&quoted[1..quoted.len() - 1]);
    });
    format!("\"{inside}\"")
}

/// Bytes that are no text become `\xff`. `valid` adds the others.
fn escape(text: &[u8], valid: impl Fn(&str, &mut String)) -> String {
    let mut out = String::new();
    for chunk in text.utf8_chunks() {
        valid(chunk.valid(), &mut out);
        for byte in chunk.invalid() {
            write!(out, "\\x{byte:02x}").expect("a text has room");
        }
    }
    out
}
