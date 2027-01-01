//! Run one piece of acceptance evidence and judge the result.
//!
//! A file that exists is not evidence. The runner has to collect the named test
//! and pass it. A skip, an empty file, a missing id, or a failure rejects the
//! category. The supported identities are these:
//!
//! - `cargo:crate/tests/file.rs::test_name`, one exact test.
//! - `cargo:crate/tests/target/file.rs::test_name`, the same in a target of several
//!   files. The file is a module of `crate/tests/target/main.rs`.
//! - `cargo:crate/tests/target/file.rs::start*`, every test of that file whose name
//!   starts so. There has to be one at least.
//!
//! Two categories that collect the same test are not independent.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Component, Path};
use std::process::{Command, Output};
use std::sync::LazyLock;

use regex::Regex;

/// `Err` says why the evidence does not count.
pub type Verdict = Result<(), String>;

/// The file, and the test inside the file when the spec names one.
pub struct Spec<'a> {
    pub file: &'a str,
    pub test: Option<&'a str>,
}

/// `None` when nothing here can run what the spec names.
pub fn split(spec: &str) -> Option<Spec<'_>> {
    let body = spec.strip_prefix("cargo:")?;
    let (file, test) = match body.split_once("::") {
        Some((file, test)) => (file, Some(test).filter(|name| !name.is_empty())),
        None => (body, None),
    };
    Some(Spec { file, test })
}

pub fn looks_like_test(file: &str) -> bool {
    let folded = file.replace('\\', "/");
    let name = folded.rsplit('/').next().unwrap_or("").to_lowercase();
    name.ends_with(".rs") && (name.contains("test") || format!("/{folded}").contains("/tests/"))
}

/// The names in a path, without `.`.
pub fn parts(file: &str) -> Vec<String> {
    Path::new(file)
        .components()
        .filter(|part| *part != Component::CurDir)
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect()
}

/// The test target that a file belongs to, and the module it is there.
fn target_and_module(parts: &[String]) -> Option<(&str, Option<&str>)> {
    match parts {
        [_, tests, file] if tests == "tests" => Some((file.strip_suffix(".rs")?, None)),
        [_, tests, folder, file] if tests == "tests" => {
            let module = file.strip_suffix(".rs")?;
            Some((folder, Some(module).filter(|name| *name != "main")))
        }
        _ => None,
    }
}

/// The one test target that a spec names, and which of its tests.
struct Wanted {
    folder: String,
    target: String,
    /// The test's whole name, or how the names start when `many` is set.
    test: String,
    many: bool,
}

fn wanted(spec: &str) -> Option<Wanted> {
    let Spec { file, test } = split(spec)?;
    let parts = parts(file);
    let (target, module) = target_and_module(&parts)?;
    let (test, many) = match test?.strip_suffix('*') {
        Some(start) => (start, true),
        None => (test?, false),
    };
    Some(Wanted {
        folder: parts[0].clone(),
        target: target.to_string(),
        test: module.map_or_else(|| test.to_string(), |module| format!("{module}::{test}")),
        many,
    })
}

impl Wanted {
    fn command(&self, root: &Path, names: &[String], more: &[&str]) -> Vec<OsString> {
        let words = |items: &[&str]| items.iter().map(OsString::from).collect::<Vec<_>>();
        let mut command = words(&["cargo", "test", "--locked", "--manifest-path"]);
        command.push(root.join(&self.folder).join("Cargo.toml").into_os_string());
        command.extend(words(&["--test", &self.target, "--"]));
        command.extend(words(more));
        command.extend(names.iter().map(OsString::from));
        command
    }

    fn exactly(&self, root: &Path, names: &[String]) -> Vec<OsString> {
        self.command(root, names, &["--exact"])
    }

