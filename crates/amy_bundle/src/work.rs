//! Carries out a plan.
use crate::hybrid;
use crate::plan::{Step, Tool};
use amy_common::look;
use serde_json::Value;
use std::fs::{self, File, Permissions};
use std::io;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// A folder for everything that is not complete yet, which is deleted at the end, whatever happens.
pub struct Stage(pub PathBuf);

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn carry_out(steps: &[Step]) -> Result<(), String> {
    steps.iter().try_for_each(carry_out_one)
}

fn carry_out_one(step: &Step) -> Result<(), String> {
    let failed = |what: &str, path: &Path| {
        let what = format!("cannot {what} {}", path.display());
        move |e: io::Error| format!("{what}: {e}")
    };
    match step {
        Step::Write { to, bytes } => folder_of(to).and_then(|()| fs::write(to, bytes)).map_err(failed("write", to)),
        Step::Copy { from, to } => folder_of(to).and_then(|()| copy(from, to)).map_err(failed("copy", from)),
        Step::Link { to, target } => symlink(target, to).map_err(failed("write", to)),
        Step::Run(tools) => run(tools),
        Step::Icon { to, pictures } => folder_of(to).and_then(|()| icon(pictures)).and_then(|bytes| fs::write(to, bytes)).map_err(failed("write", to)),
        Step::Rename(folder) => hybrid::rename(folder).map_err(failed("rename the files in", folder)),
        Step::Clean(image) => File::options().read(true).write(true).open(image).and_then(|file| hybrid::clean(&file)).map_err(failed("finish", image)),
        Step::Notarize { file, profile } => notarize(file, profile),
    }
}

fn folder_of(path: &Path) -> io::Result<()> {
    path.parent().map_or(Ok(()), fs::create_dir_all)
}

/// Copies files, folders with all that is in them, and links as links. On a disk of macOS, a copy shares its content with the
/// original until one of them changes, so this takes no time and no space.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(from)?;
    if kind.is_symlink() {
        return symlink(fs::read_link(from)?, to);
    }
    if kind.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let name = entry?.file_name();
            // Finder's own notes about the folder.
            if name != ".DS_Store" {
                copy(&from.join(&name), &to.join(&name))?;
            }
        }
        return Ok(());
    }
    fs::copy(from, to)?;
    // Package managers have libraries that nobody can write, and these get a new name and signature.
    let mode = fs::metadata(to)?.permissions().mode();
    fs::set_permissions(to, Permissions::from_mode(mode | 0o200))
}

/// The format has the letters `icns` and its size, and the same for each picture.
fn icon(pictures: &[(&[u8; 4], PathBuf)]) -> io::Result<Vec<u8>> {
    let mut bytes = b"icns\0\0\0\0".to_vec();
    for (kind, path) in pictures {
        let picture = fs::read(path)?;
        bytes.extend(*kind);
        bytes.extend((picture.len() as u32 + 8).to_be_bytes());
        bytes.extend(picture);
    }
    let size = bytes.len() as u32;
    bytes[4..8].copy_from_slice(&size.to_be_bytes());
    Ok(bytes)
}

/// Starts all of them, and then waits for each.
fn run(tools: &[Tool]) -> Result<(), String> {
    let start = |tool: &Tool| Command::new(tool.program).args(&tool.args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let started: Vec<_> = tools.iter().map(|tool| (tool, start(tool))).collect();
    let ended: Vec<_> = started.into_iter().map(|(tool, process)| (tool, process.and_then(|process| process.wait_with_output()))).collect();
    for (tool, output) in ended {
        let output = output.map_err(|e| format!("cannot run {}: {e}", tool.program))?;
        if !output.status.success() {
            return Err(format!("{} failed\n{}{}", tool.program, said(&output), tool.hint));
        }
    }
    Ok(())
}

/// What a tool wrote, with a line end behind it.
fn said(output: &Output) -> String {
    let text = [&output.stderr[..], &output.stdout].map(|bytes| String::from_utf8_lossy(bytes).trim().to_string());
    text.iter().filter(|text| !text.is_empty()).map(|text| format!("{text}\n")).collect()
}

fn notarize(file: &Path, profile: &str) -> Result<(), String> {
    let notarytool = |args: &[&str], file: Option<&Path>| {
        let mut command = Command::new("/usr/bin/xcrun");
        command.arg("notarytool").args(args).args(file).args(["--keychain-profile", profile]);
        command.stdin(Stdio::null()).output().map_err(|e| format!("cannot run xcrun: {e}"))
    };
    look::show("Apple looks at the app, which can take some minutes\n");
    let output = notarytool(&["submit", "--wait", "--output-format", "json"], Some(file))?;
    match verdict(&output.stdout) {
        Verdict::Accepted => Ok(()),
        // It says what is wrong only when asked again.
        Verdict::Refused(id) => Err(format!("Apple does not accept the app\n{}", said(&notarytool(&["log", &id], None)?))),
        Verdict::None => Err(format!("Apple was not asked\n{}`xcrun notarytool store-credentials {profile}` keeps your access under this name", said(&output))),
    }
}

#[derive(Debug, PartialEq)]
enum Verdict {
    Accepted,
    /// The number of the attempt.
    Refused(String),
    None,
}

/// Reads the answer of `notarytool`, whose status is 0 also if Apple refuses.
fn verdict(answer: &[u8]) -> Verdict {
    let answer: Value = serde_json::from_slice(answer).unwrap_or_default();
    match (answer["status"].as_str(), answer["id"].as_str()) {
        (Some("Accepted"), _) => Verdict::Accepted,
        (Some(_), Some(id)) => Verdict::Refused(id.to_string()),
        _ => Verdict::None,
    }
}

/// Puts what is complete in its place in one move, so that there is always a whole app: the old one or the new one. The old one
/// is where the new one was after that, and is deleted with it.
pub fn put(new: &Path, place: &Path) -> io::Result<()> {
    // Files take the place of others by themselves, but folders do not.
    if place.is_dir() { swap(new, place) } else { fs::rename(new, place) }
}

#[cfg(target_os = "macos")]
fn swap(one: &Path, other: &Path) -> io::Result<()> {
    use std::ffi::{CString, c_char, c_int, c_uint};
    use std::os::unix::ffi::OsStrExt;
    const RENAME_SWAP: c_uint = 2;
    unsafe extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
    }
    let (one, other) = (CString::new(one.as_os_str().as_bytes())?, CString::new(other.as_os_str().as_bytes())?);
    // SAFETY: both are texts that end with a zero, and it only reads them.
    if unsafe { renamex_np(one.as_ptr(), other.as_ptr(), RENAME_SWAP) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

#[cfg(not(target_os = "macos"))]
fn swap(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apple_has_to_accept_the_app() {
        assert_eq!(verdict(br#"{"id":"2efe","status":"Accepted","message":"Processing complete"}"#), Verdict::Accepted);
        assert_eq!(verdict(br#"{"id":"2efe","status":"Invalid","message":"Processing complete"}"#), Verdict::Refused("2efe".to_string()));
        assert_eq!(verdict(b"Error: No Keychain password item found for profile: mine"), Verdict::None);
    }
}
