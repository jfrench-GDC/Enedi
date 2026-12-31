//! Run one piece of acceptance evidence and judge the result.
//!
//! A file that exists is not evidence. The runner has to collect the named test
//! and pass it. A skip, an empty file, a missing id, or a failure rejects the
//! category. Pytest paths and `cargo:crate/tests/file.rs::test_name` are the
//! supported identities. The browser tests are Rust tests of the crate `e2e`.
//!
//! Two categories that collect the same test are not independent. A Rust identity
//! is one integration-test target and one exact test name.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

use regex::Regex;

use super::python;

/// `Err` says why the evidence does not count.
pub type Verdict = Result<(), String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pytest,
    Cargo,
}

/// The runner, the file, and the test inside the file when the spec names one.
pub struct Spec<'a> {
    pub kind: Kind,
    pub file: &'a str,
    pub test: Option<&'a str>,
}

pub fn split(spec: &str) -> Spec<'_> {
    let (kind, body) = if let Some(rest) = spec.strip_prefix("cargo:") {
        (Kind::Cargo, rest)
    } else {
        (Kind::Pytest, spec)
    };
    let (file, test) = match body.split_once("::") {
        Some((file, test)) => (file, Some(test).filter(|name| !name.is_empty())),
        None => (body, None),
    };
    Spec { kind, file, test }
}

pub fn looks_like_test(kind: Kind, file: &str) -> bool {
    let folded = file.replace('\\', "/");
    let name = folded.rsplit('/').next().unwrap_or("").to_lowercase();
    match kind {
        Kind::Pytest => name.ends_with(".py") && name.contains("test"),
        Kind::Cargo => {
            name.ends_with(".rs")
                && (name.contains("test") || format!("/{folded}").contains("/tests/"))
        }
    }
}

/// The names in a path, without `.`.
pub fn parts(file: &str) -> Vec<String> {
    Path::new(file)
        .components()
        .filter(|part| *part != Component::CurDir)
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect()
}

fn integration_target(parts: &[String]) -> Option<&str> {
    match parts {
        [_, tests, file] if tests == "tests" => file.strip_suffix(".rs"),
        [_, tests, folder, file] if tests == "tests" && file == "main.rs" => Some(folder),
        _ => None,
    }
}

fn words(items: &[&str]) -> Vec<OsString> {
    items.iter().map(OsString::from).collect()
}

/// The command and the folder it starts in. `None` when the spec names no one test target.
pub fn command_for(root: &Path, spec: &str) -> Option<(Vec<OsString>, PathBuf)> {
    let Spec { kind, file, test } = split(spec);
    match kind {
        Kind::Pytest => {
            let rootdir = format!("--rootdir={}", root.display());
            let command = words(&[
                &python(),
                "-m",
                "pytest",
                "-q",
                "--tb=line",
                "-p",
                "no:cacheprovider",
                &rootdir,
                spec,
            ]);
            Some((command, root.to_path_buf()))
        }
        Kind::Cargo => {
            let parts = parts(file);
            let (target, name) = (integration_target(&parts)?, test?);
            let manifest = root.join(&parts[0]).join("Cargo.toml");
            let mut command = words(&["cargo", "test", "--locked", "--manifest-path"]);
            command.push(manifest.into_os_string());
            command.extend(words(&["--test", target, name, "--", "--exact"]));
            Some((command, root.to_path_buf()))
        }
    }
}

/// Tests this spec would run, as stable ids.
///
/// Pytest ids come from collection. Rust ids are the integration target and
/// the exact test name.
pub fn collect_identities(root: &Path, spec: &str) -> BTreeSet<String> {
    let Spec { kind, file, test } = split(spec);
    let parts = parts(file);
    match kind {
        Kind::Pytest => collect_pytest(root, spec),
        Kind::Cargo => match (integration_target(&parts), test) {
            (Some(target), Some(name)) => {
                BTreeSet::from([format!("{}::{target}::{name}", parts[0])])
            }
            _ => BTreeSet::new(),
        },
    }
}

