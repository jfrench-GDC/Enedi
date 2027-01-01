//! The table program's own commands: check, import, demo, print and start.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{json, Value};

use crate::program::{Desk, WRITTEN};
use crate::table::*;
use crate::written::in_case;

fn ember() -> PathBuf {
    engine_folder().join("scenarios/ember_hollow.yaml")
}

fn host() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_enedi_host"));
    command.current_dir(engine_folder());
    command
        .env("DM_CONTENT", engine_folder())
        .env("DM_ENGINE_DIR", engine_folder());
    command
}

fn cli(scenario: &Path, args: &[&str]) -> Output {
    let mut command = host();
    command
        .env("ENEDI_HOST_TOKEN", "a")
        .env("ENEDI_GUEST_TOKEN", "b");
    command
        .arg("--scenario")
        .arg(scenario)
        .args(args)
        .output()
        .expect("the table program")
}

fn out(done: &Output) -> String {
    String::from_utf8_lossy(&done.stdout).into_owned()
}

fn err(done: &Output) -> String {
    String::from_utf8_lossy(&done.stderr).into_owned()
}

fn reported(scenario: &Path) -> Value {
    let done = cli(scenario, &["--validate"]);
    assert!(done.status.success(), "{}", err(&done));
    let mut rows: Vec<String> = out(&done)
        .lines()
        .filter_map(|line| line.strip_prefix("  - ").map(String::from))
        .collect();
    rows.sort();
    json!(rows)
}

/// Ember Hollow with something changed.
fn changed(folder: &Folder, change: impl FnOnce(&mut Value)) -> PathBuf {
    let text = std::fs::read_to_string(ember()).expect("the scenario");
    let mut document: Value = serde_yaml::from_str(&text).expect("the scenario");
    change(&mut document);
    let path = folder.path().join("ember.yaml");
    std::fs::write(&path, document.to_string()).expect("the scenario");
    path
}

#[test]
fn validate_says_an_empty_fight_is_wrong() {
    let folder = Folder::new();
    let file = changed(&folder, |doc| {
        doc["encounters"][0].update(json!({"enemies": [], "trigger": null}));
    });
    let said = "warning: encounter 'The Bridge Guard' has no enemies and no trigger";
    assert_eq!(reported(&file), json!([said]));
}

#[test]
fn validate_says_a_journal_entry_nothing_unlocks_is_wrong() {
    let folder = Folder::new();
    let file = changed(&folder, |doc| {
        doc["journal"] = json!([{"id": "a", "text": "A bell."}])
    });
    assert_eq!(
        reported(&file),
        json!(["journal entry 'a' has no unlock trigger"])
    );
}

#[test]
fn validate_says_an_aim_that_waits_on_nothing_is_wrong() {
    let folder = Folder::new();
    let file = changed(&folder, |doc| {
        doc["objectives"][0]["updates"] =
            json!([{"requires_fact": "moon", "description": "x"}, {"description": "y"}]);
    });
    let aim = "aim 'Learn why the fires died'";
    let said = json!([
        format!("{aim} has an update missing its fact or wording"),
        format!("{aim} update waits on unknown fact 'moon'"),
    ]);
    assert_eq!(reported(&file), said);
}

#[test]
fn validate_says_where_a_missing_aim_is_used() {
    let folder = Folder::new();
    let said = reported(&changed(&folder, |doc| doc["objectives"] = json!([])));
    assert!(said.has("warning: no objectives defined"), "{said}");
    assert!(
        said.has("journeys.topics.1.gives.1: The aim this uses is gone."),
        "{said}"
    );
}

#[test]
fn validate_refuses_what_the_reader_refuses() {
    for place in ["nowhere", ""] {
        let _case = in_case(place);
        let folder = Folder::new();
        let file = changed(&folder, |doc| doc["starting_location"] = json!(place));
        let done = cli(&file, &["--validate"]);
        assert_eq!(done.status.code(), Some(1));
        assert!(err(&done).contains("/starting_location"), "{}", err(&done));
    }
}

#[test]
fn every_shipped_scenario_is_play_ready() {
    let mut read = 0;
    for file in std::fs::read_dir(engine_folder().join("scenarios")).expect("the scenarios") {
        let path = file.expect("a scenario").path();
        if path.extension().is_none_or(|kind| kind != "yaml") {
            continue;
        }
        if std::fs::read_to_string(&path)
            .expect("a scenario")
            .contains("starting_location")
        {
            assert_eq!(reported(&path), json!([]), "{path:?}");
            read += 1;
        }
    }
    assert!(read > 5, "{read}");
}

#[test]
fn validate_reads_the_rules_a_table_plays() {
    let folder = Folder::new();
    let said = reported(&changed(&folder, |doc| {
        doc["play"]["topics"][0]["gives"] = json!([{"do": "learn", "fact": "nobody-wrote-this"}]);
    }));
    let named = |line: &Value| line.s().contains("nobody-wrote-this") || line.s().contains("fact");
    assert!(said.rows().iter().any(named), "{said}");
}

