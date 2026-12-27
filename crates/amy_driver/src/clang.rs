//! `clang`, which turns LLVM IR into programs.
use crate::tls;
use amy_codegen::Mode;
use amy_common::look;
use amy_common::target::Target;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// The command that makes one object file of several, without the files.
pub fn merge() -> Command {
    let mut clang = program();
    clang.args(["-r", "-nostdlib"]);
    clang
}

fn program() -> Command {
    Command::new(std::env::var_os("AMY_CLANG").unwrap_or("clang".into()))
}

/// The command that makes an executable from LLVM IR, without the files.
pub fn command(mode: Mode) -> Command {
    command_for(mode, Target::HERE)
}

/// The same for another computer. Between macOS and Linux, clang can only make an object file, see `link_with_zig`.
pub fn command_for(mode: Mode, target: Target) -> Command {
    let mut clang = program();
    clang.args(match mode {
        Mode::Fast | Mode::Profiled | Mode::Traced | Mode::Sized | Mode::Counted => &["-O3"][..],
        Mode::Quick => &["-O0", "-mllvm", "-global-isel=0"],
        // Optimizing first would delete some of the invalid accesses the sanitizer is there to find.
        Mode::Sanitized => &["-O0", "-mllvm", "-global-isel=0", "-fsanitize=address"],
        Mode::Races => &["-O0", "-mllvm", "-global-isel=0", "-fsanitize=thread"],
    });
    if target != Target::HERE {
        clang.arg(format!("--target={}", target.triple()));
    }
    if target.mac() {
        // Of its own, the table of calls would take at least 16 KB.
        clang.arg("-Wl,-rename_section,__LLVM_STACKMAPS,__llvm_stackmaps,__DATA_CONST,__stackmaps");
        // Apple's version of LLVM moves what a program has several times into functions of their own, also out of the
        // busiest loops. Reading JSON took up to a quarter longer.
        clang.args(["-mllvm", "-enable-machine-outliner=never"]);
    } else if target.linux() {
        // LLVM's table of calls has addresses in it. Each start would have to adjust them in a program that can be
        // anywhere, for which the system makes its code writable. Linkers other than GNU's refuse that.
        clang.arg("-no-pie");
        if target != Target::HERE && Target::HERE.linux() {
            clang.args(library_folders());
        }
    }
    // The module names no target, so clang fills in the host's; that is what the flag accepts.
    clang.arg("-Wno-override-module");
    clang
}

/// Where `LIBRARY_PATH` says that libraries are. For programs of this computer, clang looks there by itself. For others it does
/// not, since they could be libraries of this one. If so, the linker says it.
fn library_folders() -> Vec<OsString> {
    let paths = std::env::var_os("LIBRARY_PATH").unwrap_or_default();
    std::env::split_paths(&paths).filter(|folder| !folder.as_os_str().is_empty()).flat_map(|folder| ["-L".into(), folder.into()]).collect()
}

/// The same for a library at `output` that programs load when they start, or later.
pub fn library(mode: Mode, output: &Path) -> Command {
    let mut clang = command(mode);
    clang.args(["-shared", "-fPIC"]);
    if cfg!(target_os = "macos") {
        // A program notes this name, and looks for it where its `-rpath` says. Without one, that is the current folder.
        let name = output.file_name().unwrap_or_default().display();
        clang.args(["-Xlinker", "-install_name", "-Xlinker", &format!("@rpath/{name}")]);
    }
    if cfg!(target_os = "linux") {
        // The table of calls again. A library can always be anywhere, so here it is adjusted.
        clang.arg("-Wl,-z,notext");
    }
    clang
}

/// What the linker has to be told about them. On macOS, the program itself says it.
pub fn link_arguments(libraries: &[String]) -> Vec<String> {
    let told = if cfg!(target_os = "macos") { &[] } else { libraries };
    let mut arguments: Vec<String> = told.iter().map(|library| format!("-l{library}")).collect();
    if libraries.iter().any(|library| library == tls::NAME) {
        arguments.push(format!("-L{}", tls::folder().display()));
        // Most of the library is for what no program does, such as being a server.
        match cfg!(target_os = "macos") {
            true => arguments.extend(["-Wl,-dead_strip", "-framework", "Security", "-framework", "CoreFoundation"].map(String::from)),
            // Clang adds the C library, but not this part of it, which Rust needs too.
            false => arguments.extend(["-Wl,--gc-sections", "-lm"].map(String::from)),
        }
    }
    arguments
}

/// Has the first call of something in these frameworks load them, and not the start of the program. The module names them as
/// well, but cannot say this: the linker would believe it and forget to load them. `loads_late` says whether it did all of it.
pub fn late(frameworks: &[String]) -> Vec<String> {
    frameworks.iter().map(|name| format!("-Wl,-delay_framework,{name}")).collect()
}

