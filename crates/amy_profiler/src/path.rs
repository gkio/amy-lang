//! Which work decided when a program ended: from its end back to its beginning, always along what was waited for. What is not on
//! this way can be faster without the program being faster. The runtime notes who waited and who ended that, see `note` there.
use super::raw::Raw;
use amy_codegen::{PARKED as AFTER, PARKS};
use super::without::changed;
use std::collections::HashMap;

/// What a moment on the way was spent with, by the names in `help.rs`.
pub const PATH: [&str; 3] = ["path_work_ms", "path_outside_ms", "path_ready_ms"];
const WORK: usize = 0;
const OUTSIDE: usize = 1;
const READY: usize = 2;

/// The kinds of notes. The same numbers as in `runtime.c`.
const SEEN: u64 = 1;
const BEGAN: u64 = 2;
const OFFERED: u64 = 3;
const WAITED_FOR: u64 = 4;
const ENDED_WAIT: u64 = 5;
const PARKED: u64 = 6;
const MADE_READY: u64 = 7;
const JOINED: u64 = 8;
const OVER: u64 = 9;
const CAME_TO_END: u64 = 10;

/// Where the library for tasks says what happens: the file, the function, what it is, and which argument it is about.
const MOMENTS: [(&str, &str, u64, u8); 10] = [
    ("std/threads/pool.amy", "runTaken", BEGAN, 1), ("std/threads/pool.amy", "finishTask", OVER, 0), ("std/threads/pool.amy", "offer", OFFERED, 1),
    ("std/threads/pool.amy", "startApart", OFFERED, 0), ("std/threads/light.amy", "startLight", OFFERED, 0), ("std/threads/light.amy", "makeReady", MADE_READY, 0),
    ("std/threads/light.amy", "beginFlat", BEGAN, 1),
    ("std/threads/light.amy", "askForStack", OFFERED, 0), ("std/threads/light.amy", "runCall", BEGAN, 1), ("std/threads/light.amy", "handBack", MADE_READY, 0),
];
/// The same for functions that return once something is over.
const WAITS: [(&str, &str, u64, u8); 3] = [("std/threads/light.amy", "park", PARKED, 0), ("std/threads/pool.amy", "waitFor", JOINED, 1), ("std/threads/pool.amy", "waitForOthers", JOINED, 1)];
/// What happens in these comes from outside: a socket or the clock, or the end of the program.
const NEWS: [(&str, &str); 3] = [("std/threads/light.amy", "tell"), ("std/threads/light.amy", "tellTime"), ("std/threads/pool.amy", "stopPool")];
const DECLARED: &str = "\ndeclare i64 @amy_path_now()\ndeclare void @amy_path_note(i64, ptr, i64)\ndeclare void @amy_path_news(i64)\ndeclare void @amy_path_change(ptr, ptr)\n";

/// Puts calls of the runtime into the library for tasks. `file` says which file of the library the function with a number is in.
pub fn watched(ir: &str, file: impl Fn(usize) -> Option<String>) -> String {
    let ir = changed(ir, |name, head, body| {
        let (short, number) = name.trim_matches(['@', '"']).rsplit_once(':').unwrap_or_default();
        let is = |place: &str, function: &str| short == function && number.parse().ok().and_then(&file).is_some_and(|file| file == place);
        let before_return = |call: &str| body.replace("\n  ret ", &format!("\n{call}\n  ret "));
        let (begin, body) = if let Some((.., what, of)) = MOMENTS.iter().find(|(place, function, ..)| is(place, function)) {
            (format!("  call void @amy_path_note(i64 {what}, ptr %p{of}, i64 0)\n"), body.to_string())
        } else if let Some((.., what, of)) = WAITS.iter().find(|(place, function, ..)| is(place, function)) {
            ("  %path.begin = call i64 @amy_path_now()\n".into(), before_return(&format!("  call void @amy_path_note(i64 {what}, ptr %p{of}, i64 %path.begin)")))
        } else if NEWS.iter().any(|(place, function)| is(place, function)) {
            ("  call void @amy_path_news(i64 1)\n".into(), before_return("  call void @amy_path_news(i64 0)"))
        } else if is("std/threads/light.amy", "change") || is("std/threads/light.amy", "goOnAs") {
            ("  call void @amy_path_change(ptr %p0, ptr %p1)\n".into(), body.to_string())
        } else {
            return format!("{head}{}", parked(body));
        };
        format!("{head}{}", body.replacen("entry:\n", &format!("entry:\n{begin}"), 1))
    });
    ir + DECLARED
}

/// A task without a stack does not wait in a call of `park`, but between two lines of a function that this module says.
fn parked(body: &str) -> String {
    let mut whole = String::with_capacity(body.len());
    for line in body.split_inclusive('\n') {
        let name = line.trim_start().split(' ').next().unwrap_or_default();
        if line.contains(PARKS) {
            whole.push_str(&format!("  {name} = call i64 @amy_path_now()\n"));
            continue;
        }
        whole.push_str(line);
        if let Some((_, since)) = line.split_once(AFTER).filter(|(_, since)| since.starts_with(' ')) {
            whole.push_str(&format!("  call void @amy_path_note(i64 {}, ptr {name}, i64 {})\n", PARKED, since[1..].split([',', '\n']).next().unwrap_or_default()));
        }
    }
    whole
}

/// Of a thread or light task.
#[derive(Debug, Clone, Copy)]
pub struct Note {
    pub time: u64,
    pub before: u64,
    pub who: u64,
    /// What it is about. A task that is over has its group in `before`.
    pub key: u64,
    pub what: u64,
    /// Its place in `Raw::stacks`.
    pub stack: usize,
}

