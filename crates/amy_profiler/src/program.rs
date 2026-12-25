//! Programs that are to be compared: what a compiler gave to clang for them, the code that clang made of it, and executables with
//! that code at several places in memory.
use super::code::{self, Changes, Code};
use super::collect::{Collect, compiled, folder, observer, redirected};
use super::{Failure, Kind, object};
use amy_codegen::Mode;
use amy_driver::{cache, clang, loader::Loader};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// What stands in for clang to find out what a compiler gives it. The compiler then finds no program, which is no harm.
const LISTENER: &str = "#!/bin/sh\nfor argument; do printf '%s\\n' \"$argument\"; done > \"$0.arguments\"\nexec cat > \"$0.ll\"\n";

/// What an empty program needs is not the work of any other.
pub const EMPTY: &str = "print(\"\")\n";

/// A program that a compiler made.
pub struct Made {
    ir: String,
    /// What clang is told apart from the files.
    flags: Vec<OsString>,
    libraries: Vec<OsString>,
    text: String,
    code: Code,
}

pub enum Program {
    Made(Box<Made>),
    /// Something that runs by itself, of which nothing else is known.
    Executable(PathBuf, u64),
}

/// What is the same in two programs.
pub struct Alike {
    pub changes: Option<Changes>,
    /// Whether they are the same byte for byte, as far as that is known.
    pub is_one: bool,
}

impl Program {
    /// An `.amy` file is compiled the ordinary way, by the `amy` at `compiler` if it is not to be this one. Everything else has to
    /// run by itself.
    pub fn read(program: &str, compiler: Option<&str>, place: &Path) -> Result<Program, Failure> {
        let path = Path::new(program);
        if path.extension().is_some_and(|extension| extension == "amy") {
            let made = match compiler {
                Some(amy) => Made::by(amy, path, place),
                None => Made::here(program),
            };
            return Ok(Program::Made(Box::new(made?)));
        }
        // Without a folder, the system would look for a command of that name.
        let path = path.canonicalize().map_err(|e| Failure::usage(format!("cannot run {program}: {e}")))?;
        let bytes = fs::read(&path).map_err(|e| Failure::usage(format!("cannot read {program}: {e}")))?;
        Ok(Program::Executable(path, cache::hash(&bytes)))
    }

    pub fn made(&self) -> Option<&Made> {
        match self {
            Program::Made(made) => Some(made),
            Program::Executable(..) => None,
        }
    }

    pub fn alike(&self, new: &Program) -> Alike {
        match (self, new) {
            (Program::Made(old), Program::Made(new)) => {
                let changes = old.code.compare(&new.code);
                let is_one = changes.none() && !changes.moved && old.flags == new.flags;
                Alike { changes: Some(changes), is_one }
            }
            (Program::Executable(_, old), Program::Executable(_, new)) => Alike { changes: None, is_one: old == new },
            _ => Alike { changes: None, is_one: false },
        }
    }
}

/// A program before clang gets it, with the names of its functions.
pub struct Source {
    pub ir: String,
    libraries: Vec<OsString>,
    names: Vec<String>,
}

impl Source {
    pub fn read(program: &str) -> Result<Source, Failure> {
        amy_common::stack::on_big_stack(|| {
            let mut loader = Loader::default();
            let files = loader.whole(Path::new(program))?;
            files.compile(Mode::Fast, |program, sources, mode| {
                let generated = amy_codegen::generate(program, sources, mode);
                Source { ir: generated.ir, libraries: clang::link_arguments(&generated.libraries).into_iter().map(OsString::from).collect(), names: program.names.clone() }
            })
        })
        .map_err(|report| Failure::new(Kind::Build, report))
    }

    /// How the IR calls a function that every program has. Those come before all others of the same name.
    pub fn symbol(&self, name: &str) -> String {
        let id = self.names.iter().position(|known| known == name).unwrap_or_else(|| panic!("std/core.amy has no {name}"));
        format!("@\"{name}:{id}\"")
    }

    /// The program with this IR in place of its own, and some object files more.
    pub fn made(&self, ir: String, objects: &[PathBuf]) -> Result<Made, Failure> {
        let mut libraries = self.libraries.clone();
        if !objects.is_empty() {
            // What was said to be assembly before is not that any more.
            libraries.extend(["-x", "none"].map(OsString::from).into_iter().chain(objects.iter().map(OsString::from)));
        }
        Made::of(ir, clang::command(Mode::Fast).get_args().map(OsString::from).collect(), libraries)
    }
}

impl Made {
    fn here(program: &str) -> Result<Made, Failure> {
        let generated = amy_common::stack::on_big_stack(|| amy_driver::compile(amy_driver::Input::File(program), Mode::Fast, &mut Vec::new())).map_err(|report| Failure::new(Kind::Build, report))?;
        // As `amy build` does it, which is what `by` hears.
        let flags = clang::command(Mode::Fast).args(clang::late(&generated.late)).get_args().map(OsString::from).collect();
        Made::of(generated.ir, flags, clang::link_arguments(&generated.libraries).into_iter().map(OsString::from).collect())
    }

