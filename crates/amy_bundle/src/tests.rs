//! What can be tested on every computer. `tests/bundle.rs` of `amy_cli` makes real apps on a Mac.
use crate::finder;
use crate::libraries::{Library, Needs};
use crate::plan::{self, Input, Places, Step};
use crate::settings::Settings;
use std::path::Path;

fn settings(program: &str, json: &str) -> Result<Settings, String> {
    Settings::read(Path::new(program), Some(json))
}

#[test]
fn an_app_needs_no_settings() {
    let Settings { name, id, version, .. } = Settings::read(Path::new("apps/hello-server.amy"), None).unwrap();
    assert_eq!([name, id, version], ["Hello Server", "local.hello-server", "1.0"]);
}

#[test]
fn mistakes_in_settings_say_what_to_do() {
    for (json, reason) in [
        (r#"{ "nmae": "Counter" }"#, "\"nmae\" is not known\nit can have \"name\", \"id\""),
        (r#"{ "plist": { "CFBundleExecutable": "Other" } }"#, "\"plist\" cannot have CFBundleExecutable"),
        (r#"{ "id": "counter" }"#, "\"counter\" cannot be an id\nit is made of A-Z, 0-9 and -, with dots between"),
        (r#"{ "version": "1.0-beta" }"#, "\"version\" cannot be \"1.0-beta\"\nit is one to three numbers"),
        (r#"{ "resources": ["../words.txt"] }"#, "\"../words.txt\" has to be in the folder of the program"),
        (r#"{ "name": "a/b" }"#, "an app cannot have the name \"a/b\""),
        (r#"{ "opens": "csv" }"#, "\"opens\" has to be an array of texts, such as [\"csv\", \"txt\"]"),
        (r#"{ "plist": { "LSEnvironment": null } }"#, "\"plist\" has to be an object without `null`"),
    ] {
        let said = settings("counter.amy", json).unwrap_err();
        assert!(said.starts_with(reason), "{json}: {said}");
    }
}

/// The steps as lines, without the folder that they are done in.
fn lines(steps: &[Step]) -> String {
    let line = |step: &Step| match step {
        Step::Write { to, bytes } => match std::str::from_utf8(bytes) {
            Ok(text) if to.ends_with("entitlements.plist") => format!("write {} {}", to.display(), text.lines().filter(|line| line.contains("key")).collect::<String>()),
            _ => format!("write {}", to.display()),
        },
        Step::Copy { from, to } => format!("copy {} {}", from.display(), to.display()),
        Step::Link { to, target } => format!("link {} {}", to.display(), target.display()),
        Step::Run(tools) => {
            let line = |tool: &plan::Tool| [&[tool.program.trim_start_matches("/usr/bin/").into()], &tool.args[..]].concat().join(" ".as_ref()).into_string().unwrap();
            tools.iter().map(line).collect::<Vec<_>>().join("\n& ")
        }
        Step::Icon { to, pictures } => format!("icon {} of {}", to.display(), pictures.len()),
        Step::Rename(folder) => format!("rename {}", folder.display()),
        Step::Clean(image) => format!("clean {}", image.display()),
        Step::Notarize { file, profile } => format!("notarize {} as {profile}", file.display()),
    };
    steps.iter().map(|step| line(step).replace("/stage/", "") + "\n").collect()
}

#[test]
fn an_app_is_two_files_and_a_signature() {
    let settings = Settings::read(Path::new("counter.amy"), None).unwrap();
    let (needs, places) = (Needs::default(), Places::new(Path::new("/stage"), "Counter"));
    let steps = plan::steps(&Input { settings: &settings, folder: Path::new(""), icon: None, needs: &needs, places: &places, disk: false, identity: None, profile: None });
    assert_eq!(lines(&steps), "write root/Counter.app/Contents/Info.plist\ncodesign --force --sign - --strip-disallowed-xattrs root/Counter.app\n");
}

#[test]
fn a_disk_image_for_others_has_everything_signed_from_the_inside_to_the_outside() {
    let json = r#"{ "id": "com.example.counter", "icon": "icon.png", "resources": ["data/words.txt"], "macOS": "14.2", "menuBarOnly": true, "opens": [".csv"],
        "plist": { "NSCameraUsageDescription": "To scan <codes>", "CFBundleName": "Count" } }"#;
    let settings = settings("counter.amy", json).unwrap();
    let ask = |asked: &str, name: &str| vec![(asked.to_string(), name.to_string())];
    let library = |name: &str, asks| Library { name: name.into(), from: Path::new("/lib").join(name), asks };
    let needs = Needs { asks: ask("libtop.dylib", "libtop.dylib"), libraries: vec![library("libbase.dylib", vec![]), library("libtop.dylib", ask("/lib/libbase.dylib", "libbase.dylib"))], macos: (15, 1) };
    let places = Places::new(Path::new("/stage"), "Counter");
    let steps = plan::steps(&Input { settings: &settings, folder: Path::new("/here"), icon: Some(512), needs: &needs, places: &places, disk: true, identity: Some("Me"), profile: Some("mine") });
    let app = "root/Counter.app/Contents";
    assert_eq!(
        lines(&steps),
        format!(
            "write {app}/Info.plist
copy /lib/libbase.dylib {app}/Frameworks/libbase.dylib
copy /lib/libtop.dylib {app}/Frameworks/libtop.dylib
install_name_tool -change libtop.dylib @executable_path/../Frameworks/libtop.dylib {app}/MacOS/Counter
& install_name_tool -id @rpath/libbase.dylib {app}/Frameworks/libbase.dylib
& install_name_tool -id @rpath/libtop.dylib -change /lib/libbase.dylib @loader_path/libbase.dylib {app}/Frameworks/libtop.dylib
sips --resampleHeightWidth 32 32 /here/icon.png --out 32.png
& sips --resampleHeightWidth 64 64 /here/icon.png --out 64.png
& sips --resampleHeightWidth 128 128 /here/icon.png --out 128.png
& sips --resampleHeightWidth 256 256 /here/icon.png --out 256.png
icon {app}/Resources/AppIcon.icns of 5
copy /here/data/words.txt {app}/Resources/data/words.txt
rename {app}/Resources
codesign --force --sign Me --timestamp --strip-disallowed-xattrs {app}/Frameworks/libbase.dylib
& codesign --force --sign Me --timestamp --strip-disallowed-xattrs {app}/Frameworks/libtop.dylib
write entitlements.plist \t<key>com.apple.security.device.camera</key>
codesign --force --sign Me --timestamp --options runtime --entitlements entitlements.plist --strip-disallowed-xattrs root/Counter.app
link root/Applications /Applications
write root/.DS_Store
hdiutil makehybrid -hfs -hfs-volume-name Counter -o raw.dmg root
clean raw.dmg
/usr/sbin/diskutil image create from --format ULMO raw.dmg disk.dmg
codesign --sign Me --timestamp --identifier com.example.counter.dmg disk.dmg
notarize disk.dmg as mine
xcrun stapler staple disk.dmg
"
        )
    );
    let Step::Write { bytes, .. } = &steps[0] else { panic!() };
    let plist = String::from_utf8(bytes.clone()).unwrap();
    for line in [
        "\t<key>LSUIElement</key>\n\t<true/>\n",
        "\t\t\t<key>CFBundleTypeExtensions</key>\n\t\t\t<array>\n\t\t\t\t<string>csv</string>\n",
        "\t<key>NSCameraUsageDescription</key>\n\t<string>To scan &lt;codes&gt;</string>\n",
        "\t<key>CFBundleIconFile</key>\n\t<string>AppIcon</string>\n",
        // What someone writes wins, and so does a library that needs a newer macOS than the app.
        "\t<key>CFBundleName</key>\n\t<string>Count</string>\n",
        "\t<key>LSMinimumSystemVersion</key>\n\t<string>15.1</string>\n",
    ] {
        assert!(plist.contains(line), "{line} is not in {plist}");
    }
}

/// Goes the way of Finder: from the head to the table of blocks, to the tree, and to its leaf.
#[test]
fn finder_finds_the_places_of_the_icons() {
    let file = finder::window("(1) Zähler.app");
    let number = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap()) as usize;
    assert_eq!(&file[..8], b"\0\0\0\x01Bud1");
    let table = 4 + number(8);
    // The lower five bits of a place say how large the block is.
    let block = |n: usize| 4 + (number(table + 8 + 4 * n) & !31);
    let directory = table + 8 + 256 * 4;
    assert_eq!(&file[directory..directory + 9], b"\0\0\0\x01\x04DSDB");
    let leaf = block(number(block(number(directory + 9))));
    let (count, mut at) = (number(leaf + 4), leaf + 8);
    let mut records = Vec::new();
    for _ in 0..count {
        let length = number(at);
        let units: Vec<u16> = file[at + 4..at + 4 + 2 * length].as_chunks().0.iter().map(|unit| u16::from_be_bytes(*unit)).collect();
        at += 4 + 2 * length;
        let code = String::from_utf8_lossy(&file[at..at + 4]).into_owned();
        let blob = &file[at + 4..at + 8] == b"blob";
        let place = (code == "Iloc").then(|| (number(at + 12), number(at + 16)));
        at += if blob { 12 + number(at + 8) } else { 12 };
        records.push((String::from_utf16(&units).unwrap(), code, place));
    }
    let record = |file: &str, code: &str, place| (file.to_string(), code.to_string(), place);
    let window = ["bwsp", "icvl", "icvp", "vSrn"].map(|code| record(".", code, None));
    // In the order of the names, in which it searches.
    let first = record("(1) Zähler.app", "Iloc", Some((150, 160)));
    assert_eq!(records, [&[first][..], &window, &[record("Applications", "Iloc", Some((410, 160)))]].concat());
}
