//! Hands a program that one process translated to another one, which runs it. That one has everything at other addresses.
use super::{Image, Translation, link, system};
use amy_codegen::Generated;
use amy_system::memory::{self, Libraries, Memory};
use std::convert::Infallible;
use std::ffi::CString;

/// How many numbers it begins with.
const HEAD: usize = 8;

/// Packs a translated program for `run`. Fails if that could not run it.
pub fn pack(translation: Translation, Generated { libraries, places, .. }: &Generated) -> Result<Vec<u8>, String> {
    if !memory::can_have_code() {
        return Err("the system does not run code from memory".into());
    }
    let system_libraries = Libraries::open(libraries).ok_or("a library is not one of the system")?;
    let unit = translation.finish()?;
    let mut memory = Vec::new();
    let room = &mut memory;
    let (image, bytes) = link(&unit, places, move |size| {
        *room = vec![0; size];
        Some(&mut room[..])
    })?;
    let mut needed = vec![false; unit.globals.names.len()];
    image.others.iter().for_each(|(_, name)| needed[*name as usize] = true);
    let missing = |(name, needed): &(usize, bool)| *needed && system(unit.name(*name as u32), |name| system_libraries.function(name)).is_none();
    if let Some((name, _)) = needed.into_iter().enumerate().find(missing) {
        return Err(format!("{} is missing", unit.name(name as u32)));
    }
    let libraries = libraries.join("\n");
    let names = unit.globals.names.join(&b'\n');
    let head: [usize; HEAD] = [image.machine, image.code, image.size, image.mains[0], image.own.len(), image.others.len(), libraries.len(), names.len()];
    let others = image.others.iter().flat_map(|(at, name)| [*at, *name]);
    let numbers = head.into_iter().map(|number| number as u32).chain(image.own.iter().copied()).chain(others);
    let mut packed: Vec<u8> = numbers.flat_map(u32::to_le_bytes).collect();
    for part in [libraries.as_bytes(), &names, &bytes[..image.code]] {
        packed.extend_from_slice(part);
    }
    Ok(packed)
}

/// Runs what `pack` of the same version made, in place of this process.
pub fn run(packed: Vec<u8>, args: &[CString]) -> Result<Infallible, String> {
    let (image, memory) = unpack(&packed).ok_or("it is not complete")??;
    drop(packed);
    let code = memory.into_code(image.code).map_err(|e| e.to_string())?;
    memory::default_signals();
    // SAFETY: `translate` made the code, and `main` in `amy_codegen` has the type that this expects.
    std::process::exit(unsafe { code.run(image.mains[0], args) })
}

/// Puts the program into memory. `None` if a part of it is missing.
fn unpack(mut packed: &[u8]) -> Option<Result<(Image, Memory), String>> {
    let mut take = |size: usize| packed.split_off(..size);
    let numbers = |bytes: &[u8]| -> Vec<u32> { bytes.as_chunks().0.iter().map(|number| u32::from_le_bytes(*number)).collect() };
    let head: Vec<usize> = numbers(take(4 * HEAD)?).into_iter().map(|number| number as usize).collect();
    let [machine, code, size, main, own, others, libraries, names] = head[..] else { return None };
    let own = numbers(take(4 * own)?);
    let others = numbers(take(8 * others)?).as_chunks().0.iter().map(|[at, name]| (*at, *name)).collect();
    let libraries: Vec<String> = str::from_utf8(take(libraries)?).ok()?.lines().map(String::from).collect();
    let names: Vec<&[u8]> = take(names)?.split(|byte| *byte == b'\n').collect();
    let content = take(code)?;
    let image = Image { machine, code, size, mains: vec![main], own, others };
    let mut memory = Memory::new(size)?;
    let start = memory.address();
    memory.bytes()[..code].copy_from_slice(content);
    let libraries = Libraries::open(&libraries)?;
    let settled = image.settle(memory.bytes(), start, &names, |name| system(name, |name| libraries.function(name)));
    Some(settled.map(|()| (image, memory)))
}
