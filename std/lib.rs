//! The standard library, which is written in Amy and built into the compiler.
use amy_common::target::{System, Target};

/// The standard library, part of the compiler: what is the same on all systems.
pub const MODULES: &[(&str, &str)] = &[
    ("core", include_str!("core.amy")),
    ("audio", include_str!("audio.amy")),
    ("audio/mixer", include_str!("audio/mixer.amy")),
    ("bench", include_str!("bench.amy")),
    ("bits", include_str!("bits.amy")),
    ("cleanup", include_str!("cleanup.amy")),
    ("cleanup/registry", include_str!("cleanup/registry.amy")),
    ("clock", include_str!("clock.amy")),
    ("fs", include_str!("fs.amy")),
    ("html", include_str!("html.amy")),
    ("http", include_str!("http.amy")),
    ("http/client", include_str!("http/client.amy")),
    ("http/silence", include_str!("http/silence.amy")),
    ("http/words", include_str!("http/words.amy")),
    ("json", include_str!("json.amy")),
    ("log", include_str!("log.amy")),
    ("math", include_str!("math.amy")),
    ("process", include_str!("process.amy")),
    ("programs", include_str!("programs.amy")),
    ("shared", include_str!("shared.amy")),
    ("system", include_str!("system.amy")),
    ("tasks", include_str!("tasks.amy")),
    ("terminal", include_str!("terminal.amy")),
    ("test", include_str!("test.amy")),
    ("channels", include_str!("channels.amy")),
    ("net", include_str!("net.amy")),
    ("net/names", include_str!("net/names.amy")),
    ("net/sockets", include_str!("net/sockets.amy")),
    ("net/tls", include_str!("net/tls.amy")),
    ("ui", include_str!("ui.amy")),
    ("ui/controls", include_str!("ui/controls.amy")),
    ("ui/css/apply", include_str!("ui/css/apply.amy")),
    ("ui/css/box", include_str!("ui/css/box.amy")),
    ("ui/css/color", include_str!("ui/css/color.amy")),
    ("ui/css/draw", include_str!("ui/css/draw.amy")),
    ("ui/css/engine", include_str!("ui/css/engine.amy")),
    ("ui/css/flow", include_str!("ui/css/flow.amy")),
    ("ui/css/grid", include_str!("ui/css/grid.amy")),
    ("ui/css/letters", include_str!("ui/css/letters.amy")),
    ("ui/css/motion", include_str!("ui/css/motion.amy")),
    ("ui/css/property", include_str!("ui/css/property.amy")),
    ("ui/css/scan", include_str!("ui/css/scan.amy")),
    ("ui/css/sheet", include_str!("ui/css/sheet.amy")),
    ("ui/css/style", include_str!("ui/css/style.amy")),
    ("ui/css/value", include_str!("ui/css/value.amy")),
    ("ui/edit", include_str!("ui/edit.amy")),
    ("ui/glide", include_str!("ui/glide.amy")),
    ("ui/motion", include_str!("ui/motion.amy")),
    ("ui/events", include_str!("ui/events.amy")),
    ("ui/image", include_str!("ui/image.amy")),
    ("ui/keys", include_str!("ui/keys.amy")),
    ("ui/leaving", include_str!("ui/leaving.amy")),
    ("ui/layout", include_str!("ui/layout.amy")),
    ("ui/paint", include_str!("ui/paint.amy")),
    ("ui/state", include_str!("ui/state.amy")),
    ("ui/text", include_str!("ui/text.amy")),
    ("ui/theme", include_str!("ui/theme.amy")),
    ("ui/tree", include_str!("ui/tree.amy")),
    ("threads", include_str!("threads.amy")),
    ("threads/light", include_str!("threads/light.amy")),
    ("threads/pool", include_str!("threads/pool.amy")),
];

