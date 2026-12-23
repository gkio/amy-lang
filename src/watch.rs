//! `amy watch`: runs a program, and again whenever one of its files changes.
use crate::build::{Loads, Stamp};
use crate::{cache, compile};
use std::convert::Infallible;
use std::io::{IsTerminal, Write};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
use std::time::Duration;

// ponytail: looks at every file this often, which finds files that are replaced, missing or on another computer
// without a case for each. Few files take 0.2 % of a core, a thousand 6 %; `kqueue` and `inotify` if programs get that big.
const PAUSE: Duration = Duration::from_millis(50);

/// The process id of the running program, or 0.
static PROGRAM: AtomicI32 = AtomicI32::new(0);

unsafe extern "C" {
    fn signal(signal: i32, action: extern "C" fn(i32)) -> usize;
    fn kill(process: i32, signal: i32) -> i32;
    fn _exit(status: i32) -> !;
}
const SIGTERM: i32 = 15;

/// Ctrl-C reaches the program too, but this signal only the one it is sent to.
extern "C" fn stop(signal: i32) {
    // SAFETY: a signal handler may call both functions.
    unsafe {
        let program = PROGRAM.load(SeqCst);
        if program != 0 {
            kill(program, signal);
        }
        _exit(128 + signal)
    }
}

pub fn watch(file: &str, sanitize: bool, args: &[&str]) -> Result<Infallible, String> {
    // SAFETY: `stop` does only what a signal handler may do.
    unsafe { signal(SIGTERM, stop) };
    loop {
        if std::io::stdout().is_terminal() {
            print!("\x1b[2J\x1b[3J\x1b[H");
            let _ = std::io::stdout().flush();
        }
        let mut loads = Loads::new();
        let started = compile(file, sanitize, &mut loads).and_then(|ir| start(&ir, sanitize, args));
        let mut program = started.map_err(|report| eprint!("{report}")).ok();
        while !changed(&loads) {
            if let Some(child) = &mut program
                && let Ok(Some(status)) = child.try_wait()
            {
                PROGRAM.store(0, SeqCst);
                program = None;
                eprintln!("[{status}, waiting for a change]");
            }
            std::thread::sleep(PAUSE);
        }
        if let Some(mut child) = program {
            let _ = child.kill();
            PROGRAM.store(0, SeqCst);
            let _ = child.wait();
        }
    }
}

fn start(ir: &str, sanitize: bool, args: &[&str]) -> Result<Child, String> {
    let program = cache::program(ir, sanitize)?;
    let child = Command::new(&program).args(args).spawn();
    let child = child.map_err(|e| format!("error: cannot run {}: {e}\n", program.display()))?;
    PROGRAM.store(child.id() as i32, SeqCst);
    Ok(child)
}

/// Whether a file is different from what the compiler read. Waits until whoever changes them is done.
fn changed(loads: &Loads) -> bool {
    let now = || loads.iter().map(|(path, _)| Stamp::of(path)).collect::<Vec<_>>();
    let mut last = now();
    if last.iter().eq(loads.iter().map(|(_, stamp)| stamp)) {
        return false;
    }
    loop {
        std::thread::sleep(PAUSE);
        let next = now();
        if next == last {
            return true;
        }
        last = next;
    }
}
