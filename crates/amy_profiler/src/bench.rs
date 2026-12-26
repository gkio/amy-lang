//! `amy bench`: runs a program that compares functions with `std/bench.amy`, and says what came out.
use super::compare::{judge, median};
use amy_codegen::Mode;
use amy_common::look::{self, BOLD, CYAN, INDENT, MUTED, PURPLE, RESET};
use amy_common::stack::on_big_stack;
use amy_driver::{Input, cache};
use serde_json::Value;
use std::fmt::Write;
use std::io::{BufRead, BufReader};
use std::process::{ExitCode, Stdio};
use std::time::SystemTime;

/// Less can come from where the code happens to be in memory. So all of the interval has to be beyond it, as in Criterion: a middle beyond
/// it with an end below is what two equal functions show now and then.
const THRESHOLD: f64 = 0.02;

pub fn bench(file: &str, args: &[&str]) -> Result<ExitCode, String> {
    let failed = |e| look::error(&format!("cannot run {file}: {e}"));
    let compiled = on_big_stack(|| amy_driver::compile(Input::File(file), Mode::Fast, &mut Vec::new()))?;
    // Nothing that the program prints itself can look like a result.
    let mark = format!("{:016x} ", cache::hash(&(SystemTime::now(), std::process::id())));
    let mut program = cache::Programs::new(Mode::Fast)?.program(&compiled)?;
    let mut program = program.args(args).env("AMY_BENCH", &mark).stdout(Stdio::piped()).spawn().map_err(failed)?;
    let mut compared = false;
    for line in BufReader::new(program.stdout.take().expect("it is piped")).split(b'\n') {
        let line = String::from_utf8_lossy(&line.map_err(failed)?).into_owned();
        match line.strip_prefix(&mark).map(serde_json::from_str) {
            Some(Ok(measured)) => {
                look::show(&report(&measured));
                compared = true;
            }
            _ => println!("{line}"),
        }
    }
    let ended = program.wait().map_err(failed)?;
    if ended.success() && !compared {
        return Err(look::error(&format!("{file} compares nothing\ncall `compare` of the module `bench`")));
    }
    Ok(ExitCode::from(ended.code().map_or(1, |code| code as u8)))
}

/// What one function needed for a call, on average in each batch, in order.
fn per_call(side: &Value, unit: &str) -> Vec<f64> {
    let calls = side["calls"].as_f64().unwrap_or(1.0);
    let mut each: Vec<f64> = side[unit].as_array().into_iter().flatten().filter_map(Value::as_f64).map(|n| n / calls).collect();
    each.sort_by(f64::total_cmp);
    each
}

fn report(measured: &Value) -> String {
    let sides = &measured["sides"];
    // Cycles do not depend on how fast the processor runs at the moment, nor on what else runs. Not every computer has them.
    let counted = (0..4).all(|side| per_call(&sides[side], "cycles").first().is_some_and(|least| *least > 0.0));
    let (unit, short) = if counted { ("cycles", "cycles") } else { ("nanoseconds", "ns") };
    let [a, b] = [0, 1].map(|side| per_call(&sides[side], unit));
    let names = [0, 1].map(|side| look::escape(sides[side]["name"].as_str().unwrap_or_default()));
    let wide = names.iter().map(|name| name.chars().count()).max().unwrap_or(0);
    // Its first line. What comes after that is the line of source.
    let place = look::escape(measured["place"].as_str().and_then(|place| place.lines().next()).unwrap_or_default());
    let mut text = format!("{PURPLE}bench{RESET} {BOLD}{}{RESET} and {BOLD}{}{RESET} {MUTED}{place}{RESET}\n", names[0], names[1]);
    let mut nothing = Vec::new();
    for (side, each) in [&a, &b].into_iter().enumerate() {
        let nanoseconds = median(&per_call(&sides[side], "nanoseconds"));
        let [low, high] = [each[each.len() / 4], each[each.len() - 1 - each.len() / 4]].map(number);
        let time = if counted { format!(", {} ns", number(nanoseconds)) } else { String::new() };
        let _ = writeln!(text, "{INDENT}{:wide$}  {CYAN}{}{RESET} {short} a call{time} {MUTED}(half of {} batches of {} calls: {low} to {high}){RESET}", names[side], number(median(each)), each.len(), sides[side]["calls"]);
        let idle = if sides[side]["chained"] == true { 2 } else { 3 };
        if undisturbed(each) < undisturbed(&per_call(&sides[idle], unit)) * 1.1 {
            nothing.push(&names[side]);
        }
    }
    let fastest = undisturbed(&b) / undisturbed(&a) - 1.0;
    let judged = judge(a, b, THRESHOLD);
    let [low, high] = [0, 1].map(|end| judged["change_95"][end].as_f64().unwrap_or(0.0));
    let change = judged["change"].as_f64().unwrap_or(0.0) * 100.0;
    let said = said(names[1].as_ref(), [low, high], change, fastest);
    let [low, high] = [low, high].map(|end| end * 100.0);
    let _ = writeln!(text, "{INDENT}{BOLD}{said}{RESET} {MUTED}({low:+.1} % to {high:+.1} %, 95 % sure){RESET}");
    for name in nothing {
        let _ = writeln!(text, "{INDENT}{name} takes no longer than a function that does nothing, so LLVM may have removed its work");
    }
    text
}

