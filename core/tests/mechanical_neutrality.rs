//! Tripwire for one game's names in code that serves every book.
//!
//! General Rust and Studio code may not decide anything by the name of a shipped
//! game, its family or its balances. Each file that still holds such a name is
//! listed here with the reason. A new name fails, and so does a listed name that
//! is gone, so the list only shrinks. The behavioural tests also exercise unseen
//! keys through the installed host. docs/mechanics-audit.md says when the `Older` rows go.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const NAMES: &str = "Brawn Finesse Insight Vision omen dicebound quorum storyteller fate_points retrieve_bonus stress fitd fifth fourth coc7 gurps d20 brp osr icrpg gumshoe amber fate ore tiny year-zero vampire-masquerade world-of-darkness lantern-struggle relay-compact contextbound ember-lite ash-ledger fogbound gutterlight-duel saltglass-parlour";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Why {
    /// Keeps an older save or file reading as it did. New books cannot reach it.
    Pinned,
    /// An ordinary word here, such as a die's name.
    Plain,
    /// Example content or tests. It decides no rule.
    Sample,
    /// One older game's rule, for books saved before a book held its own steps. No
    /// shipped or new book reaches it. It goes when those books stop opening (M6).
    Older,
}
use Why::{Older, Pinned, Plain, Sample};

const OLDER_TABLE: &str =
    "plays a rulebook saved before books held their steps, and the recorded older games";
const OLDER_FORM: &str = "makes a character for a rulebook saved without its own form";

