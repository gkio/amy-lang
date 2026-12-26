//! What the editor gets for a piece of Amy. To add a case, write the program with `$0` where the cursor is, and with
//! `$[` and `$]` around the place that the answer has to point to. `//- name.amy` starts another file.
use super::analysis::{Desk, Job, Task};
use super::text::{Position, Text};
use super::{uri, wire};
use serde_json::{json, Value};
use std::io::BufReader;
use std::process::{Command, Stdio};
use std::time::Duration;

/// A line and a character, both from 0, as the protocol counts them.
type Place = (u64, u64);

#[derive(Debug, Default, PartialEq)]
struct Fixture {
    /// Names and texts without marks. The first is the one with the cursor.
    files: Vec<(String, String)>,
    /// The offset of the cursor.
    cursor: Option<usize>,
    /// File, start and end of the marked place.
    target: Option<(String, Place, Place)>,
}

/// Counts for itself, so that a mistake in `Text` cannot hide.
fn fixture(source: &str) -> Fixture {
    let mut fixture = Fixture::default();
    let (mut start, mut end) = (None, None);
    let parts = source.split("//- ").enumerate().filter(|(i, part)| *i > 0 || !part.is_empty());
    for (i, part) in parts {
        let (name, mut rest) = if i == 0 { ("main.amy", part) } else { part.split_once('\n').expect("a text after the name") };
        let (mut text, mut line, mut character) = (String::new(), 0, 0);
        while let Some(c) = rest.chars().next() {
            let mark = rest.get(..2).filter(|mark| ["$0", "$[", "$]"].contains(mark));
            if let Some(mark) = mark {
                let taken = match mark {
                    "$0" => fixture.cursor.replace(text.len()).is_some(),
                    "$[" => start.replace((name, (line, character))).is_some(),
                    _ => end.replace((name, (line, character))).is_some(),
                };
                assert!(!taken, "`{mark}` is there twice");
                rest = &rest[2..];
                continue;
            }
            text.push(c);
            rest = &rest[c.len_utf8()..];
            // U+10000 and up take two units.
            character += if c > '\u{FFFF}' { 2 } else { 1 };
            if c == '\n' {
                (line, character) = (line + 1, 0);
            }
        }
        fixture.files.push((name.into(), text));
    }
    fixture.target = match (start, end) {
        (Some((name, start)), Some((of, end))) if name == of => Some((name.into(), start, end)),
        (None, None) => None,
        _ => panic!("`$[` and `$]` belong together"),
    };
    fixture
}

fn address(name: &str) -> String {
    // Nothing is written there. The folder only has to exist.
    uri::uri(&std::env::temp_dir().canonicalize().unwrap().join(name))
}

fn run(fixture: &Fixture, task: Task) -> Value {
    if let Some(amy) = std::env::var_os("AMY_SERVER") {
        return run_through(Command::new(amy).arg("lsp"), fixture, task);
    }
    let open = fixture.files.iter().map(|(name, text)| (address(name), text.as_str().into())).collect();
    let job = Job { root: address(&fixture.files[0].0), open, disk: None, task };
    amy_common::stack::on_big_stack(|| {
        let answer = Job::from_json(&job.to_json()).expect("the same job").run();
        // There are two faster ways to the same answer.
        let mut desk = Desk::new();
        let quick = desk.answer(&job);
        if let Task::Check = task {
            assert_eq!(quick["problems"], answer["problems"]);
        } else {
            assert_eq!(quick, answer);
        }
        if let Task::Hover(_) | Task::Definition(_) = task && let Some(names) = desk.names(&job) {
            assert_eq!(names.answer(task, &Text::new(fixture.files[0].1.as_str())).as_ref(), Some(&answer));
        }
        answer
    })
}

