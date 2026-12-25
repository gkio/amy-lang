//! What a program is made for: a system and a processor.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// Linux with the C library of GNU, or else macOS.
    pub linux: bool,
    /// ARM with 64 bits, or else x86-64.
    pub arm: bool,
}

const NAMES: [(&str, Target, &str); 4] = [
    ("macos-arm64", Target { linux: false, arm: true }, "arm64-apple-macosx"),
    ("macos-x64", Target { linux: false, arm: false }, "x86_64-apple-macosx"),
    ("linux-arm64", Target { linux: true, arm: true }, "aarch64-linux-gnu"),
    ("linux-x64", Target { linux: true, arm: false }, "x86_64-linux-gnu"),
];

impl Default for Target {
    fn default() -> Target {
        Target::HERE
    }
}

impl Target {
    /// The computer that this compiler was built for.
    pub const HERE: Target = Target { linux: cfg!(target_os = "linux"), arm: cfg!(target_arch = "aarch64") };

    /// The one that `--target` names, or a message with all of them.
    pub fn named(name: &str) -> Result<Target, String> {
        let known = || NAMES.map(|(name, ..)| name).join(", ");
        NAMES.iter().find(|(known, ..)| *known == name).map(|(_, target, _)| *target).ok_or_else(|| format!("`{name}` is no target; there are {}", known()))
    }

    /// What clang and zig call it.
    pub fn triple(self) -> &'static str {
        NAMES.iter().find(|(_, target, _)| *target == self).expect("all have a name").2
    }

    pub fn mac(self) -> bool {
        !self.linux
    }
}
