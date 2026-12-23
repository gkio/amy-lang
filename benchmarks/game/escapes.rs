fn main() {
    // `\x80` and above do not exist in the texts of Rust.
    println!("\x00\x1b\x7f\u{80}\u{e9}\u{ff}|\x1b[38;5;196mred\x1b[0m|\u{1f600}\u{20ac}é€");
}
