//! How messages look on standard error: a word that says what it is, the message, and details below, indented a little.
//! `std/core.amy` has the same colours and spaces, for what programs report themselves. Tests compare them.
use crate::excerpt::Excerpt;
use std::fmt::Write;
use std::io::IsTerminal;

/// The colours of the terminal's theme, which fit its background.
pub const CYAN: &str = "\x1b[36m";
pub const PURPLE: &str = "\x1b[35m";
pub const RED: &str = "\x1b[31m";
/// Themes have no gray that is sure to be seen. This one can be read on black and on white.
pub const MUTED: &str = "\x1b[38;5;243m";
pub const BOLD: &str = "\x1b[1m";
pub const RESET: &str = "\x1b[0m";
/// For the word `error`.
pub const FAILED: &str = "\x1b[1;31m";

/// In front of what belongs to a message.
pub const INDENT: &str = "  ";
/// As wide as the word in front of a message, for its further lines.
const COLUMN: &str = "      ";

/// How many cells there can be in front of a line of source: `INDENT`, a number, and a line between them.
pub const MARGIN: usize = 10;

/// How wide a report is if nobody says how wide the screen is.
const WIDE: usize = 120;

/// The report of a mistake: a short reason, and on the lines after the first what else there is to say.
pub fn error(message: &str) -> String {
    let mut lines = message.trim_end().split('\n');
    let mut report = format!("{FAILED}error{RESET} {BOLD}{}{RESET}\n", escape(lines.next().unwrap_or("")));
    for line in lines {
        writeln!(report, "{COLUMN}{}", escape(line)).unwrap();
    }
    report
}

/// A line of a file, with marks below a part of it.
pub fn code(row: usize, excerpt: &Excerpt) -> String {
    let Excerpt { text, start, count } = excerpt;
    let gutter = row.to_string().len();
    let (space, marks) = (" ".repeat(*start), "^".repeat(*count));
    format!("{INDENT}{MUTED}{row} │{RESET} {text}\n{INDENT}{MUTED}{:gutter$} │{RESET} {space}{RED}{marks}{RESET}\n", "")
}

/// Writes reports to standard error.
pub fn show(report: &str) {
    eprint!("{}", if colorful() { report.to_string() } else { plain(report) });
}

/// Writes what the compiler is doing.
pub fn progress(text: &str) {
    show(&format!("{PURPLE}watch{RESET} {text}\n"));
}

/// Text from elsewhere, in which nothing can give the terminal orders or change the order of what is on the line.
pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => escape_char(c, &mut escaped),
            _ if c.is_control() && c != '\t' => escape_char(c, &mut escaped),
            _ => escaped.push(c),
        }
    }
    escaped
}

/// Writes a character as Amy code can.
pub fn escape_char(c: char, to: &mut String) {
    write!(to, "\\u{{{:x}}}", c as u32).unwrap();
}

/// The text without colours. Only `RESET` and its like can be in there, as `escape` leaves no others.
pub fn plain(text: &str) -> String {
    let mut parts = text.split("\x1b[");
    let first = parts.next().unwrap_or("").to_string();
    parts.fold(first, |all, part| all + part.split_once('m').map_or("", |(_, rest)| rest))
}

/// Whether standard error goes to a terminal that shows colours and to someone who wants them.
fn colorful() -> bool {
    let set = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    std::io::stderr().is_terminal() && set("NO_COLOR").is_none() && set("TERM").is_some_and(|term| term != "dumb")
}

/// How many cells fit on a line of standard error.
pub fn columns() -> usize {
    unsafe extern "C" {
        fn ioctl(file: i32, request: std::ffi::c_ulong, ...) -> i32;
    }
    const WINDOW_SIZE: std::ffi::c_ulong = if cfg!(target_os = "macos") { 0x4008_7468 } else { 0x5413 };
    // Rows, columns, and both in pixels.
    let mut size = [0_u16; 4];
    // SAFETY: this request writes four numbers of this type, and only if the file is a terminal.
    let known = unsafe { ioctl(2, WINDOW_SIZE, size.as_mut_ptr()) } == 0;
    if known && size[1] > 0 { size[1].into() } else { WIDE }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a program prints about itself looks like what the compiler prints about it.
    #[test]
    fn programs_have_the_same_look() {
        let core = include_str!("../std/core.amy");
        for (name, value) in [("CYAN", CYAN), ("MUTED", MUTED), ("RED", RED), ("BOLD", BOLD), ("RESET", RESET), ("FAILED", FAILED), ("INDENT", INDENT)] {
            let line = format!("const {name} = \"{}\";", value.replace('\x1b', "\\u{1b}"));
            assert!(core.contains(&line), "std/core.amy needs `{line}`");
        }
        let log = include_str!("../std/log.amy");
        assert!(log.contains(&PURPLE.replace('\x1b', "\\u{1b}")));
    }

    #[test]
    fn nothing_forges_a_message() {
        let report = error("a\x1b[2Jb\u{9b}c\rd\u{202e}e\nsecond ERROR\tline");
        assert_eq!(plain(&report), "error a\\u{1b}[2Jb\\u{9b}c\\u{d}d\\u{202e}e\n      second ERROR\tline\n");
        assert_eq!(report.matches('\x1b').count(), 4);
    }
}
