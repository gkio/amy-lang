//! Whole conversations with `amy lsp`, over its standard input and output. What it says about programs has tests of its
//! own in `crates/amy_lsp/src/tests.rs`; here it is about the protocol, and about texts that change.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

/// Far more than anything here takes. Only a server that hangs gets there.
const PATIENCE: Duration = Duration::from_secs(30);

const TWICE: &str = "function twice(n: i64): i64 { return n + n }\nconst answer = twice(21)\nprint(answer)\n";

struct Session {
    server: Child,
    stdin: Option<ChildStdin>,
    messages: Receiver<Value>,
    /// Everything received that no one asked for yet.
    received: Vec<Value>,
    asked: i64,
    /// Exists as long as the test.
    folder: PathBuf,
}

impl Session {
    /// A server that nobody has said anything to, and an empty folder.
    fn silent(name: &str) -> Session {
        let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("lsp-{name}"));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut server = Command::new(env!("CARGO_BIN_EXE_amy"));
        server.arg("lsp").current_dir(&folder).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut server = server.spawn().unwrap();
        let mut stdout = BufReader::new(server.stdout.take().unwrap());
        let (sender, messages) = channel();
        std::thread::spawn(move || {
            while let Some(message) = read(&mut stdout) {
                if sender.send(message).is_err() {
                    break;
                }
            }
        });
        let stdin = server.stdin.take();
        Session { server, stdin, messages, received: Vec::new(), asked: 0, folder }
    }

    fn start(name: &str) -> Session {
        Session::start_with(name, json!({}))
    }

    fn start_with(name: &str, capabilities: Value) -> Session {
        let mut session = Session::silent(name);
        let result = session.ask("initialize", json!({ "processId": null, "rootUri": null, "capabilities": capabilities }));
        assert_eq!(result["result"]["capabilities"]["textDocumentSync"]["change"], 2);
        session.tell("initialized", json!({}));
        session
    }

    fn send_bytes(&mut self, bytes: &[u8]) {
        self.stdin.as_mut().unwrap().write_all(bytes).unwrap();
    }

    fn send(&mut self, mut message: Value) {
        message["jsonrpc"] = "2.0".into();
        self.send_bytes(&framed(&message));
    }

    fn tell(&mut self, method: &str, params: Value) {
        self.send(json!({ "method": method, "params": params }));
    }

    /// Sends a request without waiting, and returns its id.
    fn request(&mut self, method: &str, params: Value) -> i64 {
        self.asked += 1;
        self.send(json!({ "id": self.asked, "method": method, "params": params }));
        self.asked
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        let id = self.request(method, params);
        self.answer(id)
    }

    fn answer(&mut self, id: i64) -> Value {
        self.wait(&format!("the answer to {id}"), |m| m["id"] == id && m.get("method").is_none())
    }

    /// The first message that fits. All others stay.
    #[track_caller]
    fn wait(&mut self, what: &str, fits: impl Fn(&Value) -> bool) -> Value {
        if let Some(i) = self.received.iter().position(&fits) {
            return self.received.remove(i);
        }
        loop {
            match self.messages.recv_timeout(PATIENCE) {
                Ok(message) if fits(&message) => return message,
                Ok(message) => self.received.push(message),
                Err(why) => {
                    let _ = self.server.kill();
                    let mut stderr = String::new();
                    self.server.stderr.take().unwrap().read_to_string(&mut stderr).unwrap();
                    panic!("no {what}: {why}\nreceived: {:#?}\nstderr: {stderr}", self.received);
                }
            }
        }
    }

    fn uri(&self, name: &str) -> String {
        format!("file://{}", self.folder.join(name).display())
    }

    fn open(&mut self, name: &str, text: &str) {
        let document = json!({ "uri": self.uri(name), "languageId": "amy", "version": 1, "text": text });
        self.tell("textDocument/didOpen", json!({ "textDocument": document }));
    }

    /// Replaces the first `old` in line `line` with `new`. There is only ASCII before it.
    fn edit(&mut self, name: &str, version: i64, line: u32, columns: (usize, usize), new: &str) {
        let place = |character| json!({ "line": line, "character": character });
        let change = json!({ "range": { "start": place(columns.0), "end": place(columns.1) }, "text": new });
        self.change(name, version, json!([change]));
    }

    fn change(&mut self, name: &str, version: i64, changes: Value) {
        let document = json!({ "uri": self.uri(name), "version": version });
        self.tell("textDocument/didChange", json!({ "textDocument": document, "contentChanges": changes }));
    }

    fn close(&mut self, name: &str) {
        let document = json!({ "uri": self.uri(name) });
        self.tell("textDocument/didClose", json!({ "textDocument": document }));
    }

    /// What is wrong with this version of a file. Fails if an older version comes after it.
    #[track_caller]
    fn diagnostics(&mut self, name: &str, version: impl Into<Value>) -> Value {
        let (uri, version) = (self.uri(name), version.into());
        let of_file = |m: &Value| m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == *uri;
        let found = self.wait(&format!("diagnostics of version {version} of {name}"), |m| of_file(m) && m["params"]["version"] == version);
        self.received.retain(|m| !of_file(m));
        found["params"]["diagnostics"].clone()
    }

    fn ask_at(&mut self, method: &str, name: &str, line: u32, character: u32) -> Value {
        let params = json!({ "textDocument": { "uri": self.uri(name) }, "position": { "line": line, "character": character } });
        let answer = self.ask(&format!("textDocument/{method}"), params);
        assert!(answer.get("error").is_none(), "{answer}");
        answer["result"].clone()
    }

    fn hover(&mut self, name: &str, line: u32, character: u32) -> String {
        self.ask_at("hover", name, line, character)["contents"]["value"].as_str().unwrap_or("").into()
    }

    /// Ends the conversation, and returns the exit code and what was written to the standard error. That is only at its
    /// end when no process that the server started is left.
    fn end(mut self) -> (Option<i32>, String) {
        self.ask("shutdown", Value::Null);
        self.tell("exit", Value::Null);
        self.wait_for_end()
    }

    fn wait_for_end(&mut self) -> (Option<i32>, String) {
        let mut stderr = String::new();
        self.server.stderr.take().unwrap().read_to_string(&mut stderr).unwrap();
        (self.server.wait().unwrap().code(), stderr)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

fn framed(message: &Value) -> Vec<u8> {
    let body = message.to_string();
    format!("Content-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
}

fn read(from: &mut impl BufRead) -> Option<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if from.read_line(&mut line).ok()? == 0 {
            return None;
        }
        match line.trim_end().split_once(": ") {
            Some(("Content-Length", value)) => length = value.parse().ok(),
            Some(_) => {}
            None => break,
        }
    }
    let mut body = vec![0; length?];
    from.read_exact(&mut body).ok()?;
    Some(serde_json::from_slice(&body).expect("the server writes JSON"))
}

