//! Libraries of C: what goes to them and comes back, and how programs get linked with them.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Place(folder)
    }

    fn write(&self, file: &str, text: &str) {
        fs::write(self.0.join(file), text).unwrap();
    }

    /// Makes `libamytest.a` in the folder of the test. `number` is what its `version` returns.
    fn library(&self, number: i32) {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/foreign/library.c");
        let mut clang = Command::new("clang");
        clang.current_dir(&self.0).args(["-O2", "-c", "-o", "library.o"]).arg(format!("-DVERSION={number}")).arg(source);
        assert!(clang.status().unwrap().success());
        assert!(Command::new("ar").current_dir(&self.0).args(["rcs", "libamytest.a", "library.o"]).status().unwrap().success());
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
        amy.current_dir(&self.0).env("XDG_CACHE_HOME", &self.0).env_remove("LIBRARY_PATH").args(args);
        amy
    }

    fn amy(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// The same, where the linker finds `libamytest.a`.
    fn amy_with_library(&self, args: &[&str]) -> Output {
        self.command(args).env("LIBRARY_PATH", &self.0).output().unwrap()
    }

    /// The libraries that an executable asks the system for.
    fn linked(&self, program: &str) -> String {
        let (tool, option) = if cfg!(target_os = "macos") { ("otool", "-L") } else { ("ldd", "-r") };
        said(&Command::new(tool).current_dir(&self.0).arg(option).arg(format!("./{program}")).output().unwrap())
    }
}

