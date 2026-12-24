//! Formats with the JSON formatter of Oxc, from the bytes of the text to those of the result.
#[path = "../../rust/src/bench.rs"]
mod bench;

use oxc_allocator::Allocator;
use oxc_formatter_core::LineWidth;
use oxc_formatter_json::{JsonFormatOptions, JsonVariant, format};

#[global_allocator]
static GLOBAL: mimalloc_safe::MiMalloc = mimalloc_safe::MiMalloc;

fn oxc(text: &[u8], allocator: &Allocator, variant: JsonVariant) -> String {
    let text = simdutf8::basic::from_utf8(text).unwrap();
    let options = JsonFormatOptions { variant, line_width: LineWidth::try_from(80).unwrap(), ..Default::default() };
    format(allocator, text, options).unwrap().print().unwrap().into_code()
}

/// With memory that is used again for the next text, as oxfmt does for the files of a folder.
fn again(text: &[u8], variant: JsonVariant) -> String {
    thread_local!(static ALLOCATOR: std::cell::RefCell<Allocator> = std::cell::RefCell::new(Allocator::new()));
    ALLOCATOR.with_borrow_mut(|allocator| {
        allocator.reset();
        oxc(text, allocator, variant)
    })
}

fn main() {
    bench::run(&[
        ("expand", |text| oxc(text, &Allocator::new(), JsonVariant::JsonStringify)),
        ("width", |text| oxc(text, &Allocator::new(), JsonVariant::Json)),
        ("expand-again", |text| again(text, JsonVariant::JsonStringify)),
        ("width-again", |text| again(text, JsonVariant::Json)),
    ]);
}