pub fn identities_overlap(left: &BTreeSet<String>, right: &BTreeSet<String>) -> bool {
    !left.is_disjoint(right)
}

fn collect_pytest(root: &Path, spec: &str) -> BTreeSet<String> {
    let mut command = Command::new(python());
    command.args([
        "-m",
        "pytest",
        "--collect-only",
        "-q",
        "--tb=no",
        "-p",
        "no:cacheprovider",
    ]);
    command
        .arg(format!("--rootdir={}", root.display()))
        .arg(spec)
        .current_dir(root);
    pytest_environment(&mut command, root);
    let Ok(output) = command.output() else {
        return BTreeSet::new();
    };
    let whole = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let prefix = format!("{}/", whole.display().to_string().replace('\\', "/"));
    let file = split(spec).file;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let node = line.trim().replace('\\', "/");
            let node = node.strip_prefix(&prefix).unwrap_or(&node);
            if node.contains(" collected") {
                None
            } else if node.starts_with("::") {
                Some(format!("{file}{node}"))
            } else if node.contains(".py::") {
                Some(node.to_string())
            } else {
                None
            }
        })
        .collect()
}

fn pytest_environment(command: &mut Command, root: &Path) {
    let mut paths = vec![root.join("engine")];
    if let Some(more) = std::env::var_os("PYTHONPATH") {
        paths.extend(std::env::split_paths(&more));
    }
    command.env("PYTEST_ADDOPTS", "");
    if let Ok(joined) = std::env::join_paths(paths) {
        command.env("PYTHONPATH", joined);
    }
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a fixed pattern")
}

static COUNT: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(\d+) (passed|failed|skipped|errors?|xfailed|xpassed)"));
static TIME: LazyLock<Regex> =
    LazyLock::new(|| pattern(r" in \d+(?:\.\d+)?(?:ms|s|m|h)|\(\d+(?:\.\d+)?(?:ms|s|m|h)\)"));
static ONLY_COUNTS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"^(?:\d+ (?:passed|failed|skipped|errors?|xfailed|xpassed)(?:, )?)+$")
});
static CARGO: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored; \d+ measured; (\d+) filtered out",
    )
});
static CARGO_CASE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?m)^test (.+?) \.\.\. (ok|FAILED|ignored)\b"));

fn no(detail: &str) -> Verdict {
    Err(detail.to_string())
}

pub fn judge(kind: Kind, code: i32, output: &str, expected: Option<&str>) -> Verdict {
    match (kind, expected) {
        (Kind::Cargo, Some(name)) => judge_cargo(code, output, name),
        (Kind::Cargo, None) => cargo_summary(code, output),
        _ => judge_counted(code, output),
    }
}

fn judge_counted(code: i32, output: &str) -> Verdict {
    if code == 4 {
        return no("was not collected");
    }
    if code == 5 || output.contains("no tests ran") || output.contains("No tests found") {
        return no("collected no tests");
    }
    let (mut passed, mut failed, mut skipped) = (0u64, 0u64, 0u64);
    for line in output.lines().map(str::trim) {
        if !TIME.is_match(line) && !ONLY_COUNTS.is_match(line) {
            continue;
        }
        for found in COUNT.captures_iter(line) {
            let number: u64 = found[1].parse().unwrap_or(u64::from(u32::MAX));
            match &found[2] {
                "passed" | "xpassed" => passed += number,
                "skipped" => skipped += number,
                _ => failed += number,
            }
        }
    }
    if failed > 0 {
        no("failed")
    } else if skipped > 0 {
        no("skipped")
    } else if code != 0 {
        no("failed")
    } else if passed == 0 {
        no("collected no tests")
    } else {
        Ok(())
    }
}

