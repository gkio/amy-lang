//! Programs for the web: a folder with the program as WebAssembly, the script that connects it with a page, and that page.
//! `clang` makes an object file, and `wasm-ld` a program of it.
use crate::clang;
use amy_codegen::{Generated, Mode};
use amy_common::look;
use amy_common::target::Target;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

/// What all browsers have had since 2024: four floats at once, one instruction for copying, conversions that never fail, and
/// calls at the end of a function that need no stack.
const FEATURES: [&str; 6] = ["-msimd128", "-mbulk-memory", "-msign-ext", "-mnontrapping-fptoint", "-mmutable-globals", "-mtail-call"];
/// The stack is first in memory, so that one that is full ends the program instead of changing other values. The last 16 MB are
/// left out: no address begins with the byte that stands for no function. If a function is declared in two ways, the linker only warns
/// and has the program crash where it is called, so a warning is an error.
const LINK: [&str; 12] = ["--fatal-warnings", "--no-entry", "--export=main", "--export-table", "--allow-undefined", "--gc-sections", "--strip-all", "--stack-first", "-zstack-size=1048576", "--max-memory=4278190080", "-O2", "--compress-relocations"];
/// For programs with threads: all of them have the same memory, which the page makes, and variables of their own.
const SHARED: [&str; 4] = ["--shared-memory", "--import-memory", "--export=__wasm_init_tls", "--export=__tls_size"];

fn has_threads(compiled: &Generated) -> bool {
    compiled.ir.contains("@amy_serve(")
}

/// Writes the folder.
pub fn build(file: &Path, compiled: &Generated, folder: &Path) -> Result<(), String> {
    let name = file.file_stem().unwrap_or_default().to_string_lossy();
    std::fs::create_dir_all(folder).map_err(|e| cannot_write(folder, &e))?;
    program(compiled, &folder.join(format!("{name}.wasm")))?;
    // Only a program that opens a window has this in it, or one that draws into pictures.
    let window = compiled.ir.contains("@ui_open(");
    let window_part = if compiled.ir.contains("@ui_open") { amy_std::WINDOW } else { "" };
    let threads_part = if has_threads(compiled) { amy_std::THREADS } else { "" };
    // Without comments and indentation, which nobody has to load. No text in there needs them.
    let lines = [amy_std::HOST, threads_part, window_part].into_iter().flat_map(str::lines).map(str::trim_start);
    let script = lines.filter(|line| !line.is_empty() && !line.starts_with("//")).collect::<Vec<_>>().join("\n");
    let body = if window {
        format!("<style>html, body {{ height: 100%; margin: 0; overflow: hidden }} canvas {{ display: block; width: 100%; height: 100% }}</style>\n<canvas></canvas>\n<script type=\"module\">\n  import {{ start }} from \"./{name}.js\";\n  start(\"{name}.wasm\", {{ canvas: document.querySelector(\"canvas\"), title: text => {{ document.title = text; }} }});\n</script>")
    } else {
        format!("<pre></pre>\n<script type=\"module\">\n  import {{ start }} from \"./{name}.js\";\n  const page = document.querySelector(\"pre\");\n  const text = new TextDecoder();\n  start(\"{name}.wasm\", {{ write: (file, bytes) => page.append(text.decode(bytes)) }});\n</script>")
    };
    let page = amy_std::PAGE.replace("TITLE", &name).replace("BODY", &body);
    for (file, text) in [(format!("{name}.js"), &script), ("index.html".into(), &page)] {
        let path = folder.join(file);
        std::fs::write(&path, text).map_err(|e| cannot_write(&path, &e))?;
    }
    Ok(())
}

