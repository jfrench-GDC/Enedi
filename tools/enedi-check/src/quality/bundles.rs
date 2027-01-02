//! Project checks an agent can run by name.
//!
//! `verify` runs the gates that exist and records the ones that do not.
//! `verify-release` requires every stage, so an unbuilt gate fails it.
//! `review` lists the register and exits non-zero while any requirement is
//! still open. A command whose tooling is not built fails instead of reporting
//! success. Results are written as JSON under `build/quality/`.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::Command;

use serde::Serialize;

use super::register::{self, Source};
use crate::process::without_cargo_env;

const UNBUILT: [(&str, &str); 6] = [
    (
        "verify-studio",
        "The Studio inspection CLI is not extracted from studio/src/main.rs.",
    ),
    (
        "verify-visual",
        "There are no approved Studio screenshot baselines to compare.",
    ),
    (
        "verify-accessibility",
        "Axe runs on a fixture. The player and GM surfaces are not scanned.",
    ),
    (
        "verify-architecture",
        "There is no automated architecture gate yet.",
    ),
    (
        "capture-studio",
        "Native screenshot capture is still the ignored shoot_* tests.",
    ),
    (
        "compare-reference",
        "Application baselines are separate from the v1.3 captures and are not stored yet.",
    ),
];

const EVERY_STEP: &[&str] = &[
    "quality-tests",
    "acceptance",
    "contrast",
    "engine",
    "browser",
];

fn plan(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "verify" | "verify-release" => Some(EVERY_STEP),
        "verify-acceptance" => Some(&EVERY_STEP[..3]),
        "verify-engine" => Some(&["engine"]),
        "verify-browser" => Some(&["browser"]),
        _ => None,
    }
}

fn step(root: &Path, name: &str) -> Result<Command, String> {
    let words: Vec<OsString> = match name {
        // The checker's own later stages, as a process of their own.
        "acceptance" | "contrast" => vec![
            env::current_exe()
                .map_err(|err| err.to_string())?
                .into_os_string(),
            "--root".into(),
            root.into(),
            name.into(),
        ],
        // The live tables have a job of their own.
        "browser" => {
            let manifest = "e2e/Cargo.toml";
            let mut words = vec!["cargo", "test", "--locked", "--manifest-path", manifest];
            for tests in ["site", "axe", "banner", "drift"] {
                words.extend(["--test", tests]);
            }
            words.into_iter().map(OsString::from).collect()
        }
        crate_tests => {
            let manifest = match crate_tests {
                "quality-tests" => "tools/enedi-check/Cargo.toml",
                _ => "core/Cargo.toml",
            };
            ["cargo", "test", "--locked", "--manifest-path", manifest]
                .map(OsString::from)
                .to_vec()
        }
    };
    let mut command = Command::new(&words[0]);
    command.args(&words[1..]);
    command.current_dir(root);
    without_cargo_env(&mut command);
    Ok(command)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Outcome {
    name: String,
    status: &'static str,
    detail: String,
}

fn outcome(name: &str, status: &'static str, detail: impl Into<String>) -> Outcome {
    Outcome {
        name: name.to_string(),
        status,
        detail: detail.into(),
    }
}

/// The exit code of one command.
type Spawn<'a> = &'a mut dyn FnMut(&str, Command) -> std::io::Result<i32>;

fn run_step(root: &Path, name: &str, spawn: Spawn) -> Outcome {
    let code =
        step(root, name).and_then(|command| spawn(name, command).map_err(|err| err.to_string()));
    match code {
        Ok(0) => outcome(name, "passed", ""),
        Ok(code) => outcome(name, "failed", format!("exit {code}")),
        Err(err) => outcome(name, "failed", err),
    }
}

fn review(root: &Path, record_only: bool) -> Outcome {
    let errors = register::check(root, &Source::Worktree, record_only);
    if !errors.is_empty() {
        return outcome("review", "failed", errors.join("\n"));
    }
    let register = match register::load(root, &Source::Worktree) {
        Ok(register) => register,
        Err(err) => return outcome("review", "failed", err),
    };
    let mut lines: Vec<String> = register
        .requirements
        .iter()
        .filter(|item| item.status != "complete")
        .map(|item| format!("{}\t{}\t{}", item.id, item.status, item.title))
        .collect();
    let status = if lines.is_empty() { "passed" } else { "failed" };
    lines.push(format!("{} requirements are not complete", lines.len()));
    outcome("review", status, lines.join("\n"))
}

fn print(item: &Outcome) {
    let Outcome {
        name,
        status,
        detail,
    } = item;
    if detail.contains('\n') {
        println!("{status}\t{name}\n{detail}");
    } else if detail.is_empty() {
        println!("{status}\t{name}");
    } else {
        println!("{status}\t{name}\t{detail}");
    }
}

#[derive(Serialize)]
struct Record<'a> {
    command: &'a str,
    ok: bool,
    results: &'a [Outcome],
}

