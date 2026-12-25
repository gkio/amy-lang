//! Prints and reads many floating-point numbers and compares the results with Rust's. Both promise to
//! print the fewest digits that read back as the same number, and the closest if there are several.
use std::fmt::{Debug, LowerExp};
use std::path::Path;
use std::process::Command;
use std::str::FromStr;

/// Prints the numbers whose bits are in a file, 8 bytes each.
const PRINT: &str = r#"
import { readFile } from "fs";
import { args } from "process";

const text = try readFile(args()[0]);
for (let at = 0; at < text.length; at += 8) {
  let bits: u64 = 0;
  for (let i = 7; i >= 0; i--) bits = (bits << 8) | text[at + i];
  let half = bits as u32;
  unsafe { print((__address(FLOAT)[0]); }
}
"#;

/// Prints the bits of the number on each line of a file.
const READ: &str = r#"
import { readFile } from "fs";
import { args } from "process";

for (const line of (try readFile(args()[0])).split("\n")) {
  const x = parseFloat(line);
  if (x == null) { print("null"); continue; }
  let number = x;
  unsafe { print((__address(number) as Ptr<u64>)[0]); }
}
"#;

fn run(name: &str, program: &str, input: &[u8]) -> Vec<String> {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&folder).unwrap();
    let (source, file) = (folder.join("main.amy"), folder.join("input"));
    std::fs::write(&source, program).unwrap();
    std::fs::write(&file, input).unwrap();
    let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
    let output = amy.env("XDG_CACHE_HOME", env!("CARGO_TARGET_TMPDIR")).arg("run").arg(&source).arg(&file).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap().lines().map(String::from).collect()
}

/// Every processor gives the same floats: nothing joins `a * b + c`, which would round once instead of twice.
#[test]
fn are_the_same_on_every_processor() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("processors");
    std::fs::create_dir_all(&folder).unwrap();
    let (source, program) = (folder.join("main.amy"), folder.join("main"));
    // With one rounding, `a * a - b` is what the product has lost, and not 0.
    let text = r#"
import { fma } from "math"
import { args } from "process"
const n = args().length as f64
const a = 1.0 + n / 134217729.0
const b = a * a
print(a * a - b)
print(fma(a, a, -b) == 0.0)
let xs: f64[8]
for (let i = 0; i < 8; i++) xs[i] = a + (i as f64) / 3.0
let sum = 0.0
for (const x of xs) sum = sum * x + a
for (let i = 0; i < 8; i++) xs[i] = xs[i] * xs[i] + sum
print(xs)
"#;
    std::fs::write(&source, text).unwrap();
    let portable = if cfg!(target_arch = "aarch64") { "generic" } else { "x86-64" };
    let results = [None, Some(portable), Some("native")].map(|cpu| {
        let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
        let built = amy.arg("build").args(cpu.map(|cpu| format!("--cpu={cpu}"))).arg(&source).arg("-o").arg(&program).output().unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        String::from_utf8(Command::new(&program).arg("one").output().unwrap().stdout).unwrap()
    });
    assert!(results[0].starts_with("0\nfalse\n"), "{}", results[0]);
    assert!(results.iter().all(|result| *result == results[0]), "{results:?}");

    let unknown = Command::new(env!("CARGO_BIN_EXE_amy")).args(["build", "--cpu=nonsense"]).arg(&source).arg("-o").arg(&program).output().unwrap();
    assert!(!unknown.status.success() && String::from_utf8_lossy(&unknown.stderr).contains("nonsense"));
}

fn compare<T: Debug>(inputs: &[T], results: &[String], expected: impl Fn(&T) -> String) {
    assert_eq!(inputs.len(), results.len());
    let wrong: Vec<String> = inputs.iter().zip(results).filter_map(|(input, result)| {
        let right = expected(input);
        (*result != right).then(|| format!("{input:?}: {result} instead of {right}"))
    }).collect();
    assert!(wrong.is_empty(), "{} of {} are wrong, such as\n{}", wrong.len(), inputs.len(), wrong[..wrong.len().min(10)].join("\n"));
}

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

fn to_bytes(bits: &[u64]) -> Vec<u8> {
    bits.iter().flat_map(|x| x.to_le_bytes()).collect()
}

#[test]
fn f64_prints_like_rust() {
    let bits = inputs(52, 2047, f64::to_bits);
    compare(&bits, &run("print-f64", &PRINT.replace("FLOAT", "bits) as Ptr<f64>"), &to_bytes(&bits)), |x| expected(f64::from_bits(*x)));
}

#[test]
fn f32_prints_like_rust() {
    let bits = inputs(23, 255, |x| (x as f32).to_bits() as u64);
    compare(&bits, &run("print-f32", &PRINT.replace("FLOAT", "half) as Ptr<f32>"), &to_bytes(&bits)), |x| expected(f32::from_bits(*x as u32)));
}

#[test]
fn text_reads_like_rust() {
    let numbers = inputs(52, 2047, f64::to_bits).into_iter().map(f64::from_bits).filter(|x| x.is_finite());
    let mut texts: Vec<String> = numbers.flat_map(|x| [expected(x), format!("{x:.3e}"), format!("{x:.40e}")]).collect();
    // Exactly halfway between two floats, and just beside it.
    for n in (1u64 << 53..).step_by(997).take(2000) {
        texts.extend([format!("{}", 2 * n + 1), format!("{}.0000000000000000000001", 2 * n + 1), format!("{}e-30", 2 * n + 1)]);
    }
    texts.extend(["0", "-0", "+5", ".5", "5.", "00012.50", "1E5", "1e+5", "1e400", "1e-400", "0.000000000000000000000000000000001"].map(String::from));
    // Exponents that no `i64` holds.
    texts.extend(["1e99999999999999999999", "-1e99999999999999999999", "1e-99999999999999999999", "0e99999999999999999999"].map(String::from));
    compare(&texts, &run("read-f64", READ, texts.join("\n").as_bytes()), |text| text.parse::<f64>().unwrap().to_bits().to_string());

    let not_numbers = ["", ".", "-", "e5", "1e", "1e+", "1.2.3", "0x10", "inf", "nan", " 1", "1 ", "1,5", "--1", "1e5.5"];
    assert_eq!(run("read-other", READ, not_numbers.join("\n").as_bytes()), not_numbers.map(|_| "null"));
}
