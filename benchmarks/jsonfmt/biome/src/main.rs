//! Formats with the JSON formatter of Biome, from the bytes of the text to those of the result.
#[path = "../../rust/src/bench.rs"]
mod bench;

use biome_formatter::{Expand, IndentStyle, IndentWidth, LineWidth};
use biome_json_formatter::{context::JsonFormatOptions, format_node};
use biome_json_parser::{JsonParserOptions, parse_json};

#[global_allocator]
static GLOBAL: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

fn biome(text: &[u8], expand: Expand) -> String {
    let parsed = parse_json(simdutf8::basic::from_utf8(text).unwrap(), JsonParserOptions::default());
    assert!(!parsed.has_errors());
    let options = JsonFormatOptions::default()
        .with_indent_style(IndentStyle::Space)
        .with_indent_width(IndentWidth::try_from(2).unwrap())
        .with_line_width(LineWidth::try_from(80).unwrap())
        .with_expand(expand);
    format_node(options, &parsed.syntax()).unwrap().print().unwrap().into_code()
}

fn main() {
    bench::run(&[("width", |text| biome(text, Expand::Auto)), ("expand", |text| biome(text, Expand::Always))]);
}