/// Does the same with a real server, over its standard input and output.
fn run_through(server: &mut Command, fixture: &Fixture, task: Task) -> Value {
    let mut server = server.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("`AMY_SERVER` is the path of amy");
    let mut stdin = server.stdin.take().unwrap();
    let mut say = |message: Value| wire::write(&mut stdin, &message).unwrap();
    say(json!({ "id": "start", "method": "initialize", "params": {} }));
    for (name, text) in &fixture.files {
        say(json!({ "method": "textDocument/didOpen", "params": { "textDocument": { "uri": address(name), "languageId": "amy", "version": 1, "text": text } } }));
    }
    let mut stdout = BufReader::new(server.stdout.take().unwrap());
    let mut received = std::iter::from_fn(|| wire::read(&mut stdout).unwrap().map(Result::unwrap));
    let answer = match task {
        Task::Check => {
            // Every open file gets a list, even if it is empty.
            let lists = received.by_ref().filter(|m| m["method"] == "textDocument/publishDiagnostics").take(fixture.files.len());
            let problems = lists.map(|m| json!([m["params"]["uri"], m["params"]["diagnostics"]]));
            json!({ "problems": problems.collect::<Vec<_>>() })
        }
        Task::Hover(at) | Task::Definition(at) | Task::Completion(at) => {
            let method = match task {
                Task::Hover(_) => "textDocument/hover",
                Task::Definition(_) => "textDocument/definition",
                _ => "textDocument/completion",
            };
            let (name, text) = &fixture.files[0];
            let Position { line, character } = Text::new(text.as_str()).position(at);
            say(json!({ "id": 1, "method": method, "params": { "textDocument": { "uri": address(name) }, "position": { "line": line, "character": character } } }));
            let mut answer = received.find(|m| m["id"] == 1).expect("an answer")["result"].take();
            // The server adds what kind of text it is.
            if let Some(text) = answer.pointer_mut("/contents/value").map(Value::take) {
                answer["contents"] = text;
            }
            answer
        }
    };
    say(json!({ "id": "end", "method": "shutdown" }));
    say(json!({ "method": "exit" }));
    assert!(server.wait().unwrap().success());
    answer
}

fn cursor(fixture: &Fixture) -> usize {
    fixture.cursor.expect("`$0` is missing")
}

fn range((start, end): (Place, Place)) -> Value {
    let place = |(line, character): Place| json!({ "line": line, "character": character });
    json!({ "start": place(start), "end": place(end) })
}

/// What hovering shows, and nothing if that is `""`.
#[track_caller]
fn hover(source: &str, expected: &str) {
    let fixture = fixture(source);
    let answer = run(&fixture, Task::Hover(cursor(&fixture)));
    assert_eq!(answer["contents"].as_str().unwrap_or(""), expected, "{source}");
    if let Some((_, start, end)) = fixture.target {
        assert_eq!(answer["range"], range((start, end)), "{source}");
    }
}

/// The definition is at the marked place, or nowhere if there is none.
#[track_caller]
fn definition(source: &str) {
    let fixture = fixture(source);
    let answer = run(&fixture, Task::Definition(cursor(&fixture)));
    let expected = match &fixture.target {
        Some((name, start, end)) => json!([{ "uri": address(name), "range": range((*start, *end)) }]),
        None => Value::Null,
    };
    assert_eq!(answer, expected, "{source}");
}

fn offers(source: &str) -> Vec<Value> {
    let fixture = fixture(source);
    let answer = run(&fixture, Task::Completion(cursor(&fixture)));
    if let (Some((_, start, end)), Some(first)) = (&fixture.target, answer.get(0)) {
        assert_eq!(first["textEdit"]["range"], range((*start, *end)), "{source}");
    }
    answer.as_array().cloned().unwrap_or_default()
}

/// Which of `names` are offered, in this order. The editor leaves out those that do not fit what is typed.
#[track_caller]
fn completes(source: &str, names: &[&str]) {
    let offers = offers(source);
    let labels: Vec<_> = offers.iter().filter_map(|offer| offer["label"].as_str()).collect();
    let found: Vec<_> = labels.iter().filter(|label| names.contains(label)).collect();
    assert_eq!(found, names.iter().collect::<Vec<_>>(), "{source}\n{labels:?}");
}

/// Offers nothing at all.
#[track_caller]
fn completes_nothing(source: &str) {
    assert_eq!(offers(source), Vec::<Value>::new(), "{source}");
}

/// The only mistake is at the marked place, and its message contains `expected`. Without a marked place, there is none.
#[track_caller]
fn mistake(source: &str, expected: &str) {
    let fixture = fixture(source);
    let answer = run(&fixture, Task::Check);
    let mut found = Vec::new();
    for of in answer["problems"].as_array().unwrap() {
        found.extend(of[1].as_array().unwrap().iter().map(|problem| (&of[0], &problem["range"], problem["message"].as_str().unwrap())));
    }
    match (&fixture.target, &found[..]) {
        (None, []) => {}
        (Some((name, start, end)), [(uri, place, message)]) => {
            assert_eq!((*uri, *place), (&address(name).into(), &range((*start, *end))), "{source}");
            assert!(message.contains(expected), "{source}\n{message}");
        }
        _ => panic!("{source}\n{found:#?}"),
    }
}

const SHAPE: &str = "struct Circle { radius: f64 }\nstruct Square { side: f64 }\ntype Shape = Circle | Square\n";
const TWICE: &str = "function twice(n: i64): i64 { return n + n }\n";

