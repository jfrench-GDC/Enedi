//! The Python rules are gone, and so is what only they needed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use regex::Regex;
use serde_json::json;

use crate::program::{host_command, Program, HOST};
use crate::table::*;
use crate::table_desk::pin_to;
use crate::trap::Trap;
use crate::written::{construct, document, one_room};

const CRATES: [&str; 7] = [
    "core",
    "studio",
    "web",
    "platform/services",
    "tools/enedi-check",
    "tools/enedi-assets",
    "e2e",
];
const CODE: [&str; 11] = [
    "rs", "py", "ts", "mjs", "js", "sh", "yml", "yaml", "toml", "html", "md",
];

/// Files that git holds or would add, by their name in the repository. A folder of
/// build output is not one.
fn tracked() -> Vec<String> {
    let listed = Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .current_dir(repository())
        .output()
        .expect("git");
    assert!(
        listed.status.success(),
        "{}",
        String::from_utf8_lossy(&listed.stderr)
    );
    let names = String::from_utf8(listed.stdout).expect("names");
    let names = names
        .split('\0')
        .filter(|name| repository().join(name).is_file());
    names.map(String::from).collect()
}

fn read(name: &str) -> String {
    let bytes = std::fs::read(repository().join(name)).expect("a tracked file");
    String::from_utf8_lossy(&bytes).into_owned()
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a pattern")
}

/// Rust that ships, without its tests.
fn shipped(text: &str) -> &str {
    text.split("\n#[cfg(test)]\nmod ").next().unwrap_or(text)
}

/// R3. Eligibility, price and result come from Rust, and there is nothing else to ask.
#[test]
fn requirement_r3_rust_alone_decides_and_no_other_rules_engine_is_here() {
    let roll = json!([{"op": "roll", "as": "throw", "count": {"lit": 1}, "sides": 6}]);
    let price = json!({"cost": [{"resource": "light", "amount": 1}], "player_action": true});
    let mark = merged(construct("mark", "Mark", roll, json!({})), price);
    let light =
        json!({"id": "light", "label": "Light", "initial": 1, "max": 1, "owner": "personal"});
    let book = document(
        json!([mark]),
        json!({"revision": "alone", "resources": [light]}),
    );

    let table = one_room(&book, "alone", json!(null), Dice::from([]));
    table.play("pc", "mark", &[]);
    assert_eq!(table.replay()["session"], table.campaign()["session"]);

    // The same game in the program that ships, with a trap where Python would be.
    let trap = Trap::in_folder(table.shelf.path());
    trap.springs();
    let settings = trap.settings();
    let settings: Vec<(&str, &str)> = settings
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let scenario = table.shelf.path().join("scenarios/alone.yaml");
    std::fs::write(&scenario, table.scene.to_string()).expect("the scenario");
    let save = table.shelf.path().join("alone.sqlite");
    let program = Program::start(&save, &scenario, &[], &settings);
    let seat = program.seat("pc");
    let mark =
        |state: &serde_json::Value| by_id(&state["authored"]["actions"], "mark")["blocked"].clone();
    assert_eq!(mark(&seat.state()), "");
    let (status, state) = seat.press("mark", "one", json!({}));
    assert_eq!(status, 200, "{state}");
    assert_eq!(
        by_id(&state["authored"]["resources"], "light")["current"],
        0
    );
    assert_eq!(mark(&state), "Insufficient Light");
    drop(program);
    trap.was_never_called();

    let files = tracked();
    assert!(!files
        .iter()
        .any(|name| name.split('/').any(|part| part == "dmcore")));
    // A Python file can still start the app and look at it. It can't be handed the rules.
    let imports = pattern(r"(?m)^\s*(?:from|import) (?:enedi_core|dmcore)\b");
    for name in files.iter().filter(|name| name.ends_with(".py")) {
        assert!(!imports.is_match(&read(name)), "{name}");
    }
    let bridges = pattern("pyo3|maturin|mnestic");
    for part in CRATES {
        for file in ["Cargo.toml", "Cargo.lock"] {
            assert!(
                !bridges.is_match(&read(&format!("{part}/{file}"))),
                "{part}/{file}"
            );
        }
    }
}

