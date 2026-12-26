//! `amy run` builds a program once and then runs it from its cache.
use std::fs::{self, File};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

#[test]
fn builds_only_what_changed() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cache-test");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(folder.join("amy")).unwrap();
    // Stands in for clang and writes down every time it is called.
    let (clang, calls) = (folder.join("clang"), folder.join("calls"));
    fs::write(&clang, format!("#!/bin/sh\necho called >> '{}'\nexec clang \"$@\"\n", calls.display())).unwrap();
    fs::set_permissions(&clang, fs::Permissions::from_mode(0o755)).unwrap();
    let source = folder.join("program.amy");
    let run = |flags: &[&str]| {
        let mut amy = Command::new(env!("CARGO_BIN_EXE_amy"));
        amy.env("XDG_CACHE_HOME", &folder).env("AMY_CLANG", &clang).arg("run").args(flags).arg(&source).arg("word");
        let output = amy.output().unwrap();
        assert!(output.stderr.is_empty(), "{}", String::from_utf8_lossy(&output.stderr));
        let built = fs::read_to_string(&calls).unwrap().lines().count();
        (String::from_utf8(output.stdout).unwrap(), output.status.code(), built)
    };
    let program = |text: &str| format!("import {{ args, quit }} from \"process\";\nprint(`{text} ${{args()[0]}}`);\nquit(3);\n");

    let old = folder.join("amy/old");
    File::create(&old).unwrap().set_modified(SystemTime::now() - Duration::from_secs(6 * 24 * 60 * 60)).unwrap();
    fs::write(&source, program("one")).unwrap();
    assert_eq!(run(&[]), ("one word\n".into(), Some(3), 1));
    assert!(!old.exists(), "a program that was not used for six days is still there");
    assert_eq!(run(&[]), ("one word\n".into(), Some(3), 1));

    fs::write(&source, program("two")).unwrap();
    assert_eq!(run(&[]), ("two word\n".into(), Some(3), 2));
    fs::write(&source, program("one")).unwrap();
    assert_eq!(run(&[]), ("one word\n".into(), Some(3), 2));
    assert_eq!(run(&["--sanitize"]), ("one word\n".into(), Some(3), 3));
    // Three programs, and what the last one that needs no sanitizer was made of.
    assert_eq!(fs::read_dir(folder.join("amy")).unwrap().count(), 4);
    let another = folder.join("another-clang");
    fs::copy(&clang, &another).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_amy")).env("XDG_CACHE_HOME", &folder).env("AMY_CLANG", &another).arg("run").arg(&source).arg("word").output().unwrap();
    assert_eq!((output.stdout, fs::read_to_string(&calls).unwrap().lines().count()), (b"one word\n".to_vec(), 4));
}

/// After an edit of a large program, only the units that it changed are compiled, and the program is the one of a clean build.
/// A kept unit that is not whole is made again.
#[test]
fn compiles_only_the_units_that_changed() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("units-test");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let (clang, calls, source) = (folder.join("clang"), folder.join("calls"), folder.join("program.amy"));
    fs::write(&clang, format!("#!/bin/sh\necho called >> '{}'\nexec clang \"$@\"\n", calls.display())).unwrap();
    fs::set_permissions(&clang, fs::Permissions::from_mode(0o755)).unwrap();
    let write = |more: &str| {
        let function = |i: i64| {
            let more = if i == 90 { more } else { "" };
            format!("function f{i}(xs: i64[], mut seen: string[]): i64 {{\n{more}  let sum = 0\n  for (const x of xs) if (x % {i} == 0) {{ sum += x; seen.push(`${{x}} by {i}`) }}\n  return sum + xs[{i}]\n}}\n")
        };
        let all: String = (2..300).map(function).collect();
        let sum: Vec<String> = (2..300).map(|i| format!("f{i}(xs, seen)")).collect();
        fs::write(&source, format!("{all}struct Pair {{ name: string, n: i64 }}\nconst pairs: Pair[] = [{{ name: \"one\", n: 1 }}, {{ name: \"two\", n: 2 }}]\nfor (const pair of pairs) print(pair.name)\nconst seen: string[] = []\nconst xs: i64[] = []\nfor (let i = 0; i < 300; i++) xs.push(i)\nprint({})\nprint(seen.length)\nprint(f299([1], seen))\n", sum.join(" + "))).unwrap();
    };
    // What it prints, how often clang was called for that, and the program.
    let run = |cache: &str| {
        let _ = fs::remove_file(&calls);
        let cache = folder.join(cache);
        let output = Command::new(env!("CARGO_BIN_EXE_amy")).env("XDG_CACHE_HOME", &cache).env("AMY_CLANG", &clang).arg("run").arg(&source).output().unwrap();
        let said = String::from_utf8(output.stdout).unwrap() + &String::from_utf8(output.stderr).unwrap();
        let mut programs: Vec<_> = fs::read_dir(cache.join("amy")).unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.extension().is_none()).collect();
        programs.sort_by_key(|path| fs::metadata(path).unwrap().modified().unwrap());
        (said, fs::read_to_string(&calls).unwrap().lines().count(), programs.pop().unwrap())
    };
    write("");
    let (_, all, _) = run("one");
    write("  if (xs.length > 1000) print(\"so many\")\n");
    let (said, some, program) = run("one");
    let kept = fs::read_dir(folder.join("one/amy")).unwrap().filter(|entry| entry.as_ref().unwrap().path().extension().is_some_and(|kind| kind == "unit")).count();
    // One call for each unit, one to ask clang for its options, and one to put the units together.
    assert_eq!(all + some, kept + 4);
    assert!(all > 8 && some < all / 2, "{some} calls of clang after an edit, and {all} for everything");
    // Such a report reads the tables of the units, and says places after the edit.
    assert!(said.contains("f299") && said.contains(":1500:"), "{said}");
    let (clean, _, clean_program) = run("two");
    assert_eq!(said, clean);
    assert!(fs::read(&program).unwrap() == fs::read(clean_program).unwrap(), "it is another program than that of a clean build");

    let whole = fs::read(&program).unwrap();
    for (at, entry) in fs::read_dir(folder.join("one/amy")).unwrap().enumerate() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|kind| kind != "unit") {
            fs::remove_file(path).unwrap();
            continue;
        }
        let mut bytes = fs::read(&path).unwrap();
        let middle = bytes.len() / 2;
        if at % 2 == 0 { bytes.truncate(middle) } else { bytes[middle] ^= 1 }
        fs::write(path, bytes).unwrap();
    }
    let (again, calls, program) = run("one");
    assert_eq!((again, calls), (said, all));
    assert!(fs::read(program).unwrap() == whole, "a damaged unit was taken");
}

