//! Requirement 31: every check names a problem in one form, and every program
//! times the same work and reports it in one form.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use enedi_core::diagnostic::{Diagnostic, Severity};
use enedi_core::{
    book_plan, compile_json, content, creation_plan, document, journeys, measure,
    procedure_diagnose, try_it,
};
use serde_json::{json, Value};

const KEYS: [&str; 4] = ["path", "code", "severity", "message"];

#[test]
fn requirement_31_problems_and_times_have_one_form_everywhere() {
    every_check_names_a_problem_in_one_form();
    a_running_table_keeps_a_report_and_none_of_the_story();
    the_shipped_games_keep_inside_the_limits();
}

/// The one row for `path`, once every row is known to have the shared form.
fn problem(from: &str, rows: &Value, path: &str) -> Diagnostic {
    let rows = rows.as_array().unwrap_or_else(|| panic!("{from}: {rows}"));
    for row in rows {
        let mut keys: Vec<&str> = row
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.retain(|key| *key != "repair");
        assert_eq!(keys, KEYS, "{from}: {row}");
        assert!(!row["message"].as_str().unwrap().is_empty(), "{from}");
        let code = row["code"].as_str().unwrap();
        let shouted = |ch: char| ch.is_ascii_uppercase() || ch == '_';
        assert!(
            !code.is_empty() && code.chars().all(shouted),
            "{from}: {code}"
        );
    }
    let read = Diagnostic::rows(&json!(rows));
    assert_eq!(json!(read), json!(rows), "{from} loses something when read");
    let found = read.into_iter().find(|row| row.path == path);
    found.unwrap_or_else(|| panic!("{from} did not name {path}: {rows:?}"))
}

fn every_check_names_a_problem_in_one_form() {
    let parsed = |text: String| serde_json::from_str::<Value>(&text).unwrap();
    // A procedure document with nothing wrong, and the same one with an unknown step.
    let rules = |step: &str| {
        json!({
            "version": 1, "revision": "one",
            "procedures": [{"id": "brace", "label": "Brace", "steps": [{"op": step}]}],
        })
    };
    assert_eq!(procedure_diagnose::diagnose(&rules("commit")), []);
    let broken = json!(procedure_diagnose::diagnose(&rules("ponder")));
    let step = Diagnostic::rows(&broken)[0].path.clone();
    assert!(step.starts_with("procedures.brace"), "{step}");
    problem("procedures", &broken, &step);

    let report = parsed(compile_json("{}").unwrap());
    let found = problem("the compiler", &report["diagnostics"], "/format");
    assert_eq!(found.code, "UNKNOWN_FORMAT");
    let report = document::host_plan(&json!({"format": "other"}));
    problem("the table's plan", &report["diagnostics"], "/format");
    let book = json!({
        "family": "blank", "sheet": "written", "name": "Lamp",
        "procedures": rules("ponder"),
    });
    let report = document::compile_bundle(&book);
    assert_eq!(report["ok"], false);
    let first = Diagnostic::rows(&report["diagnostics"])[0].path.clone();
    problem("the book compiler", &report["diagnostics"], &first);

    let report = parsed(content::import_saved("id: bell\ntitle: Bell\n"));
    problem("the book reader", &report["diagnostics"], "/format");
    let report = parsed(content::import_scenario("id: bell\ntitle: Bell\n"));
    let first = Diagnostic::rows(&report["diagnostics"])[0].path.clone();
    problem("the scenario reader", &report["diagnostics"], &first);

    let made = json!(creation_plan::faults(&json!({"version": 9})));
    problem("character creation", &made, "creation.version");
    let kept = json!(journeys::diagnose(&json!({"journeys": {"version": "old"}})));
    let first = Diagnostic::rows(&kept)[0].path.clone();
    assert!(!problem("the Play rules", &kept, &first).repair.is_empty());

    let tried = try_it::dispatch(&json!({"command": "sample", "document": {}}));
    problem("Try It", &tried["diagnostics"], "procedures");

    let clocks = json!({"clocks": [{
        "id": "doom", "kind": "clock", "title": "Doom", "segments": 4,
        "tick": "gone", "scope": "session", "completion": "falls",
    }]});
    let plan = book_plan::compile(&clocks, &BTreeSet::new(), "one");
    let found = problem("the book plan", &plan["diagnostics"], "doom.tick");
    assert_eq!(found.severity, Severity::Error);
    assert!(!found.repair.is_empty());
}