// ---- the helper itself ----

#[test]
fn fixtures_say_where_their_marks_are() {
    let found = fixture("é😀$0a\n$[xy$]");
    assert_eq!(found.files, [("main.amy".to_string(), "é😀a\nxy".to_string())]);
    assert_eq!(found.cursor, Some(6));
    assert_eq!(found.target, Some(("main.amy".into(), (1, 0), (1, 2))));
    assert_eq!(fixture("😀$[a$]").target, Some(("main.amy".into(), (0, 2), (0, 3))));
    let two = fixture("//- a.amy\nx$0\n//- b.amy\n$[y$]");
    assert_eq!(two.files, [("a.amy".to_string(), "x\n".to_string()), ("b.amy".to_string(), "y".to_string())]);
    assert_eq!(two.target, Some(("b.amy".into(), (0, 0), (0, 1))));
}

#[test]
#[should_panic(expected = "`$0` is missing")]
fn a_fixture_without_a_cursor_fails() {
    hover("print(1)", "");
}

#[test]
#[should_panic(expected = "`$0` is there twice")]
fn a_fixture_with_two_cursors_fails() {
    hover("pri$0nt(1$0)", "");
}

#[test]
#[should_panic(expected = "belong together")]
fn a_fixture_with_half_a_target_fails() {
    fixture("$[print(1)");
}

// ---- hover ----

#[test]
fn hover_shows_types() {
    hover("const n = 1\nprint($[n$0$])", "n: i64");
    hover("const n$0 = 1.5", "n: f64");
    hover("let n$0 = 1", "n: i64");
    hover("const face = \"é😀\"; const names = [face]; print($[na$0mes$])", "names: string[]");
    hover("function f(n: i64, mut xs: i64[]) { xs$0.push(n) }", "xs: i64[]");
    hover("for (const x of [1.5]) { print(x$0) }", "x: f64");
    hover("for (const [key, value$0] of new Map<string, i64[]>()) { print(value) }", "value: i64[]");
    hover("const all = [1].map(x => x$0 * 2.0)", "x: i64");
    hover("const all = [1].map(x => x$0 * 2)", "x: i64");
    hover("function f(x: i64 | null) { if (x != null) { const y$0 = x } }", "y: i64");
    hover("try { throw new Error(\"a\") } catch (problem) { print(prob$0lem.message) }", "problem: Error");
    hover("let text = \"\"; text = $[te$0xt$] + 1", "text: string");
}

#[test]
fn hover_shows_declarations() {
    hover(&format!("{TWICE}const answer = $[twi$0ce$](21)"), "function twice(n: i64): i64");
    hover("function half$0(n: i64) { return n as f64 / 2.0 }", "function half(n: i64): f64");
    hover("function say(text: string, times: i64 = 2) {}\nsa$0y(\"a\")", "function say(text: string, times: i64 = 2): void");
    hover("function first<T>(xs: T[]): ref T { return xs[0] }\nprint(fir$0st([1]))", "function first<T>(xs: T[]): ref T");
    hover("const word = \"a\"\nprint(word.len$0gth)", "string.length: i64");
    hover("interface Shape { area(): f64 }\nfunction f<T extends Shape>(shape: T): f64 { return shape.ar$0ea() }", "Shape.area(): f64");
    hover("interface Sha$0pe { area(): f64 }\nfunction f<T extends Shape>(shape: T) {}", "interface Shape");
    hover("interface Shape { area(): f64 }\nfunction f$0<T extends Shape>(shape: T) {}", "function f<T extends Shape>(shape: T): void");
    hover("struct P { static new(n: i64): P { return {} } }\nfunction f(p: P) {}\nf(new P$0(1))", "struct P");
    hover("enum Color { Red, Green }\nprint(Color.Gre$0en)", "Color.Green = 1");
    hover("enum Color { Red, Green }\nprint(Col$0or.Green)", "enum Color");
    let point = "struct Point { x: f64, y: f64\n static origin(): Point { return { x: 0.0, y: 0.0 } }\n mut move(by: f64) { this.x += by } }\n";
    hover(&format!("{point}const p: Poi$0nt = Point.origin()"), "struct Point");
    hover(&format!("{point}const p = Point.ori$0gin()"), "static Point.origin(): Point");
    hover(&format!("{point}let p = Point.origin()\np.mo$0ve(1.0)"), "mut Point.move(by: f64): void");
    hover(&format!("{point}const p = Point.origin()\nprint(p.x$0)"), "Point.x: f64");
    hover("struct Box<T> { ite$0m: T }", "Box<T>.item: T");
    hover("function* co$0unt(n: i64): Generator<i64> { yield n }", "function* count(n: i64): Generator<i64>");
    hover("function* count(n: i64): Generator<i64> { yield n }\nfor (const n of cou$0nt(1)) print(n)", "function* count(n: i64): Generator<i64>");
    hover("function* lines<T>(xs: T[]): Generator<T> throws { yield* xs; throw new Error(\"\") }\nfor (const n of try lin$0es([1])) print(n)", "function* lines<T>(xs: T[]): Generator<T> throws");
    hover("struct Tree { left: Tree[], *walk(): Generator<i64> { for (const t of this.left) yield* t.wa$0lk() } }", "Tree.walk(): Generator<i64>");
    hover("function* unused(xs: i64[]): Generator<i64> { for (const x of unused(xs)) { yield x$0 } }", "x: i64");
    hover("function* one(): Generator<i64> { yie$0ld 1 }", "");
    hover("for (const name of [\"a\"].values().map(s => s.length)) print(na$0me)", "name: i64");
    hover("print([\"a\"].values().map(s => s$0.length).toArray())", "s: string");
    hover("const limit = 4\nfunction f(): i64 { return lim$0it }", "limit: i64");
    hover("function made(): i64[] { return [1].map(x => x) }\nconst table = made()\nfunction f(): i64 { return tab$0le[0] }", "table: i64[]");
    hover("function made(): i64[] { return [1].map(x => x) }\nconst tab$0le = made()\nfunction f(): i64 { return table[0] }", "table: i64[]");
}

