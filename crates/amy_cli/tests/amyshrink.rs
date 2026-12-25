//! AmyShrink in apps/amyshrink: its own tests, which make videos with FFmpeg, and its command line.
use std::path::Path;
use std::process::{Command, Output};

fn run(command: &mut Command) -> Output { command.output().unwrap() }

fn text(output: &Output) -> String { format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)) }

#[test]
fn amyshrink() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/amyshrink");
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("amyshrink-files");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("results")).unwrap();
    let program = folder.join("amyshrink");
    let built = run(Command::new(env!("CARGO_BIN_EXE_amy")).arg("build").arg(app.join("main.amy")).arg("-o").arg(&program));
    assert!(built.status.success(), "{}", text(&built));
    let wrong = run(Command::new(&program).arg("--no-such-option"));
    assert_eq!(wrong.status.code(), Some(2), "{}", text(&wrong));

    if !Command::new("ffmpeg").arg("-version").output().is_ok_and(|output| output.status.success()) {
        eprintln!("skipped the videos: no ffmpeg");
        return;
    }
    let tests = run(Command::new(env!("CARGO_BIN_EXE_amy")).arg("test").arg(&app));
    assert!(tests.status.success(), "{}", text(&tests));

    // Two files with the same name before the ending, and one that is no video, in one go.
    let pictures = ["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30,noise=alls=4:allf=t", "-t", "1", "-b:v", "9M", "-pix_fmt", "yuv420p"];
    for name in ["a.mov", "a.mkv"] {
        let made = run(Command::new("ffmpeg").args(pictures).args(["-c:v", "libx264"]).arg(folder.join("results").with_file_name(name)));
        assert!(made.status.success(), "{}", text(&made));
    }
    let all = run(Command::new(&program).args(["--jobs", "2", "a.mov", "a.mkv", "missing.mov", "--output", "results"]).current_dir(&folder));
    assert_eq!(all.status.code(), Some(1), "{}", text(&all));
    let mut names: Vec<_> = std::fs::read_dir(folder.join("results")).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["a.mkv.mp4", "a.mov.mp4"], "{}", text(&all));
}