/// Runs the program in Node, with what this process has as input and output.
pub fn run(compiled: &Generated, args: &[&str]) -> Result<ExitStatus, String> {
    let folder = std::env::temp_dir().join(format!("amy-web-{}", std::process::id()));
    std::fs::create_dir_all(&folder).map_err(|e| cannot_write(&folder, &e))?;
    let run = || {
        program(compiled, &folder.join("program.wasm"))?;
        let host = format!("{}{}", amy_std::HOST, if has_threads(compiled) { amy_std::THREADS } else { "" });
        for (name, text) in [("host.mjs", host.as_str()), ("node.mjs", amy_std::NODE)] {
            std::fs::write(folder.join(name), text).map_err(|e| cannot_write(&folder, &e))?;
        }
        let status = Command::new("node").arg(folder.join("node.mjs")).arg(folder.join("program.wasm")).args(args).status();
        status.map_err(|e| look::error(&format!("cannot run `node`, which runs programs for the web without a browser: {e}")))
    };
    let result = run();
    let _ = std::fs::remove_dir_all(&folder);
    result
}

fn program(compiled: &Generated, output: &Path) -> Result<(), String> {
    let object = output.with_extension(format!("{}.o", std::process::id()));
    let mut clang = clang::command_for(Mode::Fast, Target::WEB);
    let threads = has_threads(compiled);
    if threads {
        clang.arg("-matomics");
    }
    let made = clang::start(clang.args(FEATURES).arg("-c"), &object, &[]).and_then(|clang| clang::finish(clang, &compiled.ir));
    // Apple left it out of its own for years.
    let made = made.map_err(|e| if e.contains("No available targets") { look::error("this `clang` cannot make WebAssembly: `brew install llvm` has one that can, and `AMY_CLANG` says where it is") } else { e });
    let linked = made.and_then(|()| link(&object, output, threads));
    let _ = std::fs::remove_file(&object);
    linked
}

fn link(object: &Path, output: &Path, threads: bool) -> Result<(), String> {
    let mut linker = linker()?;
    linker.args(SHARED.iter().filter(|_| threads));
    let done = linker.args(LINK).arg(object).arg("-o").arg(output).output().map_err(|e| look::error(&format!("cannot run `{}`: {e}", linker.get_program().display())))?;
    if !done.status.success() {
        return Err(look::error(&format!("the program could not be linked\n{}", String::from_utf8_lossy(&done.stderr))));
    }
    Ok(())
}

/// The linker of LLVM, which comes with `lld`, with Zig and with Rust.
fn linker() -> Result<Command, String> {
    if let Some(own) = std::env::var_os("AMY_WASM_LD") {
        return Ok(Command::new(own));
    }
    let works = |program: &OsStr, first: &[&str]| Command::new(program).args(first).arg("--version").output().is_ok_and(|output| output.status.success());
    let command = |program: &OsStr, first: &[&str]| {
        let mut command = Command::new(program);
        command.args(first);
        command
    };
    // Debian adds the version to the name.
    let names = std::iter::once("wasm-ld".to_string()).chain((18..=30).rev().map(|version| format!("wasm-ld-{version}")));
    if let Some(name) = names.into_iter().find(|name| works(name.as_ref(), &[])) {
        return Ok(Command::new(name));
    }
    if works("zig".as_ref(), &["wasm-ld"]) {
        return Ok(command("zig".as_ref(), &["wasm-ld"]));
    }
    if let Some(rust) = linker_of_rust().filter(|rust| works(rust.as_ref(), &["-flavor", "wasm"])) {
        return Ok(command(rust.as_ref(), &["-flavor", "wasm"]));
    }
    Err(look::error("programs for the web need `wasm-ld`, the linker of LLVM: `brew install lld` or `apt install lld` has it"))
}

fn linker_of_rust() -> Option<PathBuf> {
    let output = Command::new("rustc").args(["--print", "sysroot"]).output().ok()?;
    let hosts = Path::new(String::from_utf8_lossy(&output.stdout).trim()).join("lib/rustlib");
    std::fs::read_dir(hosts).ok()?.flatten().map(|host| host.path().join("bin/rust-lld")).find(|path| path.exists())
}

fn cannot_write(path: &Path, error: &std::io::Error) -> String {
    look::error(&format!("cannot write {}: {error}", path.display()))
}
