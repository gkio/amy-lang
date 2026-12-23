//! Prints many floating-point numbers and compares the digits with those Rust finds. Both promise the
//! fewest that read back as the same number, and the closest if there are several.
use std::fmt::LowerExp;
use std::path::Path;
use std::process::Command;
use std::str::FromStr;

/// Prints the numbers whose bits are in a file, 8 bytes each.
const PROGRAM: &str = r#"
import { readFile } from "fs";
import { args } from "process";

const list = args();
const text = readFile(list[0]) ?? "";
for (let at = 0; at < text.length; at += 8) {
  let bits: u64 = 0;
  for (let i = 7; i >= 0; i--) bits = (bits << 8) | text[at + i];
  let half = bits as u32;
  unsafe {
    if (list[1] == "f64") print((__address(bits) as Ptr<f64>)[0]);
    else print((__address(half) as Ptr<f32>)[0]);
  }
}
"#;

/// The number as JavaScript writes it, given that Rust's digits are right.
fn expected<F: LowerExp + FromStr + PartialEq>(x: F) -> String {
    let shortest = format!("{x:e}");
    let Some((digits, _)) = shortest.split_once('e') else { return shortest.replace("inf", "Infinity") };
    // Exactly between two equally short decimals, Rust takes the larger and JavaScript the even one,
    // which is also what Rust does when told how many digits to print.
    let after = digits.split_once('.').map_or(0, |(_, after)| after.len());
    let even = format!("{x:.after$e}");
    let text = if even.parse().is_ok_and(|back: F| back == x) { even } else { shortest };

    let (sign, text) = text.strip_prefix('-').map_or(("", &text[..]), |rest| ("-", rest));
    let (mantissa, exponent) = text.split_once('e').unwrap();
    let (digits, exponent) = (mantissa.replace('.', ""), exponent.parse::<i32>().unwrap());
    let number = match exponent + 1 {
        _ if digits == "0" => return digits,
        point @ 22.. => format!("{mantissa}e+{}", point - 1),
        point @ 1.. if digits.len() <= point as usize => format!("{digits:0<0$}", point as usize),
        point @ 1.. => format!("{}.{}", &digits[..point as usize], &digits[point as usize..]),
        point @ -5.. => format!("0.{}{digits}", "0".repeat(-point as usize)),
        point => format!("{mantissa}e{}", point - 1),
    };
    format!("{sign}{number}")
}

/// Numbers next to every border the algorithm has, and random ones.
fn inputs(fraction: u32, exponents: u64, bits: impl Fn(f64) -> u64) -> Vec<u64> {
    let mut all = vec![0, 1, 2, 3];
    // Every power of two, where the float below is closer than the one above. The last is infinity.
    all.extend((0..=exponents).map(|exponent| exponent << fraction));
    // Those that need only the lowest bits of the fraction, below the smallest normal number.
    all.extend((0..fraction).map(|n| 1 << n));
    // Where whole numbers stop being exact, short decimals, and where the notation changes.
    all.extend([24, 53, 63, 64].map(|n| bits(2f64.powi(n))));
    all.extend((1..2000).map(|k| bits(k as f64 / 100.0)));
    all.extend((-30..30).map(|n| bits(10f64.powi(n))));
    all.extend(all.clone().iter().flat_map(|x| [x.saturating_sub(1), x + 1]));
    let mut state = 88172645463325252u64;
    all.extend((0..20_000).map(|_| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    }));
    let sign = (exponents + 1) << fraction;
    all.extend(all.clone().iter().step_by(7).map(|x| x ^ sign));
    all
}

fn compare(kind: &str, bits: &[u64], expected: impl Fn(u64) -> String) {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("floats-{kind}"));
    std::fs::create_dir_all(&folder).unwrap();
    let (program, file) = (folder.join("main.amy"), folder.join("bits"));
    std::fs::write(&program, PROGRAM).unwrap();
    std::fs::write(&file, bits.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_amy")).arg("run").arg(&program).arg(&file).arg(kind).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let printed = String::from_utf8(output.stdout).unwrap();
    assert_eq!(printed.lines().count(), bits.len());
    let wrong: Vec<String> = printed.lines().zip(bits).filter_map(|(line, x)| {
        let right = expected(*x);
        (line != right).then(|| format!("{x:#x}: {line} instead of {right}"))
    }).collect();
    assert!(wrong.is_empty(), "{} of {} are wrong, such as\n{}", wrong.len(), bits.len(), wrong[..wrong.len().min(10)].join("\n"));
}

#[test]
fn f64_prints_like_rust() {
    compare("f64", &inputs(52, 2047, f64::to_bits), |x| expected(f64::from_bits(x)));
}

#[test]
fn f32_prints_like_rust() {
    compare("f32", &inputs(23, 255, |x| (x as f32).to_bits() as u64), |x| expected(f32::from_bits(x as u32)));
}
