//! The sound device, if there is one, and the example that uses it. Nothing is heard: the device gets silence, and the
//! example plays without one. What the mixer computes is tested in tests/cases/audio.amy.
use std::path::{Path, PathBuf};
use std::process::Command;

/// Builds a program that can open the device. Only those need ALSA on Linux, so the other tests do without, and these
/// do nothing if its development files are missing.
fn build(source: &str, name: &str) -> Option<PathBuf> {
    let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if cfg!(target_os = "linux") {
        let check = Command::new("clang").args(["-shared", "-x", "c", "/dev/null", "-lasound", "-o"]).arg(program.with_extension("so")).output().unwrap();
        if !check.status.success() {
            eprintln!("skipped: the development files of ALSA are missing");
            return None;
        }
    }
    let built = Command::new(env!("CARGO_BIN_EXE_amy")).arg("build").arg(Path::new(env!("CARGO_MANIFEST_DIR")).join(source)).arg("-o").arg(&program).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    Some(program)
}

fn said(command: &mut Command) -> String {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn opens_and_closes_the_device() {
    let Some(program) = build("tests/audio/device.amy", "audio-device") else { return };
    let plain = said(&mut Command::new(&program));
    // Servers have no device.
    assert!(plain == "true true\n" || plain == "ENODEV\n", "{plain}");
    if cfg!(target_os = "linux") {
        // One that takes everything, and one that does not exist.
        for (settings, expected) in [("type null", "true true\n"), ("type hw card 77", "ENODEV\n")] {
            let file = program.with_extension("conf");
            std::fs::write(&file, format!("pcm.!default {{ {settings} }}\n")).unwrap();
            assert_eq!(said(Command::new(&program).env("ALSA_CONFIG_PATH", file)), expected, "{settings}");
        }
    }
}

/// Checksums of every frame and of all sound, which are the same on every system.
#[test]
fn the_example_replays_the_same_game() {
    let Some(program) = build("../../examples/dungeon.amy", "dungeon") else { return };
    let expected = "3000 steps, 5 games, 4800000 frames of sound, 8781064 bytes drawn\nscore 720, health 59, 5 monsters left\nseen 3411070274, heard 3830151354\n";
    assert_eq!(said(Command::new(program).arg("replay")), expected);
}
