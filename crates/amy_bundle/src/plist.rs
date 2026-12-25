//! Property lists, the form in which macOS reads settings: as XML in an app, and as bytes in what Finder keeps.
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq)]
pub enum Plist {
    Bool(bool),
    Whole(i64),
    Real(f64),
    Text(String),
    List(Vec<Plist>),
    Dict(BTreeMap<String, Plist>),
}

/// A `Dict` with these entries.
pub fn dict<const N: usize>(entries: [(&str, Plist); N]) -> Plist {
    Plist::Dict(entries.into_iter().map(|(key, value)| (key.to_string(), value)).collect())
}

impl From<&str> for Plist {
    fn from(text: &str) -> Plist {
        Plist::Text(text.to_string())
    }
}

impl Plist {
    /// The same as in JSON, or nothing if a property list cannot say it: it knows no `null`, and XML no control characters.
    pub fn of(json: &Value) -> Option<Plist> {
        let fits = |text: &str| !text.contains(|c: char| c.is_control() && !matches!(c, '\t' | '\n'));
        Some(match json {
            Value::Null => return None,
            Value::Bool(value) => Plist::Bool(*value),
            Value::Number(n) => n.as_i64().map(Plist::Whole).or_else(|| n.as_f64().map(Plist::Real))?,
            Value::String(text) => Plist::Text(Some(text).filter(|text| fits(text))?.clone()),
            Value::Array(items) => Plist::List(items.iter().map(Plist::of).collect::<Option<_>>()?),
            Value::Object(entries) => Plist::Dict(entries.iter().map(|(key, value)| Some((Some(key).filter(|key| fits(key))?.clone(), Plist::of(value)?))).collect::<Option<_>>()?),
        })
    }

    /// A file of its own, as `Info.plist` is one.
    pub fn xml(&self) -> String {
        let mut to = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n");
        self.write(0, &mut to);
        to + "</plist>\n"
    }

    fn write(&self, depth: usize, to: &mut String) {
        let tabs = "\t".repeat(depth);
        let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        match self {
            Plist::Bool(value) => writeln!(to, "{tabs}<{value}/>"),
            Plist::Whole(n) => writeln!(to, "{tabs}<integer>{n}</integer>"),
            Plist::Real(n) => writeln!(to, "{tabs}<real>{n}</real>"),
            Plist::Text(text) => writeln!(to, "{tabs}<string>{}</string>", escape(text)),
            Plist::List(items) => {
                writeln!(to, "{tabs}<array>").unwrap();
                items.iter().for_each(|item| item.write(depth + 1, to));
                writeln!(to, "{tabs}</array>")
            }
            Plist::Dict(entries) => {
                writeln!(to, "{tabs}<dict>").unwrap();
                for (key, value) in entries {
                    writeln!(to, "{tabs}\t<key>{}</key>", escape(key)).unwrap();
                    value.write(depth + 1, to);
                }
                writeln!(to, "{tabs}</dict>")
            }
        }
        .unwrap();
    }

    /// The form that Finder writes. Only for a few values: there is one byte to say which one is meant.
    pub fn binary(&self) -> Vec<u8> {
        let mut objects = Vec::new();
        self.add(&mut objects);
        let count = u8::try_from(objects.len()).expect("there are only a few values");
        let mut bytes = b"bplist00".to_vec();
        let mut places = Vec::new();
        for object in objects {
            places.extend((bytes.len() as u32).to_be_bytes());
            bytes.extend(object);
        }
        let table = bytes.len() as u64;
        bytes.extend(places);
        // How wide a place and a number of an object are, how many there are, which one is the outermost, and the table.
        bytes.extend([0, 0, 0, 0, 0, 0, 4, 1]);
        for n in [count.into(), 0, table] {
            bytes.extend(n.to_be_bytes());
        }
        bytes
    }

    /// Adds this and what is in it, and returns its number.
    fn add(&self, objects: &mut Vec<Vec<u8>>) -> u8 {
        let at = objects.len();
        objects.push(Vec::new());
        // The upper half of the first byte says what it is, the lower one how much, or that a number with that comes next.
        let start = |kind: u8, count: usize| match count {
            0..15 => vec![kind | count as u8],
            _ => [&[kind | 15, 0x11][..], &u16::try_from(count).expect("it is short").to_be_bytes()].concat(),
        };
        objects[at] = match self {
            Plist::Bool(value) => vec![8 + u8::from(*value)],
            Plist::Whole(n) => [&[0x13][..], &n.to_be_bytes()].concat(),
            Plist::Real(n) => [&[0x23][..], &n.to_be_bytes()].concat(),
            Plist::Text(text) if text.is_ascii() => [&start(0x50, text.len())[..], text.as_bytes()].concat(),
            Plist::Text(text) => {
                let units: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
                [start(0x60, units.len() / 2), units].concat()
            }
            Plist::List(items) => {
                let numbers: Vec<u8> = items.iter().map(|item| item.add(objects)).collect();
                [start(0xa0, items.len()), numbers].concat()
            }
            Plist::Dict(entries) => {
                let keys: Vec<u8> = entries.keys().map(|key| Plist::Text(key.clone()).add(objects)).collect();
                let values: Vec<u8> = entries.values().map(|value| value.add(objects)).collect();
                [start(0xd0, entries.len()), keys, values].concat()
            }
        };
        at as u8
    }
}