/// `A | B`, and what tells its members apart.
#[test]
fn hover_knows_what_a_value_is_by_now() {
    hover(&format!("{SHAPE}function f(s: Sha$0pe) {{}}"), "type Shape = Circle | Square");
    hover("type Tr$0ee<T> = Leaf | T[]\nstruct Leaf {}", "type Tree<T> = Leaf | T[]");
    hover(&format!("{SHAPE}function f(s: Shape) {{ switch (s) {{ case Cir$0cle: print(1); case Square: print(2) }} }}"), "struct Circle");
    hover(&format!("{SHAPE}function f(s: Shape) {{ switch ($[s$0$]) {{ case Circle: print(1); case Square: print(2) }} }}"), "s: Shape");
    hover(&format!("{SHAPE}function f(s: Shape) {{ switch (s) {{ case Circle: const r = s.radius; print(r$0); default: print(2) }} }}"), "r: f64");
    hover(&format!("{SHAPE}function f(s: Shape) {{ if (s instanceof Squ$0are) print(s.side) }}"), "struct Square");
    hover(&format!("{SHAPE}function f(s: Shape) {{ if (s$0 instanceof Square) print(s.side) }}"), "s: Shape");
    hover(&format!("{SHAPE}function f(s: Shape) {{ if (s instanceof Square) print(s.si$0de) }}"), "Square.side: f64");
    hover("struct P { x: i64, y: f64 }\nfunction f(p: P) { for (const $[k$0$] in p) print(p[k]) }", "k: string");
    hover("struct P { x: i64, y: f64 }\nfunction f(p: P) { for (const k in p) { const v = p[k]; print(v$0) } }", "v: i64\nv: f64");
    // The rest of a `switch` is still there.
    hover(&format!("{SHAPE}function f(s: Shape) {{ switch (s) {{ case Unknown: print(1); case Circle: const r = 1; print(r$0) }} }}"), "r: i64");
    hover(&format!("{SHAPE}function f(s: Shape) {{ if (s instanceof Unknown) {{ const r = 1; print(r$0) }} }}"), "r: i64");
    hover("for (const x of [1]) { for (const k in x) { break }\n const y = x; print(y$0) }", "y: i64");
}

/// Each use can give generic code other types. Without any, a type parameter stands for itself.
#[test]
fn hover_shows_all_types_of_generic_code() {
    hover("function f<T>(x: T) { print(x$0) }\nf(1); f(\"a\")", "x: i64\nx: string");
    hover("function f<T>(xs: T[], n: i64) { const x$0 = xs[n] }", "x: T");
    hover("function f<T>(xs: T[], n: i64) { const x = xs; print(n$0) }", "n: i64");
    hover("struct Box<T> { item: T\n get(): ref T { return this.item$0 } }", "Box<T>.item: T");
    hover("extend<T> T[] { both(change: (x: T) => T) { const all$0 = this.length } }", "all: i64");
}

