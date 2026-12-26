//! The places of calls in the object file of a unit. LLVM writes a table of calls into it, with the numbers that the unit has for
//! their places. In the program, each is the number of a line in a text about all calls, see `CALLS` in `amy_codegen`.
use std::ops::Range;

/// Replaces the numbers of a unit by those in `places`. `None` if there is anything in the file that this does not know.
pub fn fill_in(object: &mut [u8], places: &[u32]) -> Option<()> {
    let section = table(object)?;
    let table = object.get_mut(section)?;
    // The third version, which is the one that `std/core.amy` reads.
    if table.first() != Some(&3) {
        return None;
    }
    let [functions, constants, calls] = [4, 8, 12].map(|at| number(table, at, 4));
    let mut at = functions?.checked_mul(24)?.checked_add(constants?.checked_mul(8)?)?.checked_add(16)?;
    for _ in 0..calls? {
        let values = number(table, at + 14, 2)?;
        // The first three say how the call was made, and the last of them how many numbers follow.
        let count = if values > 3 { number(table, at + 16 + 2 * 12 + 8, 4)? } else { 0 };
        if count > values.saturating_sub(3) {
            return None;
        }
        for value in (3..3 + count).map(|value| at + 16 + value * 12) {
            const NUMBER: u8 = 4;
            if *table.get(value)? != NUMBER {
                return None;
            }
            let place = places.get(number(table, value + 8, 4)?)?;
            table.get_mut(value + 8..value + 12)?.copy_from_slice(&place.to_le_bytes());
        }
        at = (at + 16 + values * 12).next_multiple_of(8);
        at = (at + 4 + number(table, at + 2, 2)? * 4).next_multiple_of(8);
    }
    (at <= table.len()).then_some(())
}

fn number(bytes: &[u8], at: usize, size: usize) -> Option<usize> {
    let mut number = [0; 8];
    number[..size].copy_from_slice(bytes.get(at..at.checked_add(size)?)?);
    usize::try_from(u64::from_le_bytes(number)).ok()
}

/// Where the table is in a file for macOS or Linux.
fn table(object: &[u8]) -> Option<Range<usize>> {
    let range = |start: usize, size: usize| Some(start..start.checked_add(size)?);
    match object.get(..4)? {
        [0xcf, 0xfa, 0xed, 0xfe] => {
            const SEGMENT: usize = 0x19;
            let mut at = 32;
            for _ in 0..number(object, 16, 4)? {
                if number(object, at, 4)? == SEGMENT {
                    for section in (0..number(object, at + 64, 4)?).map(|section| at + 72 + section * 80) {
                        if object.get(section..)?.starts_with(b"__llvm_stackmaps") {
                            return range(number(object, section + 48, 4)?, number(object, section + 40, 8)?);
                        }
                    }
                }
                at += number(object, at + 4, 4)?;
            }
            None
        }
        [0x7f, b'E', b'L', b'F'] => {
            let (table, entry) = (number(object, 0x28, 8)?, number(object, 0x3a, 2)?);
            let header = |section: usize| table.checked_add(section.checked_mul(entry)?);
            let content = |header: usize| range(number(object, header.checked_add(24)?, 8)?, number(object, header.checked_add(32)?, 8)?);
            let names = object.get(content(header(number(object, 0x3e, 2)?)?)?)?;
            let sections = (0..number(object, 0x3c, 2)?).filter_map(header);
            let is_table = |header: &usize| number(object, *header, 4).and_then(|name| names.get(name..)).is_some_and(|name| name.starts_with(b".llvm_stackmaps\0"));
            content(sections.into_iter().find(is_table)?)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::fill_in;
    use amy_codegen::Mode;
    use amy_common::target::Target;

    /// With its numbers filled in, a file is the one that clang makes if they are in the program from the start.
    #[test]
    fn objects_get_the_numbers_of_the_program() {
        let source = |[a, b, c]: [u32; 3]| {
            format!("declare void @g(ptr)
                define i64 @f(i64 %n) nounwind {{ %p = alloca [9 x i64] call void @g(ptr %p) [ \"deopt\"(i32 {a}) ] call void @g(ptr null) [ \"deopt\"(i32 {b}, i32 {a}, i32 {c}) ] ret i64 %n }}
                define void @h() nounwind {{ call void @f(i64 1) [ \"deopt\"(i32 {c}) ] ret void }}")
        };
        let file = std::env::temp_dir().join(format!("amy-places-{}.o", std::process::id()));
        for target in ["macos-arm64", "macos-x64", "linux-arm64", "linux-x64"].map(|name| Target::named(name).unwrap()) {
            let compile = |numbers| {
                let mut clang = crate::clang::command_for(Mode::Fast, target);
                crate::clang::finish(crate::clang::start(clang.arg("-c"), &file, &[]).unwrap(), &source(numbers)).unwrap();
                std::fs::read(&file).unwrap()
            };
            let (mut own, expected) = (compile([0, 1, 2]), compile([7, 70_000, 0]));
            let damaged = own[..own.len() / 2].to_vec();
            fill_in(&mut own, &[7, 70_000, 0]).unwrap();
            assert!(own == expected, "{}", target.triple());
            assert_eq!(fill_in(&mut own, &[7]), None, "it has a number for which there is no place");
            for length in 0..damaged.len() {
                fill_in(&mut damaged[..length].to_vec(), &[7, 70_000, 0]);
            }
        }
        std::fs::remove_file(&file).unwrap();
    }
}
