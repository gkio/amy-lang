//! The same system on the other processor, for which this computer can make programs, and often run them.
use std::path::Path;
use std::process::{Command, Stdio};

pub struct Other {
    /// What `--target` calls it, and what clang does.
    pub name: &'static str,
    #[allow(dead_code)] // Only the tests with C ask for it.
    pub triple: &'static str,
    /// What runs its programs.
    emulator: &'static [&'static str],
}

impl Other {
    /// Rosetta runs them on a Mac. Linux needs `qemu-user` and the compiler of GNU for that processor. Without them, there is
    /// nothing to test.
    pub fn new() -> Option<Other> {
        let other = match (cfg!(target_os = "linux"), cfg!(target_arch = "aarch64")) {
            (false, true) => Other { name: "macos-x64", triple: "x86_64-apple-macosx", emulator: &[] },
            (true, false) => Other { name: "linux-arm64", triple: "aarch64-linux-gnu", emulator: &["qemu-aarch64", "-L", "/usr/aarch64-linux-gnu"] },
            _ => return None,
        };
        let works = |command: &[&str]| Command::new(command[0]).args(&command[1..]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|status| status.success());
        let ready = if other.emulator.is_empty() { works(&["arch", "-x86_64", "/usr/bin/true"]) } else { works(&["qemu-aarch64", "--version"]) && works(&["aarch64-linux-gnu-gcc", "--version"]) };
        if !ready {
            eprintln!("skipped: nothing here runs programs for {}", other.name);
        }
        ready.then_some(other)
    }

    /// Starts a program that was made for it.
    pub fn command(&self, program: &Path) -> Command {
        match self.emulator {
            [] => Command::new(program),
            [emulator, options @ ..] => {
                let mut command = Command::new(emulator);
                command.args(options).arg(program);
                command
            }
        }
    }
}
