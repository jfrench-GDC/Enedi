//! Temp-repo fixtures for the enedi-check binary and the hook scripts.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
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

fn source_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

fn hooks_dir() -> PathBuf {
    source_root().join(".githooks")
}

fn output_text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn init_repo(dir: &Path) {
    assert!(git(dir, &["init", "-b", "main"]).status.success());
    let commit = git(
        dir,
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--allow-empty",
            "-m",
            "Start an empty fixture history.",
        ],
    );
    assert!(commit.status.success(), "{}", output_text(&commit));
}

fn enable_hooks(dir: &Path) {
    let path = hooks_dir();
    let status = git(
        dir,
        &[
            "config",
            "core.hooksPath",
            path.to_str().expect("hooks path"),
        ],
    );
    assert!(status.status.success(), "{}", output_text(&status));
}

fn hook_commit(dir: &Path, message: &str, extra: &[(&str, &str)]) -> Output {
    enable_hooks(dir);
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(dir)
        .args(["-c", "commit.gpgsign=false", "commit", "-m", message])
        .env("GIT_AUTHOR_NAME", "Enedi Check")
        .env("GIT_AUTHOR_EMAIL", "enedi-check@example.com")
        .env("GIT_COMMITTER_NAME", "Enedi Check")
        .env("GIT_COMMITTER_EMAIL", "enedi-check@example.com")
        .env("ENEDI_CHECK_BIN", env!("CARGO_BIN_EXE_enedi-check"))
        .env_remove("ENEDI_CHANGE_REASON")
        .env_remove("ENEDI_CHANGE_TESTING")
        .env_remove("ENEDI_CHANGE_MIGRATION")
        .env_remove("ENEDI_CHANGE_DESIGN");
    for (key, value) in extra {
        command.env(key, value);
    }
    command.output().expect("git commit")
}

fn run_hook(dir: &Path, name: &str, stdin: &str, extra: &[(&str, &str)]) -> Output {
    let mut command = Command::new(hooks_dir().join(name));
    command
        .current_dir(dir)
        .env("ENEDI_CHECK_BIN", env!("CARGO_BIN_EXE_enedi-check"))
        .env_remove("ENEDI_CHANGE_REASON")
        .env_remove("ENEDI_CHANGE_TESTING")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in extra {
        command.env(key, value);
    }
    let mut child = command.spawn().expect("hook");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(stdin.as_bytes())
        .expect("write stdin");
    child.wait_with_output().expect("hook output")
}

fn enedi_env(dir: &Path, args: &[&str], extra: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_enedi-check"));
    command
        .args(args)
        .current_dir(dir)
        .env_remove("ENEDI_CHANGE_REASON")
        .env_remove("ENEDI_CHANGE_TESTING");
    for (key, value) in extra {
        command.env(key, value);
    }
    command.output().expect("enedi-check")
}

fn formatted_rust() -> &'static str {
    "fn demo() {\n    let value = 1;\n    let _ = value;\n}\n"
}

fn path_without_rustfmt() -> String {
    std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .filter(|entry| !entry.contains(".cargo") && !entry.contains("rustup"))
        .collect::<Vec<_>>()
        .join(":")
}