fn room(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("enedi-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    root
}

fn engine() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine")
}

fn names(report: &Value) -> Vec<&str> {
    assert_eq!(report["schema"], measure::SCHEMA);
    let rows = report["measures"].as_array().unwrap();
    for row in rows {
        let figure = |key: &str| row[key].as_f64().unwrap_or_else(|| panic!("{key}: {row}"));
        assert!(figure("count") >= 1.0, "{row}");
        assert!(figure("median_ms") <= figure("p95_ms"), "{row}");
        assert!(figure("p95_ms") <= figure("max_ms"), "{row}");
        assert!(figure("max_ms") <= figure("total_ms") + 0.002, "{row}");
    }
    rows.iter()
        .map(|row| row["name"].as_str().unwrap())
        .collect()
}

fn a_running_table_keeps_a_report_and_none_of_the_story() {
    let play = |folder: Option<&Path>| {
        let mut host = Command::new(env!("CARGO_BIN_EXE_enedi_host"));
        host.env_remove(measure::FOLDER);
        if let Some(folder) = folder {
            host.env(measure::FOLDER, folder);
        }
        let scenario = engine().join("scenarios/ember_hollow.yaml");
        let done = host.arg("--demo").arg("--scenario").arg(scenario).output();
        let done = done.unwrap();
        assert!(done.status.success(), "{done:?}");
    };
    let folder = room("measured");
    play(None);
    assert!(!folder.exists());
    play(Some(&folder));
    let kept: Vec<PathBuf> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|file| file.unwrap().path())
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    let text = std::fs::read_to_string(&kept[0]).unwrap();
    let report: Value = serde_json::from_str(&text).unwrap();
    let measured = names(&report);
    for work in ["load.file", "load.campaign", "save.campaign", "play"] {
        assert!(measured.contains(&work), "{work}: {measured:?}");
    }
    let known: Vec<&str> = measure::Work::ALL.iter().map(|work| work.name()).collect();
    assert!(measured.iter().all(|name| known.contains(name)));
    for told in ["mber", "ollow", "demo", "sqlite"] {
        assert!(!text.contains(told), "{told} is in the report");
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

fn the_shipped_games_keep_inside_the_limits() {
    let measured = |args: &[&str]| -> Output {
        let program = env!("CARGO_BIN_EXE_enedi_measure");
        Command::new(program).args(args).output().unwrap()
    };
    let done = measured(&["--rounds", "1"]);
    let said = String::from_utf8_lossy(&done.stderr).into_owned();
    assert!(done.status.success(), "{said}");
    let report: Value = serde_json::from_slice(&done.stdout).unwrap();
    let known: Vec<&str> = measure::Work::ALL.iter().map(|work| work.name()).collect();
    assert_eq!(names(&report), known);
    let shipped = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("data/performance-limits.json"),
    );
    let shipped: Value = serde_json::from_str(&shipped.unwrap()).unwrap();
    let limited: Vec<&str> = shipped
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(limited, known, "every kind of work has a limit");

    // A limit that nothing can keep fails, and says which one it was.
    let folder = room("limits");
    std::fs::create_dir_all(&folder).unwrap();
    let limits = folder.join("limits.json");
    std::fs::write(&limits, r#"{"compile": {"median_ms": 0}}"#).unwrap();
    let done = measured(&["--rounds", "1", "--limits", limits.to_str().unwrap()]);
    let said = String::from_utf8_lossy(&done.stderr).into_owned();
    assert_eq!(done.status.code(), Some(1), "{said}");
    assert!(said.starts_with("compile median_ms is "), "{said}");
    assert_eq!(said.lines().count(), 1, "{said}");
    std::fs::remove_dir_all(&folder).unwrap();
}
