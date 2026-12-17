//! Temp-repo fixtures for the enedi-check binary.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn scratch() -> std::path::PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("enedi-check-repo-{stamp}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn git(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "Enedi Check")
        .env("GIT_AUTHOR_EMAIL", "enedi-check@example.com")
        .env("GIT_COMMITTER_NAME", "Enedi Check")
        .env("GIT_COMMITTER_EMAIL", "enedi-check@example.com")
        .output()
        .expect("git")
}

fn enedi(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_enedi-check"))
        .args(args)
        .current_dir(dir)
        .env_remove("ENEDI_CHANGE_REASON")
        .output()
        .expect("enedi-check")
}

#[test]
fn a_clean_repo_exits_zero() {
    let dir = scratch();
    assert!(git(&dir, &["init"]).status.success());
    let commit = git(
        &dir,
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--allow-empty",
            "-m",
            "Start an empty fixture history.",
        ],
    );
    assert!(
        commit.status.success(),
        "{}",
        String::from_utf8_lossy(&commit.stderr)
    );
    let output = enedi(&dir, &["--root", dir.to_str().unwrap(), "check"]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{text}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(text.contains("worktree clean"), "{text}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_conflict_marker_exits_nonzero() {
    let dir = scratch();
    assert!(git(&dir, &["init"]).status.success());
    let marker = "<".repeat(7);
    fs::write(dir.join("note.txt"), format!("{marker} HEAD\n")).unwrap();
    assert!(git(&dir, &["add", "note.txt"]).status.success());
    let output = enedi(&dir, &["--root", dir.to_str().unwrap(), "pre-commit"]);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!output.status.success(), "{text}");
    assert!(text.contains("conflict"), "{text}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn commit_messages_match_the_hook() {
    let dir = scratch();
    fs::write(dir.join("bad.txt"), "fix\n").unwrap();
    fs::write(
        dir.join("good.txt"),
        "Ship the hook so a conflict marker cannot be committed.\n",
    )
    .unwrap();
    let bad = enedi(
        &dir,
        &["--root", dir.to_str().unwrap(), "commit-msg", "bad.txt"],
    );
    assert!(
        !bad.status.success(),
        "{}",
        String::from_utf8_lossy(&bad.stdout)
    );
    let good = enedi(
        &dir,
        &["--root", dir.to_str().unwrap(), "commit-msg", "good.txt"],
    );
    assert!(
        good.status.success(),
        "{}",
        String::from_utf8_lossy(&good.stdout)
    );
    let _ = fs::remove_dir_all(&dir);
}