#[test]
fn hover_shows_nothing_where_nothing_is_known() {
    hover("print(1$0)", "");
    hover("print(\"twi$0ce\")", "");
    hover("// twi$0ce", "");
    hover("print(unkno$0wn)", "");
    hover("const x$0 = unknown()", "");
    hover("struct$0", "");
    hover("$0", "");
}

/// Everything but the mistake is still there.
#[test]
fn hover_survives_mistakes_elsewhere() {
    hover(&format!("{TWICE}const answer = twice(\"21\")\nprint(answ$0er)"), "answer: i64");
    hover(&format!("{TWICE}const answer = twice(21\nprint(answ$0er)"), "answer: i64");
    hover(&format!("const x = = 1\n{TWICE}twi$0ce(1)"), "function twice(n: i64): i64");
    hover(&format!("{TWICE}if (true) {{ const a = 1\nprint(a$0)"), "a: i64");
    hover("const a = 1\nprint(b.c)\nprint(a$0)", "a: i64");
    hover("function f(a: i64) { const s = \"abc\n const b = a\n print(b$0) }", "b: i64");
    hover("const r = readFile(\"x\")\nlet a = 1\nprint(a$0)", "a: i64");
    hover("struct P { x: }\nstruct Q { y: i64 }\nfunction f(q: Q) { print(q.y$0) }", "Q.y: i64");
    hover("import { a } from \"./nowhere\"\nlet b = 1\nprint(b$0)", "b: i64");
}

// ---- definition ----

#[test]
fn definition_selects_the_name() {
    definition("function $[twice$](n: i64): i64 { return n + n }\nconst answer = twi$0ce(21)");
    definition("function twice($[n$]: i64): i64 { return n$0 + n }");
    definition("function f(mut $[xs$]: i64[]) { xs$0.push(1) }");
    definition("const text = \"é😀\"; const $[answer$] = 1; print(ans$0wer)");
    definition("let $[a$] = 1\n{ let a = 2 }\nprint(a$0)");
    definition("let a = 1\n{ let $[a$] = 2\n print(a$0) }");
    definition("let a = 1\n[1].map($[a$] => a$0)");
    definition("let $[a$] = 1\n[1].map(b => a$0 + b)");
    definition("for (const $[x$] of [x()]) { print(x$0) }\nfunction x(): i64 { return 1 }");
    definition("for (const [$[k$], v] of new Map<string, i64>()) print(k$0)");
    definition("try { throw new Error(\"e\") } catch ($[e$]) { print(e$0.message) }");
    definition("struct P { $[x$]: i64 }\nfunction f(p: P): i64 { return p.x$0 }");
    definition("struct P { x: i64\n $[twice$](): i64 { return this.x * 2 } }\nfunction f(p: P): i64 { return p.twi$0ce() }");
    definition("enum Color { Red, $[Green$] }\nprint(Color.Green$0)");
    definition("struct $[P$] { x: i64 }\nfunction f(p: P$0[]) {}");
    definition("function f() throws { throw new Error(\"\") }\nlet $[a$] = 1\ntry { f() } catch { print(a$0) }");
    definition("type $[Shape$] = i64 | string\nfunction f(s: Shape$0) {}");
    definition("struct $[Circle$] {}\ntype Shape = Cir$0cle | string");
    definition("struct P { x: i64 }\nfunction f(p: P) { for (const $[k$] in p) print(p[k$0]) }");
    definition("print$0(1)");
}

#[test]
fn definition_goes_to_other_files() {
    definition("//- main.amy\nimport { twice } from \"./lib\"\nprint(twi$0ce(1))\n//- lib.amy\n// é😀\nexport function $[twice$](n: i64): i64 { return n * 2 }");
    definition("//- main.amy\nimport { twi$0ce } from \"./lib\"\n//- lib.amy\nexport function $[twice$](n: i64): i64 { return n * 2 }");
    definition("//- main.amy\nimport { limit } from \"./lib\"\nprint(lim$0it)\n//- lib.amy\nexport const $[limit$] = 3");
}

// ---- completion ----

#[test]
fn completion_offers_what_is_in_scope() {
    completes(&format!("{TWICE}const answer = $[twi$0$](21)"), &["twice"]);
    completes(&format!("{TWICE}const answer = $[twi$0$]"), &["twice"]);
    completes(&format!("{TWICE}print($[twi$0$]\nconst b = 1"), &["b", "twice"]);
    completes("function f(first: i64) { { let hidden = 1 }\n let second = 2\n print($0)\n let third = 3 }", &["second", "first", "f", "print"]);
    completes("function f(own: i64) { return [1].map(x => $0) }", &["x", "own"]);
    completes("const text = \"é😀\"; print($[te$0$])", &["text"]);
    completes("print($0", &["print"]);
    completes("fo$0", &["print"]);
    completes("unknown(1, pri$0)", &["print"]);
    completes("print(1, 2, pri$0)", &["print"]);
    completes("while (pri$0", &["print"]);
    completes("function f() { const a = 1\n if (a == 1) { pri$0", &["a", "print"]);
    completes("let a = 1\nfunction f() { $0 }", &["f"]);
}