/// R4. The host is one file with the rules in it. A save that names other rules opens no table.
#[test]
fn requirement_r4_the_rules_are_inside_the_host_and_others_get_no_screen() {
    let folder = Folder::new();
    let path = |name: &str| folder.path().join(name);
    let program = path("enedi_host");
    std::fs::copy(env!("CARGO_BIN_EXE_enedi_host"), &program).expect("the program");
    for part in ["content/scenarios", "content/rulesets"] {
        std::fs::create_dir_all(path(part)).expect("a folder");
    }
    let book = "rulesets/ash-ledger.json";
    std::fs::copy(engine_folder().join(book), path("content").join(book)).expect("the rulebook");
    let scenario = path("content/scenarios/cellar.yaml");
    let cellar = "id: cellar\ntitle: Cellar\nruleset: ash-ledger\nstarting_location: hall\nlocations:\n- {id: hall, name: Hall}\nparty:\n- {id: ada, name: Ada, hp: 8, max_hp: 8}\n";
    std::fs::write(&scenario, cellar).expect("the scenario");
    let save = path("table.sqlite");
    let open = || {
        // The program alone: no other program to call, no folder of ours beside it.
        let asked = host_command(&save, &scenario);
        let mut alone = Command::new(&program);
        alone
            .args(asked.get_args())
            .current_dir(folder.path())
            .env_clear();
        for (name, value) in asked.get_envs() {
            if let (Some(value), true) = (value, name != "DM_PYTHON") {
                alone.env(name, value);
            }
        }
        Program::run(alone, path("troubles.txt"))
    };
    let running = open().unwrap_or_else(|why| panic!("{why}"));
    assert!(running.desk(HOST).state().has("authored"));
    drop(running);

    pin_to(&save, "cellar", "ash-ledger", "hall", "future");
    let kept = std::fs::read(&save).expect("the save");
    let why = open().err().expect("a refusal");
    assert!(why.contains("version of Enedi"), "{why}");
    assert_eq!(std::fs::read(&save).expect("the save"), kept);
}

