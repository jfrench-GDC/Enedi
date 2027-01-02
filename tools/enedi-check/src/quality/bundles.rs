//! Project checks an agent can run by name.
//!
//! `verify` is the everyday bundle. `verify-release` runs every stage that one computer
//! can: the milestone gate, the browsers, and Studio's pictures. Its packages are built
//! and played by the Studio workflow, on a Mac and on Windows.
//! `review` lists the register and exits non-zero while any requirement is still open.
//! Results are written as JSON under `build/quality/`.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::Command;

use serde::Serialize;

use super::register::{self, Source};
use super::{nine_cases, older_books, structure, studio_pictures};
use crate::process::without_cargo_env;

const EVERYDAY: &[&str] = &[
    "quality-tests",
    "acceptance",
    "contrast",
    "architecture",
    "engine",
    "browser",
];

/// The browsers need the three builds first. The gate holds the tests of the core, of
/// Studio and of the tables people play, requirement 50's nine cases among them.
const RELEASE: &[&str] = &[
    "website-build",
    "host-build",
    "older-books",
    "studio-web-build",
    "quality-tests",
    "acceptance",
    "contrast",
    "architecture",
    "gate",
    "browser",
    "live-tables",
    "accessibility",
    "studio-pictures",
    "visual",
    "reference",
];

fn plan(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "verify" => Some(EVERYDAY),
        "verify-release" => Some(RELEASE),
        "verify-acceptance" => Some(&["quality-tests", "acceptance", "contrast"]),
        "verify-engine" => Some(&["engine"]),
        "verify-browser" => Some(&["browser"]),
        "verify-studio" => Some(&["studio"]),
        "verify-accessibility" => Some(&["accessibility"]),
        "verify-architecture" => Some(&["architecture"]),
        "verify-older" => Some(&["host-build", "older-books"]),
        "verify-regression" => Some(&["nine-cases"]),
        "capture-studio" => Some(&["studio-pictures"]),
        "verify-visual" => Some(&["studio-pictures", "visual"]),
        "approve-studio" => Some(&["approval"]),
        "compare-reference" => Some(&["studio-pictures", "reference"]),
        _ => None,
    }
}

/// A stage is a process, or a check in this program that says what it found.
enum Stage {
    Process(Command),
    Inside(fn(&Path) -> Result<String, String>),
}

fn architecture(root: &Path) -> Result<String, String> {
    let faults = structure::faults(root)?;
    if faults.is_empty() {
        Ok(String::new())
    } else {
        Err(faults.join("\n"))
    }
}

fn browsers(tests: &[&str]) -> Vec<OsString> {
    let mut words = vec![
        "cargo",
        "test",
        "--locked",
        "--manifest-path",
        "e2e/Cargo.toml",
    ];
    for name in tests {
        words.extend(["--test", name]);
    }
    words.into_iter().map(OsString::from).collect()
}