#[test]
fn the_pre_commit_hook_rejects_rust_that_is_only_fixed_in_the_worktree() {
    let dir = scratch();
    init_repo(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("src/lib.rs"), "fn demo( {\n").unwrap();
    assert!(git(&dir, &["add", "src/lib.rs"]).status.success());
    fs::write(dir.join("src/lib.rs"), formatted_rust()).unwrap();
    let output = hook_commit(
        &dir,
        "Reject Rust that was staged before the worktree was formatted.",
        &[],
    );
    let text = output_text(&output);
    assert!(!output.status.success(), "{text}");
    assert!(text.contains("fail\trustfmt"), "{text}");
    let staged = git(&dir, &["show", ":src/lib.rs"]);
    assert!(
        String::from_utf8_lossy(&staged.stdout).contains("fn demo("),
        "index should still hold the invalid source"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_pre_commit_hook_accepts_formatted_rust_once_it_is_staged() {
    let dir = scratch();
    init_repo(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("src/lib.rs"), formatted_rust()).unwrap();
    assert!(git(&dir, &["add", "src/lib.rs"]).status.success());
    let output = hook_commit(
        &dir,
        "Record formatted Rust so the hook sees the index copy.",
        &[],
    );
    let text = output_text(&output);
    assert!(output.status.success(), "{text}");
    assert!(text.contains("enedi-check: passed"), "{text}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_rustfmt_fails_the_hook() {
    let dir = scratch();
    init_repo(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("src/lib.rs"), formatted_rust()).unwrap();
    assert!(git(&dir, &["add", "src/lib.rs"]).status.success());
    let path = path_without_rustfmt();
    let output = run_hook(&dir, "pre-commit", "", &[("PATH", path.as_str())]);
    let text = output_text(&output);
    assert!(!output.status.success(), "{text}");
    assert!(text.contains("rustfmt is not installed"), "{text}");
    assert!(text.contains("enedi-check: failed"), "{text}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn renaming_a_protected_file_out_of_its_directory_fails() {
    let dir = scratch();
    init_repo(&dir);
    fs::create_dir_all(dir.join("docs/acceptance")).unwrap();
    fs::write(dir.join("docs/acceptance/locks.json"), "{}\n").unwrap();
    assert!(git(&dir, &["add", "docs/acceptance/locks.json"])
        .status
        .success());
    let base = git(
        &dir,
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "Record the acceptance lock before the rename.",
        ],
    );
    assert!(base.status.success(), "{}", output_text(&base));
    fs::create_dir_all(dir.join("notes")).unwrap();
    let moved = git(
        &dir,
        &["mv", "docs/acceptance/locks.json", "notes/locks.json"],
    );
    assert!(moved.status.success(), "{}", output_text(&moved));
    let output = hook_commit(
        &dir,
        "Move the lock and expect the old path to stay protected.",
        &[],
    );
    let text = output_text(&output);
    assert!(!output.status.success(), "{text}");
    assert!(
        text.lines().any(|line| {
            line.starts_with("fail\tprotected") && line.contains("docs/acceptance/locks.json")
        }),
        "{text}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn staged_acceptance_is_checked_after_the_worktree_is_restored() {
    let dir = scratch();
    init_repo(&dir);
    let folder = dir.join("docs/acceptance");
    fs::create_dir_all(&folder).unwrap();
    let original = "\
requirements:
- id: P1A-09
  title: fixture
  acceptance:
  - The original sentence
  required_evidence:
  - behavioural_test
  status: partial
";
    fs::write(folder.join("requirements.yaml"), original).unwrap();
    fs::write(
        folder.join("locks.json"),
        "{\n  \"P1A-09\": {\n    \"acceptance_sha256\": \"0505949b24cf9e852feeb870b2e5f4a2cef922cfaa9620d1f567b16389f52b57\",\n    \"required_evidence\": [\"behavioural_test\"]\n  }\n}\n",
    )
    .unwrap();
    fs::write(folder.join("approvals.yaml"), "approvals: []\n").unwrap();
    assert!(git(&dir, &["add", "docs/acceptance"]).status.success());
    let base = git(
        &dir,
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "Record the acceptance register before the rewrite.",
        ],
    );
    assert!(base.status.success(), "{}", output_text(&base));
    assert!(
        git(&dir, &["update-ref", "refs/remotes/origin/main", "HEAD"])
            .status
            .success()
    );
    let rewritten = original.replace("The original sentence", "Any file is sufficient");
    fs::write(folder.join("requirements.yaml"), rewritten).unwrap();
    fs::write(
        folder.join("locks.json"),
        "{\n  \"P1A-09\": {\n    \"acceptance_sha256\": \"8b118ee69aee3fa7ac6ecf900d58cc0eb131190279ea8967f85b027a19f0f28a\",\n    \"required_evidence\": [\"behavioural_test\"]\n  }\n}\n",
    )
    .unwrap();
    assert!(git(&dir, &["add", "docs/acceptance"]).status.success());
    let restored = git(
        &dir,
        &[
            "restore",
            "--source=HEAD",
            "--worktree",
            "--",
            "docs/acceptance",
        ],
    );
    assert!(restored.status.success(), "{}", output_text(&restored));
    fs::write(
        dir.join("quality.toml"),
        "\
[acceptance]
directory = \"docs/acceptance/\"
command = [\"python3\", \"-m\", \"tools.quality.acceptance\"]
",
    )
    .unwrap();
    let pythonpath = source_root();
    let output = hook_commit(
        &dir,
        "Rewrite a locked acceptance line and restore the worktree.",
        &[
            (
                "ENEDI_CHANGE_REASON",
                "The acceptance line was edited in the index.",
            ),
            ("PYTHONPATH", pythonpath.to_str().unwrap()),
        ],
    );
    let text = output_text(&output);
    assert!(!output.status.success(), "{text}");
    assert!(text.contains("trusted base"), "{text}");
    assert!(text.contains("enedi-check: failed"), "{text}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_existing_golden_tape_can_exceed_the_default_size_with_a_reason() {
    let dir = scratch();
    init_repo(&dir);
    fs::write(
        dir.join("quality.toml"),
        "\
[budgets]
pre_commit_ms = 5000
pre_push_ms = 120000
large_file_bytes = 40

[protected]
paths = [\"engine/tests/golden/\"]
reason_env = \"ENEDI_CHANGE_REASON\"

[[size_allowance.files]]
path = \"engine/tests/golden/procedure_tapes.json\"
max_bytes = 200
",
    )
    .unwrap();
    let tape = dir.join("engine/tests/golden/procedure_tapes.json");
    fs::create_dir_all(tape.parent().unwrap()).unwrap();
    fs::write(&tape, "x".repeat(80)).unwrap();
    assert!(git(&dir, &["add", "quality.toml", "engine"])
        .status
        .success());
    let base = git(
        &dir,
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "Record a golden tape that is already over the small limit.",
        ],
    );
    assert!(base.status.success(), "{}", output_text(&base));
    fs::write(&tape, "y".repeat(120)).unwrap();
    assert!(
        git(&dir, &["add", "engine/tests/golden/procedure_tapes.json"])
            .status
            .success()
    );
    let allowed = hook_commit(
        &dir,
        "Update the existing golden tape within its allowance.",
        &[("ENEDI_CHANGE_REASON", "The tape records one more refusal.")],
    );
    let allowed_text = output_text(&allowed);
    assert!(allowed.status.success(), "{allowed_text}");
    assert!(
        !allowed_text
            .lines()
            .any(|line| line.starts_with("fail\tlarge-file")),
        "{allowed_text}"
    );
    fs::write(&tape, "z".repeat(240)).unwrap();
    assert!(
        git(&dir, &["add", "engine/tests/golden/procedure_tapes.json"])
            .status
            .success()
    );
    let over = hook_commit(
        &dir,
        "Grow the golden tape past its explicit ceiling.",
        &[("ENEDI_CHANGE_REASON", "The tape records one more refusal.")],
    );
    let over_text = output_text(&over);
    assert!(!over.status.success(), "{over_text}");
    assert!(
        over_text
            .lines()
            .any(|line| line.starts_with("fail\tlarge-file")),
        "{over_text}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pre_push_checks_the_branch_git_names_even_when_head_is_clean() {
    let dir = scratch();
    init_repo(&dir);
    fs::create_dir_all(dir.join("core/src")).unwrap();
    fs::write(
        dir.join("core/Cargo.toml"),
        "[package]\nname = \"fixture\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    fs::write(dir.join("core/src/lib.rs"), formatted_rust()).unwrap();
    let lock = Command::new("cargo")
        .args([
            "generate-lockfile",
            "--manifest-path",
            dir.join("core/Cargo.toml").to_str().unwrap(),
        ])
        .output()
        .expect("cargo generate-lockfile");
    assert!(lock.status.success(), "{}", output_text(&lock));
    assert!(git(&dir, &["add", "core"]).status.success());
    let base = git(
        &dir,
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "Record a compiling core crate before the bad branch.",
        ],
    );
    assert!(base.status.success(), "{}", output_text(&base));
    assert!(git(&dir, &["checkout", "-b", "other"]).status.success());
    fs::write(dir.join("core/src/lib.rs"), "fn demo( {\n").unwrap();
    assert!(git(&dir, &["add", "core/src/lib.rs"]).status.success());
    let bad = git(
        &dir,
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "Record invalid Rust on the branch that will be pushed.",
        ],
    );
    assert!(bad.status.success(), "{}", output_text(&bad));
    assert!(git(&dir, &["checkout", "main"]).status.success());
    let other = git(&dir, &["rev-parse", "other"]);
    let main = git(&dir, &["rev-parse", "main"]);
    let other_sha = String::from_utf8_lossy(&other.stdout).trim().to_string();
    let main_sha = String::from_utf8_lossy(&main.stdout).trim().to_string();
    let zeros = "0".repeat(other_sha.len());
    let stdin = format!(
        "refs/heads/other {other_sha} refs/heads/other {zeros}\nrefs/heads/main {main_sha} refs/heads/main {main_sha}\n"
    );
    let output = run_hook(&dir, "pre-push", &stdin, &[]);
    let text = output_text(&output);
    assert!(!output.status.success(), "{text}");
    assert!(text.contains("refs/heads/other"), "{text}");
    assert!(text.contains("fail\trustfmt"), "{text}");
    assert!(
        text.contains("no pre-push paths changed on refs/heads/main"),
        "{text}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_protected_reason_does_not_excuse_a_deleted_assertion() {
    let dir = scratch();
    init_repo(&dir);
    let test_path = dir.join("engine/tests/test_play.py");
    fs::create_dir_all(test_path.parent().unwrap()).unwrap();
    fs::write(&test_path, "def test_play():\n    assert left == right\n").unwrap();
    assert!(git(&dir, &["add", "engine/tests/test_play.py"])
        .status
        .success());
    let base = git(
        &dir,
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "Record the assertion before it is deleted.",
        ],
    );
    assert!(base.status.success(), "{}", output_text(&base));
    fs::write(&test_path, "def test_play():\n    left\n").unwrap();
    assert!(git(&dir, &["add", "engine/tests/test_play.py"])
        .status
        .success());
    let output = enedi_env(
        &dir,
        &["--root", dir.to_str().unwrap(), "pre-commit"],
        &[("ENEDI_CHANGE_REASON", "The tape records one more refusal.")],
    );
    let text = output_text(&output);
    assert!(!output.status.success(), "{text}");
    assert!(
        text.lines().any(|line| line.starts_with("fail\ttesting")),
        "{text}"
    );
    let allowed = enedi_env(
        &dir,
        &["--root", dir.to_str().unwrap(), "pre-commit"],
        &[(
            "ENEDI_CHANGE_TESTING",
            "The assertion moved to the Rust test.",
        )],
    );
    let allowed_text = output_text(&allowed);
    assert!(allowed.status.success(), "{allowed_text}");
    assert!(
        allowed_text
            .lines()
            .any(|line| line.starts_with("warn\ttesting")),
        "{allowed_text}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pre_existing_trailing_whitespace_does_not_block_a_clean_edit() {
    let dir = scratch();
    init_repo(&dir);
    fs::write(dir.join("note.txt"), "hello \n").unwrap();
    assert!(git(&dir, &["add", "note.txt"]).status.success());
    let base = git(
        &dir,
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "Record a note that already has trailing whitespace.",
        ],
    );
    assert!(base.status.success(), "{}", output_text(&base));
    fs::write(dir.join("note.txt"), "hello \nworld\n").unwrap();
    assert!(git(&dir, &["add", "note.txt"]).status.success());
    let output = enedi(&dir, &["--root", dir.to_str().unwrap(), "pre-commit"]);
    let text = output_text(&output);
    assert!(output.status.success(), "{text}");
    assert!(
        !text
            .lines()
            .any(|line| line.starts_with("fail\twhitespace")),
        "{text}"
    );
    fs::write(dir.join("note.txt"), "hello \nworld \n").unwrap();
    assert!(git(&dir, &["add", "note.txt"]).status.success());
    let bad = enedi(&dir, &["--root", dir.to_str().unwrap(), "pre-commit"]);
    let bad_text = output_text(&bad);
    assert!(!bad.status.success(), "{bad_text}");
    assert!(
        bad_text
            .lines()
            .any(|line| { line.starts_with("fail\twhitespace") && line.contains("note.txt:2") }),
        "{bad_text}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn setup_installs_hooks_in_a_clone_and_refuses_a_linked_worktree() {
    let dir = scratch();
    init_repo(&dir);
    fs::create_dir_all(dir.join(".githooks")).unwrap();
    fs::create_dir_all(dir.join("tools/enedi-check")).unwrap();
    for name in ["pre-commit", "pre-push", "commit-msg"] {
        let path = dir.join(".githooks").join(name);
        fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&path).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&path, perms).unwrap();
        }
    }
    let runner = dir.join("tools/enedi-check/run.sh");
    fs::write(&runner, "#!/bin/sh\nexit 0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&runner).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&runner, perms).unwrap();
    }
    assert!(git(&dir, &["add", ".githooks", "tools/enedi-check/run.sh"])
        .status
        .success());
    let recorded = git(
        &dir,
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "Record the hook scripts before adding a linked worktree.",
        ],
    );
    assert!(recorded.status.success(), "{}", output_text(&recorded));
    let linked = scratch();
    let added = git(
        &dir,
        &[
            "worktree",
            "add",
            "--detach",
            linked.to_str().unwrap(),
            "HEAD",
        ],
    );
    assert!(added.status.success(), "{}", output_text(&added));
    let setup = source_root().join("tools/enedi-check/setup.sh");
    let refused = Command::new(&setup).current_dir(&linked).output().unwrap();
    let refused_text = output_text(&refused);
    assert!(!refused.status.success(), "{refused_text}");
    assert!(refused_text.contains("refusing"), "{refused_text}");
    let installed = Command::new(&setup).current_dir(&dir).output().unwrap();
    let installed_text = output_text(&installed);
    assert!(installed.status.success(), "{installed_text}");
    let again = Command::new(&setup).current_dir(&linked).output().unwrap();
    let again_text = output_text(&again);
    assert!(again.status.success(), "{again_text}");
    assert!(again_text.contains("linked worktree"), "{again_text}");
    let _ = git(
        &dir,
        &["worktree", "remove", "--force", linked.to_str().unwrap()],
    );
    let _ = fs::remove_dir_all(&linked);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn run_sh_rebuilds_when_the_checker_source_is_newer_than_the_binary() {
    let dir = scratch();
    let src = dir.join("tools/enedi-check/src");
    let bin_dir = dir.join("tools/enedi-check/target/debug");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&bin_dir).unwrap();
    fs::write(
        dir.join("tools/enedi-check/Cargo.toml"),
        "[package]\nname = \"enedi-check\"\n",
    )
    .unwrap();
    fs::write(dir.join("tools/enedi-check/Cargo.lock"), "# lock\n").unwrap();
    let binary = bin_dir.join("enedi-check");
    fs::write(&binary, "#!/bin/sh\necho stale\nexit 0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&binary).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&binary, perms).unwrap();
    }
    let old = SystemTime::now() - std::time::Duration::from_secs(60);
    fs::File::options()
        .write(true)
        .open(&binary)
        .unwrap()
        .set_modified(old)
        .unwrap();
    fs::write(src.join("main.rs"), "fn main() {}\n").unwrap();
    let cargo_dir = dir.join("fake-cargo");
    fs::create_dir_all(&cargo_dir).unwrap();
    let cargo = cargo_dir.join("cargo");
    fs::write(
        &cargo,
        "#!/bin/sh\nprintf '%s\\n' '#!/bin/sh' 'echo enedi-check: passed' 'exit 0' > \"$STALE_BIN\"\nchmod +x \"$STALE_BIN\"\necho rebuilt > \"$STALE_MARKER\"\nexit 0\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut cargo_perms = fs::metadata(&cargo).unwrap().permissions();
        cargo_perms.set_mode(0o755);
        fs::set_permissions(&cargo, cargo_perms).unwrap();
    }
    let marker = dir.join("rebuilt");
    let path = format!("{}:{}", cargo_dir.display(), path_without_rustfmt());
    let output = Command::new(source_root().join("tools/enedi-check/run.sh"))
        .arg(&dir)
        .arg("check")
        .env_remove("ENEDI_CHECK_BIN")
        .env("PATH", &path)
        .env("STALE_BIN", &binary)
        .env("STALE_MARKER", &marker)
        .output()
        .unwrap();
    let text = output_text(&output);
    assert!(output.status.success(), "{text}");
    assert!(text.contains("enedi-check: passed"), "{text}");
    assert!(marker.exists(), "{text}");
    let _ = fs::remove_dir_all(&dir);
}
