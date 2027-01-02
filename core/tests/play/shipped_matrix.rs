//! Every shipped rulebook on the real table program.
//!
//! Each book is played over HTTP by two players and a GM: a success, a miss, a
//! refusal, a question left open while the program is killed, a command sent twice,
//! and a table opened again. A book that is only for reading is named in `READ_ONLY`.
//! A new book that is in neither list, or that a table cannot play by its own rules,
//! fails here.

use std::collections::BTreeMap;

use rusqlite::Connection;
use serde_json::{json, Value};

use crate::program::{Desk, Place, Program, GUEST, HOST};
use crate::table::*;

/// The action that is tried in each book. All of them end in a success or a miss.
pub const PLAYED: [(&str, &str); 28] = [
    ("amber", "contest"),
    ("ash-ledger", "check-1"),
    ("brp", "test"),
    ("coc7", "test"),
    ("contextbound", "overcome"),
    ("d20", "check"),
    ("dicebound", "attempt"),
    ("ember-lite", "test"),
    ("fate", "overcome"),
    ("fifth", "check"),
    ("fitd", "act"),
    ("fogbound", "search"),
    ("fourth", "skill"),
    ("gumshoe", "test"),
    ("gurps", "test"),
    ("gutterlight-duel", "reach"),
    ("icrpg", "attempt"),
    ("lamplighters", "light"),
    ("lantern-struggle", "survey"),
    ("ore", "test"),
    ("osr", "chance"),
    ("quorum", "test"),
    ("relay-compact", "test"),
    ("storyteller", "test"),
    ("tiny", "test"),
    ("vampire-masquerade", "test"),
    ("world-of-darkness", "test"),
    ("year-zero", "test"),
];
/// Books whose action asks nothing before it rolls.
const AT_ONCE: [&str; 4] = ["ash-ledger", "fogbound", "lamplighters", "lantern-struggle"];
/// Books with a look and notes and no rules of their own.
const READ_ONLY: [&str; 2] = ["deathtodice", "ui-smoke-rites"];

/// What has to be pressed before the tried action opens.
pub fn first(game: &str) -> &'static [&'static str] {
    if game == "dicebound" {
        &["round"]
    } else {
        &[]
    }
}

pub fn played(game: &str) -> &'static str {
    PLAYED
        .iter()
        .find(|row| row.0 == game)
        .expect("a played book")
        .1
}

#[test]
fn every_shipped_book_is_played_or_only_read() {
    let mut books: Vec<String> = vec![];
    for file in std::fs::read_dir(engine_folder().join("rulesets")).expect("the shipped books") {
        let file = file.expect("a book").path();
        if file.extension().is_some_and(|kind| kind == "json") {
            books.push(file.file_stem().expect("a name").to_string_lossy().into());
        }
    }
    books.sort();
    let mut named: Vec<&str> = PLAYED.iter().map(|row| row.0).chain(READ_ONLY).collect();
    named.sort();
    assert_eq!(books, named);
    for game in READ_ONLY {
        let rules = &shipped_book(game)["procedures"]["procedures"];
        assert!(!rules.truthy(), "{game}");
    }
    for (game, action) in PLAYED {
        let book = shipped_book(game);
        let row = by_id(&book["procedures"]["procedures"], action);
        assert!(row.on("player_action"), "{game}");
        assert!(
            row["outputs"]
                .rows()
                .iter()
                .any(|out| out["name"] == "success"),
            "{game}"
        );
    }
}

/// Two players and the GM at one table, which can be killed and opened again.
struct Played {
    game: &'static str,
    seed: usize,
    place: Place,
    program: Option<Program>,
    desks: BTreeMap<&'static str, Desk>,
    count: usize,
}

impl Played {
    fn new(game: &'static str, seed: usize) -> Played {
        let given = cast(game).or(json!([{"sheet": {}}]));
        let sheets = ["ada", "bo"].iter().enumerate().map(|(at, seat)| {
            let sheet = &given[at % given.len()]["sheet"];
            merged(sheet, json!({"id": seat, "name": title(seat)}))
        });
        let scenario = json!({
            "id": "cellar", "title": "The Cellar", "ruleset": game, "starting_location": "cellar",
            "locations": [{"id": "cellar", "name": "The Cellar", "description": "Cold stone."}],
            "party": sheets.collect::<Vec<_>>(),
            "facts": [{"id": "trap", "text": "The floor is false.", "gm_only": true, "known_by": []}],
        });
        let desks = [("ada", GUEST), ("bo", GUEST), ("gm", HOST)];
        let mut table = Played {
            game,
            seed,
            place: Place::new(game, &scenario.to_string()),
            program: None,
            desks: desks
                .into_iter()
                .map(|(who, key)| (who, Desk::new("", key)))
                .collect(),
            count: 0,
        };
        table.open();
        for seat in ["ada", "bo"] {
            let desk = &table.desks[seat];
            let (status, state) = desk.post("/api/seats/claim", json!({"seat": seat}));
            assert_eq!(status, 200, "{state}");
            if state.get_or("character_choice", Value::Null).truthy() {
                let (status, state) =
                    desk.post("/api/character/choose", json!({"mode": "written"}));
                assert_eq!(status, 200, "{game}: {state}");
            }
        }
        table
    }