fn execute(root: &Path, name: &str, folder: &Path, spawn: Spawn) -> Result<i32, String> {
    let unbuilt = |(name, detail): &(&str, &str)| outcome(name, "unbuilt", *detail);
    let mut code = 0;
    let results: Vec<Outcome> = if let Some(item) = UNBUILT.iter().find(|item| item.0 == name) {
        vec![unbuilt(item)]
    } else if let Some(steps) = plan(name) {
        let mut results: Vec<Outcome> = steps
            .iter()
            .map(|step| run_step(root, step, &mut *spawn))
            .collect();
        if steps == EVERY_STEP {
            results.extend(UNBUILT.iter().map(unbuilt));
        }
        results
    } else if name == "review" {
        vec![review(root, false)]
    } else {
        code = 2;
        vec![outcome(name, "failed", format!("unknown command {name}"))]
    };
    let allowed =
        |item: &Outcome| item.status == "passed" || name == "verify" && item.status == "unbuilt";
    let ok = results.iter().all(allowed) && results.iter().any(|item| item.status == "passed");
    let file = if code == 2 { "unknown" } else { name };
    let path = folder.join(format!("{file}.json"));
    let record = Record {
        command: name,
        ok,
        results: &results,
    };
    let text = serde_json::to_string_pretty(&record).map_err(|err| err.to_string())? + "\n";
    fs::create_dir_all(folder)
        .and_then(|()| fs::write(&path, text))
        .map_err(|err| format!("{}: {err}", path.display()))?;
    results.iter().for_each(print);
    println!("record\t{}", path.display());
    Ok(if code == 0 && !ok { 1 } else { code })
}

/// `quality [NAME]`, where no name is `verify`.
pub fn main(root: &Path, args: &[String]) -> Result<i32, String> {
    if args.len() > 1 {
        return Err("quality takes one command name".to_string());
    }
    let name = args.first().map_or("verify", String::as_str);
    execute(
        root,
        name,
        &root.join("build/quality"),
        &mut |_, mut command| Ok(command.status()?.code().unwrap_or(1)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quality::register::tests::repo;
    use crate::tempdir::TempDir;
    use serde_json::Value;

    /// The exit code, the record, and the steps that ran, where `codes` gives each step's own exit.
    fn ran(name: &str, codes: &dyn Fn(&str) -> i32) -> (i32, Value, Vec<String>) {
        let dir = TempDir::new("quality").unwrap();
        let mut steps = Vec::new();
        let code = execute(&repo(), name, dir.path(), &mut |step, command| {
            let words: Vec<_> = std::iter::once(command.get_program())
                .chain(command.get_args())
                .map(|word| word.to_string_lossy().into_owned())
                .collect();
            steps.push(format!("{step}: {}", words.join(" ")));
            Ok(codes(step))
        })
        .unwrap();
        let text = fs::read_to_string(dir.path().join(format!("{name}.json"))).unwrap();
        (code, serde_json::from_str(&text).unwrap(), steps)
    }

    fn status<'a>(record: &'a Value, name: &str) -> &'a str {
        let results = record["results"].as_array().unwrap();
        let found = results.iter().find(|item| item["name"] == name).unwrap();
        found["status"].as_str().unwrap()
    }

    #[test]
    fn verify_runs_engine_and_browser_and_records_unbuilt_commands() {
        let (code, record, steps) = ran("verify", &|_| 0);
        assert_eq!(code, 0);
        assert_eq!(record["ok"], true);
        assert_eq!(steps.len(), 5);
        assert!(steps[3].ends_with("cargo test --locked --manifest-path core/Cargo.toml"));
        assert!(
            steps[4].ends_with("e2e/Cargo.toml --test site --test axe --test banner --test drift")
        );
        assert_eq!(status(&record, "engine"), "passed");
        for (name, _) in UNBUILT {
            assert_eq!(status(&record, name), "unbuilt");
        }
    }

    #[test]
    fn verify_release_fails_while_a_stage_is_unbuilt() {
        let (code, record, _) = ran("verify-release", &|_| 0);
        assert_eq!(code, 1);
        assert_eq!(record["ok"], false);
        assert_eq!(status(&record, "engine"), "passed");
        assert_eq!(status(&record, "browser"), "passed");
        assert_eq!(status(&record, "verify-visual"), "unbuilt");
    }

    #[test]
    fn a_failing_step_fails_verify() {
        for failing in EVERY_STEP {
            let (code, record, steps) = ran("verify", &|step| i32::from(step == *failing));
            assert_eq!(code, 1);
            assert_eq!(record["ok"], false);
            assert_eq!(status(&record, failing), "failed");
            assert_eq!(steps.len(), 5);
        }
    }

    #[test]
    fn verify_acceptance_does_not_claim_the_engine_ran() {
        let (code, _, steps) = ran("verify-acceptance", &|_| 0);
        assert_eq!(code, 0);
        assert_eq!(steps.len(), 3);
        assert!(!steps.iter().any(|step| step.contains("core/Cargo.toml")));
    }

    #[test]
    fn unbuilt_and_unknown_commands_fail() {
        for (name, detail) in UNBUILT {
            let (code, record, steps) = ran(name, &|_| 0);
            assert_eq!(code, 1, "{name}");
            assert_eq!(record["ok"], false);
            assert_eq!(status(&record, name), "unbuilt");
            assert_eq!(record["results"][0]["detail"], detail);
            assert!(steps.is_empty());
        }
        let dir = TempDir::new("quality").unwrap();
        let code = execute(&repo(), "../x", dir.path(), &mut |_, _| Ok(0));
        assert_eq!(code, Ok(2));
        assert!(dir.path().join("unknown.json").is_file());
    }

    #[test]
    fn review_lists_open_requirements_without_forbidding_completion() {
        let found = review(&repo(), true);
        assert_eq!(found.status, "failed");
        assert!(found.detail.contains("54\topen\t"), "{}", found.detail);
        assert!(!found.detail.contains("01\t"), "{}", found.detail);
        assert!(!found.detail.contains("P1A-12\t"));
        assert!(found.detail.contains("requirements are not complete"));
    }
}
