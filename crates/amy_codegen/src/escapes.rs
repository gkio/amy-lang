//! What `std/json.amy` needs to put escapes into a text quickly.
use std::fmt::Write;

/// `amy_escaped`: a table of what each byte becomes in a text of JSON. That is up to six bytes, and in the highest eight bits how
/// many more than one.
pub fn table() -> String {
    let all: Vec<String> = (0..=255).map(|byte| format!("i64 {}", escaped(byte))).collect();
    let all = all.join(", ");
    format!("@amy.escaped = private unnamed_addr constant [256 x i64] [{all}]\ndefine internal ptr @amy_escaped() alwaysinline nounwind {{\n  ret ptr @amy.escaped\n}}\n")
}

fn escaped(byte: u8) -> u64 {
    let text = match byte {
        8 => b"\\b".to_vec(),
        9 => b"\\t".to_vec(),
        10 => b"\\n".to_vec(),
        12 => b"\\f".to_vec(),
        13 => b"\\r".to_vec(),
        0..32 => format!("\\u{byte:04x}").into_bytes(),
        b'"' | b'\\' => vec![b'\\', byte],
        _ => vec![byte],
    };
    let mut word = [0; 8];
    word[..text.len()].copy_from_slice(&text);
    word[7] = text.len() as u8 - 1;
    u64::from_le_bytes(word)
}

/// `amy_widen`: copies 16 bytes with a backslash in front of each that `special` has a bit for, and says how many those were. Or
/// -1, and then nothing is copied: one of them has no name of a single letter. It has no branch that depends on where those are.
/// On ARM only: every x86-64 has to do, and the older ones cannot move bytes by a table.
pub fn widen(arm: bool) -> String {
    if arm { WIDEN.replace("ORDERS", &orders()) } else { NEVER.to_string() }
}

/// For each mask of 8 bytes, which byte goes where if there is a backslash in front of those that the mask has a bit for. 255
/// stands for the backslash.
fn orders() -> String {
    let mut rows = String::new();
    for mask in 0..256 {
        let mut order = [255; 16];
        let mut to = 0;
        for byte in 0..8 {
            to += mask >> byte & 1;
            order[to] = byte;
            to += 1;
        }
        rows.push_str(if mask == 0 { "[16 x i8] c\"" } else { ", [16 x i8] c\"" });
        for byte in order {
            write!(rows, "\\{byte:02X}").unwrap();
        }
        rows.push('"');
    }
    rows
}

const NEVER: &str = "define internal i64 @amy_widen(ptr %to, ptr %from, i64 %special) alwaysinline nounwind {
  ret i64 -1
}
";
/// `tbl` gives 0 for a byte that has no letter, and `tbx` leaves the backslash that was there for a place that does not exist.
const WIDEN: &str = "@amy.orders = private unnamed_addr constant [256 x [16 x i8]] [ORDERS], align 16
define internal i64 @amy_widen(ptr %to, ptr %from, i64 %special) alwaysinline nounwind {
  %bytes = load <16 x i8>, ptr %from, align 1
  %control = icmp ult <16 x i8> %bytes, <i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32>
  %names = call <16 x i8> @llvm.aarch64.neon.tbl1.v16i8(<16 x i8> <i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 98, i8 116, i8 110, i8 0, i8 102, i8 114, i8 0, i8 0>, <16 x i8> %bytes)
  %letters = select <16 x i1> %control, <16 x i8> %names, <16 x i8> %bytes
  %least = call i8 @llvm.vector.reduce.umin.v16i8(<16 x i8> %letters)
  %nameless = icmp eq i8 %least, 0
  br i1 %nameless, label %end, label %copy, !prof !5
copy:
  %low = and i64 %special, 255
  %low.at = getelementptr inbounds [256 x [16 x i8]], ptr @amy.orders, i64 0, i64 %low
  %low.order = load <16 x i8>, ptr %low.at, align 16
  %low.wide = call <16 x i8> @llvm.aarch64.neon.tbx1.v16i8(<16 x i8> <i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92>, <16 x i8> %letters, <16 x i8> %low.order)
  store <16 x i8> %low.wide, ptr %to, align 1
  %high = lshr i64 %special, 8
  %high.at = getelementptr inbounds [256 x [16 x i8]], ptr @amy.orders, i64 0, i64 %high
  %high.order = load <16 x i8>, ptr %high.at, align 16
  %high.letters = shufflevector <16 x i8> %letters, <16 x i8> poison, <16 x i32> <i32 8, i32 9, i32 10, i32 11, i32 12, i32 13, i32 14, i32 15, i32 8, i32 9, i32 10, i32 11, i32 12, i32 13, i32 14, i32 15>
  %high.wide = call <16 x i8> @llvm.aarch64.neon.tbx1.v16i8(<16 x i8> <i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92>, <16 x i8> %high.letters, <16 x i8> %high.order)
  %low.count = call i64 @llvm.ctpop.i64(i64 %low)
  %high.start = add i64 %low.count, 8
  %high.to = getelementptr inbounds i8, ptr %to, i64 %high.start
  store <16 x i8> %high.wide, ptr %high.to, align 1
  %count = call i64 @llvm.ctpop.i64(i64 %special)
  br label %end
end:
  %result = phi i64 [ -1, %0 ], [ %count, %copy ]
  ret i64 %result
}
declare <16 x i8> @llvm.aarch64.neon.tbx1.v16i8(<16 x i8>, <16 x i8>, <16 x i8>)
declare i8 @llvm.vector.reduce.umin.v16i8(<16 x i8>)
declare i64 @llvm.ctpop.i64(i64)
";
