//! Formats with libraries in Rust. Those that change more than spaces say so here.
mod bench;

use jjpwrgem_parse::format::{LineEnding, prettify_str};
use serde::de::IgnoredAny;

fn utf8(text: &[u8]) -> &str {
    simdutf8::basic::from_utf8(text).unwrap()
}

/// jsonxf looks for quotes and brackets and checks nothing, not even UTF-8.
fn jsonxf(text: &[u8]) -> String {
    let mut out = Vec::with_capacity(text.len() * 2);
    jsonxf::Formatter::pretty_printer().format_buf(text, &mut out).unwrap();
    out.push(b'\n');
    // SAFETY: only spaces were added to what is UTF-8 in every file that is measured.
    unsafe { String::from_utf8_unchecked(out) }
}

fn main() {
    bench::run(&[
        ("jsonxf", jsonxf),
        ("jsonxf-checked", |text| {
            sonic_rs::from_str::<IgnoredAny>(utf8(text)).unwrap();
            jsonxf(text)
        }),
        // Into a tree and back. Only the last of keys that occur twice is left, and escapes are written in another way.
        ("serde_json", |text| {
            let tree: serde_json::Value = serde_json::from_slice(text).unwrap();
            serde_json::to_string_pretty(&tree).unwrap() + "\n"
        }),
        // The same, and numbers become f64.
        ("sonic-rs", |text| {
            let tree: sonic_rs::Value = sonic_rs::from_slice(text).unwrap();
            sonic_rs::to_string_pretty(&tree).unwrap() + "\n"
        }),
        // Has a layout of its own.
        ("jjpwrgem", |text| prettify_str(utf8(text), 80, LineEnding::Lf).unwrap() + "\n"),
        ("jjpwrgem-expand", |text| prettify_str(utf8(text), 0, LineEnding::Lf).unwrap() + "\n"),
    ]);
}
