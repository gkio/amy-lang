//! Compares what whole numbers can do with Rust, for all ten kinds of operations on all eight types.
use std::fmt::{Display, Write};
use std::path::Path;
use std::process::Command;

const PROGRAM: &str = r#"
import { readFile } from "fs"
import { args } from "process"

function show<T>(n: T | null): string { return n == null ? "-" : `${n}` }
function all<T>(a: T, b: T, mut out: string) {
  out += show(a.checkedAdd(b)); out += " "; out += show(a.checkedSub(b)); out += " "; out += show(a.checkedMul(b))
  out += ` ${a.saturatingAdd(b)} ${a.saturatingSub(b)} ${a.saturatingMul(b)}`
  out += ` ${a.countOnes()} ${a.rotateLeft(b as i64)} ${a.rotateRight(b as i64)} ${a + b}\n`
}
const text = try readFile(args()[0])
let numbers: u64[] = []
for (let at = 0; at < text.length; at += 8) {
  let bits: u64 = 0
  for (let i = 7; i >= 0; i--) bits = (bits << 8) | text[at + i]
  numbers.push(bits)
}
let out = ""
for (let i = 0; i < numbers.length; i += 2) {
  const a = numbers[i]
  const b = numbers[i + 1]
  all(a as i8, b as i8, mut out); all(a as u8, b as u8, mut out)
  all(a as i16, b as i16, mut out); all(a as u16, b as u16, mut out)
  all(a as i32, b as i32, mut out); all(a as u32, b as u32, mut out)
  all(a as i64, b as i64, mut out); all(a, b, mut out)
}
print(out)
"#;

fn show(n: Option<impl Display>) -> String {
    n.map_or("-".into(), |n| n.to_string())
}

macro_rules! expect {
    ($out:ident, $a:ident, $b:ident, $($ty:ty)*) => {$(
        let (a, b) = ($a as $ty, $b as $ty);
        let places = (b as i64).rem_euclid(<$ty>::BITS as i64) as u32;
        let checked = [a.checked_add(b), a.checked_sub(b), a.checked_mul(b)].map(show).join(" ");
        let (add, sub, mul) = (a.saturating_add(b), a.saturating_sub(b), a.saturating_mul(b));
        writeln!($out, "{checked} {add} {sub} {mul} {} {} {} {}", a.count_ones(), a.rotate_left(places), a.rotate_right(places), a.wrapping_add(b)).unwrap();
    )*};
}

#[test]
fn whole_numbers_do_what_rust_does() {
    // All pairs of 8 bits, then all pairs around the ends of each type, then others.
    let mut pairs: Vec<(u64, u64)> = (0..1 << 16).map(|n| (n >> 8, n & 255)).collect();
    let mut near = Vec::new();
    for shift in [0, 7, 8, 15, 16, 31, 32, 63] {
        near.extend([-2i64, -1, 0, 1, 2].iter().flat_map(|off| [(1u64 << shift).wrapping_add_signed(*off), (1u64 << shift).wrapping_neg().wrapping_add_signed(*off)]));
    }
    // The largest squares that have room.
    near.extend([3037000499, 3037000500, 4294967295, 46340, 46341, 65535]);
    pairs.extend(near.iter().flat_map(|a| near.iter().map(move |b| (*a, *b))));
    let mut seed = 27u64;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed.wrapping_mul(0x2545_f491_4f6c_dd1d) >> (seed % 64)
    };
    pairs.extend((0..20_000).map(|_| (random(), random())));

    let mut expected = String::new();
    for (a, b) in &pairs {
        let (a, b) = (*a, *b);
        expect!(expected, a, b, i8 u8 i16 u16 i32 u32 i64 u64);
    }
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("integers");
    std::fs::create_dir_all(&folder).unwrap();
    let (source, input) = (folder.join("main.amy"), folder.join("input"));
    std::fs::write(&source, PROGRAM).unwrap();
    std::fs::write(&input, pairs.iter().flat_map(|(a, b)| [a.to_le_bytes(), b.to_le_bytes()].concat()).collect::<Vec<_>>()).unwrap();
    let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
    let output = amy.env("XDG_CACHE_HOME", env!("CARGO_TARGET_TMPDIR")).arg("run").arg(&source).arg(&input).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let printed = String::from_utf8(output.stdout).unwrap();
    assert_eq!(printed.trim_end().lines().count(), pairs.len() * 8);
    for (i, (line, right)) in printed.lines().zip(expected.lines()).enumerate() {
        assert_eq!(line, right, "{:?} as {}", pairs[i / 8], ["i8", "u8", "i16", "u16", "i32", "u32", "i64", "u64"][i % 8]);
    }
}