    /// The tests by their whole names. One exact name is not looked up: whether there
    /// is such a test shows when it runs.
    fn names(&self, root: &Path) -> Result<Vec<String>, String> {
        if !self.many {
            return Ok(vec![self.test.clone()]);
        }
        let listed = output(root, &self.command(root, &[], &["--list"]))?;
        let said = String::from_utf8_lossy(&listed.stdout).into_owned();
        if !listed.status.success() {
            eprintln!("{said}\n{}", String::from_utf8_lossy(&listed.stderr));
            return Err("failed".to_string());
        }
        let names = said.lines().filter_map(|line| line.strip_suffix(": test"));
        let names: Vec<String> = names
            .filter(|name| name.starts_with(&self.test))
            .map(str::to_string)
            .collect();
        if names.is_empty() {
            return Err("was not collected".to_string());
        }
        Ok(names)
    }
}

fn output(root: &Path, argv: &[OsString]) -> Result<Output, String> {
    let mut command = Command::new(&argv[0]);
    command.args(&argv[1..]).current_dir(root);
    crate::process::without_cargo_env(&mut command);
    command.output().map_err(|_| "failed".to_string())
}

/// Tests this spec would run, as stable ids: the test target and the exact name.
pub fn collect_identities(root: &Path, spec: &str) -> BTreeSet<String> {
    let Some(wanted) = wanted(spec) else {
        return BTreeSet::new();
    };
    let names = wanted.names(root).unwrap_or_default().into_iter();
    names
        .map(|name| format!("{}::{}::{name}", wanted.folder, wanted.target))
        .collect()
}

pub fn identities_overlap(left: &BTreeSet<String>, right: &BTreeSet<String>) -> bool {
    !left.is_disjoint(right)
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a fixed pattern")
}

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

/// Whether each expected test passed, and nothing else ran.
fn judge(code: i32, output: &str, expected: &[String]) -> Verdict {
    let mut seen: Vec<(&str, &str)> = Vec::new();
    for found in CARGO_CASE.captures_iter(output) {
        let part = |at: usize| found.get(at).map_or("", |part| part.as_str());
        seen.push((part(1), part(2)));
    }
    let others = seen
        .iter()
        .any(|(name, _)| !expected.iter().any(|one| one == name));
    let said = |status: &str| {
        let named =
            |(name, told): &(&str, &str)| *told == status && expected.iter().any(|one| one == name);
        seen.iter().filter(|row| named(row)).count()
    };
    let passed = said("ok");
    if said("FAILED") > 0 {
        no("failed")
    } else if others && passed > 0 {
        no("matched a different test")
    } else if said("ignored") > 0 {
        no("skipped")
    } else if others {
        no("was not collected")
    } else {
        cargo_summary(code, output)?;
        if passed < expected.len() {
            return no("was not collected");
        }
        Ok(())
    }
}

pub fn run(root: &Path, spec: &str) -> Verdict {
    let Some(wanted) = wanted(spec) else {
        return no("was not collected");
    };
    let names = wanted.names(root)?;
    let output = output(root, &wanted.exactly(root, &names))?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let verdict = judge(output.status.code().unwrap_or(1), &text, &names);
    if verdict.is_err() {
        // The register's own line stays short. This says what the test printed.
        let from = text.char_indices().rev().nth(3999).map_or(0, |(at, _)| at);
        eprintln!("{spec}\n{}", &text[from..]);
    }
    verdict
}

