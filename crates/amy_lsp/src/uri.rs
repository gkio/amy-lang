//! Files as an editor names them. Editors write the same address in different ways, so files are only compared by
//! `build::identity`.
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};

/// The path in a `file:` address. Anything else, such as a text without a file, is nothing to work on.
pub fn path(uri: &str) -> Option<PathBuf> {
    let encoded = uri.strip_prefix("file://")?;
    let encoded = encoded.strip_prefix("localhost").unwrap_or(encoded).as_bytes();
    let mut bytes = Vec::new();
    let mut rest = encoded;
    while let [first, after @ ..] = rest {
        let code = match after {
            [a, b, ..] if *first == b'%' => std::str::from_utf8(&[*a, *b]).ok().and_then(|hex| u8::from_str_radix(hex, 16).ok()),
            _ => None,
        };
        bytes.push(code.unwrap_or(*first));
        rest = if code.is_some() { &after[2..] } else { after };
    }
    let path = PathBuf::from(OsString::from_vec(bytes));
    path.is_absolute().then_some(path)
}

pub fn uri(path: &Path) -> String {
    exact_uri(&tidy(path))
}

/// The address of a path as it is.
pub fn exact_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'.' | b'_' | b'~' => uri.push(*byte as char),
            _ => uri += &format!("%{byte:02X}"),
        }
    }
    uri
}

/// Without the `.` and `..` of imports, so that an editor shows one file once.
fn tidy(path: &Path) -> PathBuf {
    let mut tidy = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                tidy.pop();
            }
            part => tidy.push(part),
        }
    }
    // Behind a link to a folder, `..` leads elsewhere.
    match (path.canonicalize(), tidy.canonicalize()) {
        (Ok(real), Ok(other)) if real == other => tidy,
        (Ok(real), _) => real,
        _ => tidy,
    }
}
