//! What it takes for signatures to survive in the disk images of `hdiutil makehybrid`.
//!
//! That writes an image as if it were a CD, straight from a folder, as Chrome's own tool `pkg-dmg` has it do. Everything else that
//! takes a folder (`hdiutil create`, `diskutil image create from`) attaches an empty disk, copies onto it and waits until it is let
//! go again. That takes seconds instead of a tenth of one, and fails if something looks at the disk meanwhile. Two things are left
//! to do.
use std::fs::{self, File};
use std::io::{self, Error, Write};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::process::{Command, Stdio};

/// Gives everything in a folder the name that it will have on the disk, since a signature lists the names of the files as they were.
pub fn rename(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            rename(&entry.path())?;
        }
        if let Some(name) = entry.file_name().to_str() {
            fs::rename(entry.path(), folder.join(name_on_disk(name)?))?;
        }
    }
    Ok(())
}

/// HFS+ keeps `ü` as `u` and two dots. Everywhere else, both names mean the same file.
pub fn name_on_disk(name: &str) -> io::Result<String> {
    if name.is_ascii() {
        return Ok(name.to_string());
    }
    let mut iconv = Command::new("/usr/bin/iconv").args(["-f", "UTF-8", "-t", "UTF-8-MAC"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    iconv.stdin.take().expect("it is a pipe").write_all(name.as_bytes())?;
    let output = iconv.wait_with_output()?;
    String::from_utf8(output.stdout).ok().filter(|_| output.status.success()).ok_or_else(|| Error::other(format!("iconv does not know the letters of {name:?}")))
}

/// Deletes from an image where Finder shows each file, which is noted as "nowhere yet". For a strict check, any such note makes
/// the signature of an app invalid. What to show where is in `.DS_Store`.
///
/// Apple describes the format in its technical note TN1150: a volume starts with a header, which says where the catalog is, a
/// tree whose leaves have a record for each file and folder.
pub fn clean(image: &File) -> io::Result<()> {
    let bytes = |at: u64, size: usize| {
        let mut bytes = vec![0; size];
        image.read_exact_at(&mut bytes, at).map(|()| bytes)
    };
    let volume = u64::from(u32_at(&bytes(2 * 512 + 8, 4)?, 0)) * 512;
    let header = bytes(volume + 1024, 512)?;
    // The catalog: its size, how much there is to it in blocks, and the start and size of its first part.
    let (block, size, blocks) = (u64::from(u32_at(&header, 40)), u32_at(&header, 276) as usize, u32_at(&header, 284));
    if !header.starts_with(b"H+") || u32_at(&header, 272) != 0 || u32_at(&header, 292) != blocks {
        return Err(Error::other("hdiutil made a disk image of a kind that amy does not know"));
    }
    let catalog = volume + u64::from(u32_at(&header, 288)) * block;
    let tree = bytes(catalog, size)?;
    for place in notes(&tree) {
        image.write_all_at(&[0; 4], catalog + place as u64)?;
    }
    Ok(())
}

/// Where in a catalog it says "nowhere yet".
fn notes(tree: &[u8]) -> Vec<usize> {
    const LEAF: u8 = 0xff;
    const FOLDER: usize = 1;
    const FILE: usize = 2;
    let node_size = u16_at(tree, 32);
    let mut notes = Vec::new();
    for (i, node) in tree.chunks_exact(node_size).enumerate().filter(|(_, node)| node[8] == LEAF) {
        // Where each record starts is at the end, backwards. A record is the size of its key, the key, and what belongs to it.
        for record in 0..u16_at(node, 10) {
            let start = u16_at(node, node_size - 2 * (record + 1));
            let value = start + 2 + u16_at(node, start);
            let place = value + 48 + 10;
            if matches!(u16_at(node, value), FOLDER | FILE) && node[place..place + 4] == [0xff; 4] {
                notes.push(i * node_size + place);
            }
        }
    }
    notes
}

fn u16_at(bytes: &[u8], at: usize) -> usize {
    u16::from_be_bytes([bytes[at], bytes[at + 1]]).into()
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}
