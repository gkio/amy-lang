//! What a program is made for: a system and a processor.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum System {
    Mac,
    /// With the C library of GNU.
    Linux,
    /// WebAssembly with addresses of 32 bits, in a browser or in Node. Amy still gives each address 8 bytes of memory, so that
    /// everything is where it is on the other systems.
    Web,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub system: System,
    /// ARM with 64 bits, or else x86-64, if it is not for the web.
    pub arm: bool,
    /// Any x86-64, also one that has nothing newer than SSE2. `--cpu` says otherwise.
    pub basic: bool,
}

const NAMES: [(&str, Target, &str); 5] = [
    ("macos-arm64", Target { system: System::Mac, arm: true, basic: false }, "arm64-apple-macosx"),
    ("macos-x64", Target { system: System::Mac, arm: false, basic: true }, "x86_64-apple-macosx"),
    ("linux-arm64", Target { system: System::Linux, arm: true, basic: false }, "aarch64-linux-gnu"),
    ("linux-x64", Target { system: System::Linux, arm: false, basic: true }, "x86_64-linux-gnu"),
    ("web", Target::WEB, "wasm32-unknown-unknown"),
];

impl Default for Target {
    fn default() -> Target {
        Target::HERE
    }
}

impl Target {
    /// The computer that this compiler was built for.
    pub const HERE: Target = Target { system: if cfg!(target_os = "linux") { System::Linux } else { System::Mac }, arm: cfg!(target_arch = "aarch64"), basic: cfg!(not(target_arch = "aarch64")) };
    pub const WEB: Target = Target { system: System::Web, arm: false, basic: false };

    /// The one that `--target` names, or a message with all of them.
    pub fn named(name: &str) -> Result<Target, String> {
        let known = || NAMES.map(|(name, ..)| name).join(", ");
        NAMES.iter().find(|(known, ..)| *known == name).map(|(_, target, _)| *target).ok_or_else(|| format!("`{name}` is no target; there are {}", known()))
    }

    /// What clang and zig call it.
    pub fn triple(self) -> &'static str {
        NAMES.iter().find(|(_, target, _)| (target.system, target.arm) == (self.system, self.arm)).expect("all have a name").2
    }

    pub fn mac(self) -> bool {
        self.system == System::Mac
    }

    pub fn linux(self) -> bool {
        self.system == System::Linux
    }

    pub fn web(self) -> bool {
        self.system == System::Web
    }
}
