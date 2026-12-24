//! Recorded runs of a program, from which LLVM learns what it does often and which way its branches go.
//!
//! A recording is kept with the programs that `amy run` has built, under a name made of the code and the compiler that it
//! belongs to. So one that does not fit is never found, and one that nobody uses is deleted like them.
use crate::cache;
use crate::clang;
use amy_codegen::{Generated, Mode};
use amy_common::look;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

/// Where the recording of a program is, or will be.
fn place(generated: &Generated) -> Result<PathBuf, String> {
    let mut clang = clang::command(Mode::Fast);
    let version = clang.arg("--version").stdin(Stdio::null()).output().map_err(|e| look::error(&format!("cannot run `{}`: {e}", clang.get_program().display())))?;
    let name = cache::hash(&(&generated.ir, format!("{clang:?}"), version.stdout));
    Ok(cache::folder().ok_or_else(|| look::error(cache::NO_HOME))?.join(format!("{name:016x}.recorded")))
}

/// Builds a program that uses the recording of an earlier run.
pub fn build(file: &str, generated: &Generated, output: &Path) -> Result<(), String> {
    let recording = place(generated)?;
    if !cache::mark_used(&recording) {
        return Err(look::error(&format!("no run of this version of {file} is recorded\nrun `amy record {file}` in this folder first, with arguments that it usually gets")));
    }
    let mut clang = clang::command(Mode::Fast);
    clang.arg(format!("-fprofile-use={}", recording.display()));
    clang::finish(clang::start(&mut clang, output, &generated.libraries)?, &generated.ir)
}

/// Runs a program and keeps what it did, also what was recorded before if `more` is wanted.
pub fn record(generated: &Generated, args: &[&str], more: bool) -> Result<ExitStatus, String> {
    let recording = place(generated)?;
    // Asked first, since the run can take long.
    let tool = merger()?;
    // Not with the recordings, since nobody would delete it there if a signal ends this too.
    let folder = std::env::temp_dir().join(format!("amy-record.{}", std::process::id()));
    fs::create_dir(&folder).map_err(|e| look::error(&format!("cannot create {}: {e}", folder.display())))?;
    let result = observe(generated, args, more, &recording, &folder, &tool);
    let _ = fs::remove_dir_all(&folder);
    result
}

fn observe(generated: &Generated, args: &[&str], more: bool, recording: &Path, folder: &Path, tool: &str) -> Result<ExitStatus, String> {
    let failed = |what: &str, e: std::io::Error| look::error(&format!("cannot {what}: {e}"));
    let program = folder.join("program");
    let mut clang = clang::command(Mode::Fast);
    clang::finish(clang::start(clang.arg("-fprofile-generate"), &program, &generated.libraries)?, &generated.ir)?;
    let ended = Command::new(&program).args(args).env("LLVM_PROFILE_FILE", folder.join("%p.profraw")).status().map_err(|e| failed("run the program", e))?;
    let files = fs::read_dir(folder).map_err(|e| failed("read the recording", e))?.flatten().map(|entry| entry.path());
    let mut runs: Vec<PathBuf> = files.filter(|path| path.extension().is_some_and(|kind| kind == "profraw")).collect();
    if runs.is_empty() {
        return Err(look::error("nothing was recorded, since the program was stopped\nit writes down what it did when it comes to its end"));
    }
    if more && recording.exists() {
        runs.push(recording.into());
    }
    // It gets its name when it is complete.
    let merged = recording.with_extension(std::process::id().to_string());
    fs::create_dir_all(recording.parent().expect("it is in a folder")).map_err(|e| failed("keep a recording", e))?;
    let said = Command::new(tool).args(["merge", "-o"]).arg(&merged).args(&runs).output().map_err(|e| failed("run llvm-profdata", e))?;
    if !said.status.success() {
        return Err(look::error(&format!("llvm-profdata cannot read what was recorded\n{}", String::from_utf8_lossy(&said.stderr))));
    }
    fs::rename(merged, recording).map_err(|e| failed("keep a recording", e))?;
    Ok(ended)
}

/// The tool that makes what clang reads. Its version has to be that of clang, which knows where it is.
fn merger() -> Result<String, String> {
    let mut clang = clang::command(Mode::Fast);
    let said = clang.arg("-print-prog-name=llvm-profdata").output().map_err(|e| look::error(&format!("cannot run `{}`: {e}", clang.get_program().display())))?;
    let tool = String::from_utf8_lossy(&said.stdout).trim().to_string();
    let works = Command::new(&tool).arg("--version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    works.map(|_| tool).map_err(|_| look::error("recording needs `llvm-profdata`, which belongs to clang but is not there\nit comes with the package `llvm` on Linux and with Xcode on a Mac"))
}
