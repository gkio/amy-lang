//! `amy watch`: runs a program, and again whenever one of its files changes.
use crate::build::{Loads, Mode, Stamp};
use crate::cache::Programs;
use crate::compile;
use crate::events::Events;
use std::convert::Infallible;
use std::io::{IsTerminal, Write};
use std::process::Child;
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
use std::time::Duration;

/// How often it looks at the files without being told of a change, since other computers do not tell of theirs. Also
/// how long it may take to notice that the program ended.
const PAUSE: Duration = Duration::from_millis(50);

/// How long a mistake has to be there before it is reported. Who writes a file empties it first.
const SETTLED: Duration = Duration::from_millis(20);

/// The signal that asks `amy watch` to end, or 0.
static STOP: AtomicI32 = AtomicI32::new(0);

unsafe extern "C" {
    fn signal(signal: i32, action: usize) -> usize;
}

extern "C" fn stop(signal: i32) {
    STOP.store(signal, SeqCst);
}

/// Has the signals for a closed terminal, Ctrl-C and `kill` stop the loop below instead of this process, which would
/// leave the program running. Those that are ignored stay so, which is what `nohup` relies on.
fn handle_signals() {
    const IGNORE: usize = 1;
    for number in [1, 2, 15] {
        // SAFETY: a signal handler may store a number.
        unsafe {
            if signal(number, stop as extern "C" fn(i32) as usize) == IGNORE {
                signal(number, IGNORE);
            }
        }
    }
}

pub fn watch(file: &str, sanitize: bool, args: &[&str]) -> Result<Infallible, String> {
    handle_signals();
    let mut programs = Programs::new(if sanitize { Mode::Sanitized } else { Mode::Quick })?;
    let mut running: Option<Child> = None;
    while STOP.load(SeqCst) == 0 {
        let mut loads = Loads::new();
        let ir = compile(file, sanitize, &mut loads);
        // Perhaps the compiler read a file that someone was writing.
        if changed(&loads) {
            continue;
        }
        let program = ir.and_then(|ir| programs.program(&ir));
        if program.is_err() {
            std::thread::sleep(SETTLED);
        }
        if changed(&loads) || STOP.load(SeqCst) != 0 {
            continue;
        }
        // Not before the next one is ready, so that the screen is not empty and a server not away in between.
        end(&mut running);
        if std::io::stdout().is_terminal() {
            print!("\x1b[2J\x1b[3J\x1b[H");
            let _ = std::io::stdout().flush();
        }
        let started = program.and_then(|mut program| {
            let child = program.args(args).spawn();
            child.map_err(|e| format!("error: cannot run {}: {e}\n", program.get_program().display()))
        });
        running = started.map_err(|report| eprint!("{report}")).ok();
        // Without either of them it still works, only slower.
        let _ = programs.prepare();
        let events = Events::of(&loads).ok();
        while STOP.load(SeqCst) == 0 && !changed(&loads) {
            if let Some(child) = &mut running
                && let Ok(Some(status)) = child.try_wait()
            {
                running = None;
                eprintln!("[{status}, waiting for a change]");
            }
            events.as_ref().map_or_else(|| std::thread::sleep(PAUSE), |events| events.wait(PAUSE));
        }
    }
    end(&mut running);
    programs.close();
    std::process::exit(128 + STOP.load(SeqCst))
}

fn end(running: &mut Option<Child>) {
    if let Some(mut program) = running.take() {
        // Fails if it ended by itself, which is just as good.
        let _ = program.kill();
        let _ = program.wait();
    }
}

/// Whether a file is different from what the compiler read.
fn changed(loads: &Loads) -> bool {
    loads.iter().any(|(path, stamp)| Stamp::of(path) != *stamp)
}
