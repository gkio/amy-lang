//! Looks at a program from outside, for what it cannot see of itself, such as what the processor counts. The program waits
//! before its first statement until this is ready, see `held` in `runtime.c`. What the systems offer for it is in
//! `xctrace.rs` and `perf.rs`.
use super::collect::Collect;
use super::raw::Stack;
use std::collections::BTreeMap;
use std::path::Path;

/// What was measured, by the names in `help.rs`. What is not in here was not measured.
#[derive(Default, Debug)]
pub struct Seen {
    pub totals: BTreeMap<&'static str, f64>,
    /// Where it was, as far as places were looked at.
    pub stacks: Vec<Stack>,
}

#[cfg(target_os = "linux")]
use super::perf as system;
#[cfg(target_os = "macos")]
use super::xctrace as system;

/// Why this computer cannot do it, as far as that is known before trying.
pub fn missing(collect: Collect) -> Option<String> {
    system::missing(collect)
}

pub struct Watcher(system::Watcher);

impl Watcher {
    /// Comes back once it watches the process. `files` is the beginning of the names of files that it needs meanwhile.
    pub fn begin(collect: Collect, process: u32, files: &Path) -> Result<Watcher, String> {
        system::Watcher::begin(collect, process, files).map(Watcher)
    }

    /// What there was to see, once the process has ended.
    pub fn end(self) -> Result<Seen, String> {
        self.0.end()
    }
}