fn cargo_summary(code: i32, output: &str) -> Verdict {
    let (mut passed, mut failed, mut ignored, mut filtered) = (0u64, 0u64, 0u64, 0u64);
    let (mut seen, mut ok) = (false, code == 0);
    for found in CARGO.captures_iter(output) {
        let number = |at: usize| found[at].parse::<u64>().unwrap_or(u64::from(u32::MAX));
        seen = true;
        ok &= found[1].eq_ignore_ascii_case("ok");
        passed += number(2);
        failed += number(3);
        ignored += number(4);
        filtered += number(5);
    }
    if !seen {
        no(if code == 0 {
            "collected no tests"
        } else {
            "failed"
        })
    } else if failed > 0 || !ok {
        no("failed")
    } else if passed > 0 {
        Ok(())
    } else if ignored > 0 {
        no("skipped")
    } else if filtered > 0 {
        no("was not collected")
    } else {
        no("collected no tests")
    }
}

fn judge_cargo(code: i32, output: &str, expected: &str) -> Verdict {
    let mut named = Vec::new();
    let mut others = false;
    for found in CARGO_CASE.captures_iter(output) {
        let status = found.get(2).map_or("", |status| status.as_str());
        if &found[1] == expected {
            named.push(status);
        } else {
            others = true;
        }
    }
    if named.contains(&"FAILED") {
        no("failed")
    } else if others && named.contains(&"ok") {
        no("matched a different test")
    } else if named.contains(&"ignored") && (others || !named.contains(&"ok")) {
        no("skipped")
    } else if others {
        no("was not collected")
    } else {
        cargo_summary(code, output)
    }
}

