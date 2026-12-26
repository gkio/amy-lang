//! `amy watch`: runs a program, and again whenever one of its files changes.
use amy_codegen::Mode;
use amy_common::look;
use amy_common::stack::on_big_stack;
use amy_driver::Input;
use amy_driver::cache::Programs;
use amy_driver::loader::{Loads, Stamp};
use amy_native::Translation;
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
    fn tcgetattr(file: i32, state: *mut State) -> i32;
    fn tcsetattr(file: i32, when: i32, state: *const State) -> i32;
}

/// More than a `termios` of any system.
type State = [u64; 16];

/// How the terminal is set, or `None` if the input is something else.
fn terminal() -> Option<State> {
    let mut state = State::default();
    // SAFETY: there is room for all that it writes.
    let known = unsafe { tcgetattr(0, &mut state) } == 0;
    if cfg!(target_os = "macos") {
        // PENDIN, which comes and goes by itself.
        state[3] &= !0x2000_0000;
    }
    known.then_some(state)
}

/// A program that draws its screen itself undoes that at its end, but not if it was killed.
fn restore(before: &Option<State>) {
    let Some(state) = before else { return };
    if terminal() == *before {
        return;
    }
    // SAFETY: this is what `tcgetattr` wrote.
    unsafe { tcsetattr(0, 0, state) };
    if std::io::stdout().is_terminal() {
        print!("\x1b[0m\x1b[?25h\x1b[?1049l");
        let _ = std::io::stdout().flush();
    }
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

pub fn watch(file: &str, mode: Mode, args: &[&str]) -> Result<Infallible, String> {
    handle_signals();
    let mut programs = Programs::new(mode)?;
    // Another version of Amy could not run what this one makes. If somebody installs one, `clang` goes on.
    let amy: Loads = std::env::current_exe().iter().map(|amy| (amy.clone(), Stamp::of(amy))).collect();
    // Many times faster than `clang`, which has to do it if a program has something that `amy_native` does not know.
    let mut own = !mode.checks() && !amy.is_empty();
    let before = terminal();
    let mut running: Option<Child> = None;
    while STOP.load(SeqCst) == 0 {
        let mut loads = Loads::new();
        own &= !changed(&amy);
        let mut translation = Translation::default();
        let compiled = if own {
            on_big_stack(|| amy_driver::compile_for_memory(Input::File(file), mode, &mut loads, |ir| translation.add(ir)))
        } else {
            compile(file, mode, &mut loads).map(Some)
        };
        // Perhaps the compiler read a file that someone was writing.
        if changed(&loads) {
            continue;
        }
        let program = match compiled {
            Ok(compiled) if own => match compiled.map(|compiled| amy_native::pack(translation, &compiled)) {
                Some(Ok(packed)) => programs.pass(&packed),
                _ => {
                    // Not to be tried again after each change, since most likely that stays so.
                    own = false;
                    continue;
                }
            },
            compiled => compiled.and_then(|compiled| programs.program(&compiled.expect("only `amy_native` can say no"))),
        };
        if program.is_err() {
            std::thread::sleep(SETTLED);
        }
        if changed(&loads) || STOP.load(SeqCst) != 0 {
            continue;
        }
        // Not before the next one is ready, so that the screen is not empty and a server not away in between.
        end(&mut running, &before);
        if std::io::stdout().is_terminal() {
            print!("\x1b[2J\x1b[3J\x1b[H");
            let _ = std::io::stdout().flush();
        }
        let started = program.and_then(|mut program| {
            let child = program.args(args).spawn();
            child.map_err(|e| look::error(&format!("cannot run {}: {e}", program.get_program().display())))
        });
        running = started.map_err(|report| look::show(&report)).ok();
        // Without either of them it still works, only slower.
        let _ = if own { Ok(()) } else { programs.prepare() };
        let events = Events::of(&loads).ok();
        while STOP.load(SeqCst) == 0 && !changed(&loads) {
            if let Some(child) = &mut running
                && let Ok(Some(status)) = child.try_wait()
            {
                running = None;
                restore(&before);
                look::progress(&format!("{status}, waiting for a change"));
            }
            events.as_ref().map_or_else(|| std::thread::sleep(PAUSE), |events| events.wait(PAUSE));
        }
    }
    end(&mut running, &before);
    programs.close();
    std::process::exit(128 + STOP.load(SeqCst))
}

fn end(running: &mut Option<Child>, before: &Option<State>) {
    if let Some(mut program) = running.take() {
        // Fails if it ended by itself, which is just as good.
        let _ = program.kill();
        let _ = program.wait();
        restore(before);
    }
}

/// Whether a file is different from what the compiler read.
fn changed(loads: &Loads) -> bool {
    loads.iter().any(|(path, stamp)| Stamp::of(path) != *stamp)
}