const MACOS: &[(&str, &str)] = &[
    ("audio/system", include_str!("audio/system.macos.amy")),
    ("bench/system", include_str!("bench/system.macos.amy")),
    ("clock/system", include_str!("clock/system.macos.amy")),
    ("fs/system", include_str!("fs/system.macos.amy")),
    ("http/system", include_str!("http/system.macos.amy")),
    ("programs/system", include_str!("programs/system.macos.amy")),
    ("terminal/system", include_str!("terminal/system.macos.amy")),
    ("system/errors", include_str!("system/errors.macos.amy")),
    ("ui/fonts", include_str!("ui/fonts.macos.amy")),
    ("ui/gpu", include_str!("ui/gpu.macos.amy")),
    ("ui/objc", include_str!("ui/objc.macos.amy")),
    ("ui/pictures", include_str!("ui/pictures.macos.amy")),
    ("ui/system", include_str!("ui/system.macos.amy")),
    ("ui/tray", include_str!("ui/tray.macos.amy")),
    ("threads/poller", include_str!("threads/poller.macos.amy")),
    ("threads/system", include_str!("threads/system.macos.amy")),
];

const LINUX: &[(&str, &str)] = &[
    ("audio/system", include_str!("audio/system.linux.amy")),
    ("bench/system", include_str!("bench/system.linux.amy")),
    ("clock/system", include_str!("clock/system.linux.amy")),
    ("fs/system", include_str!("fs/system.linux.amy")),
    ("http/system", include_str!("http/system.linux.amy")),
    ("programs/system", include_str!("programs/system.linux.amy")),
    ("terminal/system", include_str!("terminal/system.linux.amy")),
    ("system/errors", include_str!("system/errors.linux.amy")),
    ("ui/fonts", include_str!("ui/fonts.linux.amy")),
    ("ui/gpu", include_str!("ui/gpu.linux.amy")),
    ("ui/pictures", include_str!("ui/pictures.linux.amy")),
    ("ui/system", include_str!("ui/system.linux.amy")),
    ("ui/tray", include_str!("ui/tray.linux.amy")),
    ("threads/poller", include_str!("threads/poller.linux.amy")),
    ("threads/system", include_str!("threads/system.linux.amy")),
];

/// These come first, so a module can also be another one as a whole there.
const WEB: &[(&str, &str)] = &[
    ("core", concat!(include_str!("core.amy"), include_str!("core/memory.web.amy"))),
    ("clock/system", include_str!("clock/system.web.amy")),
    ("ui/fonts", include_str!("ui/fonts.web.amy")),
    ("ui/gpu", include_str!("ui/gpu.web.amy")),
    ("ui/pictures", include_str!("ui/pictures.web.amy")),
    ("ui/system", include_str!("ui/system.web.amy")),
    ("ui/tray", include_str!("ui/tray.web.amy")),
    ("threads/light", include_str!("threads/light.web.amy")),
    ("threads/system", include_str!("threads/system.web.amy")),
];

/// What a page needs besides the program, and what runs it in Node instead.
pub const HOST: &str = include_str!("web/host.js");
/// The part of it for programs with a window.
pub const WINDOW: &str = include_str!("web/window.js");
/// For programs with tasks, behind `HOST` as well.
pub const THREADS: &str = include_str!("web/threads.js");
pub const NODE: &str = include_str!("web/node.mjs");
/// The page itself, with TITLE and BODY to fill in.
pub const PAGE: &str = include_str!("web/index.html");

/// Modules that programs for the web cannot have, and what a page lacks for them.
const NOT_ON_WEB: &[(&str, &str)] = &[
    ("audio", "nothing here plays sound in a page yet"),
    ("bench", "no page can count the cycles of the processor"),
    ("fs", "a page cannot open files"),
    ("http", "a page cannot wait for connections"),
    ("net", "a page cannot open connections of its own"),
    ("terminal", "a page has no terminal"),
];

/// The text of a module for a system, or why there is none.
pub fn module(name: &str, system: System) -> Result<&'static str, String> {
    if system == System::Web && let Some((_, why)) = NOT_ON_WEB.iter().find(|(missing, _)| *missing == name) {
        return Err(format!("programs for the web have no \"{name}\": {why}"));
    }
    let own = match system {
        System::Mac => MACOS,
        System::Linux => LINUX,
        System::Web => WEB,
    };
    own.iter().chain(MODULES).find(|(known, _)| *known == name).map(|(_, text)| *text).ok_or_else(|| format!("there is no standard module \"{name}\""))
}

/// What is in a file of the standard library, by the name that messages give it.
pub fn text(path: &str) -> &'static str {
    let name = path.strip_prefix("std/").and_then(|path| path.strip_suffix(".amy"));
    name.and_then(|name| module(name, Target::HERE.system).ok()).unwrap_or("")
}
