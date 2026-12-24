//! Messages on the wire: a header that says how many bytes follow, and then JSON.
use serde_json::Value;
use std::io::{self, BufRead, ErrorKind, Read, Write};

/// A larger message ends the connection instead of filling the memory. No source file comes near it.
const MAX_LENGTH: usize = 64 << 20;

/// For all the headers of one message.
const MAX_HEADERS: u64 = 4096;

/// Reads the next message, or `None` at the end. What is not JSON is an error inside, since the next message can still be
/// found. After an error outside it cannot.
pub fn read(from: &mut impl BufRead) -> io::Result<Option<serde_json::Result<Value>>> {
    let mut length = None;
    let mut headers = from.by_ref().take(MAX_HEADERS);
    loop {
        let mut line = Vec::new();
        headers.read_until(b'\n', &mut line)?;
        if line.is_empty() && headers.limit() == MAX_HEADERS {
            return Ok(None);
        }
        if line.pop() != Some(b'\n') {
            return Err(io::Error::new(ErrorKind::InvalidData, "the headers of a message do not end"));
        }
        let line = line.trim_ascii();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = std::str::from_utf8(line).ok().and_then(|line| line.split_once(':'))
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().ok();
        }
    }
    let Some(length) = length.filter(|length| *length <= MAX_LENGTH) else {
        return Err(io::Error::new(ErrorKind::InvalidData, format!("a message needs a Content-Length of up to {MAX_LENGTH}")));
    };
    // Grows with what arrives, so a wrong length costs nothing.
    let mut body = Vec::new();
    if from.take(length as u64).read_to_end(&mut body)? < length {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    Ok(Some(serde_json::from_slice(&body)))
}

pub fn write(to: &mut impl Write, message: &Value) -> io::Result<()> {
    let body = message.to_string();
    write!(to, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    to.flush()
}