fn range(from: (u32, u32), to: (u32, u32)) -> Value {
    let place = |(line, character)| json!({ "line": line, "character": character });
    json!({ "start": place(from), "end": place(to) })
}

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn files(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

// ---- the experience ----

#[test]
fn shows_what_names_are_and_where_they_come_from() {
    let mut session = Session::start("names");
    session.open("main.amy", TWICE);
    assert_eq!(session.diagnostics("main.amy", 1), json!([]));
    assert_eq!(session.hover("main.amy", 1, 17), "function twice(n: i64): i64");
    assert_eq!(session.hover("main.amy", 2, 8), "answer: i64");
    let place = session.ask_at("definition", "main.amy", 1, 17);
    assert_eq!(place, json!([{ "uri": session.uri("main.amy"), "range": range((0, 9), (0, 14)) }]));
    // Nothing was needed next to the file, and nothing was left there.
    assert_eq!(files(&session.folder), [""; 0]);
    assert_eq!(session.end(), (Some(0), String::new()));
}

#[test]
fn shows_a_mistake_that_is_not_saved() {
    let mut session = Session::start("mistake");
    session.open("main.amy", TWICE);
    assert_eq!(session.diagnostics("main.amy", 1), json!([]));
    session.edit("main.amy", 2, 1, (21, 23), "\"21\"");
    let found = session.diagnostics("main.amy", 2);
    assert_eq!(found.as_array().unwrap().len(), 1, "{found}");
    assert_eq!((&found[0]["message"], &found[0]["range"]), (&"expected i64, found string".into(), &range((1, 21), (1, 25))));
    session.edit("main.amy", 3, 1, (21, 25), "21");
    assert_eq!(session.diagnostics("main.amy", 3), json!([]));
    assert_eq!(files(&session.folder), [""; 0]);
}

#[test]
fn completes_what_is_being_typed() {
    let mut session = Session::start("completion");
    session.open("main.amy", TWICE);
    // `const answer = twi(21` and then `twi` alone, with nothing behind it.
    for (version, text, end) in [(2, "twi(21", 21), (3, "twi", 18)] {
        session.edit("main.amy", version, 1, (15, if version == 2 { 24 } else { 21 }), text);
        let offers = session.ask_at("completion", "main.amy", 1, 18);
        let fits: Vec<_> = offers.as_array().unwrap().iter().filter(|o| o["label"].as_str().unwrap().starts_with("twi")).collect();
        assert_eq!(fits.len(), 1, "{offers}");
        assert_eq!(fits[0]["textEdit"], json!({ "range": range((1, 15), (1, 18)), "newText": "twice" }), "up to {end}");
    }
    session.change("main.amy", 4, json!([{ "text": "const label = \"Amy\"\nprint(label.\n" }]));
    let offers = session.ask_at("completion", "main.amy", 1, 12);
    assert!(offers.as_array().unwrap().iter().any(|o| o["label"] == "length"), "{offers}");
    session.change("main.amy", 5, json!([{ "text": "unknown.\n" }]));
    assert_eq!(session.ask_at("completion", "main.amy", 0, 8), json!([]));
}

#[test]
fn sees_other_files_as_they_are_in_the_editor() {
    let mut session = Session::start("imports");
    write(&session.folder.join("lib.amy"), "export function twice(n: i64): i64 { return n + n }\n");
    session.open("main.amy", "import { twice } from \"./lib\"\nconst answer = twice(21)\nprint(answer)\n");
    assert_eq!(session.diagnostics("main.amy", 1), json!([]));
    assert_eq!(session.hover("main.amy", 1, 17), "function twice(n: i64): i64");
    let place = session.ask_at("definition", "main.amy", 1, 17);
    assert_eq!(place, json!([{ "uri": session.uri("lib.amy"), "range": range((0, 16), (0, 21)) }]));

    // The caller sees an edit in the other file that is not saved, both the new type and the mistake that it makes.
    session.open("lib.amy", "export function twice(n: i64): i64 { return n + n }\n");
    assert_eq!(session.diagnostics("lib.amy", 1), json!([]));
    session.change("lib.amy", 2, json!([{ "text": "export function twice(text: string): string { return text + text }\n" }]));
    let found = session.wait("a mistake of the caller", |m| m["params"]["uri"].as_str().is_some_and(|uri| uri.ends_with("main.amy")) && m["params"]["diagnostics"] != json!([]));
    assert_eq!(found["params"]["diagnostics"][0]["range"], range((1, 21), (1, 23)));
    assert_eq!(session.hover("main.amy", 1, 17), "function twice(text: string): string");
    assert_eq!(session.diagnostics("lib.amy", 2), json!([]));

    // Closed without saving, the file on the disk counts again.
    session.received.clear();
    session.close("lib.amy");
    assert_eq!(session.diagnostics("main.amy", 1), json!([]));
    assert_eq!(session.hover("main.amy", 1, 17), "function twice(n: i64): i64");
    assert_eq!(session.hover("main.amy", 2, 8), "answer: i64");
}

/// Of a program that writes a file, everything is known, and the file does not appear.
#[test]
fn never_runs_the_program() {
    let mut session = Session::start("effect");
    let text = "import { writeFile } from \"fs\"\nconst done = try writeFile(\"effect.txt\", \"x\") catch null\nprint(\"ran\")\n";
    session.open("main.amy", text);
    session.diagnostics("main.amy", 1);
    session.hover("main.amy", 1, 20);
    session.ask_at("completion", "main.amy", 2, 3);
    session.tell("textDocument/didSave", json!({ "textDocument": { "uri": session.uri("main.amy") } }));
    session.hover("main.amy", 1, 20);
    let folder = session.folder.clone();
    assert_eq!(session.end().0, Some(0));
    assert_eq!(files(&folder), [""; 0]);
}

// ---- texts that change ----

/// With news of files that change on the disk, the server can answer about names from what it knows.
#[test]
fn what_is_known_about_names_is_never_old() {
    let watches = json!({ "workspace": { "didChangeWatchedFiles": { "dynamicRegistration": true } } });
    let mut session = Session::start_with("known", watches);
    write(&session.folder.join("twice.amy"), &format!("export {TWICE}"));
    let text = "import { twice } from \"./twice\"\nconst n = twice(1)\nprint(n)\n";
    session.open("main.amy", text);
    assert_eq!(session.diagnostics("main.amy", 1), json!([]));
    let about_n = |session: &mut Session, expected: &str| {
        // Once before the list of names can be there, and often enough that it is in the end.
        for _ in 0..100 {
            assert_eq!(session.hover("main.amy", 2, 6), expected);
        }
        // The list has nothing about names that could stand somewhere.
        let offers = session.ask_at("completion", "main.amy", 2, 7);
        assert!(offers.as_array().is_some_and(|offers| offers.iter().any(|offer| offer["label"] == "n")), "{offers}");
    };
    about_n(&mut session, "n: i64");
    // Another text that says the same in another place.
    session.edit("main.amy", 2, 0, (0, 0), "\n");
    assert_eq!(session.hover("main.amy", 2, 6), "n: i64");
    assert_eq!(session.hover("main.amy", 3, 6), "n: i64");
    session.edit("main.amy", 3, 0, (0, 0), "// ");
    session.change("main.amy", 4, json!([{ "text": text.replace("(1)", "(1) as f64") }]));
    about_n(&mut session, "n: f64");
    session.change("main.amy", 5, json!([{ "text": text }]));
    write(&session.folder.join("twice.amy"), "export function twice(n: i64): string { return `${n}${n}` }\n");
    let changed = json!({ "changes": [{ "uri": session.uri("twice.amy"), "type": 2 }] });
    session.tell("workspace/didChangeWatchedFiles", changed);
    about_n(&mut session, "n: string");
    session.close("main.amy");
    session.open("main.amy", &text.replace("twice(1)", "true"));
    about_n(&mut session, "n: bool");
    assert_eq!(session.end().0, Some(0));
}

/// Each process reads only so much. Nobody notices when another one takes its place.
#[test]
fn goes_on_after_a_lot_of_text() {
    let mut session = Session::start("much");
    let functions: String = (0..3000).map(|i| format!("function f{i}(n: i64): i64 {{ return n + {i} }}\n")).collect();
    session.open("main.amy", &functions);
    for version in 2..40 {
        session.change("main.amy", version, json!([{ "text": format!("{functions}const n = {version} + true\n") }]));
        assert_eq!(session.diagnostics("main.amy", version)[0]["range"]["start"]["line"], 3000, "{version}");
        assert_eq!(session.hover("main.amy", 3000, 7), "", "{version}");
        assert_eq!(session.hover("main.amy", 2999, 11), "function f2999(n: i64): i64", "{version}");
    }
    assert_eq!(session.end().0, Some(0));
}

#[test]
fn only_the_last_of_many_edits_counts() {
    let mut session = Session::start("rapid");
    session.open("main.amy", "const a = 1\nprint(a)\n");
    let last = 201;
    for version in 2..=last {
        // Every other version is wrong. The last one is, too.
        session.edit("main.amy", version, 0, (6, 7), if version % 2 == 0 { "a" } else { "b" });
    }
    let found = session.diagnostics("main.amy", last);
    assert_eq!(found[0]["message"], "`a` is not defined");
    // After it, nothing about an older version can come: this answer is younger than all of them.
    session.hover("main.amy", 0, 0);
    let late: Vec<_> = session.received.iter().filter(|m| m["method"] == "textDocument/publishDiagnostics").collect();
    assert!(late.is_empty(), "{late:?}");
}

/// What is shown after many edits is what a new server finds in the same text.
#[test]
fn many_small_edits_make_the_same_text() {
    let mut session = Session::start("same");
    let mut text = String::from("const s = \"é😀\"\r\nprint(s)\r\n");
    session.open("main.amy", &text);
    // Always in front of the closing quote, which is 13 units into the line, plus those added.
    for (i, added) in ["ü", "😀", "x", "\\n", "e\u{301}"].iter().enumerate() {
        let at = 14 - 1 + text.lines().next().unwrap()[11..].trim_end_matches('"').encode_utf16().count() - 2;
        session.edit("main.amy", i as i64 + 2, 0, (at - 1, at - 1), added);
        let quote = text.find("\"\r\n").unwrap();
        text.insert_str(quote, added);
    }
    session.edit("main.amy", 7, 1, (6, 7), "t");
    let edited = session.diagnostics("main.amy", 7);
    session.open("other.amy", &text.replace("(s)", "(t)"));
    assert_eq!(edited, session.diagnostics("other.amy", 1));
    assert_eq!(edited[0]["range"], range((1, 6), (1, 7)));
}

#[test]
fn an_edit_that_makes_no_sense_changes_nothing() {
    let mut session = Session::start("broken-edit");
    session.open("main.amy", TWICE);
    session.diagnostics("main.amy", 1);
    let insert = json!({ "range": range((0, 0), (0, 0)), "text": "const early = 1\n" });
    let reversed = json!({ "range": range((2, 0), (1, 0)), "text": "" });
    session.change("main.amy", 2, json!([insert, reversed]));
    session.wait("a complaint", |m| m["method"] == "window/logMessage");
    // Whatever it answered now could be about another text than the editor shows.
    let params = json!({ "textDocument": { "uri": session.uri("main.amy") }, "position": { "line": 1, "character": 17 } });
    assert_eq!(session.ask("textDocument/hover", params.clone())["error"]["code"], -32803);
    session.change("main.amy", 3, json!([insert]));
    assert_eq!(session.ask("textDocument/hover", params)["error"]["code"], -32803);
    // The whole text puts an end to that.
    session.change("main.amy", 4, json!([{ "text": TWICE }]));
    assert_eq!(session.diagnostics("main.amy", 4), json!([]));
    assert_eq!(session.hover("main.amy", 1, 17), "function twice(n: i64): i64");
}

#[test]
fn a_file_can_be_saved_closed_and_opened_again() {
    let mut session = Session::start("reopen");
    session.open("main.amy", "print(a)\n");
    assert_eq!(session.diagnostics("main.amy", 1)[0]["message"], "`a` is not defined");
    session.close("main.amy");
    assert_eq!(session.diagnostics("main.amy", Value::Null), json!([]));
    write(&session.folder.join("main.amy"), TWICE);
    session.open("main.amy", TWICE);
    assert_eq!(session.diagnostics("main.amy", 1), json!([]));
    session.tell("textDocument/didSave", json!({ "textDocument": { "uri": session.uri("main.amy") } }));
    assert_eq!(session.hover("main.amy", 2, 8), "answer: i64");
}

/// The address of a file can be written in several ways.
#[test]
fn addresses_that_differ_can_be_the_same_file() {
    let mut session = Session::start("addresses");
    session.open("m%61in.amy", TWICE);
    session.diagnostics("m%61in.amy", 1);
    assert_eq!(session.hover("main.amy", 2, 8), "answer: i64");
    session.open("a%20b%C3%A9.amy", "print(x)\n");
    assert_eq!(session.diagnostics("a%20b%C3%A9.amy", 1)[0]["message"], "`x` is not defined");
}

// ---- files on the disk ----

#[test]
fn a_missing_file_can_appear_and_go() {
    let watches = json!({ "workspace": { "didChangeWatchedFiles": { "dynamicRegistration": true } } });
    let mut session = Session::start_with("late-file", watches);
    let registration = session.wait("a registration", |m| m["method"] == "client/registerCapability");
    assert_eq!(registration["params"]["registrations"][0]["registerOptions"]["watchers"][0]["globPattern"], "**/*.amy");
    session.send(json!({ "id": registration["id"], "result": null }));

    session.open("main.amy", "import { a } from \"./late\"\nprint(a)\n");
    let found = session.diagnostics("main.amy", 1);
    assert!(found[0]["message"].as_str().unwrap().starts_with("cannot read "), "{found}");
    let late = session.folder.join("late.amy");
    let changed = json!({ "changes": [{ "uri": session.uri("late.amy"), "type": 1 }] });
    write(&late, "export const a = 1\n");
    session.tell("workspace/didChangeWatchedFiles", changed.clone());
    assert_eq!(session.diagnostics("main.amy", 1), json!([]));
    std::fs::remove_file(&late).unwrap();
    session.tell("workspace/didChangeWatchedFiles", changed);
    assert_eq!(session.diagnostics("main.amy", 1).as_array().unwrap().len(), 1);
}

/// A mistake in a file that is not open is shown there, and goes when the file is right.
#[test]
fn mistakes_in_closed_files_come_and_go() {
    let mut session = Session::start("closed-file");
    let lib = session.folder.join("lib.amy");
    write(&lib, "export const a = = 1\n");
    session.open("main.amy", "import { a } from \"./lib\"\nprint(a)\n");
    assert_eq!(session.diagnostics("lib.amy", Value::Null)[0]["range"], range((0, 17), (0, 18)));
    write(&lib, "export const a = 1\n");
    // This editor does not watch files, so saving anything looks again.
    session.tell("textDocument/didSave", json!({ "textDocument": { "uri": session.uri("main.amy") } }));
    assert_eq!(session.diagnostics("lib.amy", Value::Null), json!([]));
}

#[test]
fn files_can_import_each_other_in_circles() {
    let mut session = Session::start("circle");
    session.open("a.amy", "import { b } from \"./b\"\nexport const a = 1\nprint(b)\n");
    session.open("b.amy", "import { a } from \"./a\"\nexport const b = 1\n");
    let found = session.wait("a mistake", |m| m["params"]["diagnostics"][0]["message"].as_str().is_some_and(|m| m.contains("imports itself")));
    assert!(found["params"]["version"] == 1, "{found}");
    assert_eq!(session.hover("a.amy", 1, 13), "a: i64");
}

// ---- the protocol ----

#[test]
fn follows_the_order_of_a_conversation() {
    let mut session = Session::silent("order");
    session.tell("textDocument/didOpen", json!({}));
    assert_eq!(session.ask("textDocument/hover", json!({}))["error"]["code"], -32002);
    let result = session.ask("initialize", json!({ "capabilities": {} }));
    assert_eq!(result["result"]["capabilities"]["positionEncoding"], "utf-16");
    assert_eq!(session.ask("initialize", json!({}))["error"]["code"], -32600);
    session.tell("initialized", json!({}));
    assert_eq!(session.ask("textDocument/rename", json!({}))["error"]["code"], -32601);
    assert_eq!(session.ask("$/unknown", json!({}))["error"]["code"], -32601);
    session.tell("$/unknown", json!({}));
    assert_eq!(session.ask("textDocument/hover", json!({ "position": 1 }))["error"]["code"], -32602);
    let nowhere = json!({ "textDocument": { "uri": "file:///nowhere.amy" }, "position": { "line": 0, "character": 0 } });
    assert_eq!(session.ask("textDocument/hover", nowhere)["error"]["code"], -32803);
    assert_eq!(session.ask("shutdown", Value::Null)["result"], Value::Null);
    assert_eq!(session.ask("textDocument/hover", json!({}))["error"]["code"], -32600);
    session.tell("exit", Value::Null);
    assert_eq!(session.wait_for_end(), (Some(0), String::new()));
    // Each request got one answer, and no notification did.
    assert_eq!(session.received, [""; 0]);
}

#[test]
fn ends_with_an_error_without_shutdown() {
    let mut session = Session::start("exit");
    session.tell("exit", Value::Null);
    assert_eq!(session.wait_for_end().0, Some(1));
    let mut session = Session::start("end-of-input");
    session.open("main.amy", TWICE);
    session.stdin = None;
    assert_eq!(session.wait_for_end().0, Some(1));
}

#[test]
fn reads_messages_however_they_arrive() {
    let mut session = Session::start("framing");
    // One byte at a time, with another header and another way to write the first.
    let body = json!({ "jsonrpc": "2.0", "id": "é", "method": "a" }).to_string();
    let message = format!("content-length:{}\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n{body}", body.len());
    for byte in message.as_bytes() {
        session.send_bytes(&[*byte]);
    }
    assert_eq!(session.wait("an answer", |m| m["id"] == "é")["error"]["code"], -32601);
    // Two at once.
    let two = [framed(&json!({ "id": 101, "method": "b" })), framed(&json!({ "id": 102, "method": "c" }))].concat();
    session.send_bytes(&two);
    session.answer(101);
    session.answer(102);
    // Not JSON, and JSON that is no message. Both leave the next message readable.
    session.send_bytes(b"Content-Length: 5\r\n\r\n{\"a\":");
    assert_eq!(session.wait("a complaint", |m| m["error"]["code"] == -32700)["id"], Value::Null);
    session.send_bytes(b"Content-Length: 2\r\n\r\n[]");
    assert_eq!(session.wait("a complaint", |m| m["error"]["code"] == -32600)["id"], Value::Null);
    assert_eq!(session.end(), (Some(0), String::new()));
}

#[test]
fn stops_where_no_message_can_be_found() {
    for (i, bytes) in ["Content-Length: x\r\n\r\n", "Content-Length: 99999999999\r\n\r\n", "\r\n", &"a".repeat(5000), "Content-Length: 9\r\n\r\n{}"].iter().enumerate() {
        let mut session = Session::start(&format!("lost-{i}"));
        session.send_bytes(bytes.as_bytes());
        session.stdin = None;
        session.wait("a complaint", |m| m["error"]["code"] == -32700);
        assert_eq!(session.wait_for_end().0, Some(1), "{bytes:.20}");
    }
}

#[test]
fn a_question_can_be_taken_back() {
    let mut session = Session::start("cancel");
    // Large enough that the answer cannot be there before the cancellation.
    let text: String = (0..20_000).map(|i| format!("function f{i}(n: i64): i64 {{ return n + {i} }}\n")).collect();
    session.open("main.amy", &text);
    let place = json!({ "textDocument": { "uri": session.uri("main.amy") }, "position": { "line": 0, "character": 10 } });
    let ids: Vec<_> = (0..8).map(|_| session.request("textDocument/hover", place.clone())).collect();
    for id in &ids[1..] {
        session.tell("$/cancelRequest", json!({ "id": id }));
    }
    assert_eq!(session.answer(ids[0])["result"]["contents"]["value"], "function f0(n: i64): i64");
    for id in &ids[1..] {
        assert_eq!(session.answer(*id)["error"]["code"], -32800);
    }
    // Neither an answered nor an unknown one is an error.
    session.tell("$/cancelRequest", json!({ "id": ids[0] }));
    session.tell("$/cancelRequest", json!({ "id": "unknown" }));
    assert_eq!(session.end().0, Some(0));
}

/// The compiler can overflow its stack on such a program. That costs one answer, not the server.
#[test]
fn survives_a_crash_of_the_compiler() {
    let mut session = Session::start("crash");
    let (open, close) = ("(1 + ".repeat(20), ")".repeat(20));
    let deep: String = (0..9000).map(|i| format!("function f{i}() {{ return {open}f{}(){close} }}\n", i + 1)).collect();
    session.open("deep.amy", &format!("{deep}function f9000() {{ return 1 }}\n"));
    session.open("main.amy", TWICE);
    assert_eq!(session.diagnostics("main.amy", 1), json!([]));
    let found = session.diagnostics("deep.amy", 1);
    assert!(found[0]["message"].as_str().unwrap().starts_with("the compiler stopped unexpectedly"), "{found}");
    assert_eq!(session.hover("main.amy", 1, 17), "function twice(n: i64): i64");
    session.change("deep.amy", 2, json!([{ "text": TWICE }]));
    assert_eq!(session.diagnostics("deep.amy", 2), json!([]));
    assert_eq!(session.end().0, Some(0));
}

#[test]
fn tells_editors_what_they_understand() {
    let capabilities = json!({ "textDocument": { "hover": { "contentFormat": ["markdown"] }, "publishDiagnostics": { "relatedInformation": true } } });
    let mut session = Session::start_with("capabilities", capabilities);
    session.open("main.amy", "const xs = [1]\nlet ys = xs\nprint(xs)\nprint(ys)\n");
    let found = session.diagnostics("main.amy", 1);
    assert_eq!(found[0]["relatedInformation"][0]["message"], "it was moved here", "{found}");
    assert_eq!(found[0]["relatedInformation"][0]["location"]["range"], range((1, 9), (1, 11)));
    assert_eq!(session.hover("main.amy", 1, 5), "```amy\nys: i64[]\n```");
    let mut session = Session::start("no-capabilities");
    session.open("main.amy", "const xs = [1]\nlet ys = xs\nprint(xs)\nprint(ys)\n");
    assert_eq!(session.diagnostics("main.amy", 1)[0].get("relatedInformation"), None);
}
