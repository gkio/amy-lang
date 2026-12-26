//! Asks about all programs in `crates/amy_cli/tests/cases`, whole and unfinished.
use super::analysis::{Desk, Job, Task};
use super::text::Text;
use super::uri;
use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Calls `f` for each, on several threads.
fn for_all_cases(f: impl Fn(&str, &str) + Sync) {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../amy_cli/tests/cases");
    let mut paths: Vec<_> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_file()).collect();
    paths.sort();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2)) {
            std::thread::Builder::new().stack_size(amy_common::stack::STACK).spawn_scoped(s, || {
                while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
                    f(path.to_str().unwrap(), &std::fs::read_to_string(path).unwrap());
                }
            }).expect("cannot start compiler thread");
        }
    });
}

fn job(path: &str, text: &str, task: Task) -> Job {
    let uri = uri::uri(path.as_ref());
    Job { root: uri.clone(), open: vec![(uri, text.into())], disk: Some(0), task }
}

fn run_case(path: &str, text: &str, task: Task) -> Value {
    job(path, text, task).run()
}

/// Numbers below others that are different for each program and the same every time.
fn random(seed: usize) -> impl FnMut(usize) -> usize {
    let mut state = seed as u64;
    move |below| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) as usize % below
    }
}

/// A version of a program that is cut off or lacks something, as while it is written, and a place in it.
fn unfinished(text: &str, kind: usize, below: &mut impl FnMut(usize) -> usize) -> (String, usize) {
    let at = text.floor_char_boundary(below(text.len() + 1));
    let (before, after) = text.split_at(at);
    let text = match kind {
        0 => before.to_string(),
        1 => format!("{before}.{after}"),
        // Without the next bracket.
        2 => format!("{before}{}", after.replacen(['(', ')', '[', ']', '{', '}'], "", 1)),
        _ => text.to_string(),
    };
    (text, at + (kind == 1) as usize)
}

/// `crates/amy_cli/tests/cases.rs` explains the comments that say what is wrong.
#[test]
fn all_cases_have_the_same_mistakes_as_on_the_command_line() {
    for_all_cases(|path, text| {
        let name = path.rsplit('/').next().unwrap();
        let problems = &run_case(path, text, Task::Check)["problems"];
        let problems: Vec<_> = problems.as_array().unwrap().iter().flat_map(|of| of[1].as_array().unwrap()).collect();
        if !name.starts_with("fail_") {
            return assert!(problems.is_empty(), "{name}: {problems:?}");
        }
        for expected in text.lines().filter_map(|line| line.trim_start().strip_prefix("//! ")) {
            let (line, message) = expected.split_once(": ").and_then(|(line, message)| Some((line.parse::<u64>().ok()?, message))).unzip();
            let message = message.unwrap_or(expected);
            let fits = |problem: &Value| {
                let related = problem["relatedInformation"].as_array().into_iter().flatten();
                let mut all = std::iter::once((&problem["range"], &problem["message"])).chain(related.map(|r| (&r["location"]["range"], &r["message"])));
                all.any(|(range, text)| text.as_str().unwrap().contains(message) && line.is_none_or(|line| range["start"]["line"] == line - 1))
            };
            assert!(problems.iter().any(|problem| fits(problem)), "{name}: {expected}\n{problems:#?}");
        }
    });
}