#[rustfmt::skip]
const ALLOWED: &[(&str, Why, &str, &str)] = &[
    ("core/src/catalogue_play/ai/consequence.rs", Older, OLDER_TABLE, "omen"),
    ("core/src/catalogue_play/ai/context.rs", Older, OLDER_TABLE, "coc7 d20"),
    ("core/src/catalogue_play/ai/mod.rs", Older, OLDER_TABLE, "omen coc7"),
    ("core/src/catalogue_play/ai/turn.rs", Older, OLDER_TABLE, "omen"),
    ("core/src/catalogue_play/captain.rs", Older, OLDER_TABLE, "Finesse Insight"),
    ("core/src/catalogue_play/check.rs", Older, OLDER_TABLE, "storyteller"),
    ("core/src/catalogue_play/creation/form.rs", Older, OLDER_TABLE, "dicebound quorum storyteller fitd fifth fourth coc7 gurps d20 brp osr icrpg gumshoe amber fate ore tiny year-zero vampire-masquerade contextbound ember-lite"),
    ("core/src/catalogue_play/creation/mod.rs", Older, OLDER_TABLE, "dicebound quorum storyteller fitd fifth fourth gurps d20 osr icrpg gumshoe amber fate ore tiny"),
    ("core/src/catalogue_play/creation/plain.rs", Older, OLDER_TABLE, "fate_points stress contextbound"),
    ("core/src/catalogue_play/creation/points.rs", Older, OLDER_TABLE, "brp"),
    ("core/src/catalogue_play/debate.rs", Older, OLDER_TABLE, "quorum"),
    ("core/src/catalogue_play/desk.rs", Older, OLDER_TABLE, "Brawn Finesse Insight Vision omen quorum storyteller fate_points stress fifth d20 brp osr fate tiny"),
    ("core/src/catalogue_play/fight.rs", Older, OLDER_TABLE, "storyteller d20"),
    ("core/src/catalogue_play/forge.rs", Older, OLDER_TABLE, "Brawn Finesse Insight Vision"),
    ("core/src/catalogue_play/gate.rs", Older, OLDER_TABLE, "Vision omen d20"),
    ("core/src/catalogue_play/lines.rs", Older, OLDER_TABLE, "omen d20"),
    ("core/src/catalogue_play/live.rs", Older, OLDER_TABLE, "quorum"),
    ("core/src/catalogue_play/mod.rs", Older, OLDER_TABLE, "stress"),
    ("core/src/catalogue_play/omens.rs", Older, OLDER_TABLE, "omen d20"),
    ("core/src/catalogue_play/own_book.rs", Older, OLDER_TABLE, "quorum"),
    ("core/src/catalogue_play/playtest.rs", Older, OLDER_TABLE, "dicebound"),
    ("core/src/catalogue_play/pool.rs", Older, OLDER_TABLE, "Brawn Finesse Insight Vision omen dicebound"),
    ("core/src/catalogue_play/pool_blows.rs", Older, OLDER_TABLE, "omen d20"),
    ("core/src/catalogue_play/pool_moves.rs", Older, OLDER_TABLE, "omen d20"),
    ("core/src/catalogue_play/rolls.rs", Older, OLDER_TABLE, "storyteller stress fitd gumshoe amber"),
    ("core/src/catalogue_play/scene.rs", Older, OLDER_TABLE, "Vision"),
    ("core/src/catalogue_play/start.rs", Older, OLDER_TABLE, "quorum fate_points stress"),
    ("core/src/catalogue_play/talk.rs", Older, OLDER_TABLE, "omen"),
    ("core/src/catalogue_play/theater.rs", Older, OLDER_TABLE, "omen dicebound quorum storyteller coc7 d20 brp fate contextbound"),
    ("core/src/catalogue_play/view.rs", Older, OLDER_TABLE, "fate_points stress"),
    ("core/src/catalogues.rs", Pinned, "replays the shipped rules an older campaign is pinned to", "omen dicebound quorum storyteller fate_points retrieve_bonus stress fitd fifth fourth gurps d20 brp osr icrpg gumshoe amber fate ore tiny"),
    ("core/src/content.rs", Pinned, "reads the scenario section older table files use", "quorum"),
    ("core/src/executor.rs", Pinned, "an older book's roll instrument, refused in a book that names its sources", "storyteller"),
    ("core/src/migration.rs", Pinned, "field names of the older rule format it converts", "fate_points retrieve_bonus stress"),
    ("core/src/offers.rs", Pinned, "an older book's roll instrument, refused in a book that names its sources", "storyteller"),
    ("core/src/procedure_diagnose.rs", Pinned, "older formula names, and the refusal of older roll instruments", "storyteller fate_points retrieve_bonus stress"),
    ("core/src/provider.rs", Pinned, "field names of the older scenario format", "stress"),
    ("core/src/resolution.rs", Pinned, "the balance a strike read before a book could name one", "omen"),
    ("core/src/stats.rs", Pinned, "event kinds in recorded play logs", "omen"),
    ("studio/src/catalog.rs", Sample, "the shipped book a listing without one falls back to", "ember-lite"),
    ("studio/src/creation_check.rs", Older, OLDER_FORM, "dicebound quorum storyteller fitd fifth fourth coc7 gurps d20 brp osr icrpg gumshoe amber fate ore tiny contextbound ember-lite"),
    ("studio/src/creation_families.rs", Older, OLDER_FORM, "Brawn Finesse Insight Vision fate_points stress brp contextbound"),
    ("studio/src/demo.rs", Sample, "sample rows for the pictures of an empty app", "dicebound coc7 ember-lite"),
    ("studio/src/desk.rs", Older, "draws a table that sends its family, which a table played by steps never does", "Brawn Finesse Insight Vision omen dicebound quorum storyteller fourth coc7 d20 gumshoe fate contextbound ember-lite"),
    ("studio/src/dice/geometry.rs", Plain, "the name of a die shape", "d20"),
    ("studio/src/home.rs", Sample, "opens a shipped book as the example", "ember-lite"),
    ("studio/src/main.rs", Sample, "opens a shipped book as the example", "ember-lite"),
    ("studio/src/model/engine.rs", Older, "edits the engine settings an older book was saved with", "quorum"),
    ("studio/src/model/entities.rs", Older, "asks for `older_family`, which is empty in a book that plays by steps", "dicebound"),
    ("studio/src/model/files.rs", Sample, "the shipped book a new scenario starts from", "dicebound"),
    ("studio/src/model/kit.rs", Older, "asks for `older_family`, which is empty in a book that plays by steps", "storyteller"),
    ("studio/src/model/kit_rows.rs", Older, "asks for `older_family`, which is empty in a book that plays by steps", "storyteller"),
    ("studio/src/model/mod.rs", Sample, "the shipped books offered first", "dicebound ember-lite"),
    ("studio/src/model/rules_rail.rs", Older, "the dice looks of an older book, behind `older_family`", "omen"),
    ("studio/src/model/samples.rs", Sample, "sample rows for the pictures of an empty app", "ember-lite"),
    ("studio/src/model/tests.rs", Sample, "tests only", "Finesse dicebound quorum coc7 ember-lite"),
    ("studio/src/model/world.rs", Older, "the clocks tab, shown only while a rulebook has no steps", "stress"),
    ("studio/src/pictures.rs", Sample, "chooses the artwork of a shipped book", "dicebound quorum storyteller fitd fifth fourth coc7 gurps d20 brp osr icrpg gumshoe amber fate ore tiny year-zero vampire-masquerade world-of-darkness lantern-struggle relay-compact contextbound ember-lite"),
    ("studio/src/procedure_author.rs", Plain, "an example symbol the author can change", "omen"),
    ("studio/src/procedure_ui.rs", Plain, "an example balance in a starter action", "Insight"),
    ("studio/src/rulebook_model.rs", Plain, "the name of a die shape", "d20"),
    ("studio/src/rulebook_view.rs", Plain, "the name of a die shape", "d20"),
    ("studio/src/rules.rs", Older, "the dice looks of an older book, behind `older_family`", "omen dicebound"),
    ("studio/src/rules_catalog.rs", Older, "reads the engine settings an older book was saved with", "dicebound quorum d20"),
    ("studio/src/rules_engine.rs", Older, "asks for `older_family`, which is empty in a book that plays by steps", "dicebound quorum storyteller fitd fifth fourth gurps d20 brp osr icrpg gumshoe amber fate ore tiny"),
    ("studio/src/rules_kit.rs", Older, "asks for `older_family`, which is empty in a book that plays by steps", "storyteller"),
    ("studio/src/rules_world.rs", Plain, "the label of a climate's own number, which any book's steps may read", "Vision"),
    ("studio/src/scenario_author.rs", Older, "saves a person's lines, shown only while a rulebook has no steps", "Finesse Insight"),
    ("studio/src/table_designer.rs", Sample, "the sample seat the layout preview draws", "Brawn Finesse Vision dicebound quorum"),
    ("studio/src/welcome.rs", Sample, "opens a shipped scenario as the example", "dicebound"),
];

