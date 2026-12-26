//! Compiles and runs every program in `tests/cases`. A file states what it expects:
//! `//= text` is a line of standard output, `//! text` must appear in standard error (and makes
//! failure the expected result), and `//! 12: text` also pins the reported line. `//? one report`
//! means a single mistake must not surface twice. Programs that compile also run sanitized, which
//! fails on invalid memory accesses and leaks, and as a test file, for which Amy makes the machine code
//! itself. Those named `sanitize_*` have such a mistake on purpose and run only sanitized.
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Far above any healthy case, so a hang fails quickly and by name.
const TIME_LIMIT: Duration = Duration::from_secs(60);

fn run(path: &Path, flags: &[&str]) -> Result<Output, String> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_amy"));
    command.env("XDG_CACHE_HOME", env!("CARGO_TARGET_TMPDIR")).arg("run").args(flags).arg(path);
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > TIME_LIMIT {
            child.kill().unwrap();
            child.wait().unwrap();
            return Err(format!("still running after {TIME_LIMIT:?}"));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(child.wait_with_output().unwrap())
}

fn check(path: &Path) -> Result<(), String> {
    let name = path.file_name().unwrap().to_string_lossy();
    if !name.starts_with("sanitize_") {
        check_with(path, &[])?;
    }
    if !name.starts_with("sanitize_") && !name.starts_with("fail_") {
        check_as_test(path).map_err(|e| format!("as a test file: {e}"))?;
    }
    if name.starts_with("fail_") {
        return Ok(());
    }
    check_with(path, &["--sanitize"]).map_err(|e| format!("sanitized: {e}"))
}

/// Nothing in a case is a test, which is all that there is to report. Blank lines are not compared.
fn check_as_test(path: &Path) -> Result<(), String> {
    let source = std::fs::read_to_string(path).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_amy"));
    // Without clang, so that anything which Amy cannot translate itself shows up here.
    let output = command.env("AMY_CLANG", "/nonexistent").arg("test").arg(path).output().unwrap();
    let said = String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr);
    let expected = |tag| source.lines().filter_map(move |l| l.trim_start().strip_prefix(tag)).filter(|l| !l.is_empty());
    let fails = expected("//! ").next().is_some();
    let report = if fails { "    The rest of the file did not run, exit status: " } else { "    It has no tests" };
    let missing = [report].into_iter().chain(expected("//! ").map(|l| match l.split_once(": ") {
        Some((line, text)) if line.parse::<u32>().is_ok() => text,
        _ => l,
    })).find(|text| !said.contains(text));
    let name = format!("  ✖ {}", path.display());
    let is_report = |l: &&str| l.is_empty() || *l == name || l.starts_with(report) || l.starts_with("  0 passed   1 file ");
    let mut printed = said.lines().filter(|l| !is_report(l));
    let differs = expected("//= ").find(|wanted| printed.next() != Some(wanted));
    match (missing, differs, printed.next()) {
        (None, None, None) => Ok(()),
        // What comes after that is about the error.
        (None, None, Some(_)) if fails => Ok(()),
        problem => Err(format!("{problem:?} in:\n{said}")),
    }
}

fn check_with(path: &Path, flags: &[&str]) -> Result<(), String> {
    let source = std::fs::read_to_string(path).unwrap();
    let expected = |tag| source.lines().filter_map(move |l| l.trim_start().strip_prefix(tag));
    let output = run(path, flags)?;
    let (stdout, stderr) = (String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    let wanted: String = expected("//= ").map(|l| format!("{l}\n")).collect();
    if stdout != wanted {
        return Err(format!("stdout was:\n{stdout}expected:\n{wanted}stderr:\n{stderr}"));
    }
    let mut fails = false;
    for text in expected("//! ") {
        fails = true;
        let (line, text) = match text.split_once(": ") {
            Some((line, text)) if line.parse::<u32>().is_ok() => (Some(line), text),
            _ => (None, text),
        };
        // The place is in the line after the message, as in `  main.amy:3:14`.
        let line_after = |at: usize| stderr[at..].split_once('\n')?.1.split_once(".amy:")?.1.split(|c: char| !c.is_ascii_digit()).next();
        if !stderr.match_indices(text).any(|(at, _)| line.is_none() || line_after(at) == line) {
            return Err(format!("expected `{text}` in line {line:?} of stderr:\n{stderr}"));
        }
    }
    if output.status.success() == fails {
        return Err(format!("exit status was {}\n{stderr}", output.status));
    }
    let reports = stderr.lines().filter(|l| l.starts_with("error ")).count();
    if source.contains("//? one report") && reports != 1 {
        return Err(format!("{reports} errors for one mistake:\n{stderr}"));
    }
    Ok(())
}

#[test]
fn cases() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases");
    let mut paths: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_file()).collect();
    paths.sort();
    // `AMY_CASES=borrow cargo test` runs only the cases with that in their name.
    if let Ok(part) = std::env::var("AMY_CASES") {
        paths.retain(|p| p.file_name().unwrap().to_string_lossy().contains(&part));
    }
    let (next, failures) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    // Each case starts a clang, so leave half the cores free.
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2));
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Err(e) = check(path) {
                        failures.lock().unwrap().push(format!("{}:\n{e}", path.display()));
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{} of {} failed\n\n{}", failures.len(), paths.len(), failures.join("\n"));
}