    fn open(&mut self) {
        let program = self
            .place
            .open(&[("ENEDI_CATALOG_SEED", &self.seed.to_string())]);
        for desk in self.desks.values() {
            desk.moved_to(&program.address);
        }
        self.program = Some(program);
    }

    /// Kill the program. It must not have started another one.
    fn close(&mut self) {
        let Some(program) = self.program.take() else {
            return;
        };
        let pid = program.pid();
        if let Ok(children) = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")) {
            assert_eq!(children.trim(), "", "{} started another program", self.game);
        }
    }

    fn press_as(&mut self, seat: &str, action: &str) -> (u16, Value) {
        self.count += 1;
        self.desks[seat].press(action, &format!("{seat}-{}", self.count), json!({}))
    }

    fn press(&mut self, action: &str) -> Value {
        let (status, state) = self.press_as("ada", action);
        assert_eq!(status, 200, "{}: {state}", self.game);
        state
    }

    /// What each desk shows, without the address of the table.
    fn everyone(&self) -> Value {
        object(self.desks.iter().map(|(who, desk)| {
            let mut state = desk.state();
            state.drop_or("join_url", Value::Null);
            state.drop_or("desk_port", Value::Null);
            (who.to_string(), state)
        }))
    }

    fn file(&self) -> Connection {
        Connection::open(self.place.save()).expect("the save")
    }

    /// The campaign as the file has it: dice, hidden numbers and all.
    fn saved(&self) -> Value {
        let ask = "SELECT state FROM session_host WHERE campaign_id='table'";
        let state: String = self
            .file()
            .query_row(ask, [], |row| row.get(0))
            .expect("the campaign");
        let state: Value = serde_json::from_str(&state).expect("the campaign");
        state["campaigns"]["table"].clone()
    }

    /// The commands that changed the game. A refusal is kept too, as an answer to its own id.
    fn settled(&self) -> Vec<(String, Value)> {
        let file = self.file();
        let ask = "SELECT id, body FROM session_command WHERE kind='receipts' ORDER BY rowid";
        let mut ask = file.prepare(ask).expect("the commands");
        let rows = ask.query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)));
        let rows = rows.expect("the commands").map(|row| {
            let (id, body) = row.expect("a command");
            (id, serde_json::from_str::<Value>(&body).expect("a command"))
        });
        rows.filter(|(_, body)| body.get_or("kind", Value::Null) != "refusal")
            .collect()
    }

    /// One seed always answers alike, and the next one answers otherwise. A book
    /// without dice misses only that way.
    fn pick(&self, state: &Value) -> String {
        let found = answers(state);
        found[self.seed % found.len()].clone()
    }

    /// Press the book's action and answer what it asks. With `stop`, the program is
    /// killed while the first question is open.
    fn play(&mut self, stop: bool) {
        let game = self.game;
        for action in first(game) {
            let mut state = self.press(action);
            while !answers(&state).is_empty() {
                state = self.press(&self.pick(&state));
            }
        }
        let mut state = self.press(played(game));
        let asked = !answers(&state).is_empty();
        assert_ne!(asked, AT_ONCE.contains(&game), "{game}");
        if stop && asked {
            let (before, kept) = (self.everyone(), self.saved());
            self.close();
            self.open();
            assert_eq!(self.everyone(), before, "{game}");
            assert_eq!(self.saved(), kept, "{game}");
            // The question is Ada's alone.
            assert!(answers(&before["bo"]).is_empty());
            assert_eq!(self.press_as("bo", &answers(&state)[0]).0, 400);
            assert_eq!(self.saved(), kept, "{game}");
        }
        while !answers(&state).is_empty() {
            let command = format!("last-{}", self.count);
            self.count += 1;
            let (status, next) = self.desks["ada"].press(&self.pick(&state), &command, json!({}));
            assert_eq!(status, 200, "{game}: {next}");
            state = next;
        }
    }

    /// Whether the action came off, by its own result.
    fn ended(&self) -> bool {
        let rows = self.settled();
        let applied = &rows.last().expect("a command").1["applied"];
        let came_off = applied["outputs"]["success"].truthy();
        assert_eq!(
            applied["receipt"]["resolution"]["hit"], came_off,
            "{}",
            self.game
        );
        came_off
    }

    /// The game that the seed made. A command's own name is in what it made, and two
    /// runs number theirs alike.
    fn made(&self) -> Value {
        let mut kept = self.saved();
        for aside in ["command_log", "trace"] {
            kept["session"].drop_or(aside, Value::Null);
        }
        json!([kept["progress"], kept["session"], kept["last_rolls"]])
    }

    /// What a seat may not press changes nothing and rolls nothing.
    fn refuses(&mut self) {
        let game = self.game;
        let (before, kept, told) = (self.everyone(), self.saved(), self.settled());
        let rows = before["ada"]["authored"]["actions"].rows().iter();
        let shut = rows
            .filter(|row| row.on("blocked"))
            .map(|row| row["id"].s())
            .take(3);
        for action in ["no-such-rule"].into_iter().chain(shut) {
            let (status, state) = self.press_as("ada", action);
            assert!(status == 400 && state.on("error"), "{game}: {action}");
        }
        // Bo cannot act for Ada, whatever the request says.
        let forged = json!({
            "type": "play", "procedure": "no-such-rule", "actor": "ada", "command_id": "forged",
        });
        assert_eq!(self.desks["bo"].post("/api/act", forged).0, 400);
        assert_eq!(self.saved(), kept, "{game}");
        assert_eq!(self.everyone(), before, "{game}");
        assert_eq!(self.settled().len(), told.len(), "{game}");
    }

    /// The same command sent twice is one command.
    fn repeats(&self) {
        let (kept, rows) = (self.saved(), self.settled());
        let (id, last) = rows.last().expect("a command");
        let pressed = last["payload"]
            .get_or("procedure", json!(""))
            .or(played(self.game));
        self.desks["ada"].press(pressed.s(), id, json!({}));
        assert_eq!(self.saved(), kept, "{}", self.game);
        let ids =
            |rows: &[(String, Value)]| rows.iter().map(|row| row.0.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&self.settled()), ids(&rows), "{}", self.game);
    }

    /// A table that is killed and opened again shows every desk what it showed.
    fn reloads(&mut self) {
        let (before, kept, told) = (self.everyone(), self.saved(), self.settled());
        // The GM's secret is on the GM's desk and on no other.
        let secret = "The floor is false.";
        assert!(before["gm"].to_string().contains(secret));
        for seat in ["ada", "bo"] {
            assert!(!before[seat].to_string().contains(secret));
        }
        self.close();
        self.open();
        assert_eq!(self.everyone(), before, "{}", self.game);
        assert_eq!(self.saved(), kept, "{}", self.game);
        assert_eq!(self.settled(), told, "{}", self.game);
    }
}

