//! What `amy tla` says about models. Most of it needs TLC and Java: `amy tla install` gets the one, and without them these
//! tests do nothing, except in CI, where they fail.
use amy_tla::tlc;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const PASSED: i32 = 0;
const VIOLATION: i32 = 1;
const INCONCLUSIVE: i32 = 2;

struct Said {
    status: i32,
    out: String,
    error: String,
}

fn amy(args: &[&str], environment: &[(&str, &str)]) -> Said {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tla");
    let output = Command::new(env!("CARGO_BIN_EXE_amy")).arg("tla").args(args).envs(environment.iter().copied()).current_dir(folder).output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    Said { status: output.status.code().unwrap_or(-1), out: text(output.stdout), error: text(output.stderr) }
}

fn has_tlc() -> bool {
    let java = Command::new(std::env::var_os("AMY_JAVA").unwrap_or("java".into())).arg("-version").output();
    let found = tlc::jar().and_then(|_| java.map_err(|e| e.to_string())).and_then(|java| java.status.success().then_some(()).ok_or("no Java".into()));
    if let Err(why) = &found {
        assert!(std::env::var_os("CI").is_none(), "{why}");
        eprintln!("not tested: {why}");
    }
    found.is_ok()
}

/// Checks a model, unless there is no TLC, and leaves out how long it took.
fn check(args: &[&str]) -> Option<Said> {
    has_tlc().then(|| {
        let mut said = amy(args, &[]);
        if let Some((before, rest)) = said.out.split_once(" deep, in ") {
            said.out = format!("{before} deep{}", &rest[rest.find(" with TLC").unwrap()..]);
        }
        said
    })
}

#[track_caller]
fn expect(model: &str, status: i32, parts: &[&str]) {
    let Some(said) = check(&[model]) else { return };
    assert_eq!(said.status, status, "{}{}", said.out, said.error);
    for part in parts {
        assert!(said.out.contains(part), "`{part}` is missing:\n{}", said.out);
    }
}