/// A small crate with one file of tests, which cargo can run without the network.
#[cfg(test)]
pub fn fixture_crate(folder: &Path) {
    std::fs::create_dir_all(folder.join("tests")).unwrap();
    std::fs::write(
        folder.join("Cargo.toml"),
        "[package]\nname = 'fixture'\nversion = '0.0.0'\nedition = '2021'\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(
        folder.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"fixture\"\nversion = \"0.0.0\"\n",
    )
    .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempdir::TempDir;
    use std::fs;

    fn detail(verdict: Verdict) -> String {
        verdict.err().unwrap_or_default()
    }

    fn plain(root: &Path, spec: &str) -> Option<Vec<String>> {
        let wanted = wanted(spec)?;
        let words = wanted
            .exactly(root, std::slice::from_ref(&wanted.test))
            .into_iter();
        Some(words.map(|part| part.into_string().unwrap()).collect())
    }

    #[test]
    fn cargo_must_pass_a_collected_test() {
        let line = |passed, ignored, filtered| {
            format!(
                "test result: ok. {passed} passed; 0 failed; {ignored} ignored; 0 measured; \
                 {filtered} filtered out; finished in 0.01s"
            )
        };
        let judged = |code, output: &str| detail(cargo_summary(code, output));
        assert_eq!(judged(0, &line(1, 0, 0)), "");
        assert_eq!(judged(0, &line(0, 0, 4)), "was not collected");
        assert_eq!(judged(0, &line(0, 1, 0)), "skipped");
        assert_eq!(judged(101, "could not compile"), "failed");
        assert_eq!(judged(0, ""), "collected no tests");
    }

    #[test]
    fn cargo_commands_name_the_exact_test() {
        let root = Path::new("/tmp/enedi");
        let cargo = plain(root, "cargo:core/tests/saves.rs::saves").unwrap();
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
                "--",
                "--exact",
                "saves"
            ]
        );
        assert!(plain(root, "cargo:core/tests/saves.rs").is_none());
        assert!(plain(root, "cargo:core/src/lib.rs::saves").is_none());
        // A target of several files is named by its folder, and each file by its module.
        let browser = plain(root, "cargo:e2e/tests/tables/main.rs::chromium::joins").unwrap();
        assert_eq!(
            browser[5..],
            ["--test", "tables", "--", "--exact", "chromium::joins"]
        );
        let play = plain(root, "cargo:core/tests/play/dice.rs::rolls").unwrap();
        assert_eq!(
            play[5..],
            ["--test", "play", "--", "--exact", "dice::rolls"]
        );
        // The older tests ran in Playwright and pytest, and nothing can run them so now.
        assert!(split("playwright:e2e/tables/ids.spec.ts::joins").is_none());
        assert!(split("engine/tests/test_live_dice.py").is_none());
    }

    #[test]
    fn a_file_of_a_larger_target_is_run_whole_or_in_part() {
        let dir = TempDir::new("evidence").unwrap();
        let root = dir.path();
        fixture_crate(&root.join("fixture"));
        let play = root.join("fixture/tests/play");
        fs::create_dir(&play).unwrap();
        fs::write(play.join("main.rs"), "mod dice;\nmod cards;\n").unwrap();
        fs::write(
            play.join("dice.rs"),
            "#[test]\nfn one_a() {}\n#[test]\nfn one_b() {}\n#[test]\nfn two_a() {}\n\
             #[test]\nfn two_b() { panic!() }\n#[test]\nfn three_a() {}\n\
             #[test]\n#[ignore]\nfn three_b() {}\n",
        )
        .unwrap();
        fs::write(play.join("cards.rs"), "#[test]\nfn one_a() { panic!() }\n").unwrap();
        let spec = |test: &str| format!("cargo:fixture/tests/play/dice.rs::{test}");
        let result = |test: &str| detail(run(root, &spec(test)));
        assert_eq!(
            result("one_*"),
            "",
            "the other file's failure is not this one's"
        );
        assert_eq!(result("two_*"), "failed");
        assert_eq!(result("three_*"), "skipped");
        assert_eq!(result("four_*"), "was not collected");
        assert_eq!(result("one_a"), "");
        assert_eq!(result("one_"), "was not collected");
        let ids = |test: &str| collect_identities(root, &spec(test));
        assert_eq!(ids("one_*").len(), 2);
        assert!(identities_overlap(&ids("one_*"), &ids("one_b")));
        assert!(!identities_overlap(&ids("one_*"), &ids("two_*")));
    }

    #[test]
    fn cargo_rejects_an_ignored_or_missing_test_when_a_similar_name_passes() {
        let dir = TempDir::new("evidence").unwrap();
        let root = dir.path();
        fixture_crate(&root.join("fixture"));
        let tests = root.join("fixture/tests");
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
            detail(judge(0, &output, &["saves".to_string()]))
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
