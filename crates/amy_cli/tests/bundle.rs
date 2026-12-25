//! Apps and disk images for the Mac, made and checked with the tools of macOS. `amy_bundle` tests the plan for them.
#![cfg(target_os = "macos")]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Place(folder)
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn amy(&self, args: &[&str]) -> (Option<i32>, String) {
        let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
        let output = amy.current_dir(&self.0).env("XDG_CACHE_HOME", &self.0).env("LIBRARY_PATH", &self.0).args(args).output().unwrap();
        (output.status.code(), String::from_utf8(output.stdout).unwrap() + &String::from_utf8(output.stderr).unwrap())
    }

    /// Runs a tool that has to succeed.
    fn tool(&self, program: &str, args: &[&str]) {
        let output = Command::new(program).current_dir(&self.0).args(args).output().unwrap();
        assert!(output.status.success(), "{program} {args:?}: {output:?}");
    }

    /// What an app prints that is started as Finder does it, in `/`.
    fn start(&self, app: &str, name: &str) -> String {
        let output = Command::new(self.0.join(app).join("Contents/MacOS").join(name)).current_dir("/").output().unwrap();
        String::from_utf8(output.stdout).unwrap() + &String::from_utf8(output.stderr).unwrap()
    }
}

/// Lets go of the disk image also if a check fails.
struct Mounted<'a>(&'a Place);

impl Drop for Mounted<'_> {
    fn drop(&mut self) {
        let _ = Command::new("hdiutil").current_dir(&self.0.0).args(["detach", "-force", "mounted"]).output();
    }
}

/// With all that can go wrong on the way: a library that needs another one, a note of Finder on a file, and letters that the disk
/// writes in another way.
#[test]
fn an_app_works_from_its_disk_image() {
    let place = Place::new("bundle-disk");
    place.write("base.amy", "extern function base(): i32 { return 40 }\n");
    place.write("top.amy", "extern library \"base\"\nextern function base(): i32\nextern function top(): i32 { unsafe { return base() + 2 } }\n");
    place.write("zähler.amy", "import { readFile } from \"fs\"\nextern library \"top\"\nextern function top(): i32\nprint(try readFile(\"daten/grüße.txt\"))\nunsafe { print(top()) }\n");
    place.write("daten/grüße.txt", "Grüße");
    place.write("zähler.app.json", r#"{ "id": "com.example.zaehler", "icon": "icon.png", "resources": ["daten"] }"#);
    place.tool("xattr", &["-wx", "com.apple.FinderInfo", &"54".repeat(32), "daten/grüße.txt"]);
    let picture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/mascot/head.webp");
    place.tool("sips", &["-s", "format", "png", "-z", "512", "512", picture.to_str().unwrap(), "--out", "icon.png"]);
    for library in ["base.amy", "top.amy"] {
        assert_eq!(place.amy(&["build", "--library", library]), (Some(0), String::new()));
    }
    assert_eq!(place.amy(&["build", "--dmg", "zähler.amy"]), (Some(0), String::new()));
    // The app has its own.
    fs::remove_file(place.0.join("libbase.dylib")).unwrap();
    fs::remove_file(place.0.join("libtop.dylib")).unwrap();

    fs::create_dir(place.0.join("mounted")).unwrap();
    place.tool("hdiutil", &["attach", "-nobrowse", "-readonly", "-mountpoint", "mounted", "Zähler.dmg"]);
    let _mounted = Mounted(&place);
    assert_eq!(fs::read_link(place.0.join("mounted/Applications")).unwrap(), Path::new("/Applications"));
    place.tool("codesign", &["--verify", "--deep", "--strict", "mounted/Zähler.app"]);
    place.tool("plutil", &["-lint", "mounted/Zähler.app/Contents/Info.plist"]);
    place.tool("iconutil", &["-c", "iconset", "-o", "icon.iconset", "mounted/Zähler.app/Contents/Resources/AppIcon.icns"]);
    assert_eq!(place.start("mounted/Zähler.app", "Zähler"), "Grüße\n42\n");
}

#[test]
fn a_failure_leaves_the_old_app() {
    let place = Place::new("bundle-failure");
    let names = || fs::read_dir(&place.0).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect::<std::collections::BTreeSet<_>>();
    place.write("counter.amy", "print(1)\n");
    assert_eq!(place.amy(&["build", "--app", "counter.amy"]), (Some(0), String::new()));
    // An icon that starts like one, and ends there. Only the tool that makes it smaller sees that, when the program is there.
    fs::write(place.0.join("icon.png"), b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x04\0\0\0\x04\0").unwrap();
    place.write("counter.app.json", r#"{ "icon": "icon.png" }"#);
    let before = names();
    for (program, reason) in [("print(2", "error expected"), ("print(2)", "error /usr/bin/sips failed")] {
        place.write("counter.amy", program);
        let (status, said) = place.amy(&["build", "--app", "counter.amy"]);
        assert!(status == Some(1) && said.starts_with(reason), "{said}");
        assert_eq!(place.start("Counter.app", "Counter"), "1\n");
        assert_eq!(names(), before);
    }

    place.write("counter.app.json", "{}");
    assert_eq!(place.amy(&["build", "--app", "counter.amy"]), (Some(0), String::new()));
    assert_eq!(place.start("Counter.app", "Counter"), "2\n");
    place.tool("codesign", &["--verify", "--deep", "--strict", "Counter.app"]);

    // Nothing else than an app is replaced.
    place.write("Notes.app/letter.txt", "");
    let (status, said) = place.amy(&["build", "--app", "counter.amy", "-o", "Notes.app"]);
    assert_eq!((status, said.lines().next()), (Some(1), Some("error Notes.app is something else than what would take its place")));
}
