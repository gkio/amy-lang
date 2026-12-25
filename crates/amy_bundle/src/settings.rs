//! What an app is called, what belongs to it and so on: the file `counter.app.json` next to `counter.amy`. It has what is
//! always the same. What differs from one computer or day to the next, such as the certificate, is said with the command.
use crate::plist::Plist;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Component, Path};

/// What `NSView.displayLink` of `"ui"` needs. Without a number, clang makes programs that only run on this version of macOS
/// and later ones.
const MACOS: &str = "14.0";

#[derive(Debug, PartialEq)]
pub struct Settings {
    pub name: String,
    /// Under which macOS knows the app, and keeps what someone has allowed it.
    pub id: String,
    /// Whether someone chose the `id`.
    pub chosen: bool,
    pub version: String,
    /// A PNG. All paths start in the folder of the program.
    pub icon: Option<String>,
    /// Neither in the Dock nor in the list of ⌘⇥.
    pub menu_bar_only: bool,
    /// Endings of files that the app can open.
    pub opens: Vec<String>,
    /// Files and folders that come along.
    pub resources: Vec<String>,
    /// The oldest version it runs on.
    pub macos: String,
    /// More for `Info.plist`, which wins over what it would have otherwise.
    pub plist: BTreeMap<String, Plist>,
}

const KNOWN: &str = "it can have \"name\", \"id\", \"version\", \"icon\", \"menuBarOnly\", \"opens\", \"resources\", \"macOS\" and \"plist\"";

impl Settings {
    /// Reads the text of the file, if there is one, for the app of `program`.
    pub fn read(program: &Path, json: Option<&str>) -> Result<Settings, String> {
        let mut json = match json.map(serde_json::from_str) {
            None => Map::new(),
            Some(Ok(Value::Object(entries))) => entries,
            Some(Ok(_)) => return Err(format!("it has to be an object, such as {{ \"name\": \"Counter\" }}\n{KNOWN}")),
            Some(Err(e)) => return Err(e.to_string()),
        };
        let name = text(&mut json, "name", "Counter")?.unwrap_or_else(|| title(program));
        let id = text(&mut json, "id", "com.example.counter")?;
        let settings = Settings {
            chosen: id.is_some(),
            id: id.unwrap_or_else(|| format!("local.{}", name.to_lowercase().replace(|c: char| !c.is_ascii_alphanumeric(), "-"))),
            version: text(&mut json, "version", "1.0.2")?.unwrap_or_else(|| "1.0".to_string()),
            icon: text(&mut json, "icon", "icon.png")?,
            menu_bar_only: match json.remove("menuBarOnly") {
                None => false,
                Some(Value::Bool(value)) => value,
                Some(_) => return Err("\"menuBarOnly\" has to be true or false".to_string()),
            },
            opens: texts(&mut json, "opens", "[\"csv\", \"txt\"]")?,
            resources: texts(&mut json, "resources", "[\"sounds\", \"words.txt\"]")?,
            macos: text(&mut json, "macOS", "14.0")?.unwrap_or_else(|| MACOS.to_string()),
            plist: match json.remove("plist").as_ref().map(Plist::of) {
                None => BTreeMap::new(),
                Some(Some(Plist::Dict(entries))) => entries,
                Some(_) => return Err("\"plist\" has to be an object without `null`, such as { \"NSCameraUsageDescription\": \"To scan codes\" }".to_string()),
            },
            name,
        };
        if let Some(unknown) = json.keys().next() {
            return Err(format!("\"{unknown}\" is not known\n{KNOWN}"));
        }
        settings.check().map(|()| settings)
    }

    fn check(&self) -> Result<(), String> {
        let Settings { name, id, version, macos, .. } = self;
        if name.is_empty() || name.starts_with('.') || name.len() > 200 || name.contains(|c: char| c.is_control() || matches!(c, '/' | ':')) {
            return Err(format!("an app cannot have the name {name:?}"));
        }
        // Apple's rules for `CFBundleIdentifier` and `CFBundleVersion`.
        let plain = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if !id.contains('.') || !id.split('.').all(plain) {
            return Err(format!("{id:?} cannot be an id\nit is made of A-Z, 0-9 and -, with dots between, and starts with a domain backwards, such as com.example.counter"));
        }
        for (key, value) in [("version", version), ("macOS", macos)] {
            if value.split('.').count() > 3 || !value.split('.').all(|part| part.parse::<u16>().is_ok_and(|n| n.to_string() == part)) {
                return Err(format!("\"{key}\" cannot be {value:?}\nit is one to three numbers with dots between, such as 1.0.2"));
            }
        }
        // They keep their path in the app, so that the program finds them in the same way there.
        for path in self.resources.iter().chain(&self.icon) {
            if path.is_empty() || !Path::new(path).components().all(|part| matches!(part, Component::Normal(_))) {
                return Err(format!("{path:?} has to be in the folder of the program, and be named from there"));
            }
        }
        if self.plist.contains_key("CFBundleExecutable") {
            return Err("\"plist\" cannot have CFBundleExecutable, since amy names the program".to_string());
        }
        Ok(())
    }
}

/// `hello-server.amy` is the program of `Hello Server`.
fn title(program: &Path) -> String {
    let stem = program.file_stem().unwrap_or_default().to_string_lossy();
    let word = |word: &str| word.chars().take(1).flat_map(char::to_uppercase).chain(word.chars().skip(1)).collect::<String>();
    stem.split(['-', '_', ' ']).filter(|part| !part.is_empty()).map(word).collect::<Vec<_>>().join(" ")
}

fn text(json: &mut Map<String, Value>, key: &str, example: &str) -> Result<Option<String>, String> {
    match json.remove(key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(format!("\"{key}\" has to be a text, such as \"{example}\"")),
    }
}

fn texts(json: &mut Map<String, Value>, key: &str, example: &str) -> Result<Vec<String>, String> {
    let texts = match json.remove(key) {
        None => Some(Vec::new()),
        Some(Value::Array(items)) => items.into_iter().map(|item| item.as_str().map(str::to_string)).collect(),
        Some(_) => None,
    };
    texts.ok_or_else(|| format!("\"{key}\" has to be an array of texts, such as {example}"))
}
