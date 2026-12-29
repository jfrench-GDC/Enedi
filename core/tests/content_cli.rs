//! Requirement 28: the terminal reads, writes and refuses content as Studio does.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use enedi_core::{content, scenario_edit};
use serde_json::{json, Value};

const PIER: &str = "id: pier
title: The Pier
genre: gothic
author: R. Hale
starting_location: quay
journal_file: pier_journal.yaml
art: pier.yaml|pier.png
locations:
- {id: quay, name: Quay, exits: [lane]}
- {id: lane, name: Lane, exits: [quay]}
objectives:
- {name: Leave}
party:
- {id: ada, name: Ada}
";
const JOURNAL: &str = "journal:\n- {id: one, text: You came by night., unlock: {on: start}}\n";

fn run(args: &[&str], stdin: &str) -> (bool, Value) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_enedi_content"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // A command that takes no request may exit before this is written.
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    let output = child.wait_with_output().unwrap();
    let report = String::from_utf8(output.stdout).unwrap();
    (
        output.status.success(),
        serde_json::from_str(&report).unwrap_or(Value::Null),
    )
}

fn room(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("enedi-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn document(path: &Path) -> Value {
    let read = content::import_scenario_file(path.to_str().unwrap());
    let mut document = serde_json::from_str::<Value>(&read).unwrap()["document"].take();
    // Where the journal is kept, and the file's own name, are not the story.
    document.as_object_mut().unwrap().remove("journal_file");
    document
}

#[test]
fn requirement_28_a_scenario_goes_through_the_terminal_and_keeps_every_field() {
    let root = room("scenario");
    let from = root.join("desk/pier.yaml");
    std::fs::create_dir_all(root.join("desk/pier.art")).unwrap();
    std::fs::write(&from, PIER).unwrap();
    std::fs::write(root.join("desk/pier_journal.yaml"), JOURNAL).unwrap();
    std::fs::write(root.join("desk/pier.art/pier.png"), "a pier").unwrap();
    let library = root.join("library");
    let (library_arg, from_arg) = (library.to_str().unwrap(), from.to_str().unwrap());

    assert_eq!(
        run(&["check", from_arg], ""),
        (true, json!({"ok": true, "issues": [], "warnings": []}))
    );
    let (ok, made) = run(&["import", from_arg, library_arg], "");
    assert!(ok, "{made}");
    assert_eq!(made["missing"], json!([]));
    let held = library.join(made["file"].as_str().unwrap());
    let whole = document(&held);
    assert_eq!(whole["genre"], "gothic");
    assert_eq!(whole["journal"][0]["text"], "You came by night.");

    for encoding in ["yaml", "json"] {
        let out = root.join("out");
        let (ok, sent) = run(
            &[
                "export",
                held.to_str().unwrap(),
                encoding,
                out.to_str().unwrap(),
            ],
            "",
        );
        assert!(ok, "{sent}");
        let path = PathBuf::from(sent["path"].as_str().unwrap());
        assert_eq!(document(&path), whole);
        let art = path.with_extension("art").join("pier.png");
        assert_eq!(std::fs::read_to_string(art).unwrap(), "a pier");
    }
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn requirement_28_the_terminal_gives_the_reasons_studio_gives_and_writes_nothing() {
    let root = room("refused");
    let library = root.join("library");
    let path = root.join("bad.yaml");
    for (text, says) in [
        (PIER.replace("exits: [lane]", "exits: [nowhere]"), "nowhere"),
        (PIER.replace("genre: gothic", "genre: opera"), "/genre"),
        (PIER.replace("title:", "headline: x\ntitle:"), "headline"),
        (PIER.replace("title: The Pier", "title: ["), "could not"),
    ] {
        let text = text.replace("journal_file: pier_journal.yaml\n", "");
        std::fs::write(&path, &text).unwrap();
        let (ok, checked) = run(&["check", path.to_str().unwrap()], "");
        assert!(!ok);
        assert!(checked["issues"].to_string().contains(says), "{checked}");
        let editor: Value = serde_json::from_str(&content::import_scenario(&text)).unwrap();
        for reason in scenario_edit::refusals(&editor) {
            // A check imports nothing, so it does not say that it did not.
            let reason = reason.replace(" This file was not imported.", "");
            assert!(
                checked["issues"][0].as_str().unwrap().contains(&reason),
                "{reason}\n{checked}"
            );
        }
        assert!(!checked.to_string().contains("not imported"), "{checked}");
        let (ok, refused) = run(
            &["import", path.to_str().unwrap(), library.to_str().unwrap()],
            "",
        );
        assert!(!ok && !refused["issues"][0].as_str().unwrap().is_empty());
        let left = std::fs::read_dir(&library).map_or(0, |rows| rows.count());
        assert_eq!(left, 0, "{refused}");
    }
    std::fs::remove_dir_all(&root).unwrap();
}

/// Many programs write an emoji in JSON as two escapes, which YAML refuses.
#[test]
fn requirement_28_a_json_scenario_with_escaped_letters_is_imported() {
    let root = room("escapes");
    let path = root.join("ghost.json");
    std::fs::write(
        &path,
        r#"{"id": "ghost", "title": "Ghost \ud83d\udc7b", "ruleset": "r", "starting_location": "p",
            "locations": [{"id": "p", "name": "P", "exits": []}], "party": [{"id": "a", "name": "A"}]}"#,
    )
    .unwrap();
    let library = root.join("library");
    let (ok, made) = run(
        &["import", path.to_str().unwrap(), library.to_str().unwrap()],
        "",
    );
    assert!(ok, "{made}");
    let held = document(&library.join(made["file"].as_str().unwrap()));
    assert_eq!(held["title"], "Ghost \u{1f47b}");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn requirement_28_a_pack_becomes_a_scenario_from_the_terminal() {
    let root = room("pack");
    let pack = root.join("pack");
    std::fs::create_dir_all(pack.join("Maps")).unwrap();
    std::fs::write(pack.join("Maps/keep.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    std::fs::write(pack.join("brief.txt"), "Lantern Ferry\nA cold wind.").unwrap();
    let (staging, scenarios) = (root.join("staging"), root.join("scenarios"));
    let request = json!({
        "staging_root": staging, "scenarios_dir": scenarios, "local_path": pack,
        "ruleset": "pack-rules", "provider": "scripted",
    });
    let (ok, scanned) = run(&["pack", "scan"], &request.to_string());
    assert!(ok, "{scanned}");
    let mut request = request;
    request["session"] = scanned["session"].clone();
    request["queue"] = scanned["queue"].clone();
    let (ok, made) = run(&["pack", "commit"], &request.to_string());
    assert!(ok, "{made}");
    let (ok, checked) = run(&["check", made["path"].as_str().unwrap()], "");
    assert!(ok, "{checked}");

    let (ok, refused) = run(&["pack", "commit"], "{}");
    assert!(!ok && refused["ok"] == json!(false), "{refused}");
    std::fs::remove_dir_all(&root).unwrap();
}