fn rust_files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
}

/// The first line each name is written on, outside comments and the test module.
fn names_in(source: &str) -> BTreeMap<&str, usize> {
    let names: BTreeSet<&str> = NAMES.split(' ').collect();
    let mut found = BTreeMap::new();
    let mut lines = source.lines().enumerate().peekable();
    while let Some((index, line)) = lines.next() {
        let text = line.trim();
        if text == "#[cfg(test)]"
            && lines
                .peek()
                .is_some_and(|(_, next)| next.contains("mod ") && next.trim_end().ends_with('{'))
        {
            break;
        }
        if text.starts_with("//") {
            continue;
        }
        for literal in line.split('"').skip(1).step_by(2) {
            if names.contains(literal) {
                found.entry(literal).or_insert(index + 1);
            }
        }
    }
    found
}

#[test]
fn catalogue_literals_stay_out_of_general_mechanics() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = vec![];
    for folder in ["core/src", "studio/src"] {
        rust_files(&root.join(folder), &mut files);
    }
    assert!(files.len() > 100, "the scan must reach the subfolders");
    let mut allowed: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (file, _, reason, names) in ALLOWED {
        assert!(!reason.is_empty(), "{file} needs a reason");
        let earlier = allowed.insert(*file, names.split(' ').collect());
        assert!(earlier.is_none(), "{file} is listed twice");
    }
    let mut problems = vec![];
    for path in files {
        let file = path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let source = std::fs::read_to_string(&path).unwrap();
        let mut listed = allowed.remove(file.as_str()).unwrap_or_default();
        for (name, line) in names_in(&source) {
            if !listed.remove(name) {
                problems.push(format!("{file}:{line} catalogue literal {name}"));
            }
        }
        for name in listed {
            problems.push(format!(
                "{file} no longer holds {name}: take it off the list"
            ));
        }
    }
    for file in allowed.keys() {
        problems.push(format!("{file} is gone: take it off the list"));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The rules a published book runs on hold no shipped game's rule of their own.
#[test]
fn the_shared_executor_waits_on_no_game() {
    for (file, why, _, _) in ALLOWED {
        if file.starts_with("core/src/") && !file.starts_with("core/src/catalogue_play/") {
            assert_eq!(*why, Pinned, "{file}");
        }
    }
}

#[test]
fn a_name_is_found_on_its_line_and_skipped_in_comments_and_tests() {
    let source =
        "// \"omen\"\nlet a = \"fine\";\nlet b = \"omen\";\n#[cfg(test)]\nmod tests {\n\"tiny\"\n}";
    assert_eq!(names_in(source), BTreeMap::from([("omen", 3)]));
}

/// Every shipped book plays by its own steps and makes characters by its own form, so
/// the `Older` rows decide nothing in a shipped game. A new book starts empty or as a
/// copy of one of these.
#[test]
fn no_shipped_book_waits_on_an_older_game() {
    let only_read = ["deathtodice", "ui-smoke-rites"];
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/rulesets");
    let mut seen = 0;
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let book: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let steps = book["procedures"]["procedures"].as_array();
        let plays = steps.is_some_and(|rows| !rows.is_empty());
        assert_eq!(plays, !only_read.contains(&name.as_str()), "{name}");
        // A blank-family book has no older game to fall back on.
        if plays && book["family"] != "blank" {
            assert!(book["creation"]["sections"].is_array(), "{name}");
        }
        seen += 1;
    }
    assert!(seen > 20, "{seen}");
}