/// What a program printed, which must not have failed.
fn said(output: &Output) -> String {
    assert!(output.status.success() && output.stderr.is_empty(), "{output:?}");
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn c_and_amy_agree() {
    let place = Place::new("foreign-agree");
    place.library(1);
    fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/foreign/program.amy"), place.0.join("program.amy")).unwrap();
    let expected = "0\n4295000061\n1099511728820.375 true\n9 [45, 49, 50, 44, 0, 7]\n[55]\nlast 2\n[2]\nfalse\n[2]\n-128 -56 -10 -2\ntrue false true\n38.75\n1000 2000 2\n3051.75\n";
    std::thread::scope(|scope| {
        for args in [&["run", "program.amy"][..], &["run", "--sanitize", "program.amy"]] {
            let place = &place;
            scope.spawn(move || assert_eq!(said(&place.amy_with_library(args)), expected, "{args:?}"));
        }
        scope.spawn(|| {
            said(&place.amy_with_library(&["build", "program.amy"]));
            assert_eq!(said(&Command::new(place.0.join("program")).output().unwrap()), expected);
        });
        // `amy test` and `amy watch` pass the arguments themselves. Without `clang`, the library has to be there already.
        scope.spawn(|| {
            let mut program = fs::read_to_string(place.0.join("program.amy")).unwrap().replace("extern library \"amytest\"\n", "");
            let mut expected = expected.to_string();
            // There, C gets large structs on the stack, and only `clang` can do that.
            if cfg!(target_arch = "x86_64") {
                let is_wide = |line: &&str| ["Wide", "wide.", "weigh(", "three("].iter().any(|word| line.contains(word));
                program = program.lines().filter(|line| !is_wide(line)).map(|line| format!("{line}\n")).collect();
                expected = expected.replace("1000 2000 2\n3051.75\n", "");
            }
            place.write("program.test.amy", &program);
            let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/foreign/library.c");
            let clang = Command::new("clang").current_dir(&place.0).args(["-O2", "-shared", "-fPIC", "-DVERSION=1", "-o", "library.so"]).arg(source).status();
            assert!(clang.unwrap().success());
            let loaded = if cfg!(target_os = "macos") { "DYLD_INSERT_LIBRARIES" } else { "LD_PRELOAD" };
            let output = place.command(&["test", "program.test.amy"]).env("AMY_CLANG", "/nonexistent").env(loaded, place.0.join("library.so")).output().unwrap();
            assert!(String::from_utf8_lossy(&output.stdout).contains(&expected), "{output:?}");
        });
    });
    // From the cache.
    assert_eq!(said(&place.amy_with_library(&["run", "program.amy"])), expected);
}

/// What was printed has to be written before C prints, but nobody notices a copy in memory or what the time is. Asking every
/// time took a tenth of the time of a program that copies short pieces, and printing takes 70 times as long if each line is
/// written on its own.
#[test]
fn writes_only_before_c_that_can_be_noticed() {
    let place = Place::new("foreign-noticed");
    let program = "extern function memcpy(to: Ptr<u8>, from: Ptr<u8>, size: i64): Ptr<u8>
        extern function snprintf(to: Ptr<u8>, size: i64, format: Ptr<u8>, ...): i32
        extern function time(to: Ptr<i64>): i64
        extern function write(file: i32, from: Ptr<u8>, size: i64): i64
        const text = \"b\\n\".bytes()
        const copy: u8[] = [0, 0]
        print(\"a\")
        unsafe {
          memcpy(__address(copy[0]), __address(text[0]), 2)
          snprintf(null, 0, __address(text[0]))
          time(null)
          write(1 as i32, __address(copy[0]), 2)
        }
        print(\"c\")\n";
    place.write("program.amy", program);
    assert_eq!(said(&place.amy(&["run", "program.amy"])), "a\nb\nc\n");
    let flushes = |text: &str| {
        place.write("program.amy", text);
        said(&place.amy(&["ir", "program.amy"])).lines().filter(|line| line.contains("call void") && line.contains("flush")).count()
    };
    let without = |name: &str| program.lines().filter(|line| !line.contains(&format!("{name}("))).collect::<Vec<_>>().join("\n");
    let all = flushes(program);
    for quiet in ["memcpy", "snprintf", "time"] {
        assert_eq!(flushes(&without(quiet)), all, "{quiet}");
    }
    assert_eq!(flushes(&without("write")), all - 1);
}

#[test]
fn a_new_library_is_linked_again() {
    let place = Place::new("foreign-version");
    place.write("program.amy", "extern library \"amytest\"\nextern function version(): i32\nunsafe { print(version()) }\n");
    for number in [1, 1, 23, 456] {
        place.library(number);
        assert_eq!(said(&place.amy_with_library(&["run", "program.amy"])), format!("{number}\n"));
    }
}

#[test]
#[cfg(target_os = "macos")]
fn links_only_what_is_used() {
    const ZLIB: &str = "extern library \"z\"
        extern function crc32(old: u64, bytes: Ptr<u8>, length: u32): u64
        export function checksum(text: string): u64 {
          const bytes = text.bytes()
          unsafe { return crc32(0, __address(bytes[0]), bytes.length as u32) }
        }\n";
    let place = Place::new("foreign-used");
    // Two files want the same library, and the program knows of neither.
    place.write("zlib.amy", ZLIB);
    let again = ZLIB.replace("export function checksum", "function again");
    place.write("other.amy", &format!("import {{ checksum }} from \"./zlib\"\n{again}export function both(text: string): bool {{ return checksum(text) == again(text) }}\n"));
    place.write("program.amy", "import { both } from \"./other\"\nimport { checksum } from \"./zlib\"\nprint(both(\"a\"))\nprint(checksum(\"hello\"))\n");
    place.write(
        "sound.amy",
        "extern framework \"AudioToolbox\"
        extern function AudioServicesDisposeSystemSoundID(id: u32): i32
        export function dispose() { unsafe { AudioServicesDisposeSystemSoundID(0) } }
        export function silent(): i64 { return 7 }\n",
    );
    let (quiet, loud) = ("import { silent } from \"./sound\"\nprint(silent())\n", "import { dispose } from \"./sound\"\ndispose()\nprint(\"done\")\n");
    place.write("quiet.amy", quiet);
    place.write("loud.amy", loud);

    assert_eq!(said(&place.amy(&["ir", "program.amy"])).matches("!\"-lz\"").count(), 1);
    for (program, expected, library, count) in [("program", "true\n907060870\n", "/libz.", 2), ("loud", "done\n", "AudioToolbox", 2), ("quiet", "7\n", "libSystem", 1)] {
        let file = format!("{program}.amy");
        assert_eq!(said(&place.amy(&["run", &file])), expected);
        said(&place.amy(&["build", &file]));
        assert_eq!(said(&Command::new(place.0.join(program)).output().unwrap()), expected);
        let linked = place.linked(program);
        // After the name of the file, one line for each.
        assert!(linked.contains(library) && linked.lines().count() == count + 1, "{linked}");
    }
    // Libraries of the system are no reason to make an executable.
    if cfg!(target_arch = "aarch64") {
        assert!(!fs::read_dir(place.0.join("amy")).unwrap().any(|file| file.unwrap().path().extension().is_some_and(|e| e == "linked")));
    }
    // A program that starts and stops using one.
    place.write("program.amy", quiet);
    assert_eq!(said(&place.amy(&["run", "program.amy"])), "7\n");
    place.write("program.amy", loud);
    assert_eq!(said(&place.amy(&["run", "program.amy"])), "done\n");
}

/// The start of a program does not load its frameworks. The first call does, and so does whoever looks for something by its name.
/// Where the program asks for anything that could look in another way, it is built as if there were no such thing.
#[test]
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn frameworks_wait_for_the_first_call() {
    let place = Place::new("foreign-late");
    let program = |wants: &str| {
        format!(
            "extern framework \"CoreFoundation\"
            extern function CFStringGetTypeID(): u64
            extern function CFGetTypeID(object: Ptr<u8>): u64
            extern function CFStringCreateWithCString(allocator: Ptr<u8>, text: Ptr<u8>, encoding: u32): Ptr<u8>
            extern function dlsym(library: i64, name: Ptr<u8>): Ptr<Ptr<u8>>
            const name = \"kCFPreferencesAnyUser\\0\".bytes()
            unsafe {{ print(CFGetTypeID({wants}) == CFStringGetTypeID()) }}\n"
        )
    };
    let by_name = program("dlsym(-2, __address(name[0]))[0]");
    // Without having been loaded, the framework would have no memory for a text.
    for text in [&program("CFStringCreateWithCString(null, __address(name[0]), 0x08000100)"), &by_name] {
        place.write("program.amy", text);
        said(&place.amy(&["build", "program.amy"]));
        assert_eq!(said(&Command::new(place.0.join("program")).output().unwrap()), "true\n", "{text}");
        let sections = said(&Command::new("otool").current_dir(&place.0).args(["-l", "program"]).output().unwrap());
        assert!(sections.contains("__delay_stubs"), "{sections}");
    }
    let waits = |more: &str| {
        place.write("program.amy", &format!("{by_name}{more}"));
        said(&place.amy(&["ir", "program.amy"])).contains("@amy.dlsym(")
    };
    assert!(waits(""));
    for more in [
        "extern library \"z\"",
        "extern framework \"IOKit\"",
        "extern function objc_getClass(name: Ptr<u8>): Ptr<u8>\nunsafe { objc_getClass(null) }",
        "extern function CFBundleGetMainBundle(): Ptr<u8>\nunsafe { CFBundleGetMainBundle() }",
        "extern function dlopen(path: Ptr<u8>, how: i32): Ptr<u8>\nunsafe { dlopen(null, 2) }",
    ] {
        assert!(!waits(more), "{more}");
    }
}

#[test]
#[cfg(target_os = "linux")]
fn links_only_what_is_used() {
    let place = Place::new("foreign-used");
    let roots = "extern library \"m\"\nextern function j0(x: f64): f64\nexport function root(x: f64): f64 { unsafe { return j0(x) } }\nexport function one(): i64 { return 1 }\n";
    place.write("roots.amy", roots);
    place.write("again.amy", &format!("import {{ one }} from \"./roots\"\n{}", roots.replace("one()", "two()").replace("return 1", "return one() + 1")));
    let (used, unused) = ("import { root } from \"./again\"\nprint(root(0.0))\n", "import { two } from \"./again\"\nprint(two())\n");
    for (text, expected, linked) in [(used, "1\n", true), (unused, "2\n", false), (used, "1\n", true)] {
        place.write("program.amy", text);
        assert_eq!(said(&place.amy(&["run", "program.amy"])), expected);
        said(&place.amy(&["build", "program.amy"]));
        assert_eq!(place.linked("program").contains("libm."), linked);
    }
}

#[test]
fn a_missing_library_is_named() {
    let place = Place::new("foreign-missing");
    place.write("program.amy", "extern library \"amynothing\"\nextern function amy_nothing(): i32\nunsafe { print(amy_nothing()) }\n");
    for args in [&["run", "program.amy"][..], &["build", "program.amy"], &["run", "program.amy"]] {
        let output = place.amy(args);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains("amynothing") && error.contains("error clang c"), "{error}");
    }
    assert!(!place.0.join("program").exists());
}