/// How long the way was at each stack, in nanoseconds.
#[derive(Default, Debug)]
pub struct Way {
    pub spent: HashMap<usize, [u64; PATH.len()]>,
    /// The time before the oldest note that is left. Nobody knows who worked then.
    pub unknown: u64,
}

impl Way {
    fn add(&mut self, stack: usize, kind: usize, time: u64) {
        self.spent.entry(stack).or_default()[kind] += time;
    }
}

/// `None` if nothing says how the program ended.
pub fn back(raw: &Raw) -> Option<Way> {
    let notes = &raw.notes;
    let last = notes.iter().rposition(|note| note.what == CAME_TO_END)?;
    // What each did that began or went on because of something else, where each was seen, and what ended or began something.
    let (mut arrivals, mut seen, mut causes) = (HashMap::<u64, Vec<usize>>::new(), HashMap::<u64, Vec<usize>>::new(), HashMap::<(u64, u64), Vec<usize>>::new());
    for (i, note) in notes[..last].iter().enumerate() {
        match note.what {
            SEEN => seen.entry(note.who).or_default().push(i),
            BEGAN | WAITED_FOR | PARKED | JOINED => arrivals.entry(note.who).or_default().push(i),
            OVER => [note.key, note.before].iter().for_each(|key| causes.entry((OVER, *key)).or_default().push(i)),
            _ => causes.entry((note.what, note.key)).or_default().push(i),
        }
    }
    let latest = |all: Option<&Vec<usize>>, before: usize| all.and_then(|all| all[..all.partition_point(|i| *i < before)].last().copied());
    let mut way = Way::default();
    let begin = if notes[0].time > raw.begin && raw.notes_lost { notes[0].time } else { raw.begin };
    way.unknown = begin - raw.begin;
    // `who` was at work until `until`, which is about the note `at`. Everything that led to it has a lower number.
    let (mut who, mut until, mut at) = (notes[last].who, raw.end?, last);
    let work = |way: &mut Way, who: u64, from: u64, until: u64, or: usize| {
        let Some(time) = until.checked_sub(from.max(begin)).filter(|time| *time > 0) else { return };
        let all = seen.get(&who).map_or(&[][..], Vec::as_slice);
        let place = |time: u64| all.partition_point(|i| notes[*i].time < time);
        let during = &all[place(from)..place(until).max(place(from))];
        for i in during {
            way.add(notes[*i].stack, WORK, time / during.len() as u64);
        }
        way.add(during.last().map_or(or, |i| notes[*i].stack), WORK, if during.is_empty() { time } else { time % during.len() as u64 });
    };
    let mut before = last;
    while let Some(i) = latest(arrivals.get(&who), before) {
        let note = notes[i];
        let cause = match note.what {
            BEGAN => latest(causes.get(&(OFFERED, note.key)), i),
            PARKED => latest(causes.get(&(MADE_READY, note.key)), i),
            JOINED => latest(causes.get(&(OVER, note.key)), i),
            _ => latest(causes.get(&(ENDED_WAIT, note.key)), i),
        };
        let cause = cause.filter(|cause| note.what == BEGAN || notes[*cause].time >= note.before);
        // It was over before anybody asked. If it had to wait inside, there is a note of that too.
        if note.what == JOINED && cause.is_none() {
            before = i;
            continue;
        }
        work(&mut way, who, note.time, until, notes[at].stack);
        // Something outside of the program, or the clock, ended the wait. This one goes on before that.
        let is_news = note.what == PARKED && cause.is_some_and(|cause| notes[cause].before != 0);
        let ended = cause.map_or(note.time, |cause| notes[cause].time.clamp(begin, note.time));
        let from = note.before.clamp(begin, ended);
        way.add(if note.what == BEGAN { cause.map_or(note.stack, |cause| notes[cause].stack) } else { note.stack }, READY, note.time.max(begin) - ended);
        (until, before, at) = match cause {
            Some(cause) if !is_news => {
                who = notes[cause].who;
                (ended, cause, cause)
            }
            // Whoever offered it did so before the oldest note.
            None if note.what == BEGAN => (note.time, 0, i),
            _ => {
                way.add(note.stack, OUTSIDE, ended - from);
                (from, i, i)
            }
        };
    }
    work(&mut way, who, begin, until, notes[at].stack);
    Some(way)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first thread starts a task and waits for it. That one waits for the clock and works. Another works all the time.
    #[test]
    fn goes_back_along_what_was_waited_for() {
        let note = |time, before, who, key, what, stack| Note { time, before, who, key, what, stack };
        // The light task is the one with the number 70.
        let notes = vec![
            note(10, 0, 1, 70, OFFERED, 0), note(15, 0, 70, 70, BEGAN, 1), note(50, 0, 3, 0, SEEN, 9), note(60, 1, 3, 70, MADE_READY, 9), note(62, 20, 70, 70, PARKED, 2),
            note(80, 0, 70, 0, SEEN, 3), note(90, 0, 3, 0, SEEN, 9), note(100, 7, 70, 70, OVER, 4), note(104, 12, 1, 7, JOINED, 5), note(110, 0, 1, 0, SEEN, 6), note(120, 0, 1, 0, CAME_TO_END, 7),
        ];
        let raw = Raw { begin: 5, end: Some(120), notes, ..Raw::default() };
        let way = back(&raw).unwrap();
        let mut spent: Vec<_> = way.spent.into_iter().filter(|(_, times)| *times != [0; 3]).collect();
        spent.sort_unstable();
        // Work before the first note counts where that was.
        assert_eq!(spent, [(0, [5, 0, 5]), (2, [5, 40, 2]), (3, [38, 0, 0]), (5, [0, 0, 4]), (6, [16, 0, 0])]);
        assert_eq!(spent.iter().map(|(_, times)| times.iter().sum::<u64>()).sum::<u64>(), 115);
    }
}
