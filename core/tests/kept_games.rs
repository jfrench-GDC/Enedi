//! Every game that an earlier release played still opens here, shows what it showed
//! then, and goes on. `docs/save-versions.md` says how a release's games are kept.

use std::path::{Path, PathBuf};

use enedi_core::store::SCHEMA_VERSION;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

#[path = "support/kept.rs"]
mod kept;
use kept::{folder, Table, Told, GM};

/// What a page shows differently on purpose since a release: its game, where, and why.
const CHANGED: [(&str, &str, &str); 3] = [
    (
        "build-374/night-dock",
        "/ada/pc/name",
        "a person is shown by name, not by id",
    ),
    (
        "build-374/night-dock",
        "/bram/pc/name",
        "a person is shown by name, not by id",
    ),
    (
        "build-395/ember-hollow",
        "/gm/procedure_prompt",
        "a player's own choice is no longer a question to the GM",
    ),
];

/// The folders that hold one kept game each, by release.
fn games() -> Vec<PathBuf> {
    let inside = |folder: &Path| -> Vec<PathBuf> {
        let entries = std::fs::read_dir(folder).unwrap();
        entries.map(|entry| entry.unwrap().path()).collect()
    };
    let mut found: Vec<PathBuf> = inside(&folder())
        .iter()
        .filter(|release| release.is_dir() && !release.ends_with("games"))
        .flat_map(|release| inside(release))
        .collect();
    found.sort();
    found
}

fn copy(from: &Path, to: &Path) {
    if from.is_dir() {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            copy(&entry.path(), &to.join(entry.file_name()));
        }
    } else {
        std::fs::copy(from, to).unwrap();
    }
}

/// What `is` lost of `was`. A page may gain things, so a new field is no loss.
fn lost(was: &Value, is: &Value, at: &str, found: &mut Vec<String>) {
    match (was, is) {
        (Value::Object(was), Value::Object(now)) => {
            for (name, value) in was {
                let missing = Value::Null;
                let now = now.get(name).unwrap_or(&missing);
                lost(value, now, &format!("{at}/{name}"), found);
            }
        }
        (Value::Array(was), Value::Array(now)) if was.len() == now.len() => {
            for (row, (was, now)) in was.iter().zip(now).enumerate() {
                lost(was, now, &format!("{at}/{row}"), found);
            }
        }
        _ if was == is => {}
        _ => found.push(format!("{at} was {was} and is {is}")),
    }
}

/// Open one kept game, compare it, play on, and open it once more.
fn goes_on(game: &Path, work: &Path) -> Result<(), String> {
    copy(game, work);
    let told = std::fs::read(work.join("told.json")).map_err(|err| err.to_string())?;
    let told: Told = serde_json::from_slice(&told).map_err(|err| err.to_string())?;
    let host = Path::new(env!("CARGO_BIN_EXE_enedi_host"));
    let (content, save) = (work.join("content"), work.join("save.sqlite"));
    let open = || -> Result<Table, String> {
        let mut table = Table::open(host, &content, &told.scenario, &save)?;
        table.people = told.people.clone();
        Ok(table)
    };
    let same = |was: &_, table: &mut Table, when: &str| -> Result<(), String> {
        let is = table.shown(&told.seats)?;
        let (was, is) = (serde_json::json!(was), serde_json::json!(is));
        let mut found = vec![];
        lost(&was, &is, "", &mut found);
        found.retain(|fault| {
            !CHANGED.iter().any(|(name, at, _)| {
                game.ends_with(name) && fault.starts_with(&format!("{at} was "))
            })
        });
        match found.is_empty() {
            true => Ok(()),
            false => Err(format!("{when}:\n  {}", found.join("\n  "))),
        }
    };
    let after = {
        let mut table = open()?;
        same(&told.shown, &mut table, "opened, it is not as it was left")?;
        for step in &told.next {
            table.does(step)?;
        }
        let state = table.state(GM)?;
        for (at, wanted) in &told.then {
            let is = state.pointer(at);
            if is != Some(wanted) {
                return Err(format!("played on, {at} is {is:?} and not {wanted}"));
            }
        }
        table.shown(&told.seats)?
    };
    let mut table = open()?;
    same(&after, &mut table, "opened a second time")
}

#[test]
fn every_kept_game_opens_as_it_was_left_and_goes_on() {
    let work = std::env::temp_dir().join(format!("enedi-kept-{}", std::process::id()));
    let mut faults = vec![];
    let games = games();
    assert!(!games.is_empty(), "no kept game");
    for (number, game) in games.iter().enumerate() {
        if let Err(why) = goes_on(game, &work.join(number.to_string())) {
            faults.push(format!("{}: {why}", game.display()));
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// A change of the save's form is tried on real saves of the form before it, because
/// those are kept already. This asks for one of the new form, for the change after it.
#[test]
fn the_newest_form_of_a_save_is_among_the_kept_ones() {
    let forms: Vec<i64> = games()
        .iter()
        .map(|game| {
            let save = game.join("save.sqlite");
            let conn = Connection::open_with_flags(save, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            conn.query_row("PRAGMA user_version", [], |row| row.get(0))
                .unwrap()
        })
        .collect();
    assert!(
        forms.contains(&i64::from(SCHEMA_VERSION)),
        "no kept save has form {SCHEMA_VERSION}. Keep one: see docs/save-versions.md"
    );
}