/// The same name can be another file, and what can be read only once is left to the compiler.
#[test]
fn reads_what_it_was_told_to() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("unchanged-test");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(folder.join("other")).unwrap();
    let run = |within: &Path, file: &str, input: Stdio| {
        let output = Command::new(env!("CARGO_BIN_EXE_amy")).current_dir(within).env("XDG_CACHE_HOME", &folder).args(["run", file]).stdin(input).output().unwrap();
        String::from_utf8(output.stdout).unwrap() + &String::from_utf8(output.stderr).unwrap()
    };
    let program = |n: i64| format!("import {{ n }} from \"./n\"\nprint(n() + {n})\n");
    let number = |n: i64| format!("export function n(): i64 {{ return {n} }}\n");
    let other = folder.join("other");
    for (within, n) in [(&folder, 1), (&other, 2)] {
        fs::write(within.join("main.amy"), program(n)).unwrap();
        fs::write(within.join("n.amy"), number(10 * n)).unwrap();
    }
    for _ in 0..2 {
        assert_eq!(run(&folder, "main.amy", Stdio::null()), "11\n");
        assert_eq!(run(&other, "main.amy", Stdio::null()), "22\n");
    }
    let input = folder.join("input.amy");
    for n in [1, 1, 5, 5] {
        fs::write(&input, format!("print({n})\n")).unwrap();
        assert_eq!(run(&folder, "/dev/stdin", File::open(&input).unwrap().into()), format!("{n}\n"));
    }
}

