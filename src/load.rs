//! Runs an object file from memory, without an executable, as `tcc -run` and LLVM's JITLink do.
//!
//! macOS examines every new executable before its first start. That takes about 0.2 s, longer than compiling most
//! programs. It does not examine code that a process writes into its own memory. This only knows what the code
//! generator makes of Amy programs. Where there is anything else, `None` says that it takes an executable.
use crate::{build, look};
use std::convert::Infallible;
use std::ffi::{CStr, CString};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

/// Apple's processors protect memory in pages of this size.
const PAGE: usize = 16 << 10;

/// Runs a program in place of the compiler. `args` are the object file and then the arguments of the program.
pub fn run(args: &[&str]) -> Result<Infallible, String> {
    let object = args[0];
    let bytes = std::fs::read(object).map_err(|e| look::error(&format!("cannot read {object}: {e}")))?;
    if let Some((memory, code, main)) = load(&bytes) {
        drop(bytes);
        let args: Vec<CString> = args.iter().map(|a| CString::new(*a).expect("arguments contain no zero")).collect();
        // SAFETY: the code generator made the code, and `main` in `codegen.rs` has the type that `run` expects.
        let error = unsafe { memory.run(code, main, &args) };
        return Err(look::error(&format!("cannot run {object}: {error}")));
    }
    let executable = build::link(Path::new(object))?;
    let error = Command::new(&executable).args(&args[1..]).exec();
    Err(look::error(&format!("cannot run {}: {error}", executable.display())))
}

/// Everything the compiler cannot check.
mod memory {
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::io::Error;

    unsafe extern "C" {
        fn mmap(address: *mut c_void, size: usize, access: c_int, flags: c_int, file: c_int, offset: i64) -> *mut c_void;
        fn munmap(address: *mut c_void, size: usize) -> c_int;
        fn mprotect(address: *mut c_void, size: usize, access: c_int) -> c_int;
        fn sys_icache_invalidate(address: *mut c_void, size: usize);
        fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        fn signal(signal: c_int, action: usize) -> usize;
    }
    const READ_WRITE: c_int = 1 | 2;
    const READ_EXECUTE: c_int = 1 | 4;
    const PRIVATE_ANONYMOUS: c_int = 0x2 | 0x1000;
    const RTLD_NOW: c_int = 2;
    const DEFAULT: usize = 0;

    /// Whole pages of zeros that nothing else uses.
    pub struct Memory {
        start: *mut u8,
        size: usize,
    }

    impl Memory {
        pub fn new(size: usize) -> Option<Memory> {
            // SAFETY: asks for new memory, wherever there is some.
            let start = unsafe { mmap(std::ptr::null_mut(), size, READ_WRITE, PRIVATE_ANONYMOUS, -1, 0) };
            (start as isize != -1).then_some(Memory { start: start.cast(), size })
        }

        pub fn address(&self) -> u64 {
            self.start as u64
        }

        pub fn bytes(&mut self) -> &mut [u8] {
            // SAFETY: `new` got this many bytes, which are zero at first, and only `self` leads to them.
            unsafe { std::slice::from_raw_parts_mut(self.start, self.size) }
        }

        /// Makes the first `code` bytes executable instead of writable and runs the `main` in them. Returns only if
        /// that does not work.
        ///
        /// # Safety
        /// They have to be whole pages of valid code, with a C `main` at `main`.
        pub unsafe fn run(self, code: usize, main: usize, args: &[CString]) -> Error {
            let mut pointers: Vec<*const c_char> = args.iter().map(|a| a.as_ptr()).collect();
            pointers.push(std::ptr::null());
            // SAFETY: the pages are inside the memory, and the caller vouches for what is in them. Rust ignores
            // SIGPIPE and has its own SIGBUS and SIGSEGV; programs start with the defaults.
            unsafe {
                if mprotect(self.start.cast(), code, READ_EXECUTE) != 0 {
                    return Error::last_os_error();
                }
                sys_icache_invalidate(self.start.cast(), code);
                for number in [13, 10, 11] {
                    signal(number, DEFAULT);
                }
                let main: extern "C" fn(c_int, *const *const c_char) -> c_int = std::mem::transmute(self.start.add(main));
                std::process::exit(main(args.len() as c_int, pointers.as_ptr()))
            }
        }
    }