    /// Asks another compiler, which can be older than everything here but the way in which it calls clang.
    fn by(amy: &str, program: &Path, place: &Path) -> Result<Made, Failure> {
        let listener = place.with_extension("clang");
        let near = |end: &str| PathBuf::from(format!("{}.{end}", listener.display()));
        let failed = |e: std::io::Error| Failure::tool(format!("cannot write {}: {e}", listener.display()));
        write_command(&listener, LISTENER).map_err(failed)?;
        let output = near("out");
        let said = Command::new(amy).arg("build").arg(program).arg("-o").arg(&output).env("AMY_CLANG", &listener).stdin(Stdio::null()).output();
        let said = said.map_err(|e| Failure::usage(format!("cannot run {amy}: {e}")))?;
        let heard = (fs::read_to_string(near("ll")), fs::read_to_string(near("arguments")));
        for file in [listener.clone(), near("ll"), near("arguments"), output] {
            let _ = fs::remove_file(file);
        }
        let (Ok(ir), Ok(arguments)) = heard else {
            return Err(Failure::new(Kind::Build, format!("{amy} cannot build it: {}", String::from_utf8_lossy(&said.stderr))));
        };
        // `-x ir - -o FILE` is between what clang is told and the libraries.
        let arguments: Vec<OsString> = arguments.lines().map(OsString::from).collect();
        let at = arguments.windows(4).position(|four| four[0] == "-x" && four[1] == "ir" && four[2] == "-" && four[3] == "-o");
        let at = at.ok_or_else(|| Failure::tool(format!("{amy} calls clang in an unknown way: {arguments:?}")))?;
        Made::of(ir, arguments[..at].to_vec(), arguments.get(at + 5..).unwrap_or_default().to_vec())
    }

    fn of(ir: String, flags: Vec<OsString>, libraries: Vec<OsString>) -> Result<Made, Failure> {
        // Both programs are read at the same time, and can be the same.
        static READ: AtomicUsize = AtomicUsize::new(0);
        let place = folder("runs")?.join(format!("text-{}-{}.s", std::process::id(), READ.fetch_add(1, Relaxed)));
        let mut clang = command(&flags);
        // What is for the linker is not needed yet.
        clang.args(["-Wno-unused-command-line-argument", "-fverbose-asm", "-S", "-x", "ir", "-", "-o"]).arg(&place);
        compiled(start(&mut clang)?, &ir)?;
        let text = fs::read_to_string(&place).map_err(|e| Failure::tool(format!("cannot read what clang made: {e}")))?;
        let _ = fs::remove_file(place);
        Ok(Made { code: Code::read(&text), ir, flags, libraries, text })
    }

    /// Makes an executable. With another `seed`, the code is at other places; 0 is as `amy build` makes it, but for the order in
    /// which the linker of macOS puts functions.
    pub fn link(&self, seed: u64, to: &Path) -> Result<(), Failure> {
        let mut clang = command(&self.flags);
        clang.args(["-Wno-unused-command-line-argument", "-x", "assembler", "-", "-o"]).arg(to).args(&self.libraries);
        compiled(start(&mut clang)?, &code::moved(&self.text, seed)).map(drop)
    }

    /// Makes an executable that counts what it asks the system for. `false` if this program begins in an unknown way.
    pub fn count(&self, to: &Path) -> Result<bool, Failure> {
        let begin = "  call void @amy_profile_begin(ptr @main, ptr null, i64 0)\n  store ptr %arguments";
        let ir = self.ir.replacen("  store ptr %arguments", begin, 1).replacen("  ret i32 %status", "  call void @amy_profile_end()\n  ret i32 %status", 1);
        if ir.matches("@amy_profile_").count() != 2 {
            return Ok(false);
        }
        let ir = ir + "\ndeclare void @amy_profile_begin(ptr, ptr, i64)\ndeclare void @amy_profile_end()\n";
        let (object, observer) = (to.with_extension("o"), observer(&folder("objects")?, Collect::Memory)?);
        let mut clang = command(&self.flags);
        compiled(start(clang.args(["-Wno-unused-command-line-argument", "-c", "-x", "ir", "-", "-o"]).arg(&object))?, &ir)?;
        let wanted = redirected(Collect::Memory);
        if cfg!(target_os = "macos") {
            let failed = |e: std::io::Error| Failure::tool(format!("cannot change an object file: {e}"));
            let mut bytes = fs::read(&object).map_err(failed)?;
            object::redirect(&mut bytes, &wanted).ok_or_else(|| Failure::tool("clang made an object file of an unknown kind"))?;
            fs::write(&object, bytes).map_err(failed)?;
        }
        let mut clang = command(&self.flags);
        clang.arg("-Wno-unused-command-line-argument").arg(&object).arg(observer).arg("-o").arg(to);
        if !cfg!(target_os = "macos") {
            clang.args(wanted.iter().map(|name| format!("-Wl,--wrap={name}"))).arg("-lpthread");
        }
        let linked = compiled(start(clang.args(&self.libraries))?, "");
        let _ = fs::remove_file(object);
        linked.map(|_| true)
    }
}

fn command(flags: &[OsString]) -> Command {
    let mut clang = Command::new(std::env::var_os("AMY_CLANG").unwrap_or("clang".into()));
    clang.args(flags);
    clang
}

fn start(clang: &mut Command) -> Result<Child, Failure> {
    clang.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| Failure::tool(format!("cannot run clang: {e}")))
}

fn write_command(path: &Path, text: &str) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, text)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}
