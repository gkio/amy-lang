//! The libraries that a program needs and that not every Mac has: which ones these are, according to the program itself, and
//! where they are on this computer.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// By which path a program asks for a library, and the name of its file in the app.
pub type Asks = Vec<(String, String)>;

#[derive(Debug, PartialEq)]
pub struct Library {
    pub name: String,
    pub from: PathBuf,
    /// The libraries that it needs itself.
    pub asks: Asks,
}

#[derive(Debug, Default, PartialEq)]
pub struct Needs {
    pub asks: Asks,
    pub libraries: Vec<Library>,
    /// The newest macOS that one of the libraries was made for, as the major and the minor number.
    pub macos: (u16, u16),
}

/// What a program or a library says about itself.
#[derive(Default)]
struct Said {
    libraries: Vec<String>,
    /// Where it looks for those that start with `@rpath`.
    folders: Vec<String>,
    macos: (u16, u16),
}

/// Follows a program to all libraries that it needs. `folders` are those in which the linker looked.
pub fn needs(program: &Path, folders: &[PathBuf]) -> Result<Needs, String> {
    let mut found: BTreeMap<String, Library> = BTreeMap::new();
    let mut needs = Needs::default();
    let mut open = vec![(program.to_path_buf(), None)];
    while let Some((path, library)) = open.pop() {
        let bytes = std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let said = read(&bytes).ok_or_else(|| format!("{} is no program or library for this processor", path.display()))?;
        let mut asks = Asks::new();
        for asked in said.libraries.iter().filter(|name| !name.starts_with("/usr/lib/") && !name.starts_with("/System/")) {
            let name = Path::new(asked).file_name().unwrap_or_default().to_string_lossy().into_owned();
            let from = find(asked, &name, &path, &said.folders, folders)
                .ok_or_else(|| format!("cannot find {asked}, which {} needs\nadd its folder to LIBRARY_PATH", library.as_deref().unwrap_or("the program")))?;
            if asked.contains(".framework/") {
                return Err(format!("{} is part of a framework, and amy can only pack libraries\nlink with a `.dylib` of it", from.display()));
            }
            match found.get(&name) {
                Some(other) if other.from != from => return Err(format!("the program needs two libraries of the name {name}:\n{}\n{}", other.from.display(), from.display())),
                Some(_) => {}
                None => {
                    found.insert(name.clone(), Library { name: name.clone(), from: from.clone(), asks: Asks::new() });
                    open.push((from, Some(name.clone())));
                }
            }
            asks.push((asked.clone(), name));
        }
        match library {
            Some(name) => {
                needs.macos = needs.macos.max(said.macos);
                found.get_mut(&name).expect("it was found before it was opened").asks = asks;
            }
            None => needs.asks = asks,
        }
    }
    needs.libraries = found.into_values().collect();
    Ok(needs)
}

/// Looks where the system would, and then where the linker did: many libraries say a place where they are only later.
fn find(asked: &str, name: &str, by: &Path, runtime: &[String], folders: &[PathBuf]) -> Option<PathBuf> {
    let here = by.parent()?;
    let expand = |path: &str| match path.strip_prefix("@loader_path/").or_else(|| path.strip_prefix("@executable_path/")) {
        Some(rest) => here.join(rest),
        None => PathBuf::from(path),
    };
    let usual: Vec<PathBuf> = match asked.strip_prefix("@rpath/") {
        Some(rest) => runtime.iter().map(|folder| expand(folder).join(rest)).collect(),
        None => vec![expand(asked)],
    };
    let path = usual.into_iter().chain(folders.iter().map(|folder| folder.join(name))).find(|path| path.is_file())?;
    // The names of a library are often links to one file.
    path.canonicalize().ok()
}

/// Reads the commands at the start of a Mach-O file, of which `mach-o/loader.h` lists the kinds.
fn read(bytes: &[u8]) -> Option<Said> {
    const HERE: u32 = if cfg!(target_arch = "aarch64") { 0x0100_000c } else { 0x0100_0007 };
    let word = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let big = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    // One for several processors has a list in front of the parts for each.
    let start = match big(0)? {
        0xcafe_babe => (0..big(4)? as usize).map(|i| 8 + i * 20).find(|at| big(*at) == Some(HERE)).and_then(|at| big(at + 8))? as usize,
        _ => 0,
    };
    if word(start)? != 0xfeed_facf || word(start + 4)? != HERE {
        return None;
    }
    let mut said = Said::default();
    let mut at = start + 32;
    for _ in 0..word(start + 16)? {
        let size = word(at + 4)? as usize;
        // A text is at the end of its command. Where it starts is said first.
        let text = || {
            let text = bytes.get(at + word(at + 8)? as usize..at + size)?;
            Some(String::from_utf8_lossy(text.split(|byte| *byte == 0).next()?).into_owned())
        };
        let version = |at: usize| word(at).map(|n| ((n >> 16) as u16, (n >> 8) as u16 & 0xff));
        match word(at)? & 0x7fff_ffff {
            // `LC_LOAD_DYLIB`, and those that may be missing, are passed on, or are loaded late.
            0xc | 0x18 | 0x1f | 0x20 => said.libraries.push(text()?),
            0x1c => said.folders.push(text()?),
            0x24 => said.macos = version(at + 8)?,
            0x32 => said.macos = version(at + 12)?,
            _ => {}
        }
        at += size;
    }
    Some(said)
}