    impl Drop for Memory {
        fn drop(&mut self) {
            // SAFETY: `new` got it, and nothing that borrows it is left.
            unsafe { munmap(self.start.cast(), self.size) };
        }
    }

    pub struct Library(*mut c_void);

    /// The address of a C function in it.
    pub fn function(library: &Library, name: &CStr) -> Option<u64> {
        // SAFETY: the text ends with a zero, and nothing closes a library.
        let address = unsafe { dlsym(library.0, name.as_ptr()) };
        (!address.is_null()).then_some(address as u64)
    }

    /// Opens a library for as long as the process lasts.
    pub fn open(path: &CStr) -> Option<Library> {
        // SAFETY: the text ends with a zero. Only libraries that came with the system are opened.
        let library = unsafe { dlopen(path.as_ptr(), RTLD_NOW) };
        (!library.is_null()).then_some(Library(library))
    }
}
use memory::{Library, Memory};

/// A part of the object file that the program needs in memory.
struct Section {
    /// Where the object file assumes it, and where it is from the start of the memory.
    old: u64,
    new: usize,
    size: usize,
    /// Where it is in the file, unless it is all zeros.
    content: Option<usize>,
    relocations: usize,
    count: usize,
}

fn part(bytes: &[u8], at: usize, size: usize) -> Option<&[u8]> {
    bytes.get(at..at.checked_add(size)?)
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(part(bytes, at, 4)?.try_into().ok()?))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(part(bytes, at, 8)?.try_into().ok()?))
}

/// A number that counts or measures something in the file.
fn size_at(bytes: &[u8], at: usize) -> Option<usize> {
    u32_at(bytes, at).map(|n| n as usize)
}

/// Puts a program into memory. Returns that, how much of it is code, and where in it `main` is.
fn load(object: &[u8]) -> Option<(Memory, usize, usize)> {
    const ARM64_OBJECT: [u8; 16] = [0xcf, 0xfa, 0xed, 0xfe, 0x0c, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0];
    if !object.starts_with(&ARM64_OBJECT) {
        return None;
    }
    let (mut headers, mut table) = (Vec::new(), None);
    let mut libraries = vec![memory::open(c"/usr/lib/libSystem.B.dylib")?];
    let mut at = 32;
    for _ in 0..size_at(object, 16)? {
        let command = part(object, at, size_at(object, at + 4)?.max(8))?;
        match u32_at(command, 0)? {
            0x19 => headers.extend(part(command, 72, size_at(command, 64)?.checked_mul(80)?)?.as_chunks::<80>().0),
            2 => table = Some((size_at(command, 8)?, size_at(command, 12)?, size_at(command, 16)?)),
            0x2d => libraries.push(library(command)?),
            _ => {}
        }
        at += command.len();
    }
    let (symbols, symbol_count, names) = table?;
    let symbols = part(object, symbols, symbol_count.checked_mul(16)?)?;

    // The code, 16 bytes for every symbol, and from the next page on the data, which stays writable.
    let mut sections: Vec<Option<Section>> = Vec::new();
    sections.resize_with(headers.len(), || None);
    let code_size = place(&headers, &mut sections, b"__TEXT\0", 0)?;
    let jumps = code_size.next_multiple_of(16);
    let code = (jumps + symbol_count * 16).next_multiple_of(PAGE);
    let size = place(&headers, &mut sections, b"__DATA\0", code)?;
    // Where calls are in the source, for reports of failures.
    let size = place(&headers, &mut sections, b"__LLVM_STACKMAPS", size)?;
    // What describes the code to debuggers is not needed. Anything else is.
    let described = |header: &[u8; 80]| header[16..].starts_with(b"__DWARF\0") || header[16..].starts_with(b"__LD\0");
    if sections.iter().zip(&headers).any(|(section, header)| section.is_none() && !described(header)) {
        return None;
    }

    let mut memory = Memory::new(size)?;
    let base = memory.address();
    let bytes = memory.bytes();
    for section in sections.iter().flatten() {
        if let Some(content) = section.content {
            bytes[section.new..section.new + section.size].copy_from_slice(part(object, content, section.size)?);
        }
    }
    let mut main = None;
    let mut addresses = Vec::with_capacity(symbol_count);
    for (i, symbol) in symbols.as_chunks::<16>().0.iter().enumerate() {
        let name = CStr::from_bytes_until_nul(object.get(names + size_at(symbol, 0)?..)?).ok()?;
        let (kind, section, value) = (symbol[4] & 0x0e, symbol[5] as usize, u64_at(symbol, 8)?);
        addresses.push(if kind == 0x0e {
            // Those in sections that are not loaded have no address.
            sections.get(section.checked_sub(1)?)?.as_ref().map(|s| (base + s.new as u64).wrapping_add(value).wrapping_sub(s.old))
        } else {
            // The system is further away than a call reaches, so there is a jump to it nearby: `ldr x16, .+8`, `br x16`
            // and the address. C puts an underscore before every name, and `dlsym` does so by itself.
            let name = CStr::from_bytes_with_nul(name.to_bytes_with_nul().strip_prefix(b"_")?).ok()?;
            let jump = jumps + i * 16;
            bytes[jump..jump + 8].copy_from_slice(&0xd61f_0200_5800_0050_u64.to_le_bytes());
            let found = libraries.iter().find_map(|library| memory::function(library, name))?;
            bytes[jump + 8..jump + 16].copy_from_slice(&found.to_le_bytes());
            Some(base + jump as u64)
        });
        if name == c"_main" {
            main = addresses[i].and_then(|address| usize::try_from(address.checked_sub(base)?).ok());
        }
    }
    for section in sections.iter().flatten() {
        relocate(object, section, &addresses, base, bytes)?;
    }
    let main = main.filter(|main| *main < code_size && main % 4 == 0)?;
    Some((memory, code, main))
}