fn stage(root: &Path, name: &str) -> Result<Stage, String> {
    let words = |words: &[&str]| words.iter().map(OsString::from).collect::<Vec<_>>();
    // This program's own commands, as a process of their own.
    let own = |more: &[&str]| -> Result<Vec<OsString>, String> {
        let program = env::current_exe().map_err(|err| err.to_string())?;
        let mut all = vec![program.into_os_string(), "--root".into(), root.into()];
        all.extend(words(more));
        Ok(all)
    };
    let tests = |manifest| words(&["cargo", "test", "--locked", "--manifest-path", manifest]);
    let line = match name {
        "architecture" => return Ok(Stage::Inside(architecture)),
        "older-books" => return Ok(Stage::Inside(older_books::open)),
        "nine-cases" => return Ok(Stage::Inside(nine_cases::run)),
        "visual" => return Ok(Stage::Inside(studio_pictures::compare)),
        "approval" => return Ok(Stage::Inside(studio_pictures::approve)),
        "reference" => return Ok(Stage::Inside(studio_pictures::reference)),
        "acceptance" | "contrast" | "gate" => own(&[name])?,
        "studio" => own(&["gate", "--studio"])?,
        "quality-tests" => tests("tools/enedi-check/Cargo.toml"),
        "engine" => tests("core/Cargo.toml"),
        "website-build" => words(&["bash", "web/build.sh"]),
        "studio-web-build" => words(&["bash", "studio/web/build.sh"]),
        "host-build" => words(&[
            "cargo",
            "build",
            "--locked",
            "--manifest-path",
            "core/Cargo.toml",
            "--bin",
            "enedi_host",
        ]),
        // The live tables have a job of their own.
        "browser" => browsers(&["site", "axe", "banner", "drift"]),
        "live-tables" => browsers(&["tables", "studio_pages"]),
        "accessibility" => browsers(&["axe", "desks_axe"]),
        "studio-pictures" => {
            let mut command = studio_pictures::capture(root)?;
            command.current_dir(root);
            without_cargo_env(&mut command);
            return Ok(Stage::Process(command));
        }
        other => return Err(format!("no stage named {other}")),
    };
    let mut command = Command::new(&line[0]);
    command.args(&line[1..]).current_dir(root);
    without_cargo_env(&mut command);
    Ok(Stage::Process(command))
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
    let done = match stage(root, name) {
        Ok(Stage::Process(command)) => match spawn(name, command) {
            Ok(0) => Ok(String::new()),
            Ok(code) => Err(format!("exit {code}")),
            Err(err) => Err(err.to_string()),
        },
        Ok(Stage::Inside(check)) => check(root),
        Err(err) => Err(err),
    };
    match done {
        Ok(detail) => outcome(name, "passed", detail),
        Err(detail) => outcome(name, "failed", detail),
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
    let mut code = 0;
    let results: Vec<Outcome> = if let Some(steps) = plan(name) {
        steps
            .iter()
            .map(|step| run_step(root, step, &mut *spawn))
            .collect()
    } else if name == "review" {
        vec![review(root, false)]
    } else {
        code = 2;
        vec![outcome(name, "failed", format!("unknown command {name}"))]
    };
    let ok = results.iter().all(|item| item.status == "passed");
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
    fn verify_runs_the_engine_the_browsers_and_the_architecture() {
        let (code, record, steps) = ran("verify", &|_| 0);
        assert_eq!(code, 0, "{record}");
        assert_eq!(record["ok"], true);
        assert_eq!(steps.len(), 5);
        assert!(steps[3].ends_with("cargo test --locked --manifest-path core/Cargo.toml"));
        assert!(
            steps[4].ends_with("e2e/Cargo.toml --test site --test axe --test banner --test drift")
        );
        assert_eq!(status(&record, "engine"), "passed");
        assert_eq!(status(&record, "architecture"), "passed");
    }

    /// The pictures are drawn by Studio, which does not run here, so the two stages that
    /// read them have none and must fail the release.
    #[test]
    fn verify_release_runs_every_stage_and_fails_without_pictures() {
        let dir = TempDir::new("release").unwrap();
        let mut steps = Vec::new();
        let code = execute(dir.path(), "verify-release", dir.path(), &mut |step, _| {
            steps.push(step.to_string());
            Ok(0)
        });
        assert_eq!(code, Ok(1));
        let text = fs::read_to_string(dir.path().join("verify-release.json")).unwrap();
        let record: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(record["ok"], false);
        assert_eq!(record["results"].as_array().unwrap().len(), RELEASE.len());
        for stage in ["gate", "browser", "live-tables", "accessibility"] {
            assert_eq!(status(&record, stage), "passed", "{stage}");
            assert!(steps.iter().any(|step| step == stage), "{stage}");
        }
        assert_eq!(status(&record, "visual"), "failed");
        assert_eq!(status(&record, "reference"), "failed");
    }

    #[test]
    fn a_failing_step_fails_verify() {
        for failing in EVERYDAY.iter().filter(|step| **step != "architecture") {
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
    fn every_planned_stage_exists() {
        let root = repo();
        let named = [
            "verify-studio",
            "verify-accessibility",
            "verify-architecture",
            "verify-older",
            "verify-regression",
        ];
        let all = named.iter().flat_map(|name| plan(name).unwrap());
        for name in all.chain(EVERYDAY).chain(RELEASE) {
            if *name != "studio-pictures" {
                assert!(stage(&root, name).is_ok(), "{name}");
            }
        }
        for script in [
            "web/build.sh",
            "studio/web/build.sh",
            "e2e/tests/desks_axe.rs",
        ] {
            assert!(root.join(script).is_file(), "{script}");
        }
        assert!(stage(&root, "no-such-stage").is_err());
    }

    #[test]
    fn an_unknown_command_fails() {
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
