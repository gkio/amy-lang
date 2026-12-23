//! See terminal.amy. run.py has set the terminal up already, since that needs a crate or C here.
use std::io::{Read, Write};
use std::time::Instant;

fn draw(step: usize, frame: &mut Vec<u8>) {
    frame.clear();
    for row in 0..50 {
        write!(frame, "\x1b[{};1H", row + 1).unwrap();
        for column in 0..160 {
            if column % 4 == 0 {
                write!(frame, "\x1b[48;5;{}m", 16 + (column + row * 3 + step) % 200).unwrap();
            }
            frame.push(b" .:-=+*#%@"[(column * 7 + row + step) % 10]);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // Not `stdout()`, which looks for the end of a line in all that it writes.
    let mut out = std::fs::File::from(std::os::fd::AsFd::as_fd(&std::io::stdout()).try_clone_to_owned().unwrap());
    if args[1] == "keys" {
        let mut key = [0];
        while std::io::stdin().read(&mut key).unwrap() == 1 && key[0] != 3 {
            out.write_all(&key).unwrap();
        }
        return;
    }
    let (mut frame, mut formatting, mut writing, mut bytes) = (Vec::new(), String::new(), String::new(), 0);
    for i in 0..args[2].parse().unwrap() {
        let start = Instant::now();
        draw(i, &mut frame);
        let between = Instant::now();
        out.write_all(&frame).unwrap();
        let end = Instant::now();
        bytes += frame.len();
        formatting += &format!(" {}", (between - start).as_nanos());
        writing += &format!(" {}", (end - between).as_nanos());
    }
    eprintln!("terminal.format {bytes}{formatting}\nterminal.write {bytes}{writing}");
}