#[test]
fn import_refuses_a_file_that_is_no_scenario() {
    assert!(out(&cli(&ember(), &["--import"])).contains("Rust import kept 'ember-hollow'."));
    let folder = Folder::new();
    let path = folder.path().join("bad.yaml");
    std::fs::write(&path, "title: No id\nlocations: []\n").expect("a file");
    let done = cli(&path, &["--import"]);
    assert_eq!(done.status.code(), Some(1));
    assert!(
        err(&done).contains("Nothing was imported."),
        "{}",
        err(&done)
    );
}

#[test]
fn the_demo_shows_a_refused_action_and_leaves_no_files() {
    // A folder of its own for passing files, so that no other program's are counted.
    let folder = Folder::new();
    let done = host()
        .args(["--demo", "--seed", "1", "--scenario"])
        .arg(ember())
        .env("TMPDIR", folder.path())
        .env("TEMP", folder.path())
        .env("TMP", folder.path())
        .output()
        .expect("the table program");
    assert!(done.status.success(), "{}", err(&done));
    let told = out(&done);
    let (person, model) = told
        .split_once("A model runs the table")
        .expect("two games");
    assert!(person.contains("Halven turns the ring over."));
    // It is offered once, and the rules say why the second time is refused.
    assert_eq!(person.matches("[refused]").count(), 1);
    assert!(model.contains("The path climbs into a cold that has a shape."));
    // The model walks somewhere no way leads to, and the table does not follow.
    assert!(model.contains("[refused] The GM described a move this table does not allow."));
    let left = std::fs::read_dir(folder.path())
        .expect("the folder")
        .count();
    assert_eq!(left, 0, "the demo left files behind");
    if let Ok(files) = std::fs::read_dir(engine_folder().join("data")) {
        for file in files.flatten() {
            assert!(
                !file.file_name().to_string_lossy().starts_with("demo"),
                "{file:?}"
            );
        }
    }
}

#[test]
fn a_printed_state_resumes_and_an_unknown_table_is_refused() {
    let folder = Folder::new();
    let save = folder.path().join("new/tables.sqlite");
    let save = save.to_str().expect("a path");
    let first = cli(
        &ember(),
        &["--print-state", "--campaign", "mine", "--db", save],
    );
    assert!(first.status.success(), "{}", err(&first));
    let resume = |name| {
        cli(
            &ember(),
            &[
                "--print-state",
                "--resume",
                "--campaign",
                name,
                "--db",
                save,
            ],
        )
    };
    let id = |done: &Output| -> Value {
        let state: Value = serde_json::from_slice(&done.stdout).expect("a state");
        state["campaign_id"].clone()
    };
    assert!(id(&first).truthy());
    assert_eq!(id(&resume("mine")), id(&first));
    let missing = resume("theirs");
    assert_eq!(missing.status.code(), Some(1));
    assert!(err(&missing).contains("no saved table is called theirs"));
}

#[test]
fn a_restarted_table_prints_links_that_open_it() {
    let folder = Folder::new();
    let path = |name: &str| folder.path().join(name);
    std::fs::write(path("room.yaml"), WRITTEN).expect("the scenario");
    std::fs::create_dir(path("web")).expect("a folder");
    std::fs::write(path("web/index.html"), "<title>desk</title>").expect("a page");
    std::fs::write(path("web/app_bg.wasm"), b"\0asm").expect("a page");
    let mut invites = vec![];
    for _ in 0..2 {
        let mut process = host()
            .env("DM_STUDIO_WEB", path("web"))
            .env_remove("ENEDI_HOST_TOKEN")
            .env_remove("ENEDI_GUEST_TOKEN")
            .arg("--scenario")
            .arg(path("room.yaml"))
            .arg("--db")
            .arg(path("table.sqlite"))
            .args(["--bind", "127.0.0.1:0", "--print-links"])
            .args(["--public-url", "https://table.example/"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("the table program");
        let mut lines = BufReader::new(process.stdout.take().expect("its output")).lines();
        let mut link = |part: &str| loop {
            let line = lines.next().expect("both links").expect("a line");
            if line.contains(part) {
                break line.split_whitespace().last().expect("a link").to_string();
            }
        };
        let first = link("k=");
        let second = link("k=");
        let (gm, invite) = if first.contains("/gm?k=") {
            (first, second)
        } else {
            (second, first)
        };
        assert!(
            invite.starts_with("https://table.example/join?k="),
            "{invite}"
        );
        let (base, _) = gm.split_once("/gm?k=").expect("the GM's link");
        let address = base.strip_prefix("http://").expect("an address");
        let desk = Desk::stranger(address);
        desk.raw("GET", gm.strip_prefix(base).expect("a path"), &[], b"");
        desk.state();
        invites.push(invite);
        process.kill().expect("the table program");
        process.wait().expect("the table program");
        assert!(std::net::TcpStream::connect(address).is_err());
    }
    assert_eq!(invites[0], invites[1]);
}
