//! What LLVM says about its own work: what it could not do, and why. That is where a language or library can change
//! something that no measurement shows.
use super::recording::{Recording, ms};
use super::{Failure, Kind};
use amy_codegen::Mode;
use amy_driver::clang;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::process::Stdio;

/// Passes that only describe, and those that say what everybody knows: that a function of the system cannot be inlined.
const DULL: &[&str] = &["asm-printer", "prologepilog", "size-info", "annotation-remarks", "hotcoldsplit", "NoDefinition", "NeverInline", "MissedDetails", "SpillReloadCopies"];

/// Of the program of a run, those first whose lines cost the most. Compiles it again.
pub fn rows(recording: &Recording) -> Result<Vec<Value>, Failure> {
    if recording.info["kind"] != "run" {
        return Ok(Vec::new());
    }
    let ir = Path::new(recording.info["object"].as_str().unwrap_or_default()).with_extension("ll");
    if !ir.exists() {
        return Err(Failure { kind: Kind::Tool, message: "the code of this run is gone".into(), hint: "it is kept for 5 days after its last use; run the program again".into() });
    }
    let file = ir.with_extension(format!("remarks.{}", std::process::id()));
    let mut clang = clang::command(Mode::Profiled);
    clang.args(["-c", "-fsave-optimization-record=yaml", "-x", "ir"]).arg(&ir).arg(format!("-foptimization-record-file={}", file.display())).args(["-o", "/dev/null"]);
    let status = clang.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let text = std::fs::read_to_string(&file);
    let _ = std::fs::remove_file(&file);
    let text = text.ok().filter(|_| status.is_ok_and(|status| status.success())).ok_or_else(|| Failure::tool("this clang does not say what it could not do"))?;

    let mut cost: HashMap<(String, u32), u64> = HashMap::new();
    recording.lines().into_iter().for_each(|part| *cost.entry((part.frame.file, part.frame.line)).or_default() += part.own.get("cpu_ms"));
    // The same place is in several functions if it was built into them, or if there are copies for several types.
    let mut same: BTreeMap<Remark, (u64, BTreeSet<String>)> = BTreeMap::new();
    remarks(&text).into_iter().filter(|remark| !DULL.contains(&&*remark.pass) && !DULL.contains(&&*remark.name)).for_each(|mut remark| {
        let function = std::mem::take(&mut remark.function);
        let (count, functions) = same.entry(remark).or_default();
        *count += 1;
        functions.insert(function);
    });
    let mut rows: Vec<_> = same.into_iter().map(|(remark, (count, functions))| (cost.get(&(remark.file.clone(), remark.line)).copied().unwrap_or(0), count, remark, functions)).collect();
    rows.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)).then_with(|| a.2.cmp(&b.2)));
    Ok(rows.into_iter().enumerate().map(|(i, (cost, count, r, functions))| {
        json!({ "id": format!("rm{}", i + 1), "pass": r.pass, "name": r.name, "at": format!("{}:{}:{}", r.file, r.line, r.column), "in_functions": functions.len(), "such_as": functions.first(), "says": r.says, "self_ms": ms(cost), "remarks": count })
    }).collect())
}

#[derive(Default, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Remark {
    pass: String,
    name: String,
    file: String,
    line: u32,
    column: u32,
    function: String,
    says: String,
}

/// Those about what was not done, from the YAML that LLVM writes: one document for each, with one value on each line.
fn remarks(text: &str) -> Vec<Remark> {
    let mut all = Vec::new();
    for document in text.split("--- !").filter(|document| document.starts_with("Missed") || document.starts_with("Analysis")) {
        let mut remark = Remark::default();
        for line in document.lines() {
            // Those further in say where something else is.
            let argument = line.strip_prefix("  - ");
            let Some((name, value)) = argument.unwrap_or(line).split_once(':') else { continue };
            let value = value.trim();
            match name {
                _ if argument.is_some() => remark.says.push_str(&plain(value)),
                "Pass" => remark.pass = plain(value),
                "Name" => remark.name = plain(value),
                "Function" => remark.function = plain(value),
                "DebugLoc" => {
                    let part = |name: &str| value.split_once(name).map(|(_, rest)| rest.trim_start());
                    let number = |name: &str| part(name).and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()).unwrap_or(0);
                    remark.file = part("File:").and_then(|rest| rest.rsplit_once(", Line:")).map(|(file, _)| plain(file)).unwrap_or_default();
                    (remark.line, remark.column) = (number(", Line:"), number(", Column:"));
                }
                _ => {}
            }
        }
        all.push(remark);
    }
    all
}

/// A value without the quotes that YAML puts around some.
fn plain(value: &str) -> String {
    if let Some(inside) = value.strip_prefix('\'').and_then(|value| value.strip_suffix('\'')) {
        return inside.replace("''", "'");
    }
    value.strip_prefix('"').and_then(|value| value.strip_suffix('"')).map_or(value.into(), |inside| inside.replace("\\\"", "\"").replace("\\n", " "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_llvm_writes() {
        let text = "--- !Passed\nPass:            inline\nName:            Inlined\nFunction:        a.0\n...\n--- !Analysis\nPass:            loop-vectorize\nName:            CantVectorizeLibcall\nDebugLoc:        { File: 'it''s, Line: 1.amy', Line: 12, Column: 3 }\nFunction:        'b string[].0'\nArgs:\n  - String:          'loop not vectorized: '\n  - Callee:          grow\n    DebugLoc:        { File: 'c.amy', Line: 9, Column: 9 }\n  - String:          ' isn''t known'\n...\n";
        let remark = Remark { pass: "loop-vectorize".into(), name: "CantVectorizeLibcall".into(), file: "it's, Line: 1.amy".into(), line: 12, column: 3, function: "b string[].0".into(), says: "loop not vectorized: grow isn't known".into() };
        let read = remarks(text);
        assert_eq!(read.len(), 1);
        // The file has a comma and a word of the format in its name, which only costs the line.
        assert_eq!((&read[0].file, &read[0].says, read[0].column), (&remark.file, &remark.says, 3));
    }
}