#[test]
fn shows_how_a_violation_happens() {
    let Some(said) = check(&["stock.tla.amy"]) else { return };
    assert_eq!(said.out, "\
violation  enoughStock()  stock.tla.amy:9:17
0  start   stock = 1
1  send()  stock = 1 → 0   stock.amy:2:3
2  send()  stock = 0 → -1  stock.amy:2:3
   stock >= 0 is false
replay  amy tla replay stock.tla.amy 'send()' 'send()'

holds         no panic, no deadlock
not checked   what comes after a state in which enoughStock() fails
assumed       each action happens as a whole, one after another, and only actions change the state
searched      3 states, 4 generated, 3 deep with TLC 1.7.4
result        1 violation
");
    assert_eq!(said.status, VIOLATION);
    assert_eq!(check(&["stock.tla.amy"]).unwrap().out, said.out);
}

#[test]
fn passes_only_after_all_states() {
    expect("guarded.tla.amy", PASSED, &["holds         enoughStock(), no panic, no deadlock\n", "2 states, 3 generated, 2 deep", "result        passed"]);
    let Some(said) = check(&["--states", "50", "endless.tla.amy"]) else { return };
    assert_eq!(said.status, INCONCLUSIVE);
    assert!(said.out.contains("not checked   positive(), no panic, no deadlock\n") && said.out.contains("inconclusive: there are more than 50 states"), "{}", said.out);
    let said = check(&["--seconds", "1", "--states", "2000000000", "endless.tla.amy"]).unwrap();
    assert_eq!(said.status, INCONCLUSIVE);
    assert!(said.out.contains("inconclusive: the time is up"), "{}", said.out);
}

#[test]
fn checks_the_first_state() {
    expect("initial.tla.amy", VIOLATION, &["0  start  stock = -1\n   stock >= 0 is false\nreplay  amy tla replay initial.tla.amy\n"]);
}

#[test]
fn reports_every_property_that_fails() {
    expect("two_failures.tla.amy", VIOLATION, &["violation  smallA()", "2  left()  a = 1 → 2", "violation  smallB()", "3  right()  b = 2 → 3", "holds         positive()", "2 violations"]);
}

/// TLC names its folder after the second in which it starts, and gives up if that is there. On a fast computer, two searches for
/// the same model start in one second. This Java makes every second the same.
#[test]
fn starts_twice_in_the_same_second() {
    if !has_tlc() {
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let slow = Path::new(env!("CARGO_TARGET_TMPDIR")).join("java-in-one-second");
    let java = std::env::var("AMY_JAVA").unwrap_or("java".into());
    std::fs::write(&slow, format!("#!/bin/sh\nif [ -e states ]; then echo 'that directory already exists' >&2; exit 1; fi\nexec '{java}' \"$@\"\n")).unwrap();
    std::fs::set_permissions(&slow, std::fs::Permissions::from_mode(0o755)).unwrap();
    let said = amy(&["stock.tla.amy"], &[("AMY_JAVA", slow.to_str().unwrap())]);
    assert!(said.out.contains("holds         no panic, no deadlock"), "{}{}", said.out, said.error);
}

#[test]
fn tells_a_deadlock_from_an_end() {
    expect("deadlock.tla.amy", VIOLATION, &["violation  deadlock\n", "1  takeFirst()  first = false → true", "holds         fine(), no panic\n"]);
}

#[test]
fn reports_every_panic() {
    expect("panics.tla.amy", VIOLATION, &["divide(0)  panic: division by zero  panics.tla.amy:12:10", "4  next()  panic: index out of bounds  panics.tla.amy:7:10", "small(), no other panic"]);
}

/// Two clients that read and write in separate steps lose an update.
#[test]
fn has_the_states_of_two_clients_in_separate_steps() {
    compare("counter_split", VIOLATION, "NothingLost");
}

/// In one step, they do not.
#[test]
fn has_the_states_of_two_clients_in_one_step() {
    compare("counter_atomic", PASSED, "NothingLost");
}

#[test]
fn has_the_states_of_a_queue() {
    compare("queue", PASSED, "InOrder");
}

/// A specification that was written by hand has the same states, and the same property holds in it or does not.
#[track_caller]
fn compare(name: &str, status: i32, property: &str) {
    if !has_tlc() {
        return;
    }
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("tla-{name}"));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/tla/{name}.tla")), folder.join(format!("{name}.tla"))).unwrap();
    let search = |config: &str| {
        std::fs::write(folder.join(format!("{name}.cfg")), format!("INIT Init\nNEXT Next\n{config}")).unwrap();
        tlc::search(&tlc::jar().unwrap(), &folder, name, Instant::now() + Duration::from_secs(300))
    };
    let all = search("");
    assert_eq!(all.end, tlc::End::Complete);
    let end = search(&format!("INVARIANT {property}\n")).end;
    assert_eq!(end, if status == PASSED { tlc::End::Complete } else { tlc::End::Violated(property.into()) });
    expect(&format!("{name}.tla.amy"), status, &[&format!("searched      {} states, {} generated, {} deep", all.distinct, all.generated, all.depth)]);
}

#[test]
fn finds_the_mistake_in_a_queue() {
    expect("broken_queue.tla.amy", VIOLATION, &["violation  neverTooMany()", "violation  inOrder()", "violation  answersFit()", "4  add(1)  queue.count = 3 → 4", "broken_queue.amy:19:3", "queue.count <= capacity is false"]);
}

#[test]
fn computes_as_the_compiled_program() {
    replay("walk.tla.amy", "onTheWay");
}

#[test]
fn takes_the_steps_of_the_compiled_program() {
    replay("counter_split.tla.amy", "nothingLost");
    replay("stock.tla.amy", "enoughStock");
}

/// The compiled functions do on each step what TLC says that they do, and then the property does not hold.
#[track_caller]
fn replay(model: &str, violation: &str) {
    let Some(said) = check(&[model]) else { return };
    assert_eq!(said.status, VIOLATION, "{}{}", said.out, said.error);
    let trace = said.out.split_once("   ").unwrap().1.split_once("\nreplay  ").unwrap();
    let calls: Vec<&str> = trace.1.lines().next().unwrap().split('\'').skip(1).step_by(2).collect();
    let replay = amy(&[&["replay", model], &calls[..]].concat(), &[]);
    assert_eq!(replay.status, 0, "{}", replay.error);
    assert!(replay.out.contains(&format!("\n{violation}() is false\n")), "{}", replay.out);
    let steps: Vec<&str> = replay.out.lines().take_while(|line| line.starts_with(|c: char| c.is_ascii_digit())).collect();
    assert_eq!(steps.len(), calls.len() + 1);
    // Every new value of a variable without parts is there as well.
    let mut step = 0;
    for line in trace.0.lines().skip(1) {
        step = line.split(' ').next().and_then(|number| number.parse().ok()).unwrap_or(step);
        let Some((before, after)) = line.split_once(" → ") else { continue };
        let name = before.split_once(" = ").unwrap().0.rsplit(' ').next().unwrap();
        let new = after.split("  ").next().unwrap();
        if !name.contains(['.', '[']) {
            assert!(format!("{},", steps[step]).contains(&format!(" {name} = {new},")), "step {step}: {line}\n{}", steps[step]);
        }
    }
    assert_eq!(step, calls.len());
}

#[test]
fn replays_a_panic() {
    let said = amy(&["replay", "panics.tla.amy", "next()", "divide(0)"], &[]);
    assert_eq!((said.status, said.out.lines().count()), (101, 2));
    assert!(said.error.contains("Division by zero") && said.error.contains("panics.tla.amy:12:10"), "{}", said.error);
}

#[test]
fn writes_a_specification_without_java() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("tla-export");
    let said = amy(&["export", "stock.tla.amy", folder.to_str().unwrap()], &[("AMY_TLC", "nowhere"), ("AMY_JAVA", "nowhere")]);
    assert_eq!(said.status, 0, "{}", said.error);
    let [module, config] = ["Model.tla", "Model.cfg"].map(|name| std::fs::read_to_string(folder.join(name)).unwrap());
    assert!(module.contains("\\* stock.amy:1:17\nship(stock_1) ==\n  LET stock_2 == stock_1 - 1 IN\n  stock_2\n"), "{module}");
    assert!(config.contains("INVARIANT holds_enoughStock\n"), "{config}");
}