/// Wherever a definition is found in the same file, it selects the word that the question was about. Only `this` has
/// none of its own and leads to its method.
#[test]
fn definitions_are_the_same_word() {
    let found = AtomicUsize::new(0);
    for_all_cases(|path, text| {
        if path.contains("/fail_") {
            return;
        }
        let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let words = text.char_indices().filter(|(i, c)| is_word(*c) && !text[..*i].ends_with(is_word)).map(|(i, _)| i);
        for start in words.step_by(17) {
            let word = text[start..].split(|c| !is_word(c)).next().unwrap();
            let answer = &run_case(path, text, Task::Definition(start))[0];
            if word != "this" && answer["uri"] == uri::uri(path.as_ref()) {
                let (line, character) = (&answer["range"]["start"]["line"], &answer["range"]["start"]["character"]);
                // All lines with a name are ASCII up to it.
                let line = text.lines().nth(line.as_u64().unwrap() as usize).unwrap();
                let length = answer["range"]["end"]["character"].as_u64().unwrap() as usize;
                let selected = &line[character.as_u64().unwrap() as usize..length];
                assert_eq!(selected, word, "{path}: {line}");
                found.fetch_add(1, Ordering::Relaxed);
            }
        }
    });
    assert!(found.into_inner() > 100);
}

/// Asks about places in programs that are cut off or lack something, as while they are written.
#[test]
fn no_question_about_an_unfinished_program_fails() {
    // `AMY_QUESTIONS=100 cargo test unfinished` asks more.
    let questions = std::env::var("AMY_QUESTIONS").map_or(1, |n| n.parse().unwrap());
    for_all_cases(|path, text| {
        let mut below = random(text.len());
        for i in 0..questions {
            let (text, at) = unfinished(text, (i + text.len()) % 4, &mut below);
            for task in [Task::Hover(at), Task::Completion(at)] {
                let failed = std::panic::catch_unwind(|| run_case(path, &text, task)).is_err();
                assert!(!failed, "{task:?} in {path}:\n{text}");
            }
        }
    });
}

/// A process that keeps what it knows gives the same answers as one that starts from nothing, whatever it did before.
#[test]
fn a_desk_answers_as_if_it_had_no_memory() {
    let questions = std::env::var("AMY_QUESTIONS").map_or(1, |n| n.parse().unwrap());
    let (tried, quick) = (AtomicUsize::new(0), AtomicUsize::new(0));
    for_all_cases(|path, text| {
        // Creates types without end, so each answer takes seconds, and this asks for hundreds.
        if path.ends_with("/fail_generic_fan.amy") {
            return;
        }
        let mut desk = Desk::new();
        let mut below = random(text.len());
        for i in 0..4 * questions {
            let (text, at) = unfinished(text, 3 - i % 4, &mut below);
            for task in [Task::Check, Task::Hover(at), Task::Definition(at), Task::Completion(at)] {
                let job = job(path, &text, task);
                let found = desk.try_answer(&job);
                tried.fetch_add(1, Ordering::Relaxed);
                let Some(mut found) = found else { continue };
                quick.fetch_add(1, Ordering::Relaxed);
                let mut expected = job.run();
                if let Task::Check = task {
                    // It can know of more files that the program reads, which is on the safe side. That it reads its own
                    // file needs no saying.
                    let read = [&mut found, &mut expected].map(|answer| {
                        answer["problems"].as_array_mut().unwrap().sort_by_key(|of| of[0].to_string());
                        answer["read"].take()
                    });
                    let [more, read] = read.each_ref().map(|read| read.as_array().unwrap());
                    assert!(read.iter().all(|file| *file == job.root || more.contains(file)), "{path}: {more:?}");
                }
                assert_eq!(found, expected, "{task:?} in {path}:\n{text}");
            }
            // The list of names has the same answers, wherever the question is about.
            let Some(names) = desk.names(&job(path, &text, Task::Check)) else { continue };
            for _ in 0..3 {
                let at = text.floor_char_boundary(below(text.len() + 1));
                for task in [Task::Hover(at), Task::Definition(at)] {
                    assert_eq!(names.answer(task, &Text::new(text.as_str())), Some(job(path, &text, task).run()), "{task:?} in {path}:\n{text}");
                }
            }
        }
    });
    // Otherwise this would prove nothing.
    let (tried, quick) = (tried.into_inner(), quick.into_inner());
    assert!(quick * 10 > tried * 9, "{quick} of {tried}");
}