pub fn run(root: &Path, spec: &str) -> Verdict {
    let Some((argv, folder)) = command_for(root, spec) else {
        return no("was not collected");
    };
    let Spec { kind, test, .. } = split(spec);
    let mut command = Command::new(&argv[0]);
    command.args(&argv[1..]).current_dir(folder);
    if kind == Kind::Pytest {
        pytest_environment(&mut command, root);
    }
    let Ok(output) = command.output() else {
        return no("failed");
    };
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let expected = test.filter(|_| kind != Kind::Pytest);
    let verdict = judge(kind, output.status.code().unwrap_or(1), &text, expected);
    if verdict.is_err() {
        // The register's own line stays short. This says what the test printed.
        let from = text.char_indices().rev().nth(3999).map_or(0, |(at, _)| at);
        eprintln!("{spec}\n{}", &text[from..]);
    }
    verdict
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempdir::TempDir;
    use std::fs;

    fn detail(verdict: Verdict) -> String {
        verdict.err().unwrap_or_default()
    }

    fn plain(root: &Path, spec: &str) -> Option<(Vec<String>, PathBuf)> {
        command_for(root, spec).map(|(argv, folder)| {
            let argv = argv
                .into_iter()
                .map(|part| part.into_string().unwrap())
                .collect();
            (argv, folder)
        })
    }

    #[test]
    fn pytest_summaries_match_a_real_run() {
        let judged = |code, output| detail(judge(Kind::Pytest, code, output, None));
        assert_eq!(judged(0, ". [100%]\n1 passed in 0.00s"), "");
        assert_eq!(judged(0, "s [100%]\n1 skipped in 0.00s"), "skipped");
        assert_eq!(judged(1, "F [100%]\n1 failed in 0.00s"), "failed");
        assert_eq!(judged(0, "1 passed, 1 xfailed in 0.00s"), "failed");
        assert_eq!(judged(1, "1 passed, 1 error in 0.00s"), "failed");
        assert_eq!(judged(5, "\nno tests ran in 0.00s\n"), "collected no tests");
        assert_eq!(
            judged(
                4,
                "ERROR: not found: test_node.py::test_absent\n\nno tests ran in 0.00s\n"
            ),
            "was not collected"
        );
    }

    #[test]
    fn cargo_must_pass_a_collected_test() {
        let line = |passed, ignored, filtered| {
            format!(
                "test result: ok. {passed} passed; 0 failed; {ignored} ignored; 0 measured; \
                 {filtered} filtered out; finished in 0.01s"
            )
        };
        let judged = |code, output: &str| detail(judge(Kind::Cargo, code, output, None));
        assert_eq!(judged(0, &line(1, 0, 0)), "");
        assert_eq!(judged(0, &line(0, 0, 4)), "was not collected");
        assert_eq!(judged(0, &line(0, 1, 0)), "skipped");
        assert_eq!(judged(101, "could not compile"), "failed");
        assert_eq!(judged(0, ""), "collected no tests");
    }

    #[test]
    fn cargo_commands_name_the_exact_test() {
        let root = Path::new("/tmp/enedi");
        let (cargo, folder) = plain(root, "cargo:core/tests/saves.rs::saves").unwrap();
        assert_eq!(folder, root);
        let manifest = root.join("core").join("Cargo.toml").display().to_string();
        assert_eq!(
            cargo,
            [
                "cargo",
                "test",
                "--locked",
                "--manifest-path",
                &manifest,
                "--test",
                "saves",
                "saves",
                "--",
                "--exact"
            ]
        );
        assert!(plain(root, "cargo:core/tests/saves.rs").is_none());
        assert!(plain(root, "cargo:core/src/lib.rs::saves").is_none());
        // A target of several files is named by its folder.
        let (browser, _) = plain(root, "cargo:e2e/tests/tables/main.rs::chromium::joins").unwrap();
        assert_eq!(browser[5..8], ["--test", "tables", "chromium::joins"]);
        // The browser tests once ran in Playwright, and nothing can run them so now.
        let gone = split("playwright:e2e/tables/ids.spec.ts::joins");
        assert!(!looks_like_test(gone.kind, gone.file));
    }

    #[test]
    fn cargo_rejects_an_ignored_or_missing_test_when_a_similar_name_passes() {
        let dir = TempDir::new("evidence").unwrap();
        let root = dir.path();
        let tests = root.join("fixture/tests");
        fs::create_dir_all(&tests).unwrap();
        fs::write(
            root.join("fixture/Cargo.toml"),
            "[package]\nname = 'fixture'\nversion = '0.0.0'\nedition = '2021'\n[workspace]\n",
        )
        .unwrap();
        fs::write(
            root.join("fixture/Cargo.lock"),
            "version = 4\n\n[[package]]\nname = \"fixture\"\nversion = \"0.0.0\"\n",
        )
        .unwrap();
        fs::write(
            tests.join("saves.rs"),
            "#[test]\n#[ignore]\nfn saves() {}\n\n#[test]\nfn saves_other() {}\n\
             #[test]\nfn breaks() { panic!() }\n",
        )
        .unwrap();
        let result =
            |name: &str| detail(run(root, &format!("cargo:fixture/tests/saves.rs::{name}")));
        assert_eq!(result("saves"), "skipped");
        assert_eq!(result("save"), "was not collected");
        assert_eq!(result("breaks"), "failed");
        assert_eq!(result("saves_other"), "");
        assert_eq!(
            detail(run(root, "cargo:fixture/tests/absent.rs::saves")),
            "failed"
        );
    }

    #[test]
    fn a_rust_pass_counts_only_when_that_exact_test_passed() {
        let judged = |cases: &str| {
            let output = format!(
                "running tests\n{cases}\ntest result: ok. 1 passed; 0 failed; 0 ignored; \
                 0 measured; 0 filtered out; finished in 0.00s\n"
            );
            detail(judge(Kind::Cargo, 0, &output, Some("saves")))
        };
        assert_eq!(judged("test saves ... ok\n"), "");
        assert_eq!(judged("test saves_other ... ok\n"), "was not collected");
        assert_eq!(
            judged("test saves ... ok\ntest saves_other ... ok\n"),
            "matched a different test"
        );
        assert_eq!(
            judged("test saves ... ignored\ntest saves_other ... ok\n"),
            "skipped"
        );
        assert_eq!(
            judged("test saves ... FAILED\ntest saves_other ... ok\n"),
            "failed"
        );
    }
}