/// Whatever goes wrong with TLC, the model did not pass.
#[test]
fn needs_an_answer_of_the_right_tlc() {
    let wrong = |variable: &str, path: &str, expected: &str| {
        let said = amy(&["guarded.tla.amy"], &[(variable, path)]);
        assert_eq!(said.status, INCONCLUSIVE);
        assert!(said.out.contains(expected) || said.error.contains(expected), "{}{}", said.out, said.error);
    };
    wrong("AMY_TLC", "nowhere", "`amy tla install` downloads");
    wrong("AMY_TLC", "stock.amy", "stock.amy is not TLC 1.7.4");
    if has_tlc() {
        wrong("AMY_JAVA", "nowhere", "inconclusive: cannot run `nowhere`");
        wrong("AMY_JAVA", "true", "inconclusive: TLC did not say how the search ended");
    }
}

/// What a model cannot have is refused where it is written.
#[test]
fn refuses_what_it_does_not_know() {
    const MODEL: &str = "let n: i64 = 0\nexport function add() {\n  n += 1\n}\nexport function fine(): bool {\n  return n >= 0\n}\n";
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("tla-refused");
    std::fs::create_dir_all(&folder).unwrap();
    let cases = [
        ("", "", "there is nothing to check"),
        ("let n: i64 = 0\nexport function fine(): bool { return n >= 0 }", "", "nothing happens in this model"),
        ("let n: i64 = 0\nexport function add() { n += 1 }", "", "there is nothing to check"),
        ("let f: f64 = 1.5", MODEL, ":1:1"),
        ("let f: f64 = 1.5", MODEL, "a number with a fraction"),
        ("let items = [1]", MODEL, "`items` is part of the state of this model, so it needs a type"),
        ("let big: i64 = 5000000000", MODEL, "too large for TLC"),
        ("let items: i64[] = []\nlet first: i64 = items[0]", MODEL, "the model cannot start: index out of bounds"),
        ("import { readFile } from \"fs\"\nlet size: i64 = 0\ntry { size = readFile(\"/etc/hosts\").length } catch (e) { size = 1 }", MODEL, "a model cannot have"),
        (MODEL, "export function talk() { print(\"hi\"); n += 1 }", ":9:32"),
        (MODEL, "export function by(k: i64) { n += k }", "which values `k` can have"),
        ("const k: i64[] = []", "let n: i64 = 0\nexport function by(k: i64) { n += k }\nexport function fine(): bool { return true }", "no values for `k`"),
        ("const k = [1, 300]", "let n: i64 = 0\nexport function by(k: u8) { n += k as i64 }\nexport function fine(): bool { return true }", "have its type"),
        (MODEL, "export function read(): i64 { return n }", "`read` is neither an action"),
        (MODEL, "export function step(): bool { n += 1; return true }", "could be an action or a property"),
        (MODEL, "export function done(): i64 { return n }", "`done` says whether the model may end here"),
        (MODEL, "export function other() { const n = 3 }", "use another name here"),
        (MODEL, "export function other() { const [n, m] = [1, 2]; n += m }", "use another name here"),
        ("let board: i64[4]", MODEL, "with a value"),
        ("let board: i64[4] = [0, 0, 0, 0]", MODEL, "an array of a fixed length"),
        (MODEL, "export function other<T>(x: T) { n += 1 }", "cannot try all types"),
        (MODEL, "export function other() { n = n ^ 3 }", "an operation on single bits"),
        (MODEL, "function twice(f: () => void) { f() }\nexport function other() { twice(() => { n += 1 }) }", "a function that is passed or kept"),
        (MODEL, "export function other() { n = true }", "expected i64, found bool"),
    ];
    for (i, (before, after, expected)) in cases.iter().enumerate() {
        let path = folder.join(format!("{i}.tla.amy"));
        std::fs::write(&path, format!("{before}\n{after}\n")).unwrap();
        let said = amy(&[path.to_str().unwrap()], &[("AMY_TLC", "nowhere")]);
        assert_eq!(said.status, INCONCLUSIVE, "{before}\n{after}");
        assert!(said.error.contains(expected), "`{expected}` is missing:\n{}", said.error);
    }
}