/// Whether a program has the code that loads a framework before a call, and is for macOS 15 or later, the first one that knows this.
pub fn loads_late(program: &Path) -> bool {
    const SEGMENT: usize = 0x19;
    const MADE_FOR: usize = 0x32;
    let bytes = std::fs::read(program).unwrap_or_default();
    let word = |at: usize| bytes.get(at..at + 4).map_or(0, |word| u32::from_le_bytes(word.try_into().expect("these are four")) as usize);
    let (mut at, mut loads, mut knows) = (32, false, false);
    let commands = if word(0) == 0xfeed_facf { word(16) } else { 0 };
    for _ in 0..commands {
        match word(at) {
            SEGMENT => loads |= (0..word(at + 64)).any(|i| bytes.get(at + 72 + i * 80..).is_some_and(|section| section.starts_with(b"__delay_stubs\0"))),
            MADE_FOR => knows = word(at + 12) >= 15 << 16,
            _ => {}
        }
        at += word(at + 4);
    }
    loads && knows
}

/// Starts `clang`, which then waits for the IR to make `output` from.
pub fn start(clang: &mut Command, output: &Path, libraries: &[String]) -> Result<Child, String> {
    // The linker takes from a library what it knows by then to be missing, so they come last.
    let command = clang.args(["-x", "ir", "-", "-o"]).arg(output).args(link_arguments(libraries)).stdin(Stdio::piped()).stderr(Stdio::piped());
    command.spawn().map_err(|e| look::error(&format!("cannot run `{}`: {e}", command.get_program().display())))
}

/// Gives `ir` to a started clang and waits until its output is complete.
pub fn finish(mut clang: Child, ir: &str) -> Result<(), String> {
    let written = clang.stdin.take().expect("`start` makes a pipe").write_all(ir.as_bytes());
    end(clang, written)
}

/// Has `linker` make `output` of several object files.
pub fn link_all(linker: &mut Command, objects: &[PathBuf], output: &Path, libraries: &[String]) -> Result<(), String> {
    let linker = linker.args(objects).arg("-o").arg(output).args(link_arguments(libraries)).stdin(Stdio::null()).stderr(Stdio::piped()).spawn();
    end(linker.map_err(|e| look::error(&format!("cannot run clang: {e}")))?, Ok(()))
}

/// Waits for a clang that has all of its input.
fn end(clang: Child, written: std::io::Result<()>) -> Result<(), String> {
    let output = clang.wait_with_output().map_err(|e| look::error(&format!("clang: {e}")))?;
    if !output.status.success() || written.is_err() {
        let said = String::from_utf8_lossy(&output.stderr);
        return Err(look::error(&format!("clang could not compile the generated code\n{said}")));
    }
    Ok(())
}

/// The compiler has the library for HTTPS only for the computer that it was built for.
pub fn check_target(target: Target, libraries: &[String]) -> Result<(), String> {
    match target != Target::HERE && libraries.iter().any(|library| library == tls::NAME) {
        true => Err(look::error("a program that uses HTTPS can only be built on a computer like the one that it is for: this compiler has the library for its own")),
        false => Ok(()),
    }
}

/// Makes a program for Linux of an object file on a Mac, which has neither a linker nor a C library for that. Zig has both
/// in one download.
pub fn link_with_zig(target: Target, object: &Path, output: &Path, libraries: &[String]) -> Result<(), String> {
    let mut zig = Command::new("zig");
    zig.args(["cc", "-no-pie", "-s", "-target", target.triple()]).arg(object).arg("-o").arg(output);
    zig.args(library_folders());
    zig.args(libraries.iter().map(|library| format!("-l{library}")));
    let output = zig.output().map_err(|e| look::error(&format!("cannot run `zig`, which links programs for Linux on a Mac: {e}. `brew install zig` has it")))?;
    if !output.status.success() {
        return Err(look::error(&format!("zig could not link the program\n{}", String::from_utf8_lossy(&output.stderr))));
    }
    Ok(())
}

/// Makes an executable of an object file and returns its path. One that is there already is taken.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub fn link(object: &Path) -> Result<PathBuf, String> {
    let object = object.canonicalize().map_err(|e| look::error(&format!("cannot read {}: {e}", object.display())))?;
    let executable = object.with_extension("linked");
    if !crate::cache::is_whole(&executable) {
        let unfinished = object.with_extension(std::process::id().to_string());
        // Which libraries it needs is written in there, but not where this one is.
        let option = format!("-l{}", tls::NAME);
        let needs = std::fs::read(&object).is_ok_and(|bytes| bytes.windows(option.len()).any(|part| part == option.as_bytes()));
        let libraries = if needs { &[tls::NAME.to_string()][..] } else { &[] };
        let status = program().arg(&object).arg("-o").arg(&unfinished).args(link_arguments(libraries)).status().map_err(|e| look::error(&format!("cannot run clang: {e}")))?;
        if !status.success() {
            return Err(look::error(&format!("clang cannot make a program of {}", object.display())));
        }
        std::fs::rename(&unfinished, &executable).map_err(|e| look::error(&format!("cannot write {}: {e}", executable.display())))?;
    }
    Ok(executable)
}