/// The files of the skill that teaches coding agents Amy.
fn skill_files() -> Vec<PathBuf> {
    let skill = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.agents/skills/amy-lang");
    let references = std::fs::read_dir(skill.join("references")).unwrap().map(|e| e.unwrap().path());
    std::iter::once(skill.join("SKILL.md")).chain(references).collect()
}

/// Agents are told that what the skill does not name does not exist, so it has to name all that a program can import.
#[test]
fn skill_names_the_library() {
    let skill: String = skill_files().iter().map(|path| std::fs::read_to_string(path).unwrap()).collect();
    let words: HashSet<&str> = skill.split(|c: char| !c.is_alphanumeric() && c != '_').collect();
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std")).unwrap() {
        let path = entry.unwrap().path();
        // Nobody imports what tags become, and `html.md` describes the tags instead.
        if path.extension().is_none_or(|e| e != "amy") || path.ends_with("html.amy") {
            continue;
        }
        // Whether the line is in a struct that others can use, or in `extend`.
        let mut open = false;
        for line in std::fs::read_to_string(&path).unwrap().lines() {
            if line.starts_with(|c: char| c.is_ascii_lowercase()) {
                open = line.starts_with("export struct") || line.starts_with("extend");
            }
            // `export function name(`, `export struct Name {`, `export const NAME =`
            let exported = line.strip_prefix("export ").map(|rest| rest.strip_prefix("extern ").unwrap_or(rest)).and_then(|rest| rest.split(' ').nth(1));
            // `  mut name(...) {`
            let method = line.strip_prefix("  ").filter(|_| open && line.contains(" {")).map(|rest| {
                ["mut ", "own ", "static "].iter().find_map(|word| rest.strip_prefix(word)).unwrap_or(rest)
            });
            let Some(name) = exported.or(method.filter(|rest| rest.contains(['(', '<']))) else { continue };
            let name = name.split(['(', '<']).next().unwrap().trim_end_matches(':');
            let public = !name.is_empty() && name.chars().all(char::is_alphanumeric);
            // What Amy calls `string` is a struct with this name in the library.
            if public && !words.contains(if name == "String" { "string" } else { name }) {
                missing.push(format!("{}: {name}", path.display()));
            }
        }
    }
    assert!(missing.is_empty(), "`.agents/skills/amy-lang` does not name:\n{}", missing.join("\n"));
}

/// The code blocks in the documentation are programs too. A line marked `// error: text` has to be
/// rejected with that text, and nothing else may be. After "In `shop/cart.amy`:", the next one is in that file, so that
/// others can import it. What ends in `.tla.amy` is a model for `amy tla`.
#[test]
fn documentation() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("documentation");
    std::fs::create_dir_all(&folder).unwrap();
    // For the example of `embedText`.
    for name in ["page.html", "logo.png"] {
        std::fs::write(folder.join(name), "").unwrap();
    }
    let mut failures = Vec::new();
    let skill = skill_files().into_iter().map(|path| path.strip_prefix(&root).unwrap().to_string_lossy().into_owned());
    for document in ["README.md", "SPEC.md"].map(String::from).into_iter().chain(skill) {
        let text = std::fs::read_to_string(root.join(&document)).unwrap();
        let parts: Vec<_> = text.split("```ts\n").collect();
        for (i, pair) in parts.windows(2).enumerate() {
            let source = pair[1].split("```").next().unwrap();
            let name = pair[0].trim_end().strip_suffix(".amy`:").and_then(|before| before.rsplit('`').next());
            let file = folder.join(name.map_or(format!("{}-{i}.amy", document.replace('/', "-")), |name| format!("{name}.amy")));
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, source).unwrap();
            let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
            if name.is_some_and(|name| name.ends_with(".tla")) {
                amy.args(["tla", "export"]).arg(&file).arg(folder.join("specification"));
            } else {
                amy.arg("ir").arg(&file);
            }
            let output = amy.output().unwrap();
            let stderr = String::from_utf8_lossy(&output.stderr);
            let expected = source.lines().enumerate().find_map(|(at, line)| Some((at + 1, line.split_once("// error: ")?.1)));
            let right = match expected {
                None => output.status.success(),
                Some((line, text)) => stderr.lines().filter(|l| l.starts_with("error ")).count() == 1 && stderr.contains(text) && stderr.contains(&format!(".amy:{line}:")),
            };
            if !right {
                failures.push(format!("{document}, block {}:\n{source}\n{stderr}", i + 1));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