#[test]
fn completion_offers_members() {
    completes("const label = \"Amy\"\nlabel.$[$0$]", &["length"]);
    completes("const label = \"Amy\"\nprint(label.$[le$0$]", &["length"]);
    completes("const label = \"Amy\"\nlabel.$0\nprint(1)", &["length"]);
    completes("struct P { x: i64, _y: i64\n go() {} }\nfunction f(p: P) { p.$0 }", &["x", "_y", "go"]);
    completes("struct P { x: i64\n static make(): P { return { x: 1 } }\n go() {} }\nP.$0", &["make"]);
    completes("enum Color { Red, Green }\nconst c = Color.$0", &["Red", "Green"]);
    completes("function f(p: string | null) { p.$0 }", &["length"]);
    completes("[1].map(x => \"a\".$0)", &["length"]);
    completes("print(`${\"a\".$0}`)", &["length"]);
    // Its module comes without an import, and not only once the whole name is there.
    completes("[1, 2].$[p$0$]", &["parallelMap"]);
    completes("function f(mask: u64) { mask.$[tr$0$] }", &["trailingZeros"]);
    completes(&format!("{SHAPE}function f(s: Shape) {{ switch (s) {{ case Circle: print(s.$0"), &["radius"]);
    completes(&format!("{SHAPE}function f(s: Shape) {{ switch (s) {{ case Circle: print(1); default: s.$0 }} }}"), &["side"]);
    completes(&format!("{SHAPE}function f(s: Shape) {{ if (s instanceof Square) {{ s.$0 }} }}"), &["side"]);
    // The fields only when it is known which one it is.
    let mut others = offers(&format!("{SHAPE}function f(s: Shape) {{ s.$0 }}"));
    others.retain(|offer| !["toString", "equals", "hash", "clone"].iter().any(|all| offer["label"] == *all));
    assert!(others.is_empty(), "{others:?}");
    let both = "struct A { x: i64\n get(): i64 { return 1 }\n own_() {} }\nstruct B { y: i64\n get(): i64 { return 2 } }\ntype AB = A | B\n";
    completes(&format!("{both}function f(v: AB) {{ v.$0 }}"), &["get"]);
    completes("interface Shape { area(): f64 }\nfunction f<T extends Shape>(shape: T) { shape.$0 }", &["area"]);
    completes("function* count(n: i64): Generator<i64> { yield n }\ncount(3).$0", &["map", "filter", "take", "reduce", "toArray", "forEach", "find", "some", "every"]);
    completes("[1].values().map(x => x).$[f$0$]", &["filter", "forEach"]);
    completes("[1].$0", &["values", "map"]);
    completes_nothing("unknown.$0");
    completes_nothing("const a = unknown()\na.$0");
}

#[test]
fn completion_offers_types_and_imports() {
    completes("struct Point { x: i64 }\nfunction f(p: Po$0) {}", &["Point", "i64"]);
    completes(&format!("{SHAPE}function f(s: $0) {{}}"), &["Circle", "Shape", "Square"]);
    completes("struct Circle {}\ntype Shape = i64 | $[Cir$0$]", &["Circle"]);
    completes(&format!("{SHAPE}function f(s: Shape) {{ switch (s) {{ case $[Cir$0$]"), &["Circle"]);
    completes(&format!("{SHAPE}function f(s: Shape) {{ switch (s) {{ case Circle: print(1); case $0: print(2) }} }}"), &["Square"]);
    completes(&format!("{SHAPE}function f(s: Shape) {{ if (s instanceof $0) print(1) }}"), &["Circle", "Square"]);
    completes("function f<T>(p: $0) {}\nf<i64>(1)", &["T"]);
    completes("struct Box<T> { item: T\n get(): $0 }", &["Box", "T"]);
    completes("struct Box<T> { item: T\n get(): ref T { return this.$0 } }", &["item", "get"]);
    completes("struct P { static new(n: i64): P { return {} } }\nfunction f(p: P) {}\nf(new $0", &["P"]);
    completes("//- main.amy\nimport { $0 } from \"./lib\"\n//- lib.amy\nexport function twice(n: i64): i64 { return n * 2 }\nfunction other() {}", &["twice"]);
    assert!(offers("//- main.amy\nimport { $0 } from \"./lib\"\n//- lib.amy\nfunction other() {}").is_empty());
}