/// The time of a batch that hardly anything else came between, of batches in order. Whatever else runs on the computer only makes
/// them slower. If it meets one of two equal functions more often, their medians differ, but not this.
fn undisturbed(each: &[f64]) -> f64 {
    each[each.len() / 10]
}

/// What the interval of a change means, whose middle is `change` percent. `fastest` is the change of the undisturbed batches.
fn said(name: &str, [low, high]: [f64; 2], change: f64, fastest: f64) -> String {
    if high.max(fastest) <= -THRESHOLD {
        format!("{name} needs {:.1} % less", -change)
    } else if low.min(fastest) >= THRESHOLD {
        format!("{name} needs {change:.1} % more")
    } else if low > -THRESHOLD && high < THRESHOLD {
        "both need the same".into()
    } else if low > 0.0 || high < 0.0 {
        "not clear, this can come from what else runs or from where the code is in memory".into()
    } else {
        "not clear, the numbers differ too much each time".into()
    }
}

/// Three digits that say something.
fn number(n: f64) -> String {
    let digits = (2 - n.max(1e-3).log10().floor() as i32).clamp(0, 3) as usize;
    format!("{n:.digits$}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The ends are those of two equal functions, measured on computers of others. Each middle is beyond the threshold.
    #[test]
    fn equal_functions_are_not_called_different() {
        for (ends, change) in [([0.019, 0.042], 3.2), ([0.007, 0.055], 3.2), ([0.014, 0.053], 3.4), ([-0.039, -0.01], -2.4), ([-0.049, -0.008], -2.8)] {
            assert!(said("other", ends, change, change / 100.0).starts_with("not clear"));
        }
        assert_eq!(said("two", [-0.06, -0.04], -5.0, -0.05), "two needs 5.0 % less");
        assert_eq!(said("other", [-0.01, 0.012], 0.5, 0.0), "both need the same");
    }

    /// What is said about two functions, of which the second needs `more` times as long, and was interrupted in six of ten batches.
    fn interrupted(more: f64, nothing: f64) -> String {
        let batches = |time: f64, often: usize| (0..100).map(|i| (time + (i % 7) as f64) * if i % 10 < often { 3.0 } else { 1.0 }).collect::<Vec<f64>>();
        let side = |name, nanoseconds| json!({ "name": name, "calls": 1, "nanoseconds": nanoseconds, "cycles": [], "chained": true });
        report(&json!({ "place": "", "sides": [side("a", batches(1000.0, 1)), side("b", batches(1000.0 * more, 6)), side("", batches(nothing, 0)), side("", batches(nothing, 0))] }))
    }

    #[test]
    fn interruptions_are_no_difference() {
        let (equal, slower, empty) = (interrupted(1.0, 1.0), interrupted(1.1, 1.0), interrupted(1.0, 1000.0));
        assert!(equal.contains("not clear") && !equal.contains("does nothing"), "{equal}");
        assert!(slower.contains("b needs") && slower.contains("% more"), "{slower}");
        assert!(empty.contains("a takes no longer than a function that does nothing") && empty.contains("b takes no longer"), "{empty}");
    }
}
