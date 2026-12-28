//! Requirement 28: one reader and one writer for a scenario file.

use enedi_core::content;
use enedi_core::scenario_file::{
    copy, export, import, read, write, Expect, Source, CHANGED, TAKEN,
};
use serde_json::{json, Value};
use std::path::PathBuf;

const SCENE: &str = "id: quay
title: The Quay
ruleset: harbour
starting_location: quay
author: R. Hale
journal_file: quay_journal.yaml
locations:
- {id: quay, name: The Quay, exits: []}
";
const JOURNAL: &str = "journal:
- {id: landfall, title: Landfall, text: You came by night., unlock: {on: start}}
";

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("enedi-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn both() -> Source {
    Source {
        text: SCENE.into(),
        journal: Some(("quay_journal.yaml".into(), JOURNAL.into())),
    }
}

fn names(dir: &PathBuf) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn requirement_28_a_save_changes_both_files_or_neither() {
    let dir = folder("scenario-both");
    let path = dir.join("quay.yaml");
    let first = write(&path, &both(), Expect::New).unwrap();
    assert_eq!(read(&path).unwrap().revision(), first);
    assert_eq!(write(&path, &both(), Expect::New).unwrap_err(), TAKEN);

    // The importer refuses a journal entry that waits on a place this file lacks.
    let mut broken = both();
    broken.text = SCENE.replace("The Quay\nruleset", "Renamed\nruleset");
    broken.journal.as_mut().unwrap().1 =
        JOURNAL.replace("{on: start}", "{on: enter, location: nowhere}");
    let said = write(&path, &broken, Expect::Revision(&first)).unwrap_err();
    assert!(
        said.contains("nowhere") || said.contains("journal"),
        "{said}"
    );
    assert_eq!(read(&path).unwrap(), both());

    // The scenario cannot be replaced, so the journal goes back too.
    let blocked = dir.join("blocked.yaml");
    std::fs::create_dir(&blocked).unwrap();
    std::fs::write(blocked.join("keep"), "x").unwrap();
    let mut other = both();
    other.text = SCENE.replace("quay_journal", "blocked_journal");
    other.journal.as_mut().unwrap().0 = "blocked_journal.yaml".into();
    assert!(write(&blocked, &other, Expect::New).is_err());
    assert_eq!(
        names(&dir),
        ["blocked.yaml", "quay.yaml", "quay_journal.yaml"]
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn requirement_28_a_stale_draft_is_refused_when_either_file_moved() {
    let dir = folder("scenario-stale");
    let path = dir.join("quay.yaml");
    let first = write(&path, &both(), Expect::New).unwrap();
    std::fs::write(
        dir.join("quay_journal.yaml"),
        JOURNAL.replace("by night", "at dawn"),
    )
    .unwrap();
    assert_eq!(
        write(&path, &both(), Expect::Revision(&first)).unwrap_err(),
        CHANGED
    );
    assert!(read(&path).unwrap().journal.unwrap().1.contains("at dawn"));

    // Leaving the journal out keeps the one on disk and still checks it.
    let now = read(&path).unwrap().revision();
    let next = Source::new(SCENE.replace("title: The Quay", "title: The Long Quay"));
    write(&path, &next, Expect::Revision(&now)).unwrap();
    let kept = read(&path).unwrap();
    assert!(kept.text.contains("The Long Quay"));
    assert!(kept.journal.unwrap().1.contains("at dawn"));

    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        write(&path, &both(), Expect::Revision(&now)).unwrap_err(),
        CHANGED,
        "a deleted scenario is not brought back by an old draft"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn requirement_28_a_journal_name_cannot_leave_the_folder() {
    let dir = folder("scenario-escape");
    let path = dir.join("quay.yaml");
    for name in ["../out.yaml", "/tmp/out.yaml", "quay.yaml", "other.yaml"] {
        let mut next = both();
        if name != "other.yaml" {
            next.text = SCENE.replace("quay_journal.yaml", name);
        }
        next.journal.as_mut().unwrap().0 = name.into();
        assert!(write(&path, &next, Expect::New).is_err(), "{name}");
    }
    assert!(names(&dir).is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn requirement_28_text_in_hand_reads_the_same_as_the_file() {
    let dir = folder("scenario-parts");
    let path = dir.join("quay.yaml");
    write(&path, &both(), Expect::New).unwrap();
    let file: Value =
        serde_json::from_str(&content::import_scenario_file(path.to_str().unwrap())).unwrap();
    let parts: Value =
        serde_json::from_str(&content::import_scenario_parts(SCENE, Some(JOURNAL))).unwrap();
    assert_eq!(file["ok"], true, "{file}");
    assert_eq!(file, parts);
    assert_eq!(parts["document"]["journal"][0]["id"], "landfall");
    let missing: Value =
        serde_json::from_str(&content::import_scenario_parts(SCENE, None)).unwrap();
    assert_eq!(
        missing["ok"], false,
        "a journal that was not sent is not dropped"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn requirement_28_a_copy_keeps_every_field_the_journal_and_the_files() {
    let scenarios = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/scenarios");
    let dir = folder("scenario-copy");
    for file in ["nightmare_dicebound.yaml", "minster_journal.yaml"] {
        std::fs::copy(scenarios.join(file), dir.join(file)).unwrap();
    }
    std::fs::create_dir(dir.join("nightmare_dicebound.art")).unwrap();
    std::fs::write(dir.join("nightmare_dicebound.art/cover.png"), "cover").unwrap();
    let ask = json!({
        "file": "nightmare_dicebound.yaml", "id": "Night copy", "title": "Night copy",
        "credit": {"designer": "Kept", "author": "R. Hale", "publisher": "", "developer": ""},
    });
    let made = copy(&dir, &ask).unwrap();
    assert_eq!(made["file"], "night-copy.yaml", "{made}");
    let document = |file: &str| -> Value {
        let path = dir.join(file);
        let report: Value =
            serde_json::from_str(&content::import_scenario_file(path.to_str().unwrap())).unwrap();
        assert_eq!(report["ok"], true, "{report}");
        report["document"].clone()
    };
    let mut before = document("nightmare_dicebound.yaml");
    let mut after = document("night-copy.yaml");
    assert_eq!(after["id"], "night-copy");
    assert_eq!(after["title"], "Night copy");
    assert_eq!(after["designer"], "Kept");
    assert_eq!(after["author"], "R. Hale");
    assert_eq!(after["art"], "night-copy.yaml|cover.png");
    assert_ne!(after["built_in"], true, "a copy can be edited");
    assert!(!after["journal"].as_array().unwrap().is_empty());
    for document in [&mut before, &mut after] {
        for key in [
            "id",
            "title",
            "designer",
            "author",
            "publisher",
            "developer",
            "built_in",
            "journal_file",
        ] {
            document.as_object_mut().unwrap().remove(key);
        }
    }
    let moved = before
        .to_string()
        .replace("nightmare_dicebound.yaml|", "night-copy.yaml|");
    assert_eq!(after, serde_json::from_str::<Value>(&moved).unwrap());
    assert_eq!(
        std::fs::read(dir.join("night-copy.art/cover.png")).unwrap(),
        b"cover"
    );
    assert!(!made["missing"]
        .as_array()
        .unwrap()
        .contains(&json!("cover.png")));
    assert_eq!(copy(&dir, &ask).unwrap()["file"], "night-copy-2.yaml");

    // The importer refuses this source, so its copy leaves no files behind.
    std::fs::write(dir.join("odd.yaml"), SCENE.replace("ruleset:", "rulest:")).unwrap();
    std::fs::write(dir.join("quay_journal.yaml"), JOURNAL).unwrap();
    std::fs::create_dir(dir.join("odd.art")).unwrap();
    std::fs::write(dir.join("odd.art/a.png"), "a").unwrap();
    let was = names(&dir);
    assert!(copy(&dir, &json!({"file": "odd.yaml", "id": "odd-copy"})).is_err());
    assert_eq!(names(&dir), was);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn requirement_28_an_export_comes_back_the_same_in_yaml_and_json() {
    let scenarios = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/scenarios");
    let dir = folder("scenario-export");
    let (library, out) = (dir.join("library"), dir.join("out"));
    std::fs::create_dir_all(&library).unwrap();
    for file in ["nightmare_dicebound.yaml", "minster_journal.yaml"] {
        std::fs::copy(scenarios.join(file), library.join(file)).unwrap();
    }
    std::fs::create_dir(library.join("nightmare_dicebound.art")).unwrap();
    std::fs::write(library.join("nightmare_dicebound.art/cover.png"), "cover").unwrap();
    let document = |path: PathBuf| -> Value {
        let report: Value =
            serde_json::from_str(&content::import_scenario_file(path.to_str().unwrap())).unwrap();
        assert_eq!(report["ok"], true, "{report}");
        report["document"].clone()
    };
    let mut original = document(library.join("nightmare_dicebound.yaml"));
    original.as_object_mut().unwrap().remove("journal_file");
    original.as_object_mut().unwrap().remove("built_in");
    let id = original["id"].as_str().unwrap().to_string();
    for encoding in ["yaml", "json"] {
        let path = export(&library, "nightmare_dicebound.yaml", encoding, &out).unwrap();
        let shelf = dir.join(format!("again-{encoding}"));
        let back = import(&shelf, &json!({"path": path})).unwrap();
        assert_eq!(back["id"], id.as_str(), "the id is kept: {back}");
        let file = format!("{id}.yaml");
        let mut again = document(shelf.join(&file));
        again.as_object_mut().unwrap().remove("built_in");
        let moved = original
            .to_string()
            .replace("nightmare_dicebound.yaml|", &format!("{file}|"));
        assert_eq!(again, serde_json::from_str::<Value>(&moved).unwrap());
        assert_eq!(
            std::fs::read(shelf.join(format!("{id}.art/cover.png"))).unwrap(),
            b"cover"
        );
        assert!(!back["missing"]
            .as_array()
            .unwrap()
            .contains(&json!("cover.png")));
    }
    assert!(export(&library, "nightmare_dicebound.yaml", "xml", &out).is_err());
    assert_eq!(
        names(&out),
        ["nightmare_dicebound", "nightmare_dicebound-2"]
    );

    let odd = dir.join("odd.json");
    std::fs::write(&odd, r#"{"id": "odd", "title": "Odd", "wether": "fog"}"#).unwrap();
    let said = import(&library, &json!({"path": odd})).unwrap_err();
    assert!(
        said.contains("/wether"),
        "the refusal names the field: {said}"
    );
    assert!(!library.join("odd.yaml").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}