fn answers(state: &Value) -> Vec<String> {
    let rows = state["authored"]["actions"].rows().iter();
    let open = rows.filter(|row| row["id"].s().starts_with("answer-") && !row.on("blocked"));
    open.map(|row| text(&row["id"])).collect()
}

/// Play a book until it has had both a success and a miss.
fn matrix(game: &'static str) {
    let mut ends: BTreeMap<bool, Value> = BTreeMap::new();
    for seed in 1..60 {
        let mut table = Played::new(game, seed);
        table.play(false);
        let came_off = table.ended();
        if ends.contains_key(&came_off) {
            table.close();
            continue;
        }
        let made = table.made();
        table.close();
        // The same seed gives the same game, and a killed table goes on with it.
        let mut again = Played::new(game, seed);
        again.play(true);
        assert_eq!(again.ended(), came_off, "{game} {seed}");
        assert_eq!(again.made(), made, "{game} {seed}");
        again.refuses();
        again.repeats();
        again.reloads();
        again.close();
        ends.insert(came_off, made);
        if ends.len() == 2 {
            return;
        }
    }
    panic!(
        "{game} never had both a success and a miss: {:?}",
        ends.keys()
    );
}

fn every_fifth(part: usize) {
    PLAYED
        .iter()
        .skip(part)
        .step_by(5)
        .for_each(|(game, _)| matrix(game));
}

#[test]
fn every_shipped_book_succeeds_misses_refuses_and_survives_1() {
    every_fifth(0);
}

#[test]
fn every_shipped_book_succeeds_misses_refuses_and_survives_2() {
    every_fifth(1);
}

#[test]
fn every_shipped_book_succeeds_misses_refuses_and_survives_3() {
    every_fifth(2);
}

#[test]
fn every_shipped_book_succeeds_misses_refuses_and_survives_4() {
    every_fifth(3);
}

#[test]
fn every_shipped_book_succeeds_misses_refuses_and_survives_5() {
    every_fifth(4);
}
