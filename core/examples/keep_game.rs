//! Keep a game that a release played, so that later versions are tried on it.
//!
//!   keep_game HOST ENGINE RELEASE [GAME ...]
//!
//! HOST is the release's `enedi_host`, ENGINE its `engine` folder and RELEASE its name,
//! such as `build-446`. Each game in `core/tests/kept/games` is played on that host and
//! its save is written to `core/tests/kept/RELEASE/GAME`. See `docs/save-versions.md`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{json, Value};

#[path = "../tests/support/kept.rs"]
mod kept;
use kept::{folder, Step, Table, Told, GM};

/// A game to play: `core/tests/kept/games/<name>.json`.
#[derive(Deserialize)]
struct Game {
    /// Its file in the release's own content, or beside this list when it is ours.
    scenario: String,
    ruleset: String,
    seats: Vec<String>,
    play: Vec<Step>,
    /// What is done with the save after it was opened again.
    next: Vec<Step>,
    /// What the GM's page then shows, by JSON pointer.
    then: BTreeMap<String, Value>,
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::copy(from, to).unwrap_or_else(|err| panic!("{}: {err}", from.display()));
}

/// Everybody sits down: the GM, then one browser for each seat.
fn seat(table: &mut Table, seats: &[String]) -> Result<(), String> {
    table.state(GM)?;
    for seat in seats {
        table.state(seat)?;
        table.does(&Step {
            who: seat.clone(),
            path: "/api/seats/claim".into(),
            body: json!({"seat": seat}),
        })?;
    }
    Ok(())
}

/// The save in one file, without the log that SQLite keeps beside it.
fn in_one_file(save: &Path) -> rusqlite::Result<()> {
    let conn = rusqlite::Connection::open(save)?;
    conn.query_row("PRAGMA journal_mode=DELETE", [], |_| Ok(()))?;
    conn.execute_batch("VACUUM")
}

fn keep(host: &Path, engine: &Path, release: &str, name: &str) -> Result<PathBuf, String> {
    let games = folder().join("games");
    let list = std::fs::read(games.join(format!("{name}.json"))).map_err(|err| err.to_string())?;
    let game: Game = serde_json::from_slice(&list).map_err(|err| err.to_string())?;
    // Our own games lie beside their list. A shipped one is taken as the release had it.
    let own = games.join(name);
    let source = if own.is_dir() { &own } else { engine };
    let to = folder().join(release).join(name);
    let _ = std::fs::remove_dir_all(&to);
    for file in [
        format!("scenarios/{}", game.scenario),
        format!("rulesets/{}.json", game.ruleset),
    ] {
        copy(&source.join(&file), &to.join("content").join(&file));
    }
    let work = std::env::temp_dir().join(format!("enedi-keep-{}", std::process::id()));
    std::fs::create_dir_all(&work).map_err(|err| err.to_string())?;
    let save = work.join("save.sqlite");
    let (people, shown) = {
        let mut table = Table::open(host, &to.join("content"), &game.scenario, &save)?;
        seat(&mut table, &game.seats)?;
        for step in &game.play {
            table.does(step)?;
        }
        let shown = table.shown(&game.seats)?;
        (table.people.clone(), shown)
    };
    in_one_file(&save).map_err(|err| err.to_string())?;
    copy(&save, &to.join("save.sqlite"));
    let _ = std::fs::remove_dir_all(&work);
    let told = Told {
        release: release.into(),
        scenario: game.scenario,
        seats: game.seats,
        next: game.next,
        then: game.then,
        people,
        shown,
    };
    let text = serde_json::to_string_pretty(&told).map_err(|err| err.to_string())?;
    std::fs::write(to.join("told.json"), text + "\n").map_err(|err| err.to_string())?;
    Ok(to)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [host, engine, release, games @ ..] = &args[..] else {
        eprintln!("keep_game HOST ENGINE RELEASE [GAME ...]");
        std::process::exit(2);
    };
    let host = PathBuf::from(host).canonicalize().expect("the host");
    let engine = PathBuf::from(engine).canonicalize().expect("the engine");
    let mut games = games.to_vec();
    if games.is_empty() {
        let lists = std::fs::read_dir(folder().join("games")).unwrap();
        games = lists
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .map(|path| path.file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        games.sort();
    }
    let mut failed = false;
    for name in &games {
        match keep(&host, &engine, release, name) {
            Ok(to) => println!("{}", to.display()),
            Err(why) => {
                failed = true;
                let _ = std::fs::remove_dir_all(folder().join(release).join(name));
                eprintln!("{name}: {why}");
            }
        }
    }
    std::process::exit(i32::from(failed));
}