/// Opens the library that a linker option is about, if it is one of the system.
fn library(command: &[u8]) -> Option<Library> {
    // Here, clang would look for it in other folders first.
    if std::env::var_os("LIBRARY_PATH").is_some() {
        return None;
    }
    let mut texts = command.get(12..)?.split(|byte| *byte == 0);
    let first = std::str::from_utf8(texts.next()?).ok()?;
    let path = match (size_at(command, 8)?, first) {
        (1, option) => format!("/usr/lib/lib{}.dylib", option.strip_prefix("-l")?),
        (2, "-framework") => {
            let name = std::str::from_utf8(texts.next()?).ok()?;
            format!("/System/Library/Frameworks/{name}.framework/{name}")
        }
        _ => return None,
    };
    memory::open(&CString::new(path).ok()?)
}

/// Finds places for the sections of a segment, the first at `size` or after it. Returns where they end.
fn place(headers: &[&[u8; 80]], sections: &mut [Option<Section>], segment: &[u8], mut size: usize) -> Option<usize> {
    const ZEROS: u32 = 1;
    for (section, &header) in sections.iter_mut().zip(headers) {
        if !header[16..].starts_with(segment) {
            continue;
        }
        let kind = u32_at(header, 64)? & 0xff;
        // Besides zeros: anything, texts, and numbers of 4, 8 and 16 bytes. Not variables of threads, nor functions to
        // call before `main`.
        if !matches!(kind, 0 | ZEROS | 2 | 3 | 4 | 14) {
            return None;
        }
        let align = 1usize.checked_shl(u32_at(header, 52)?).filter(|align| *align <= PAGE)?;
        let new = size.next_multiple_of(align);
        let length = usize::try_from(u64_at(header, 40)?).ok().filter(|length| *length <= u32::MAX as usize)?;
        size = new + length;
        *section = Some(Section {
            old: u64_at(header, 32)?,
            new,
            size: length,
            content: if kind == ZEROS { None } else { Some(size_at(header, 48)?) },
            relocations: size_at(header, 56)?,
            count: size_at(header, 60)?,
        });
    }
    Some(size)
}

