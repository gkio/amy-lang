//! Says which commit the compiler was built from, for `amy version`.
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok().filter(|output| output.status.success())?;
    Some(String::from_utf8(output.stdout).ok()?.trim().to_string())
}

fn main() {
    // Another commit writes here, also in a worktree, where `.git` is a file.
    if let Some(log) = git(&["rev-parse", "--path-format=absolute", "--git-path", "logs/HEAD"]) {
        println!("cargo:rerun-if-changed={log}");
    }
    println!("cargo:rerun-if-env-changed=AMY_COMMIT");
    // Without git, as in an archive of the sources, whoever builds can say it.
    let commit = std::env::var("AMY_COMMIT").ok().or_else(|| git(&["rev-parse", "--short", "HEAD"])).unwrap_or_default();
    println!("cargo:rustc-env=AMY_COMMIT={commit}");
}
