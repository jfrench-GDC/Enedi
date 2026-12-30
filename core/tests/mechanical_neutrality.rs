//! Tripwire for one game's names in code that serves every book.
//!
//! General Rust and Studio code may not decide anything by the name of a shipped
//! game, its family or its balances. Each file that still holds such a name is
//! listed here with the reason. A new name fails, and so does a listed name that
//! is gone, so the list only shrinks. The behavioural tests also exercise unseen
//! keys through the installed host. docs/mechanics-audit.md tracks the `Replace` rows.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const NAMES: &str = "Brawn Finesse Insight Vision omen dicebound quorum storyteller fate_points retrieve_bonus stress fitd fifth fourth coc7 gurps d20 brp osr icrpg gumshoe amber fate ore tiny year-zero vampire-masquerade world-of-darkness lantern-struggle relay-compact contextbound ember-lite ash-ledger";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Why {
    /// Keeps an older save or file reading as it did. New books cannot reach it.
    Pinned,
    /// An ordinary word here, such as a die's name.
    Plain,
    /// Example content or tests. It decides no rule.
    Sample,
    /// One game's rule still in code. It goes when that game is rebuilt as steps.
    Replace,
}
use Why::{Pinned, Plain, Replace, Sample};

#[rustfmt::skip]
const ALLOWED: &[(&str, Why, &str, &str)] = &[
    ("core/src/catalogue_play/ai/consequence.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "omen"),
    ("core/src/catalogue_play/ai/context.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "coc7 d20"),
    ("core/src/catalogue_play/ai/mod.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "omen coc7"),
    ("core/src/catalogue_play/ai/turn.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "omen"),
    ("core/src/catalogue_play/captain.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "Finesse Insight"),
    ("core/src/catalogue_play/check.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "storyteller"),
    ("core/src/catalogue_play/creation/form.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "dicebound quorum storyteller fitd fifth fourth coc7 gurps d20 brp osr icrpg gumshoe amber fate ore tiny year-zero vampire-masquerade contextbound ember-lite"),
    ("core/src/catalogue_play/creation/mod.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "dicebound quorum storyteller fitd fifth fourth gurps d20 osr icrpg gumshoe amber fate ore tiny"),
    ("core/src/catalogue_play/creation/plain.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "fate_points stress contextbound"),
    ("core/src/catalogue_play/creation/points.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "brp"),
    ("core/src/catalogue_play/debate.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "quorum"),
    ("core/src/catalogue_play/desk.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "Brawn Finesse Insight Vision omen quorum storyteller fate_points stress fifth d20 brp osr fate tiny"),
    ("core/src/catalogue_play/fight.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "storyteller d20"),
    ("core/src/catalogue_play/forge.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "Brawn Finesse Insight Vision"),
    ("core/src/catalogue_play/gate.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "Vision omen d20"),
    ("core/src/catalogue_play/lines.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "omen d20"),
    ("core/src/catalogue_play/live.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "quorum"),
    ("core/src/catalogue_play/mod.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "stress"),
    ("core/src/catalogue_play/omens.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "omen d20"),
    ("core/src/catalogue_play/own_book.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "quorum"),
    ("core/src/catalogue_play/playtest.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "dicebound"),
    ("core/src/catalogue_play/pool.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "Brawn Finesse Insight Vision omen dicebound"),
    ("core/src/catalogue_play/pool_blows.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "omen d20"),
    ("core/src/catalogue_play/pool_moves.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "omen d20"),
    ("core/src/catalogue_play/rolls.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "storyteller stress fitd gumshoe amber"),
    ("core/src/catalogue_play/scene.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "Vision"),
    ("core/src/catalogue_play/start.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "quorum fate_points stress"),
    ("core/src/catalogue_play/talk.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "omen"),
    ("core/src/catalogue_play/theater.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "omen dicebound quorum storyteller coc7 d20 brp fate contextbound"),
    ("core/src/catalogue_play/view.rs", Replace, "plays a shipped game by its own code until that game is rebuilt as steps", "fate_points stress"),
    ("core/src/catalogues.rs", Pinned, "replays the shipped rules an older campaign is pinned to", "omen dicebound quorum storyteller fate_points retrieve_bonus stress fitd fifth fourth gurps d20 brp osr icrpg gumshoe amber fate ore tiny"),
    ("core/src/content.rs", Pinned, "reads the scenario section older table files use", "quorum"),
    ("core/src/executor.rs", Pinned, "an older book's roll instrument, refused in a book that names its sources", "storyteller"),
    ("core/src/migration.rs", Pinned, "field names of the older rule format it converts", "fate_points retrieve_bonus stress"),
    ("core/src/offers.rs", Pinned, "an older book's roll instrument, refused in a book that names its sources", "storyteller"),
    ("core/src/procedure_diagnose.rs", Pinned, "older formula names, and the refusal of older roll instruments", "storyteller fate_points retrieve_bonus stress"),
    ("core/src/provider.rs", Pinned, "field names of the older scenario format", "stress"),
    ("core/src/resolution.rs", Pinned, "the balance a strike read before a book could name one", "omen"),
    ("core/src/stats.rs", Pinned, "event kinds in recorded play logs", "omen"),
    ("studio/src/cards.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "Brawn"),
    ("studio/src/catalog.rs", Sample, "the shipped book a listing without one falls back to", "ember-lite"),
    ("studio/src/creation_check.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "dicebound quorum storyteller fitd fifth fourth coc7 gurps d20 brp osr icrpg gumshoe amber fate ore tiny contextbound ember-lite"),
    ("studio/src/creation_families.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "Brawn Finesse Insight Vision fate_points stress brp contextbound"),
    ("studio/src/demo.rs", Sample, "sample rows for the pictures of an empty app", "dicebound coc7 ember-lite"),
    ("studio/src/desk.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "Brawn Finesse Insight Vision omen dicebound quorum storyteller fourth coc7 d20 gumshoe fate contextbound ember-lite"),
    ("studio/src/dice/geometry.rs", Plain, "the name of a die shape", "d20"),
    ("studio/src/home.rs", Sample, "opens a shipped book as the example", "ember-lite"),
    ("studio/src/main.rs", Sample, "opens a shipped book as the example", "ember-lite"),
    ("studio/src/model/dice.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "Brawn Finesse Insight Vision"),
    ("studio/src/model/engine.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "quorum"),
    ("studio/src/model/entities.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "dicebound"),
    ("studio/src/model/files.rs", Sample, "the shipped book a new scenario starts from", "dicebound ember-lite"),
    ("studio/src/model/kit.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "storyteller"),
    ("studio/src/model/kit_rows.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "Brawn storyteller"),
    ("studio/src/model/mod.rs", Sample, "the shipped books offered first", "dicebound ember-lite"),
    ("studio/src/model/rules_rail.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "omen"),
    ("studio/src/model/samples.rs", Sample, "sample rows for the pictures of an empty app", "ember-lite"),
    ("studio/src/model/tests.rs", Sample, "tests only", "Finesse dicebound quorum coc7 ember-lite"),
    ("studio/src/model/world.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "stress"),
    ("studio/src/pictures.rs", Sample, "chooses the artwork of a shipped book", "dicebound quorum storyteller fitd fifth fourth coc7 gurps d20 brp osr icrpg gumshoe amber fate ore tiny year-zero vampire-masquerade world-of-darkness lantern-struggle relay-compact contextbound ember-lite"),
    ("studio/src/procedure_author.rs", Plain, "an example symbol the author can change", "omen"),
    ("studio/src/procedure_ui.rs", Plain, "an example balance in a starter action", "Insight"),
    ("studio/src/rulebook_model.rs", Plain, "the name of a die shape", "d20"),
    ("studio/src/rulebook_view.rs", Plain, "the name of a die shape", "d20"),
    ("studio/src/rules.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "omen dicebound fifth fourth gurps d20 osr icrpg ore tiny"),
    ("studio/src/rules_catalog.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "dicebound quorum d20"),
    ("studio/src/rules_engine.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "dicebound quorum storyteller fitd fifth fourth gurps d20 brp osr icrpg gumshoe amber fate ore tiny"),
    ("studio/src/rules_kit.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "storyteller"),
    ("studio/src/rules_world.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "Vision"),
    ("studio/src/scenario_author.rs", Replace, "an editor or desk rule for one family, until that family's games are rebuilt as steps", "Finesse Insight"),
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