/// Each step changes something after a program was noted, in a way that is easy to miss: no time and no size tells the files apart.
/// The first run after it compiles, the second one may take what was kept, and both have to say what is so now.
#[test]
fn never_runs_an_old_program() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("old-test");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(folder.join("deep/n")).unwrap();
    let write = |path: &str, text: &[u8]| {
        fs::write(folder.join(path), text).unwrap();
        File::open(folder.join(path)).unwrap().set_modified(SystemTime::UNIX_EPOCH).unwrap();
    };
    let number = |path: &str, n: i64| write(path, format!("export function n(): i64 {{ return {n} }}\n").as_bytes());
    let command = |amy: &Path, args: &[&str]| {
        let mut command = Command::new(amy);
        command.current_dir(&folder).env("XDG_CACHE_HOME", &folder).args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
        command
    };
    let twice = |what: &str, command: &mut Command, wanted: &str| {
        for _ in 0..2 {
            let output = command.output().unwrap();
            let said = String::from_utf8(output.stdout).unwrap() + &String::from_utf8(output.stderr).unwrap();
            assert!(said.contains(wanted), "{what}: {said}");
        }
    };
    let amy = Path::new(env!("CARGO_BIN_EXE_amy"));
    let main = |what: &str, wanted: &str| twice(what, &mut command(amy, &["run", "main.amy"]), wanted);

    write("main.amy", b"import { PI } from \"math\"\nimport { n } from \"./deep/n\"\nprint(`${n()} and ${PI}`)\n");
    number("deep/n.amy", 1);
    main("the first time", "1 and 3.14");
    for path in ["deep/n.linux.amy", "deep/n.macos.amy", "deep/n/index.amy", "n.amy", "math.amy"] {
        number(path, 2);
    }
    main("files that an import does not name", "1 and 3.14");
    number("deep/n.amy", 3);
    main("another text", "3 and 3.14");

    let import = folder.join("deep/n.amy");
    fs::remove_file(&import).unwrap();
    main("no file", "cannot read ./deep/n.amy");
    fs::create_dir(&import).unwrap();
    main("a folder", "cannot read ./deep/n.amy");
    fs::remove_dir(&import).unwrap();
    symlink("n.linux.amy", &import).unwrap();
    main("a link", "2 and 3.14");
    fs::remove_file(&import).unwrap();
    number("deep/other.amy", 4);
    symlink("other.amy", &import).unwrap();
    main("a link to another file", "4 and 3.14");
    fs::rename(folder.join("deep"), folder.join("before")).unwrap();
    fs::create_dir(folder.join("after")).unwrap();
    number("after/n.amy", 5);
    symlink("after", folder.join("deep")).unwrap();
    main("a link to another folder", "5 and 3.14");

    for file in fs::read_dir(folder.join("amy")).unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.extension().is_some_and(|kind| kind == "note")) {
        let file = File::options().write(true).open(file).unwrap();
        file.set_len(file.metadata().unwrap().len() / 2).unwrap();
    }
    main("notes that were cut off", "5 and 3.14");
    let programs = || fs::read_dir(folder.join("amy")).unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.extension().is_none());
    for share in [0, 1, 99] {
        for program in programs() {
            let file = File::options().write(true).open(program).unwrap();
            file.set_len(file.metadata().unwrap().len() * share / 100).unwrap();
        }
        // The second time, it was replaced.
        main("programs that were cut off", "5 and 3.14");
    }
    for n in 10..13 {
        number("deep/n.amy", n);
        let all = [(); 4].map(|()| command(amy, &["run", "main.amy"]).spawn().unwrap());
        for one in all {
            assert_eq!(String::from_utf8(one.wait_with_output().unwrap().stdout).unwrap(), format!("{n} and 3.141592653589793\n"), "several at once");
        }
    }

    // Another standard library, of which the source of the compiler and its version say nothing.
    let mut bytes = fs::read(amy).unwrap();
    let copy = folder.join("compiler");
    let install = |bytes: &[u8]| {
        let _ = fs::remove_file(&copy);
        write("compiler", bytes);
        fs::set_permissions(&copy, fs::Permissions::from_mode(0o755)).unwrap();
        if cfg!(target_os = "macos") {
            assert!(Command::new("codesign").args(["--force", "--sign", "-"]).arg(&copy).output().unwrap().status.success());
        }
    };
    install(&bytes);
    twice("a compiler", &mut command(&copy, &["run", "main.amy"]), "12 and 3.14");
    let pi = b"PI = 3.141592653589793";
    let places: Vec<usize> = bytes.windows(pi.len()).enumerate().filter(|(_, part)| part == pi).map(|(at, _)| at).collect();
    places.iter().for_each(|at| bytes[at + 7] = b'5');
    install(&bytes);
    twice("a compiler with another library", &mut command(&copy, &["run", "main.amy"]), "12 and 3.54");

    // Reports show paths from the current folder or the home folder.
    write("fail.amy", b"const all: i64[] = []\nfunction at(i: i64): i64 { return all[i] }\nprint(at(3))\n");
    let fail = folder.join("fail.amy");
    let fail = |within: &str, home: &str, wanted: &str| twice("a report", command(amy, &["run", fail.to_str().unwrap()]).current_dir(folder.join(within)).env("HOME", folder.join(home)), wanted);
    fail("", "", " fail.amy:2");
    fail("after", "", " ~/fail.amy:2");
    fail("after", "before", &format!(" {}:2", folder.join("fail.amy").display()));

    // Libraries that end up in the program.
    write("own.amy", b"extern library \"own\"\nextern function own_number(): i32\nfunction own(): i32 { unsafe { return own_number() } }\nprint(own())\n");
    let library = |to: &str, n: i64| {
        fs::write(folder.join("own.c"), format!("int own_number(void) {{ return {n}; }}")).unwrap();
        let _ = fs::remove_file(folder.join("own.a"));
        for (tool, args) in [("clang", &["-c", "own.c", "-o", "own.o"][..]), ("ar", &["rcs", "own.a", "own.o"])] {
            assert!(Command::new(tool).current_dir(&folder).args(args).output().unwrap().status.success(), "{tool}");
        }
        fs::create_dir_all(folder.join(to)).unwrap();
        write(&format!("{to}/libown.a"), &fs::read(folder.join("own.a")).unwrap());
    };
    let own = |what: &str, folders: &str, wanted: &str| twice(what, command(amy, &["run", "own.amy"]).env("LIBRARY_PATH", folder.join(folders)), wanted);
    library("one", 7);
    own("a library", "one", "7\n");
    library("one", 8);
    own("a new version of it", "one", "8\n");
    library("two", 9);
    own("one from another folder", "two", "9\n");
    own("the first one again", "one", "8\n");
}