#[test]
fn completion_is_empty_where_no_name_can_be_known() {
    completes_nothing("print(\"pri$0\")");
    completes_nothing("// pri$0");
    completes_nothing("/* pri$0 */");
    completes_nothing("const pri$0");
    completes_nothing("function pri$0");
    completes_nothing("print(12$0)");
}

/// The word may go on behind the cursor, or be a keyword so far.
#[test]
fn completion_replaces_what_is_typed() {
    completes(&format!("{TWICE}print($[tw$0$]ice(1))"), &["twice"]);
    completes("function format(): i64 { return 1 }\nprint($[for$0$])", &["format"]);
    completes("function f() {}\n$[$0$]f()", &["f"]);
}

// ---- mistakes ----

#[test]
fn mistakes_are_those_of_the_compiler() {
    mistake(&format!("{TWICE}const answer = twice(21)\nprint(answer)"), "");
    mistake(&format!("{TWICE}const answer = twice($[\"21\"$])"), "expected i64, found string");
    mistake("print(\"é😀\"); print($[x$])", "`x` is not defined");
    mistake("print(1$[$]", "expected `)`, found end of input");
    mistake("const s = $[\"abc$]\nprint(1)", "unterminated string");
    mistake("function f() {}\nfunction $[f$]() {}", "`f` is already defined");
    mistake("const xs = [1]\nlet ys = xs\nprint($[xs$].length)", "`xs` no longer has a value here");
    mistake("//- main.amy\nimport { twice } from \"./lib\"\n//- lib.amy\nexport function twice(n: i64): i64 { return $[\"é😀\"$] }", "expected i64, found string");
    mistake("$[import { a } from \"./main\"$]", "imports itself");
    mistake(&format!("{SHAPE}function f(s: Shape) {{ $[switch (s) {{ case Circle: print(1) }}$] }}"), "no `case` for Square");
}

// ---- texts and addresses ----

#[test]
fn positions_count_utf16() {
    let text = Text::new("a😀é\r\ne\u{301}\r\rx\n");
    let at = |line, character| text.offset(Position { line, character });
    assert_eq!([at(0, 0), at(0, 1), at(0, 3), at(0, 4)], [0, 1, 5, 7]);
    // Within a character that takes two units, and past the end of a line and of the text.
    assert_eq!([at(0, 2), at(0, 99), at(1, 2), at(1, 99), at(9, 9)], [1, 7, 12, 12, 16]);
    assert_eq!([at(2, 0), at(2, 5), at(3, 0), at(4, 0), at(4, 1)], [13, 13, 14, 16, 16]);
    for offset in [0, 1, 5, 7, 9, 10, 12, 13, 14, 15, 16] {
        assert_eq!(text.offset(text.position(offset)), offset);
    }
    assert_eq!(text.position(12), Position { line: 1, character: 2 });
    assert_eq!(Text::new("").offset(Position { line: 3, character: 1 }), 0);
}

#[test]
fn edits_need_an_order() {
    let at = |line, character| Position { line, character };
    let text = Text::new("one\ntwo\n");
    assert_eq!(&*text.edit(at(0, 1), at(1, 1), "é").unwrap().content, "oéwo\n");
    assert_eq!(&*text.edit(at(9, 0), at(9, 0), "x").unwrap().content, "one\ntwo\nx");
    assert!(text.edit(at(1, 0), at(0, 0), "").is_none());
}