/// 30. Every flag, setting, build option, request and tool has someone at the other end.
#[test]
fn requirement_30_nothing_is_kept_that_nobody_uses() {
    let here = "core/tests/play/nothing_left_over.rs";
    let kind = |name: &str| {
        Path::new(name)
            .extension()
            .map(PathBuf::from)
            .unwrap_or_default()
    };
    let texts: BTreeMap<String, String> = tracked()
        .into_iter()
        .filter(|name| CODE.iter().any(|code| kind(name) == Path::new(code)))
        .map(|name| (name.clone(), read(&name)))
        .collect();
    let rust_in = |folder: &str| -> Vec<&String> {
        let folder = format!("{folder}/");
        texts
            .keys()
            .filter(|name| name.starts_with(&folder) && name.ends_with(".rs"))
            .collect()
    };
    let (core, studio) = (rust_in("core/src"), rust_in("studio/src"));
    assert!(
        core.len() > 50 && studio.len() > 50,
        "{} and {}",
        core.len(),
        studio.len()
    );
    let mut unused = vec![];

    let flag_names = pattern(r#""(--[a-z-]+)""#);
    let mut flags = 0;
    for program in ["enedi_host", "enedi_platform_host"] {
        let source = format!("core/src/bin/{program}.rs");
        let text = &texts[&source];
        let named: BTreeSet<&str> = flag_names
            .captures_iter(text)
            .map(|found| found.get(1).expect("a flag").as_str())
            .collect();
        flags += named.len();
        for flag in named {
            // A longer flag that begins alike is another one.
            let used = pattern(&format!(r"{}(?:[^a-z-]|$)", regex::escape(flag)));
            let explained = pattern(&format!(r"//!.*{}\b", regex::escape(flag)));
            let mut others = texts
                .iter()
                .filter(|(name, _)| **name != source && *name != here);
            if !explained.is_match(text) && !others.any(|(_, text)| used.is_match(text)) {
                unused.push(format!("{program} {flag}"));
            }
        }
    }

    let setting_names = pattern(r#""((?:DM|ENEDI)_[A-Z_0-9]+)""#);
    let mut settings: BTreeMap<&str, BTreeSet<&String>> = BTreeMap::new();
    for name in core.iter().chain(&studio) {
        for found in setting_names.captures_iter(shipped(&texts[*name])) {
            settings
                .entry(found.get(1).expect("a name").as_str())
                .or_default()
                .insert(name);
        }
    }
    for (setting, readers) in &settings {
        let named = pattern(&format!(r"\b{setting}\b"));
        let explained = pattern(&format!(r"//[/!].*\b{setting}\b"));
        let elsewhere = texts
            .iter()
            .any(|(name, text)| !readers.contains(name) && named.is_match(text));
        let told = readers.iter().any(|name| explained.is_match(&texts[*name]));
        if !elsewhere && readers.len() == 1 && !told {
            unused.push(format!("setting {setting}"));
        }
    }

    let option_names = pattern(r"^([a-z][\w-]*) *=");
    let mut options = 0;
    for part in CRATES {
        let manifest = &texts[&format!("{part}/Cargo.toml")];
        let Some((_, features)) = manifest.split_once("\n[features]\n") else {
            continue;
        };
        let features = features.split("\n[").next().unwrap_or(features);
        for line in features.lines() {
            let Some(found) = option_names.captures(line) else {
                continue;
            };
            let asked = format!("feature = \"{}\"", &found[1]);
            options += 1;
            if &found[1] != "default"
                && !rust_in(part)
                    .iter()
                    .any(|name| texts[*name].contains(&asked))
            {
                unused.push(format!("{part} option {}", &found[1]));
            }
        }
    }

    let served: String = core.iter().map(|name| shipped(&texts[*name])).collect();
    let request_names = pattern(r#""(/api/[a-z_/]+)["?{]"#);
    let mut requests = 0;
    for name in &studio {
        for found in request_names.captures_iter(shipped(&texts[*name])) {
            requests += 1;
            if !served.contains(&found[1]) {
                unused.push(format!("{name} asks for {}", &found[1]));
            }
        }
    }

    // The tools: every command, program and script is run or explained by another file.
    let mut callers = texts.clone();
    for name in tracked() {
        if name == "justfile" || name.starts_with(".githooks/") {
            callers.insert(name.clone(), read(&name));
        }
    }
    let named_beside = |source: &str, word: &str| {
        let word = pattern(&format!(r"(?:^|[^\w-]){}(?:[^\w-]|$)", regex::escape(word)));
        callers
            .iter()
            .any(|(name, text)| name != source && name != here && word.is_match(text))
    };
    let command_names = pattern(r#"(?m)^        \[?"([a-z][a-z-]*)"[^\n]*=>"#);
    let mut commands = 0;
    for (tool, call) in [
        (
            "tools/enedi-check",
            r"(?:enedi(?:-check)?|run\.sh\S* \S+|enedi-check/Cargo\.toml --)",
        ),
        ("tools/enedi-assets", "enedi-assets"),
    ] {
        let source = format!("{tool}/src/main.rs");
        let text = texts[&source].split("\nmod tests {").next();
        for found in command_names.captures_iter(text.unwrap_or_default()) {
            commands += 1;
            let call = pattern(&format!(r"\b{call} {}(?:[^\w-]|$)", &found[1]));
            if !callers
                .iter()
                .any(|(name, text)| *name != source && name != here && call.is_match(text))
            {
                unused.push(format!("{tool} {}", &found[1]));
            }
        }
    }
    let mut programs = 0;
    for source in callers.keys() {
        let (folder, file) = source.rsplit_once('/').unwrap_or(("", source));
        let stem = file.trim_end_matches(".rs");
        let program = ["core/src/bin", "core/examples"].contains(&folder);
        if program || file.ends_with(".sh") {
            programs += 1;
            if !named_beside(source, if program { stem } else { file }) {
                unused.push(source.clone());
            }
        }
    }

    // A pattern that stopped matching would find nothing unused.
    assert!(flags > 10 && settings.len() > 10 && options > 0 && requests > 10);
    assert!(commands > 15 && programs > 15, "{commands} and {programs}");
    assert!(unused.is_empty(), "{}", unused.join("\n"));

    // What went with the Python rules is refused by name, not taken and ignored.
    for flag in ["--force", "--non-deterministic", "--play-source"] {
        let done = Command::new(env!("CARGO_BIN_EXE_enedi_host"))
            .arg(flag)
            .output();
        let done = done.expect("the table program");
        let said = String::from_utf8_lossy(&done.stderr).trim().to_string();
        assert_eq!(
            (done.status.code(), said),
            (Some(2), format!("unknown argument {flag}"))
        );
    }
}

/// R1. Each ownership row names the Python caller, the Rust owner, the regression, and
/// the removal condition.
#[test]
fn each_row_names_the_caller_the_owner_the_regression_and_the_removal() {
    let text = read("docs/ownership.md");
    assert!(text.contains("Python to Rust ownership ledger"));
    let cells = |line: &str| -> Vec<String> {
        line.trim_matches('|')
            .split('|')
            .map(|cell| cell.trim().to_string())
            .collect()
    };
    let rows: Vec<Vec<String>> = text
        .lines()
        .filter(|line| line.starts_with('|'))
        .map(cells)
        .collect();
    let header = &rows[0];
    assert!(rows.len() > 2, "no rows");
    for row in &rows[2..] {
        assert_eq!(row.len(), header.len(), "{row:?}");
        for column in [
            "Python today",
            "Rust today",
            "Regression",
            "Removal criteria",
        ] {
            let at = header.iter().position(|name| name == column);
            assert!(
                !row[at.unwrap_or_else(|| panic!("no column {column}"))].is_empty(),
                "{row:?} is missing {column}"
            );
        }
    }
}