/// The answer has to be the same, and a recording must never be taken for a program that has changed since.
#[test]
fn builds_with_the_recording_of_the_same_program() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("recorded-test");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let source = folder.join("program.amy");
    let amy = |args: &[&str], rest: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_amy")).env("XDG_CACHE_HOME", &folder).args(args).arg(&source).args(rest).output().unwrap();
        (output.status.code(), String::from_utf8(output.stdout).unwrap(), String::from_utf8(output.stderr).unwrap())
    };
    let program = |step: i64| format!("import {{ args }} from \"process\"\nlet n = 0\nfor (let i = 0; i < 1000; i += {step}) if (i % 7 == 0) n += i\nprint(`${{args().length}} ${{n}}`)\n");
    fs::write(&source, program(1)).unwrap();
    let built = folder.join("built");
    let build = || amy(&["build", "--recorded"], &["-o", built.to_str().unwrap()]);
    let (status, _, why) = build();
    assert!(status == Some(1) && why.contains("no run of this version"), "{why}");
    let (status, printed, why) = amy(&["record"], &["a"]);
    if why.contains("needs `llvm-profdata`") {
        return eprintln!("skipped: {why}");
    }
    assert_eq!((status, printed.as_str(), why.as_str()), (Some(0), "1 71071\n", ""));
    assert_eq!(amy(&["record", "--more"], &[]).0, Some(0));
    assert_eq!(build().0, Some(0));
    assert_eq!(Command::new(&built).output().unwrap().stdout, b"0 71071\n");
    fs::write(&source, program(2)).unwrap();
    assert_eq!(build().0, Some(1));
}

/// A file that is a part of the program counts like its source. Nothing gets in that is not in the project.
#[test]
fn files_become_a_part_of_the_program() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("embed-test");
    let _ = fs::remove_dir_all(&folder);
    let project = folder.join("project");
    fs::create_dir_all(project.join(".git")).unwrap();
    fs::create_dir_all(project.join("code")).unwrap();
    fs::write(folder.join("secret.txt"), "outside").unwrap();
    std::os::unix::fs::symlink(folder.join("secret.txt"), project.join("link.txt")).unwrap();
    fs::write(project.join("logo.png"), [0u8, 200, 255, 34, 92, 10]).unwrap();
    let source = project.join("code/program.amy");
    let run = |code: &str| {
        fs::write(&source, format!("import {{ embedText, embedBytes, embedText as text }} from \"fs\"\n{code}\n")).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_amy")).env("XDG_CACHE_HOME", &folder).arg("run").arg(&source).output().unwrap();
        String::from_utf8(output.stdout).unwrap() + &String::from_utf8(output.stderr).unwrap()
    };
    let page = "const page = embedText(\"../page.html\")\nprint(page)";
    let missing = run(page);
    assert!(missing.contains("cannot read ") && missing.contains("program.amy:2:24"), "{missing}");
    assert_eq!(run("print(text(\"./program.amy\").length > 0)"), "true\n");
    for text in ["one", "two \"é\"", ""] {
        fs::write(project.join("page.html"), text).unwrap();
        assert_eq!(run(page), format!("{text}\n"));
    }
    fs::remove_file(project.join("page.html")).unwrap();
    assert_eq!(run(page), missing);

    assert_eq!(run("const logo = embedBytes(\"../logo.png\")\nfunction sum(): i64 { let n = 0; for (const b of logo) n += b as i64; return n }\nprint(`${logo} ${sum()}`)"), "[0, 200, 255, 34, 92, 10] 591\n");
    for (code, wanted) in [
        ("print(embedText(\"../../secret.txt\"))", "secret.txt is outside of the project, which is "),
        ("print(embedText(\"../link.txt\"))", "secret.txt is outside of the project, which is "),
        ("print(embedText(\"/etc/hosts\"))", "has to begin with `./` or `../`"),
        ("print(embedText(\"../logo.png\"))", "this file is no UTF-8 text; use `embedBytes`"),
        ("const name = \"../logo.png\"\nprint(embedBytes(name))", "its path has to be written out"),
        ("let logo = embedBytes(\"../logo.png\")", "are a part of the program, so nothing can take them over; make a copy"),
    ] {
        let said = run(code);
        assert!(said.contains(wanted) && !said.contains("outside\n"), "{code}: {said}");
    }
}