/// An edit only looks for lines in what it changes, and can take a line ending apart or put one together.
#[test]
fn edits_know_the_lines_that_a_new_text_has() {
    let parts = ["a", "é", "\r", "\n"];
    let mut texts = vec![String::new()];
    for shorter in 0..85 {
        texts.extend(parts.map(|part| format!("{}{part}", texts[shorter])));
    }
    for text in &texts {
        let old = Text::new(text.as_str());
        let places: Vec<Position> = text.char_indices().map(|(i, _)| i).chain([text.len()]).map(|i| old.position(i)).collect();
        for (i, from) in places.iter().enumerate() {
            for to in &places[i..] {
                for with in &texts[..21] {
                    let edited = old.edit(*from, *to, with).unwrap();
                    let new = Text::new(edited.content.clone());
                    for at in 0..=new.content.len() {
                        assert_eq!(edited.position(at), new.position(at), "{at} after {from:?} to {to:?} of {text:?} became {with:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn addresses_survive_the_way_back() {
    let path = std::path::Path::new("/a b/é%/#1/😀.amy");
    assert_eq!(uri::uri(path), "file:///a%20b/%C3%A9%25/%231/%F0%9F%98%80.amy");
    assert_eq!(uri::path(&uri::uri(path)).as_deref(), Some(path));
    assert_eq!(uri::path("file:///a%3Ab/c.amy"), uri::path("file:///a:b/c.amy"));
    assert_eq!(uri::path("file://localhost/a.amy").as_deref(), Some(std::path::Path::new("/a.amy")));
    assert_eq!(uri::uri(std::path::Path::new("/x/./y/../z.amy")), "file:///x/z.amy");
    assert_eq!([uri::path("untitled:Untitled-1"), uri::path("https://a/b"), uri::path("file://host/a")], [None, None, None]);
}

// ---- when the compiler does not answer ----

/// Says `messages` to a server whose jobs run `command`, and returns what it answers up to the end.
fn conversation(command: &[&str], limit: Duration, messages: &[Value], answers: usize) -> Vec<Value> {
    let (input, mut to_server) = std::io::pipe().unwrap();
    let (from_server, output) = std::io::pipe().unwrap();
    let command = command.iter().map(|word| word.into()).collect();
    let server = std::thread::spawn(move || super::converse(input, output, command, limit));
    messages.iter().for_each(|message| wire::write(&mut to_server, message).unwrap());
    let mut from_server = BufReader::new(from_server);
    let mut next = || wire::read(&mut from_server).unwrap().map(|message| message.unwrap());
    let mut received: Vec<_> = std::iter::from_fn(&mut next).take(answers).collect();
    wire::write(&mut to_server, &json!({ "id": "end", "method": "shutdown" })).unwrap();
    wire::write(&mut to_server, &json!({ "method": "exit" })).unwrap();
    received.extend(std::iter::from_fn(next));
    assert_eq!(server.join().unwrap(), 0);
    received
}

/// Nothing calls these functions, but what they return is known anyway.
#[test]
fn hover_shows_what_unused_functions_return() {
    hover("function fi$0rst<T>(xs: T[], n: i64) { return n }", "function first<T>(xs: T[], n: i64): i64");
    hover("function tw$0o<T>(x: T) { return two(x) }", "function two<T>(x: T)");
}

fn opened_and_asked(questions: usize) -> Vec<Value> {
    let file = json!({ "uri": address("main.amy"), "languageId": "amy", "version": 1, "text": "print(1)" });
    let place = json!({ "textDocument": file, "position": { "line": 0, "character": 0 } });
    let mut messages = vec![json!({ "id": "start", "method": "initialize", "params": {} }), json!({ "method": "textDocument/didOpen", "params": { "textDocument": file } })];
    messages.extend((0..questions).map(|id| json!({ "id": id, "method": "textDocument/hover", "params": place })));
    messages
}

#[test]
fn a_compiler_that_hangs_is_stopped() {
    let received = conversation(&["sleep", "1000"], Duration::from_millis(50), &opened_and_asked(1), 3);
    let answer = received.iter().find(|m| m["id"] == 0).unwrap();
    assert_eq!(answer["error"], json!({ "code": -32803, "message": "the compiler took too long and was stopped" }));
    let shown = received.iter().find(|m| m["method"] == "textDocument/publishDiagnostics").unwrap();
    assert_eq!(shown["params"]["diagnostics"][0]["message"], "the compiler took too long and was stopped");
}

#[test]
fn a_compiler_that_cannot_start_is_no_end() {
    let received = conversation(&["/nowhere/amy"], Duration::from_secs(60), &opened_and_asked(1), 3);
    let answer = received.iter().find(|m| m["id"] == 0).unwrap();
    assert!(answer["error"]["message"].as_str().unwrap().starts_with("cannot start the compiler: "), "{answer}");
}

/// Four run and 64 wait. The oldest of the others get an error at once, and the rest when the server ends.
#[test]
fn every_question_gets_one_answer() {
    let received = conversation(&["sleep", "1000"], Duration::from_secs(60), &opened_and_asked(100), 20);
    let mut ids: Vec<_> = received.iter().filter_map(|m| m["id"].as_u64()).collect();
    ids.sort();
    assert_eq!(ids, (0..100).collect::<Vec<_>>());
    let refused = received.iter().filter(|m| m["error"]["message"] == "too many requests wait for an answer").count();
    // The check of the open file can take one of the four places.
    assert!([100 - 64 - 3, 100 - 64 - 4].contains(&refused), "{refused}");
}