/// Writes the addresses that were unknown when a section was compiled into it.
fn relocate(object: &[u8], section: &Section, addresses: &[Option<u64>], base: u64, bytes: &mut [u8]) -> Option<()> {
    const ADDRESS: u32 = 0;
    /// Eight bytes, for a symbol, and not relative to where they are.
    const WHOLE: u32 = 0xe;
    const CALL: u32 = 2;
    const PAGE_OF: u32 = 3;
    const OFFSET_IN_PAGE: u32 = 4;
    const ADDEND: u32 = 10;
    let mut addend = 0;
    for relocation in part(object, section.relocations, section.count.checked_mul(8)?)?.as_chunks::<8>().0 {
        let what = u32_at(relocation, 4)?;
        let (symbol, kind) = (what as usize & 0xff_ffff, what >> 28);
        if kind == ADDEND {
            // Belongs to the next one. A number of 24 bits that may be negative.
            addend = i64::from((what << 8) as i32 >> 8);
            continue;
        }
        let at = section.new + size_at(relocation, 0)?;
        let target = (*addresses.get(symbol)?)?.wrapping_add_signed(std::mem::take(&mut addend));
        if kind == ADDRESS {
            if what >> 24 & 0xf != WHOLE {
                return None;
            }
            let address = u64_at(bytes, at)?.wrapping_add(target);
            bytes[at..at + 8].copy_from_slice(&address.to_le_bytes());
            continue;
        }
        let instruction = u32_at(bytes, at)?;
        let place = base + at as u64;
        let changed = match kind {
            CALL => instruction & 0xfc00_0000 | signed(target.wrapping_sub(place) as i64 >> 2, 26)?,
            PAGE_OF => {
                let pages = signed((target >> 12).wrapping_sub(place >> 12) as i64, 21)?;
                instruction & 0x9f00_001f | (pages & 3) << 29 | pages >> 2 << 5
            }
            OFFSET_IN_PAGE => {
                // Loads and stores count in units of what they move: 1, 2, 4, 8 or 16 bytes.
                let unit = match instruction {
                    i if i & 0x3b00_0000 != 0x3900_0000 => 0,
                    i if i & 0xc480_0000 == 0x0480_0000 => 4,
                    i => i >> 30,
                };
                let offset = target as u32 & 0xfff;
                if !offset.is_multiple_of(1 << unit) {
                    return None;
                }
                instruction & !(0xfff << 10) | offset >> unit << 10
            }
            _ => return None,
        };
        bytes[at..at + 4].copy_from_slice(&changed.to_le_bytes());
    }
    Some(())
}

/// The lowest `bits` of a number, if they are enough for it and its sign.
fn signed(number: i64, bits: u32) -> Option<u32> {
    let limit = 1 << (bits - 1);
    (-limit..limit).contains(&number).then_some(number as u32 & ((1 << bits) - 1))
}

#[cfg(test)]
mod tests {
    /// Changes every byte of the headers, symbols and relocations of an object in several ways.
    #[test]
    fn damaged_objects_are_no_reason_to_crash() {
        let source = "define internal i32 @f(i32 %x) noinline nounwind { ret i32 %x }
            @g = internal global [9 x i64] zeroinitializer
            @table = private constant [2 x ptr] [ptr @g, ptr getelementptr (i8, ptr @g, i64 8)]
            declare i64 @write(i32, ptr, i64)
            define i32 @main() nounwind { %i = call i64 @write(i32 1, ptr @g, i64 0) %p = getelementptr ptr, ptr @table, i64 %i %q = load ptr, ptr %p %n = call i64 @write(i32 1, ptr %q, i64 0) %r = call i32 @f(i32 0) ret i32 %r }";
        let object = std::env::temp_dir().join(format!("amy-load-{}.o", std::process::id()));
        let mut clang = crate::build::clang(crate::build::Mode::Quick);
        crate::build::finish(crate::build::start(clang.arg("-c"), &object, &[]).unwrap(), source).unwrap();
        let whole = std::fs::read(&object).unwrap();
        std::fs::remove_file(&object).unwrap();
        assert!(super::load(&whole).is_some());
        assert!(super::load(&whole[..whole.len() / 2]).is_none());
        for at in 0..whole.len() {
            super::load(&whole[..at]);
            for value in [0, 1, 0x7f, 0x80, 0xff, whole[at] ^ 1, whole[at] ^ 0x10] {
                let mut damaged = whole.clone();
                damaged[at] = value;
                super::load(&damaged);
            }
        }
    }
}
