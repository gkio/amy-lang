//! The standard library, which is written in Amy and built into the compiler.

/// The standard library, part of the compiler.
pub const MODULES: &[(&str, &str)] = &[
    ("core", include_str!("core.amy")),
    ("audio", include_str!("audio.amy")),
    ("audio/mixer", include_str!("audio/mixer.amy")),
    #[cfg(target_os = "linux")]
    ("audio/system", include_str!("audio/system.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("audio/system", include_str!("audio/system.macos.amy")),
    ("bench", include_str!("bench.amy")),
    #[cfg(target_os = "linux")]
    ("bench/system", include_str!("bench/system.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("bench/system", include_str!("bench/system.macos.amy")),
    ("bits", include_str!("bits.amy")),
    ("cleanup", include_str!("cleanup.amy")),
    ("cleanup/registry", include_str!("cleanup/registry.amy")),
    ("clock", include_str!("clock.amy")),
    #[cfg(target_os = "linux")]
    ("clock/system", include_str!("clock/system.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("clock/system", include_str!("clock/system.macos.amy")),
    ("fs", include_str!("fs.amy")),
    #[cfg(target_os = "linux")]
    ("fs/system", include_str!("fs/system.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("fs/system", include_str!("fs/system.macos.amy")),
    ("http", include_str!("http.amy")),
    #[cfg(target_os = "linux")]
    ("http/system", include_str!("http/system.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("http/system", include_str!("http/system.macos.amy")),
    ("json", include_str!("json.amy")),
    ("log", include_str!("log.amy")),
    ("math", include_str!("math.amy")),
    ("process", include_str!("process.amy")),
    ("shared", include_str!("shared.amy")),
    ("system", include_str!("system.amy")),
    ("tasks", include_str!("tasks.amy")),
    ("terminal", include_str!("terminal.amy")),
    #[cfg(target_os = "linux")]
    ("terminal/system", include_str!("terminal/system.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("terminal/system", include_str!("terminal/system.macos.amy")),
    #[cfg(target_os = "linux")]
    ("system/errors", include_str!("system/errors.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("system/errors", include_str!("system/errors.macos.amy")),
    ("test", include_str!("test.amy")),
    ("channels", include_str!("channels.amy")),
    ("net", include_str!("net.amy")),
    ("net/sockets", include_str!("net/sockets.amy")),
    ("ui", include_str!("ui.amy")),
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
    #[cfg(target_os = "linux")]
    ("ui/fonts", include_str!("ui/fonts.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("ui/fonts", include_str!("ui/fonts.macos.amy")),
    #[cfg(target_os = "linux")]
    ("ui/gpu", include_str!("ui/gpu.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("ui/gpu", include_str!("ui/gpu.macos.amy")),
    ("ui/image", include_str!("ui/image.amy")),
    ("ui/keys", include_str!("ui/keys.amy")),
    ("ui/layout", include_str!("ui/layout.amy")),
    #[cfg(not(target_os = "linux"))]
    ("ui/objc", include_str!("ui/objc.macos.amy")),
    ("ui/paint", include_str!("ui/paint.amy")),
    ("ui/state", include_str!("ui/state.amy")),
    #[cfg(target_os = "linux")]
    ("ui/system", include_str!("ui/system.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("ui/system", include_str!("ui/system.macos.amy")),
    ("ui/text", include_str!("ui/text.amy")),
    #[cfg(target_os = "linux")]
    ("ui/tray", include_str!("ui/tray.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("ui/tray", include_str!("ui/tray.macos.amy")),
    ("ui/theme", include_str!("ui/theme.amy")),
    ("ui/tree", include_str!("ui/tree.amy")),
    ("threads", include_str!("threads.amy")),
    ("threads/light", include_str!("threads/light.amy")),
    ("threads/pool", include_str!("threads/pool.amy")),
    #[cfg(target_os = "linux")]
    ("threads/poller", include_str!("threads/poller.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("threads/poller", include_str!("threads/poller.macos.amy")),
    #[cfg(target_os = "linux")]
    ("threads/system", include_str!("threads/system.linux.amy")),
    #[cfg(not(target_os = "linux"))]
    ("threads/system", include_str!("threads/system.macos.amy")),
];

/// What is in a file of the standard library, by the name that messages give it.
pub fn text(path: &str) -> &'static str {
    let name = path.strip_prefix("std/").and_then(|path| path.strip_suffix(".amy"));
    MODULES.iter().find(|(known, _)| Some(*known) == name).map_or("", |(_, text)| text)
}