/// Another process would have to read the imports again, however large they are.
#[test]
fn a_desk_stays_for_large_imports() {
    let address = |name: &str| uri::uri(&std::env::temp_dir().canonicalize().unwrap().join(name));
    let lib = format!("export const limit = 3\n//{}\n", "-".repeat(3 << 20));
    amy_common::stack::on_big_stack(|| {
        let mut desk = Desk::new();
        for text in ["import { limit } from \"./lib\"\n", "import { limit } from \"./lib\"\nprint(limit)\n"] {
            let open = vec![(address("main.amy"), text.into()), (address("lib.amy"), lib.as_str().into())];
            let job = Job { root: address("main.amy"), open, disk: Some(0), task: Task::Check };
            assert!(desk.try_answer(&job).is_some() && !desk.is_full());
        }
    });
}

/// A test says where it is, and only the text that is being edited has that place.
#[test]
fn a_desk_knows_files_with_tests() {
    let text = "import { test } from \"test\"\n\ntest(\"adds\", t => {\n  const sum = 1 + 1\n  t.is(sum, 2)\n  t.ok(sum > 1)\n})\n";
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../amy_cli/tests/cases/sums.test.amy");
    amy_common::stack::on_big_stack(|| {
        let mut desk = Desk::new();
        for text in [text.to_string(), format!("{text}{text}"), text.replace("sum > 1", "summ")] {
            let at = text.rfind("sum").unwrap();
            for task in [Task::Check, Task::Hover(at), Task::Definition(at), Task::Completion(at)] {
                let job = job(path, &text, task);
                let [found, expected] = [desk.try_answer(&job).unwrap(), job.run()].map(|mut answer| {
                    // It knows of all files that it read before.
                    if let Task::Check = task { answer["problems"].take() } else { answer }
                });
                assert_eq!(found, expected, "{task:?} in:\n{text}");
            }
        }
    });
}

/// The files that an open file imports change as well. The desk checks each version without starting from nothing, and
/// nothing that it found out about an older one counts for the next.
#[test]
fn a_desk_keeps_nothing_of_older_imports() {
    let main = "import { add, limit } from \"./lib\"\nlet xs = [1]\nadd(xs, limit)\nprint(xs.length)\n";
    // `more` changes its first parameter without saying so, which only turns out on the way.
    let lib = "function more(xs: i64[], n: i64) { xs.push(n) }\nexport function add(mut xs: i64[], n: i64) { more(xs, n) }\nexport const limit = 3\n";
    let harmless = "function more(xs: i64[], n: i64) { print(n + 1) }\nexport function add(xs: i64[], n: i64) { more(xs, n) }\nexport const limit = 3\n";
    let steps = [
        (main.to_string(), lib.to_string(), 0),
        (main.replace("limit)", "\"3\")"), lib.to_string(), 1),
        (main.to_string(), harmless.to_string(), 0),
        (main.to_string(), lib.replace("limit = 3", "limit = \"3\""), 1),
        (main.to_string(), lib.replace("add(mut xs: i64[], n: i64) {", "add(mut xs: i64[]) { const n = 1;"), 1),
        (main.to_string(), lib.to_string(), 0),
    ];
    let address = |name: &str| uri::uri(&std::env::temp_dir().canonicalize().unwrap().join(name));
    amy_common::stack::on_big_stack(|| {
        let mut desk = Desk::new();
        for (i, (main, lib, mistakes)) in steps.into_iter().enumerate() {
            let open = vec![(address("main.amy"), main.as_str().into()), (address("lib.amy"), lib.as_str().into())];
            let job = Job { root: address("main.amy"), open, disk: Some(0), task: Task::Check };
            let found = desk.try_answer(&job).unwrap_or_else(|| panic!("step {i} was done from nothing"));
            assert_eq!(found["problems"], job.run()["problems"], "step {i}");
            let count: usize = found["problems"].as_array().unwrap().iter().map(|of| of[1].as_array().unwrap().len()).sum();
            assert_eq!(count, mistakes, "step {i}: {found:#}");
        }
    });
}
