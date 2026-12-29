//! Temp-repo fixtures for the enedi-check binary and the hook scripts.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

fn scratch() -> PathBuf {
    for attempt in 0..64 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "enedi-check-repo-{}-{nanos}-{attempt}",
            std::process::id()
        ));
        match fs::create_dir(&dir) {
            Ok(()) => return dir,
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => panic!("create {}: {err}", dir.display()),
        }
    }
    panic!("could not create a unique directory");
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
        "Update the existing golden tape within its allowance.\n\nFixture-Update: The tape records one more refusal.",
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

fn sha(dir: &Path, rev: &str) -> String {
    let output = git(dir, &["rev-parse", rev]);
    assert!(output.status.success(), "{}", output_text(&output));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn commit_staged(dir: &Path, subject: &str, body: Option<&str>) {
    let mut args = vec![
        "-c".to_string(),
        "commit.gpgsign=false".to_string(),
        "commit".to_string(),
        "-m".to_string(),
        subject.to_string(),
    ];
    if let Some(body) = body {
        args.push("-m".to_string());
        args.push(body.to_string());
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = git(dir, &refs);
    assert!(output.status.success(), "{}", output_text(&output));
}

fn stripped(dir: &Path, args: &[&str], extra: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_enedi-check"));
    command
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .env_remove("ENEDI_CHANGE_REASON")
        .env_remove("ENEDI_CHANGE_TESTING")
        .env_remove("ENEDI_CHANGE_MIGRATION")
        .env_remove("ENEDI_CHANGE_DESIGN")
        .env_remove("GITHUB_EVENT_NAME")
        .env_remove("GITHUB_SHA")
        .env_remove("GITHUB_BASE_REF")
        .env_remove("GITHUB_REF")
        .env_remove("ENEDI_CI_BEFORE")
        .env_remove("ENEDI_CI_PR_HEAD")
        .env_remove("ENEDI_CI_DEFAULT_BRANCH");
    for (key, value) in extra {
        command.env(key, value);
    }
    command.output().expect("enedi-check")
}

fn write_message(dir: &Path, text: &str) -> PathBuf {
    let path = dir.join("COMMIT_EDITMSG");
    fs::write(&path, text).unwrap();
    path
}

#[test]
fn temporary_repo_directories_do_not_collide() {
    let mut handles = Vec::new();
    for _ in 0..32 {
        handles.push(thread::spawn(scratch));
    }
    let mut paths = std::collections::BTreeSet::new();
    for handle in handles {
        let path = handle.join().unwrap();
        assert!(path.is_dir(), "{}", path.display());
        assert!(paths.insert(path.clone()), "{}", path.display());
    }
    for path in paths {
        let _ = fs::remove_dir_all(path);
    }
}

#[test]
fn a_module_shared_from_another_crate_is_part_of_the_snapshot() {
    let dir = scratch();
    init_repo(&dir);
    for name in ["desk", "web"] {
        fs::create_dir_all(dir.join(name).join("src")).unwrap();
        fs::write(
            dir.join(name).join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n"),
        )
        .unwrap();
    }
    fs::write(dir.join("web/src/lib.rs"), "//! Web.\npub mod recording;\n").unwrap();
    fs::write(
        dir.join("web/src/recording.rs"),
        "//! Recording.\n\npub fn start() -> i32 {\n    1\n}\n",
    )
    .unwrap();
    let desk = "#[path = \"../../web/src/recording.rs\"]\nmod recording;\n";
    fs::write(dir.join("desk/src/lib.rs"), format!("//! Desk.\n{desk}")).unwrap();
    assert!(git(&dir, &["add", "desk", "web"]).status.success());
    commit_staged(&dir, "Record two crates that share a module.", None);
    fs::write(
        dir.join("desk/src/lib.rs"),
        format!("//! Desk.\n//! A formatted note.\n{desk}"),
    )
    .unwrap();
    assert!(git(&dir, &["add", "desk/src/lib.rs"]).status.success());
    let root = dir.to_str().unwrap();
    let staged = stripped(&dir, &["--root", root, "pre-commit"], &[]);
    let staged_text = output_text(&staged);
    assert!(staged.status.success(), "{staged_text}");
}

#[test]
fn a_comment_only_edit_of_a_crate_root_includes_nested_modules() {
    let dir = scratch();
    init_repo(&dir);
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"fixture\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("src/nested")).unwrap();
    fs::write(dir.join("src/lib.rs"), "//! Crate root.\nmod nested;\n").unwrap();
    fs::write(
        dir.join("src/nested.rs"),
        "//! Nested module.\nmod child;\n\npub fn nested() -> i32 {\n    1\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/nested/child.rs"),
        "//! Child module.\nmod leaf;\n\npub fn child() -> i32 {\n    2\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/nested/leaf.rs"),
        "//! Leaf module.\n\npub fn leaf() -> i32 {\n    3\n}\n",
    )
    .unwrap();
    assert!(git(&dir, &["add", "Cargo.toml", "src"]).status.success());
    commit_staged(
        &dir,
        "Record a crate whose root imports nested modules.",
        None,
    );
    let root = dir.to_str().unwrap();
    fs::write(
        dir.join("src/lib.rs"),
        "//! Crate root.\n//! A formatted note.\nmod nested;\n",
    )
    .unwrap();
    assert!(git(&dir, &["add", "src/lib.rs"]).status.success());
    let staged = stripped(&dir, &["--root", root, "pre-commit"], &[]);
    let staged_text = output_text(&staged);
    assert!(staged.status.success(), "{staged_text}");
    assert!(
        staged_text
            .lines()
            .any(|line| line.starts_with("ok\trustfmt")),
        "{staged_text}"
    );
    let parent = sha(&dir, "HEAD");
    commit_staged(&dir, "Note the crate root without reformatting it.", None);
    let recorded = stripped(&dir, &["--root", root, "diff", &parent, "HEAD"], &[]);
    let recorded_text = output_text(&recorded);
    assert!(recorded.status.success(), "{recorded_text}");
    assert!(
        recorded_text
            .lines()
            .any(|line| line.starts_with("ok\trustfmt")),
        "{recorded_text}"
    );
    fs::write(
        dir.join("src/nested/child.rs"),
        "//! Child module.\n//! Still formatted.\nmod leaf;\n\npub fn child() -> i32 {\n    2\n}\n",
    )
    .unwrap();
    assert!(git(&dir, &["add", "src/nested/child.rs"]).status.success());
    let nested = stripped(&dir, &["--root", root, "pre-commit"], &[]);
    let nested_text = output_text(&nested);
    assert!(nested.status.success(), "{nested_text}");
    assert!(
        nested_text
            .lines()
            .any(|line| line.starts_with("ok\trustfmt")),
        "{nested_text}"
    );
    fs::write(
        dir.join("src/lib.rs"),
        "fn bad(){let value=1;}\nmod nested;\n",
    )
    .unwrap();
    assert!(git(&dir, &["add", "src/lib.rs"]).status.success());
    let broken = stripped(&dir, &["--root", root, "pre-commit"], &[]);
    let broken_text = output_text(&broken);
    assert!(!broken.status.success(), "{broken_text}");
    assert!(
        broken_text
            .lines()
            .any(|line| line.starts_with("fail\trustfmt")),
        "{broken_text}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn exception_trailers_are_scoped_to_one_commit_and_ignore_the_environment() {
    let dir = scratch();
    init_repo(&dir);
    let root = dir.to_str().unwrap();
    let test_path = dir.join("engine/tests/test_play.py");
    fs::create_dir_all(test_path.parent().unwrap()).unwrap();
    fs::write(&test_path, "def test_play():\n    assert left == right\n").unwrap();
    assert!(git(&dir, &["add", "engine/tests/test_play.py"])
        .status
        .success());
    commit_staged(&dir, "Record the assertion before it is deleted.", None);
    let base = sha(&dir, "HEAD");
    fs::write(&test_path, "def test_play():\n    left\n").unwrap();
    assert!(git(&dir, &["add", "engine/tests/test_play.py"])
        .status
        .success());
    let missing = write_message(&dir, "Remove the assertion without recording why.\n");
    let rejected = stripped(
        &dir,
        &["--root", root, "commit-msg", missing.to_str().unwrap()],
        &[],
    );
    let rejected_text = output_text(&rejected);
    assert!(!rejected.status.success(), "{rejected_text}");
    assert!(rejected_text.contains("Testing-Change:"), "{rejected_text}");
    let present = write_message(
        &dir,
        "Remove the assertion now that Rust owns it.\n\nTesting-Change: the assertion moved to the Rust test.\n",
    );
    let accepted = stripped(
        &dir,
        &["--root", root, "commit-msg", present.to_str().unwrap()],
        &[],
    );
    let accepted_text = output_text(&accepted);
    assert!(accepted.status.success(), "{accepted_text}");
    commit_staged(
        &dir,
        "Remove the assertion now that Rust owns it.",
        Some("Testing-Change: the assertion moved to the Rust test."),
    );
    let excused = stripped(&dir, &["--root", root, "diff", &base, "HEAD"], &[]);
    let excused_text = output_text(&excused);
    assert!(excused.status.success(), "{excused_text}");
    assert!(
        excused_text
            .lines()
            .any(|line| line.starts_with("warn\ttesting")),
        "{excused_text}"
    );
    let second = dir.join("engine/tests/test_again.py");
    fs::write(&second, "def test_again():\n    assert left == right\n").unwrap();
    assert!(git(&dir, &["add", "engine/tests/test_again.py"])
        .status
        .success());
    commit_staged(
        &dir,
        "Record a second assertion before it is deleted.",
        None,
    );
    fs::write(&second, "def test_again():\n    left\n").unwrap();
    assert!(git(&dir, &["add", "engine/tests/test_again.py"])
        .status
        .success());
    commit_staged(&dir, "Remove the second assertion.", None);
    let leaked = stripped(
        &dir,
        &["--root", root, "diff", &base, "HEAD"],
        &[(
            "ENEDI_CHANGE_TESTING",
            "The assertion moved to the Rust test.",
        )],
    );
    let leaked_text = output_text(&leaked);
    assert!(!leaked.status.success(), "{leaked_text}");
    assert!(
        leaked_text
            .lines()
            .any(|line| line.starts_with("fail\ttesting")),
        "{leaked_text}"
    );
    assert!(
        leaked_text
            .lines()
            .any(|line| line.starts_with("warn\ttesting")),
        "{leaked_text}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_testing_trailer_does_not_excuse_a_protected_file_or_acceptance() {
    let dir = scratch();
    init_repo(&dir);
    let root = dir.to_str().unwrap();
    let tape = dir.join("engine/tests/golden/procedure_tapes.json");
    fs::create_dir_all(tape.parent().unwrap()).unwrap();
    fs::write(&tape, "{}\n").unwrap();
    assert!(git(&dir, &["add", "engine"]).status.success());
    commit_staged(&dir, "Record the golden tape before it changes.", None);
    let parent = sha(&dir, "HEAD");
    fs::write(&tape, "{\"added\": true}\n").unwrap();
    assert!(
        git(&dir, &["add", "engine/tests/golden/procedure_tapes.json"])
            .status
            .success()
    );
    commit_staged(
        &dir,
        "Touch the golden tape with the wrong trailer.",
        Some("Testing-Change: the assertion moved to the Rust test."),
    );
    let wrong = stripped(&dir, &["--root", root, "diff", &parent, "HEAD"], &[]);
    let wrong_text = output_text(&wrong);
    assert!(!wrong.status.success(), "{wrong_text}");
    assert!(
        wrong_text
            .lines()
            .any(|line| line.starts_with("fail\tprotected")),
        "{wrong_text}"
    );
    let _ = fs::remove_dir_all(&dir);

    let dir = scratch();
    init_repo(&dir);
    let root = dir.to_str().unwrap();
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
    commit_staged(
        &dir,
        "Record the acceptance register before the rewrite.",
        None,
    );
    assert!(
        git(&dir, &["update-ref", "refs/remotes/origin/main", "HEAD"])
            .status
            .success()
    );
    let parent = sha(&dir, "HEAD");
    fs::write(
        folder.join("requirements.yaml"),
        original.replace("The original sentence", "Any file is sufficient"),
    )
    .unwrap();
    fs::write(
        folder.join("locks.json"),
        "{\n  \"P1A-09\": {\n    \"acceptance_sha256\": \"8b118ee69aee3fa7ac6ecf900d58cc0eb131190279ea8967f85b027a19f0f28a\",\n    \"required_evidence\": [\"behavioural_test\"]\n  }\n}\n",
    )
    .unwrap();
    assert!(git(&dir, &["add", "docs/acceptance"]).status.success());
    commit_staged(
        &dir,
        "Rewrite a locked acceptance line.",
        Some("Fixture-Update: the acceptance line was edited in this commit."),
    );
    fs::write(
        dir.join("quality.toml"),
        "\
[acceptance]
directory = \"docs/acceptance/\"
command = [\"python3\", \"-m\", \"tools.quality.acceptance\"]
",
    )
    .unwrap();
    let rewritten = stripped(
        &dir,
        &["--root", root, "diff", &parent, "HEAD"],
        &[("PYTHONPATH", source_root().to_str().unwrap())],
    );
    let rewritten_text = output_text(&rewritten);
    assert!(!rewritten.status.success(), "{rewritten_text}");
    assert!(rewritten_text.contains("trusted base"), "{rewritten_text}");
    assert!(
        rewritten_text
            .lines()
            .any(|line| line.starts_with("warn\tprotected")),
        "{rewritten_text}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn migration_and_design_trailers_do_not_cross_categories() {
    let dir = scratch();
    init_repo(&dir);
    let root = dir.to_str().unwrap();
    fs::create_dir_all(dir.join("engine")).unwrap();
    fs::write(dir.join("engine/fresh.py"), "print(\"fresh\")\n").unwrap();
    assert!(git(&dir, &["add", "engine/fresh.py"]).status.success());
    let missing = write_message(&dir, "Add a Python helper beside the Rust core.\n");
    let rejected = stripped(
        &dir,
        &["--root", root, "commit-msg", missing.to_str().unwrap()],
        &[],
    );
    let rejected_text = output_text(&rejected);
    assert!(!rejected.status.success(), "{rejected_text}");
    assert!(
        rejected_text.contains("Migration-Change:"),
        "{rejected_text}"
    );
    let present = write_message(
        &dir,
        "Add a Python helper beside the Rust core.\n\nMigration-Change: the host still owns this adapter.\n",
    );
    let accepted = stripped(
        &dir,
        &["--root", root, "commit-msg", present.to_str().unwrap()],
        &[],
    );
    assert!(accepted.status.success(), "{}", output_text(&accepted));
    let parent = sha(&dir, "HEAD");
    commit_staged(
        &dir,
        "Add a Python helper beside the Rust core.",
        Some("Migration-Change: the host still owns this adapter."),
    );
    let migrated = stripped(&dir, &["--root", root, "diff", &parent, "HEAD"], &[]);
    let migrated_text = output_text(&migrated);
    assert!(migrated.status.success(), "{migrated_text}");
    assert!(
        migrated_text
            .lines()
            .any(|line| line.starts_with("warn\tmigration")),
        "{migrated_text}"
    );
    fs::write(dir.join("web.css"), "body { color: #abcdef; }\n").unwrap();
    assert!(git(&dir, &["add", "web.css"]).status.success());
    commit_staged(
        &dir,
        "Add a colour with the migration trailer.",
        Some("Migration-Change: the host still owns this adapter."),
    );
    let colour = stripped(&dir, &["--root", root, "diff", &parent, "HEAD"], &[]);
    let colour_text = output_text(&colour);
    assert!(!colour.status.success(), "{colour_text}");
    assert!(
        colour_text
            .lines()
            .any(|line| line.starts_with("fail\tdesign")),
        "{colour_text}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rewritten_feature_push_fetches_the_old_tip_without_moving_main() {
    let origin = scratch();
    init_repo(&origin);
    let main = sha(&origin, "HEAD");
    assert!(git(&origin, &["checkout", "-b", "feature"])
        .status
        .success());
    fs::write(origin.join("old.txt"), "old feature tip\n").unwrap();
    assert!(git(&origin, &["add", "old.txt"]).status.success());
    commit_staged(&origin, "Record the original feature tip.", None);
    let before = sha(&origin, "HEAD");
    assert!(git(&origin, &["reset", "--hard", "main"]).status.success());
    let dir = scratch();
    init_repo(&dir);
    assert!(
        git(&dir, &["remote", "add", "origin", origin.to_str().unwrap()])
            .status
            .success()
    );
    assert!(!git(&dir, &["cat-file", "-e", &before]).status.success());
    let script = Command::new("sh")
        .arg(source_root().join("tools/enedi-check/ci-base.sh"))
        .current_dir(&dir)
        .env("GITHUB_EVENT_NAME", "push")
        .env("GITHUB_REF", "refs/heads/feature")
        .env("ENEDI_CI_DEFAULT_BRANCH", "main")
        .env("ENEDI_CI_BEFORE", &before)
        .output()
        .unwrap();
    assert!(script.status.success(), "{}", output_text(&script));
    assert!(git(&dir, &["cat-file", "-e", &before]).status.success());
    assert_eq!(sha(&dir, "refs/remotes/origin/main"), main);
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&origin);
}

#[test]
fn ci_checks_the_pull_request_head_and_the_commits_a_push_added() {
    let workflow = fs::read_to_string(source_root().join(".github/workflows/quality.yml")).unwrap();
    assert!(workflow.contains("tools/enedi-check/ci-base.sh"));
    assert!(workflow.contains("ENEDI_CI_PR_HEAD: ${{ github.event.pull_request.head.sha }}"));
    assert!(workflow.contains("ENEDI_CI_BEFORE: ${{ github.event.before }}"));
    assert!(workflow.contains("-- ci"));
    assert!(!workflow.contains("pull_request.head.sha || github.sha"));
    let recipe = fs::read_to_string(source_root().join("justfile")).unwrap();
    assert!(recipe.contains("pre-push --outgoing"));

    let dir = scratch();
    init_repo(&dir);
    let before = sha(&dir, "HEAD");
    let pushed = git(
        &dir,
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--allow-empty",
            "-m",
            "Record the commit that was pushed.",
        ],
    );
    assert!(pushed.status.success(), "{}", output_text(&pushed));
    assert!(
        git(&dir, &["update-ref", "refs/remotes/origin/main", "HEAD"])
            .status
            .success()
    );
    let script = Command::new("sh")
        .arg(source_root().join("tools/enedi-check/ci-base.sh"))
        .current_dir(&dir)
        .env("GITHUB_EVENT_NAME", "push")
        .env("GITHUB_REF", "refs/heads/main")
        .env("ENEDI_CI_DEFAULT_BRANCH", "main")
        .env("ENEDI_CI_BEFORE", &before)
        .output()
        .unwrap();
    assert!(script.status.success(), "{}", output_text(&script));
    assert_eq!(sha(&dir, "refs/remotes/origin/main"), before);
    let _ = fs::remove_dir_all(&dir);

    let dir = scratch();
    init_repo(&dir);
    let root = dir.to_str().unwrap();
    fs::write(dir.join("lib.rs"), formatted_rust()).unwrap();
    assert!(git(&dir, &["add", "lib.rs"]).status.success());
    commit_staged(&dir, "Record formatted Rust before the push.", None);
    let previous = sha(&dir, "HEAD");
    fs::write(dir.join("lib.rs"), "fn bad(){let value=1;}\n").unwrap();
    assert!(git(&dir, &["add", "lib.rs"]).status.success());
    commit_staged(&dir, "Record Rust that rustfmt rejects.", None);
    let pushed_sha = sha(&dir, "HEAD");
    assert!(
        git(&dir, &["update-ref", "refs/remotes/origin/main", "HEAD"])
            .status
            .success()
    );
    let direct = stripped(
        &dir,
        &["--root", root, "ci"],
        &[
            ("GITHUB_EVENT_NAME", "push"),
            ("ENEDI_CI_BEFORE", previous.as_str()),
            ("GITHUB_SHA", pushed_sha.as_str()),
            ("ENEDI_CI_DEFAULT_BRANCH", "main"),
        ],
    );
    let direct_text = output_text(&direct);
    assert!(!direct.status.success(), "{direct_text}");
    assert!(
        direct_text.contains(&format!("enedi-check: range {previous} {pushed_sha}")),
        "{direct_text}"
    );
    assert!(
        !direct_text.contains("no changes in range"),
        "{direct_text}"
    );
    assert!(
        direct_text
            .lines()
            .any(|line| line.starts_with("fail\trustfmt")),
        "{direct_text}"
    );
    let _ = fs::remove_dir_all(&dir);

    let dir = scratch();
    init_repo(&dir);
    let root = dir.to_str().unwrap();
    fs::write(dir.join("lib.rs"), formatted_rust()).unwrap();
    assert!(git(&dir, &["add", "lib.rs"]).status.success());
    commit_staged(&dir, "Record formatted Rust on main.", None);
    assert!(
        git(&dir, &["update-ref", "refs/remotes/origin/main", "HEAD"])
            .status
            .success()
    );
    assert!(git(&dir, &["checkout", "-b", "pr"]).status.success());
    fs::write(dir.join("lib.rs"), "fn bad(){let value=1;}\n").unwrap();
    assert!(git(&dir, &["add", "lib.rs"]).status.success());
    commit_staged(
        &dir,
        "Record Rust that only the pull request head has.",
        None,
    );
    let pr_head = sha(&dir, "HEAD");
    assert!(git(&dir, &["checkout", "main"]).status.success());
    fs::write(dir.join("notes.txt"), "hello\n").unwrap();
    assert!(git(&dir, &["add", "notes.txt"]).status.success());
    commit_staged(
        &dir,
        "Record a merge-commit stand-in that is already formatted.",
        None,
    );
    let decoy = sha(&dir, "HEAD");
    let pull = stripped(
        &dir,
        &["--root", root, "ci"],
        &[
            ("GITHUB_EVENT_NAME", "pull_request"),
            ("GITHUB_BASE_REF", "main"),
            ("ENEDI_CI_PR_HEAD", pr_head.as_str()),
            ("GITHUB_SHA", decoy.as_str()),
            ("ENEDI_CI_DEFAULT_BRANCH", "main"),
        ],
    );
    let pull_text = output_text(&pull);
    assert!(!pull.status.success(), "{pull_text}");
    assert!(
        pull_text.contains(&format!("enedi-check: range origin/main {pr_head}")),
        "{pull_text}"
    );
    assert!(!pull_text.contains(&decoy), "{pull_text}");
    assert!(
        pull_text
            .lines()
            .any(|line| line.starts_with("fail\trustfmt")),
        "{pull_text}"
    );
    let _ = fs::remove_dir_all(&dir);

    let dir = scratch();
    init_repo(&dir);
    let root = dir.to_str().unwrap();
    fs::write(dir.join("lib.rs"), formatted_rust()).unwrap();
    assert!(git(&dir, &["add", "lib.rs"]).status.success());
    commit_staged(
        &dir,
        "Record formatted Rust before the feature branch.",
        None,
    );
    assert!(
        git(&dir, &["update-ref", "refs/remotes/origin/main", "HEAD"])
            .status
            .success()
    );
    fs::write(dir.join("lib.rs"), "fn bad(){let value=1;}\n").unwrap();
    assert!(git(&dir, &["add", "lib.rs"]).status.success());
    commit_staged(&dir, "Record Rust that is already on the remote tip.", None);
    let remote_tip = sha(&dir, "HEAD");
    fs::write(dir.join("notes.txt"), "hello\n").unwrap();
    assert!(git(&dir, &["add", "notes.txt"]).status.success());
    commit_staged(&dir, "Record a note that this push actually adds.", None);
    let head = sha(&dir, "HEAD");
    let feature = stripped(
        &dir,
        &["--root", root, "ci"],
        &[
            ("GITHUB_EVENT_NAME", "push"),
            ("ENEDI_CI_BEFORE", remote_tip.as_str()),
            ("GITHUB_SHA", head.as_str()),
            ("ENEDI_CI_DEFAULT_BRANCH", "main"),
        ],
    );
    let feature_text = output_text(&feature);
    assert!(feature.status.success(), "{feature_text}");
    assert!(
        feature_text.contains(&format!("enedi-check: range {remote_tip} {head}")),
        "{feature_text}"
    );
    assert!(
        !feature_text
            .lines()
            .any(|line| line.starts_with("fail\trustfmt")),
        "{feature_text}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn noninteractive_check_push_checks_outgoing_commits() {
    let dir = scratch();
    init_repo(&dir);
    let root = dir.to_str().unwrap();
    fs::create_dir_all(dir.join("core/src")).unwrap();
    fs::write(
        dir.join("core/Cargo.toml"),
        "[package]\nname = \"fixture\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    fs::write(dir.join("core/src/lib.rs"), formatted_rust()).unwrap();
    assert!(git(&dir, &["add", "core"]).status.success());
    commit_staged(
        &dir,
        "Record a compiling core crate before the outgoing commit.",
        None,
    );
    assert!(git(&dir, &["checkout", "-b", "feature"]).status.success());
    assert!(git(&dir, &["branch", "upstream"]).status.success());
    assert!(git(&dir, &["branch", "--set-upstream-to=upstream"])
        .status
        .success());
    fs::write(dir.join("core/src/lib.rs"), "fn bad(){let value=1;}\n").unwrap();
    assert!(git(&dir, &["add", "core/src/lib.rs"]).status.success());
    commit_staged(&dir, "Record Rust that the outgoing check must see.", None);
    let quiet = stripped(&dir, &["--root", root, "pre-push"], &[]);
    let quiet_text = output_text(&quiet);
    assert!(quiet.status.success(), "{quiet_text}");
    assert!(quiet_text.contains("nothing to push"), "{quiet_text}");
    let outgoing = stripped(&dir, &["--root", root, "pre-push", "--outgoing"], &[]);
    let outgoing_text = output_text(&outgoing);
    assert!(!outgoing.status.success(), "{outgoing_text}");
    assert!(
        !outgoing_text.contains("nothing to push"),
        "{outgoing_text}"
    );
    assert!(
        outgoing_text
            .lines()
            .any(|line| line.starts_with("fail\trustfmt")),
        "{outgoing_text}"
    );
    let _ = fs::remove_dir_all(&dir);
}

fn commit_section<'a>(text: &'a str, commit: &str) -> &'a str {
    let marker = format!("enedi-check: commit {commit}");
    let rest = text
        .split(&marker)
        .nth(1)
        .unwrap_or_else(|| panic!("missing {marker} in {text}"));
    rest.split("enedi-check: commit ").next().unwrap_or(rest)
}

#[test]
fn a_merge_keeps_a_fixture_exception_recorded_on_the_branch() {
    let dir = scratch();
    init_repo(&dir);
    let root = dir.to_str().unwrap();
    let tape = dir.join("engine/tests/golden/procedure_tapes.json");
    fs::create_dir_all(tape.parent().unwrap()).unwrap();
    fs::write(&tape, "{}\n").unwrap();
    assert!(git(&dir, &["add", "engine"]).status.success());
    commit_staged(
        &dir,
        "Record the golden tape before the branch edits it.",
        None,
    );
    let base = sha(&dir, "HEAD");
    assert!(git(&dir, &["checkout", "-b", "feature"]).status.success());
    fs::write(&tape, "{\"added\": true}\n").unwrap();
    assert!(
        git(&dir, &["add", "engine/tests/golden/procedure_tapes.json"])
            .status
            .success()
    );
    commit_staged(
        &dir,
        "Record one more refusal in the golden tape.",
        Some("Fixture-Update: the tape records one more refusal."),
    );
    let feature = sha(&dir, "HEAD");
    assert!(git(&dir, &["checkout", "main"]).status.success());
    let merged = git(
        &dir,
        &[
            "merge",
            "--no-ff",
            "feature",
            "-m",
            "Merge the fixture update.",
        ],
    );
    assert!(merged.status.success(), "{}", output_text(&merged));
    let merge = sha(&dir, "HEAD");
    let message = git(&dir, &["log", "-1", "--format=%B"]);
    let message_text = String::from_utf8_lossy(&message.stdout).to_string();
    assert!(!message_text.contains("Fixture-Update:"), "{message_text}");
    let output = stripped(&dir, &["--root", root, "diff", &base, "HEAD"], &[]);
    let text = output_text(&output);
    assert!(output.status.success(), "{text}");
    let branch = commit_section(&text, &feature);
    assert!(branch.contains("warn\tprotected"), "{text}");
    assert!(!branch.contains("fail\tprotected"), "{text}");
    let merged_section = commit_section(&text, &merge);
    assert!(
        merged_section.contains("merge commit has no conflict resolution to check"),
        "{text}"
    );
    assert!(!merged_section.contains("fail\tprotected"), "{text}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn independent_edits_to_one_tape_only_need_their_original_trailers() {
    let dir = scratch();
    init_repo(&dir);
    let tape = dir.join("engine/tests/golden/procedure_tapes.json");
    fs::create_dir_all(tape.parent().unwrap()).unwrap();
    let initial = "[\n  1,\n  2,\n  3\n]\n";
    fs::write(&tape, initial).unwrap();
    assert!(git(&dir, &["add", "engine"]).status.success());
    commit_staged(&dir, "Set up the original golden tape.", None);
    let base = sha(&dir, "HEAD");
    assert!(git(&dir, &["checkout", "-b", "feature"]).status.success());
    fs::write(&tape, initial.replace('1', "10")).unwrap();
    assert!(git(&dir, &["add", "engine"]).status.success());
    commit_staged(
        &dir,
        "Update the opening roll.",
        Some("Fixture-Update: Record the new opening roll."),
    );
    assert!(git(&dir, &["checkout", "main"]).status.success());
    fs::write(&tape, initial.replace('3', "30")).unwrap();
    assert!(git(&dir, &["add", "engine"]).status.success());
    commit_staged(
        &dir,
        "Update the final roll.",
        Some("Fixture-Update: Record the new final roll."),
    );
    let merge = git(
        &dir,
        &[
            "merge",
            "--no-ff",
            "feature",
            "-m",
            "Combine the independent rolls.",
        ],
    );
    assert!(merge.status.success(), "{}", output_text(&merge));
    assert_eq!(
        fs::read_to_string(&tape).unwrap(),
        "[\n  10,\n  2,\n  30\n]\n"
    );
    let output = stripped(
        &dir,
        &["--root", dir.to_str().unwrap(), "diff", &base, "HEAD"],
        &[],
    );
    let text = output_text(&output);
    assert!(output.status.success(), "{text}");
    assert_eq!(text.matches("warn\tprotected").count(), 2, "{text}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_merge_keeps_a_design_exception_recorded_on_the_branch() {
    let dir = scratch();
    init_repo(&dir);
    let root = dir.to_str().unwrap();
    let base = sha(&dir, "HEAD");
    assert!(git(&dir, &["checkout", "-b", "feature"]).status.success());
    fs::write(dir.join("web.css"), "body { color: #abcdef; }\n").unwrap();
    assert!(git(&dir, &["add", "web.css"]).status.success());
    commit_staged(
        &dir,
        "Add a colour the author approved.",
        Some("Design-Change: the new colour is the one the author chose."),
    );
    let feature = sha(&dir, "HEAD");
    assert!(git(&dir, &["checkout", "main"]).status.success());
    let merged = git(
        &dir,
        &[
            "merge",
            "--no-ff",
            "feature",
            "-m",
            "Merge the approved colour.",
        ],
    );
    assert!(merged.status.success(), "{}", output_text(&merged));
    let merge = sha(&dir, "HEAD");
    let output = stripped(&dir, &["--root", root, "diff", &base, "HEAD"], &[]);
    let text = output_text(&output);
    assert!(output.status.success(), "{text}");
    assert!(
        commit_section(&text, &feature).contains("warn\tdesign"),
        "{text}"
    );
    assert!(
        commit_section(&text, &merge).contains("merge commit has no conflict resolution to check"),
        "{text}"
    );
    assert!(!text.contains("fail\tdesign"), "{text}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_merge_resolution_that_neither_parent_contains_still_needs_a_trailer() {
    let dir = scratch();
    init_repo(&dir);
    let root = dir.to_str().unwrap();
    fs::write(dir.join("web.css"), "keep\n").unwrap();
    assert!(git(&dir, &["add", "web.css"]).status.success());
    commit_staged(&dir, "Record the stylesheet before the two edits.", None);
    let base = sha(&dir, "HEAD");
    assert!(git(&dir, &["checkout", "-b", "feature"]).status.success());
    fs::write(dir.join("web.css"), "keep\nbranch\n").unwrap();
    assert!(git(&dir, &["add", "web.css"]).status.success());
    commit_staged(&dir, "Edit the stylesheet on the feature branch.", None);
    let feature = sha(&dir, "HEAD");
    assert!(git(&dir, &["checkout", "main"]).status.success());
    fs::write(dir.join("web.css"), "keep\nmain\n").unwrap();
    assert!(git(&dir, &["add", "web.css"]).status.success());
    commit_staged(&dir, "Edit the stylesheet on main.", None);
    let conflicted = git(&dir, &["merge", "--no-ff", "feature"]);
    assert!(!conflicted.status.success(), "{}", output_text(&conflicted));
    fs::write(dir.join("web.css"), "keep\nbody { color: #abcdef; }\n").unwrap();
    assert!(git(&dir, &["add", "web.css"]).status.success());
    commit_staged(&dir, "Merge the stylesheet and pick a new colour.", None);
    let merge = sha(&dir, "HEAD");
    let output = stripped(&dir, &["--root", root, "diff", &base, "HEAD"], &[]);
    let text = output_text(&output);
    assert!(!output.status.success(), "{text}");
    let feature_section = commit_section(&text, &feature);
    assert!(!feature_section.contains("fail\tdesign"), "{text}");
    let merge_section = commit_section(&text, &merge);
    assert!(merge_section.contains("fail\tdesign"), "{text}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_squash_merge_must_carry_its_own_exception_trailer() {
    let dir = scratch();
    init_repo(&dir);
    let root = dir.to_str().unwrap();
    let tape = dir.join("engine/tests/golden/procedure_tapes.json");
    fs::create_dir_all(tape.parent().unwrap()).unwrap();
    fs::write(&tape, "{}\n").unwrap();
    assert!(git(&dir, &["add", "engine"]).status.success());
    commit_staged(&dir, "Record the golden tape before the squash.", None);
    let base = sha(&dir, "HEAD");
    assert!(git(&dir, &["checkout", "-b", "feature"]).status.success());
    fs::write(&tape, "{\"added\": true}\n").unwrap();
    assert!(
        git(&dir, &["add", "engine/tests/golden/procedure_tapes.json"])
            .status
            .success()
    );
    commit_staged(
        &dir,
        "Record one more refusal in the golden tape.",
        Some("Fixture-Update: the tape records one more refusal."),
    );
    assert!(git(&dir, &["checkout", "main"]).status.success());
    let squashed = git(&dir, &["merge", "--squash", "feature"]);
    assert!(squashed.status.success(), "{}", output_text(&squashed));
    commit_staged(&dir, "Squash the fixture update.", None);
    let dropped = stripped(&dir, &["--root", root, "diff", &base, "HEAD"], &[]);
    let dropped_text = output_text(&dropped);
    assert!(!dropped.status.success(), "{dropped_text}");
    assert!(
        dropped_text
            .lines()
            .any(|line| line.starts_with("fail\tprotected")),
        "{dropped_text}"
    );
    assert!(git(&dir, &["reset", "--hard", &base]).status.success());
    let again = git(&dir, &["merge", "--squash", "feature"]);
    assert!(again.status.success(), "{}", output_text(&again));
    commit_staged(
        &dir,
        "Squash the fixture update.",
        Some("Fixture-Update: the tape records one more refusal."),
    );
    let kept = stripped(&dir, &["--root", root, "diff", &base, "HEAD"], &[]);
    let kept_text = output_text(&kept);
    assert!(kept.status.success(), "{kept_text}");
    assert!(
        kept_text
            .lines()
            .any(|line| line.starts_with("warn\tprotected")),
        "{kept_text}"
    );
    let _ = fs::remove_dir_all(&dir);
}
