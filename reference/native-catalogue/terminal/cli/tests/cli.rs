use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use enedi_cli::args::parse;
use enedi_cli::content::validate_text;
use enedi_cli::play::Table;
use enedi_cli::run;
use serde_json::{json, Value};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/kindle.json")
}

fn temp_dir(name: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("enedi-cli-{name}-{stamp}"));
    fs::create_dir_all(&path).unwrap();
    path
}

fn run_cli(args: &[&str]) -> (i32, String, String) {
    let parsed = parse(args.iter().copied()).expect("args");
    let mut input = Cursor::new(Vec::new());
    let mut output = Vec::new();
    let mut error = Vec::new();
    let code = run(&parsed, &mut input, &mut output, &mut error);
    (
        code,
        String::from_utf8(output).unwrap(),
        String::from_utf8(error).unwrap(),
    )
}

fn track_light(campaign: &Value) -> i64 {
    campaign
        .pointer("/procedure_state/session/values")
        .and_then(Value::as_object)
        .and_then(|values| {
            values
                .iter()
                .find(|(key, _)| key.contains("ada.light") || key.contains("light"))
                .and_then(|(_, value)| value.as_i64())
        })
        .unwrap_or(-1)
}

#[test]
fn rust_import_refuses_an_unknown_format_and_imports_nothing() {
    let dir = temp_dir("import");
    let path = dir.join("bad.json");
    fs::write(&path, r#"{"format":"authoring_v1","id":"bell"}"#).unwrap();
    let (code, output, _) = run_cli(&["--scenario", path.to_str().unwrap(), "--rust-import"]);
    assert_eq!(code, 1, "{output}");
    assert!(output.contains("Rust import refused"), "{output}");
    assert!(output.contains("Nothing was imported"), "{output}");
    assert!(
        output.contains("unknown format") || output.contains("authoring_v1"),
        "{output}"
    );
}

#[test]
fn rust_import_refuses_a_catalog_scenario() {
    let catalog =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/scenarios/ember_hollow.yaml");
    let (code, output, error) =
        run_cli(&["--scenario", catalog.to_str().unwrap(), "--rust-import"]);
    assert_eq!(code, 1, "{output}{error}");
    assert!(
        output.contains("Nothing was imported") || error.contains("catalog"),
        "{output}{error}"
    );
}

#[test]
fn validate_accepts_the_kindle_fixture_and_refuses_a_broken_document() {
    let (code, output, error) = run_cli(&["--scenario", fixture().to_str().unwrap(), "--validate"]);
    assert_eq!(code, 0, "{output}{error}");
    assert!(output.contains("play-ready"), "{output}");

    let dir = temp_dir("validate");
    let path = dir.join("broken.json");
    fs::write(
        &path,
        r#"{"format":"authoring_v2","rules":{},"presentation":{"title":"Broken","labels":{},"advice":[],"panels":[]}}"#,
    )
    .unwrap();
    let (code, output, _) = run_cli(&["--scenario", path.to_str().unwrap(), "--validate"]);
    assert_eq!(code, 1, "{output}");
    assert!(output.contains("issue"), "{output}");
}

#[test]
fn print_state_starts_a_rust_pinned_campaign() {
    let dir = temp_dir("print");
    let db = dir.join("state.sqlite");
    let (code, output, error) = run_cli(&[
        "--scenario",
        fixture().to_str().unwrap(),
        "--db",
        db.to_str().unwrap(),
        "--campaign",
        "print-kindle",
        "--print-state",
        "--seed",
        "1",
    ]);
    assert_eq!(code, 0, "{output}{error}");
    assert!(output.contains("print-kindle"), "{output}");
    assert!(output.contains("\"executor\": \"rust\""), "{output}");
    let loaded = Table::resume(db.to_str().unwrap(), "print-kindle", Some(1)).unwrap();
    assert_eq!(
        loaded.campaign.pointer("/procedure_state/executor"),
        Some(&json!("rust"))
    );
}

#[test]
fn manual_play_mutates_then_reloads() {
    let dir = temp_dir("play");
    let db = dir.join("play.sqlite");
    let text = fs::read_to_string(fixture()).unwrap();
    let loaded = validate_text(&text).expect("fixture compiles");
    let mut table = Table::start(db.to_str().unwrap(), "play-kindle", &loaded, 1).unwrap();
    let before = track_light(&table.campaign);
    let played = table
        .submit(json!({
            "schema": 1,
            "type": "play",
            "procedure": "kindle",
            "actor": "ada",
            "inputs": {}
        }))
        .expect("play");
    assert_eq!(played["status"], "completed", "{played}");
    table.persist().unwrap();
    let after = track_light(&table.campaign);
    assert_ne!(after, before, "kindle should raise the light track");
    drop(table);

    let reloaded = Table::resume(db.to_str().unwrap(), "play-kindle", Some(1)).unwrap();
    assert_eq!(track_light(&reloaded.campaign), after);
}

#[test]
fn no_session_leaves_the_save_unchanged() {
    let dir = temp_dir("nosession");
    let db = dir.join("gate.sqlite");
    let text = fs::read_to_string(fixture()).unwrap();
    let loaded = validate_text(&text).expect("fixture compiles");
    let mut table = Table::start(db.to_str().unwrap(), "gate-kindle", &loaded, 1).unwrap();
    let before = table.store.load_snapshot("gate-kindle").unwrap();
    let before_light = track_light(&before);
    table.detach_cli().unwrap();
    let refused = table
        .submit(json!({
            "schema": 1,
            "type": "play",
            "procedure": "kindle",
            "actor": "ada",
            "inputs": {}
        }))
        .unwrap();
    assert_eq!(refused["code"], "NO_SESSION", "{refused}");
    let saved = table.store.load_snapshot("gate-kindle").unwrap();
    assert_eq!(track_light(&saved), before_light);
    assert_eq!(
        saved.pointer("/procedure_state/session/values"),
        before.pointer("/procedure_state/session/values")
    );
    table.attach_cli().unwrap();
    let played = table
        .submit(json!({
            "schema": 1,
            "type": "play",
            "procedure": "kindle",
            "actor": "ada",
            "inputs": {}
        }))
        .unwrap();
    assert_eq!(played["status"], "completed", "{played}");
    let after = table.store.load_snapshot("gate-kindle").unwrap();
    assert_ne!(track_light(&after), before_light);
}

#[test]
fn ai_provider_flags_fail_without_calling_python() {
    let (code, _, error) = run_cli(&[
        "--scenario",
        fixture().to_str().unwrap(),
        "--provider",
        "ollama",
        "--manual",
        "--db",
        ":memory:",
    ]);
    assert_eq!(code, 1, "{error}");
    assert!(error.contains("does not need a model"), "{error}");
}

#[test]
fn catalog_print_state_runs_on_the_native_cli() {
    let catalog =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/scenarios/ember_hollow.yaml");
    let (code, output, error) = run_cli(&[
        "--scenario",
        catalog.to_str().unwrap(),
        "--print-state",
        "--db",
        ":memory:",
        "--force",
        "--seed",
        "1",
    ]);
    assert_eq!(code, 0, "{error}");
    let state: Value = serde_json::from_str(&output).expect("catalog state");
    assert!(
        state.get("campaign_id").is_some() || state.get("location").is_some(),
        "{state}"
    );
    assert!(state.get("token").is_none(), "{state}");
}

#[test]
fn the_enedi_binary_validates_the_fixture() {
    let output = Command::new(env!("CARGO_BIN_EXE_enedi"))
        .args(["--scenario", fixture().to_str().unwrap(), "--validate"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn demo_runs_the_kindle_fixture() {
    let (code, output, error) = run_cli(&[
        "--scenario",
        fixture().to_str().unwrap(),
        "--demo",
        "--db",
        ":memory:",
        "--campaign",
        "demo-kindle",
    ]);
    assert_eq!(code, 0, "{output}{error}");
    assert!(output.contains("DEMO"), "{output}");
    assert!(
        output.contains("kindle") || output.contains("completed"),
        "{output}"
    );
}
