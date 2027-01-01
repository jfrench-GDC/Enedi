//! A rulebook written before procedures still plays, with a model or a person as the GM.

use std::path::Path;
use std::time::{Duration, Instant};

use rusqlite::Connection;
use serde_json::{json, Value};

use crate::older::*;
use crate::program::{Desk, Program, GUEST, HOST};
use crate::table::*;
use crate::written::{in_case, matches};

fn said(state: &Value) -> String {
    state["transcript"].to_string()
}

fn kinds(state: &Value) -> Value {
    let rows = state["transcript"].rows().iter();
    list(rows.map(|row| {
        row.get_or("meta", json!({}))
            .or(json!({}))
            .get_or("kind", Value::Null)
    }))
}

/// Press Continue until the roll is done.
fn finish_the_roll(player: &Desk) -> Value {
    let mut state = Value::Null;
    for _ in 0..4 {
        let (status, next) = player.post("/api/act", json!({"type": "continue_roll"}));
        assert_eq!(status, 200, "{next}");
        state = next;
        if !state.on("waiting") {
            break;
        }
    }
    state
}

#[test]
fn a_model_runs_a_live_table() {
    for provider in ["ollama", "routed"] {
        let _case = in_case(provider);
        let table = ModelTable::new(provider, "ember_hollow");
        let (model, player) = (&table.model, &table.player);
        let state = player.state();
        assert!(said(&state).contains(&format!("GM: {provider}.")));
        let door = &state["location"]["exits"][0];
        let there = if door.is_object() { &door["id"] } else { door };
        model.will_say([
            tells("You go.", json!([{"type": "move", "location": there}])),
            tells("The path bends and the lamps thin out.", json!([])),
        ]);
        let (status, state) = table.say("I walk on");
        assert_eq!(status, 200, "{state}");
        assert_eq!(state["location"]["id"], *there);
        assert!(said(&state).contains("the lamps thin out"));
        assert!(!player.state().on("turn_pending"));
        let asked = model.asked();
        let [first, second] = &asked[..] else {
            panic!("{} questions", asked.len())
        };
        let routed = provider == "routed";
        assert_eq!(first["model"], if routed { DECIDER } else { NARRATOR });
        assert_eq!(first.get_or("format", Value::Null) == "json", routed);
        assert_eq!(second["model"], NARRATOR);
        assert!(!second.has("format"));
        let last = first["messages"].rows().last().expect("a message");
        assert!(last["content"].s().contains("I walk on"));
        // What the GM told is in the next question, and in the save.
        table.say("I wait");
        assert!(model.asked()[2].to_string().contains("the lamps thin out"));
        assert!(kept(&table.save).to_string().contains("the lamps thin out"));
    }
}

#[test]
fn a_roll_that_names_nobody_can_be_thrown() {
    for (name, act) in [
        (
            "ember_hollow",
            json!({"type": "check", "actor": null, "ability": "WIS", "dc": 12}),
        ),
        ("nightmare_dicebound", json!({"type": "look"})),
        ("fixtures/relay_compact", json!({"type": "retrieve"})),
    ] {
        let _case = in_case(name);
        let table = ModelTable::new("ollama", name);
        let mut replies = vec![tells("", json!([act]))];
        replies.extend((0..5).map(|_| tells("You hear water.", json!([]))));
        table.model.will_say(replies);
        let (status, state) = table.say("I listen at the wall");
        assert_eq!(
            (status, state["waiting"].s()),
            (200, "Waiting for the roll")
        );
        assert!(!finish_the_roll(&table.player).on("waiting"));
    }
}

#[test]
fn a_small_model_that_fails_leaves_the_choice_to_the_narrator() {
    let table = ModelTable::new("routed", "ember_hollow");
    table.model.will_say([
        None,
        tells("", json!([])),
        tells("Nothing stirs.", json!([])),
    ]);
    let (status, state) = table.say("I wait");
    assert_eq!(status, 200, "{state}");
    assert!(said(&state).contains("Nothing stirs."));
    let asked = list(table.model.asked().iter().map(|asked| &asked["model"]));
    assert_eq!(asked, json!([DECIDER, NARRATOR, NARRATOR]));
}

#[test]
fn a_model_that_does_not_answer_changes_nothing() {
    let table = ModelTable::new("ollama", "ember_hollow");
    let before = table.player.post("/api/glance", json!({})).1;
    let saved = kept(&table.save);
    table.model.will_say([None]);
    let (status, body) = table.say("I wait");
    assert_eq!(status, 502);
    assert!(body["error"]
        .s()
        .contains("did not answer, so nothing happened"));
    assert!(!body.to_string().contains("out of memory"));
    assert_eq!(kept(&table.save), saved);
    assert_eq!(table.player.state()["transcript"], before["transcript"]);
    table.model.will_say([tells("Nothing stirs.", json!([]))]);
    assert!(said(&table.say("I wait").1).contains("Nothing stirs."));
}

#[test]
fn a_reply_can_be_stopped_while_the_table_stays_open() {
    for who in ["player", "host"] {
        let _case = in_case(who);
        let table = ModelTable::new("ollama", "ember_hollow");
        let (model, player) = (&table.model, &table.player);
        player.post("/api/glance", json!({}));
        model.forget();
        let saved = kept(&table.save);
        assert!(player.state().on("can_stop_turn"));
        model.hold_back(true);
        let asking = player.clone();
        let turn = std::thread::spawn(move || asking.post("/api/turn", json!({"text": "I wait"})));
        let began = Instant::now();
        while model.asked().is_empty() {
            assert!(
                began.elapsed() < Duration::from_secs(20),
                "the model was never asked"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        // The others can look, nobody can change anything, and the GM may stop it.
        let began = Instant::now();
        let state = player.state();
        assert!(state.on("turn_pending") && state.on("can_stop_turn"));
        let (status, refused) = player.post("/api/glance", json!({}));
        assert_eq!(status, 409);
        assert!(refused["error"].s().contains("still answering"));
        let stops = if who == "host" { &table.host } else { player };
        assert_eq!(stops.post("/api/turn/stop", json!({})).0, 200);
        let (status, body) = turn.join().expect("the turn");
        assert!(began.elapsed() < Duration::from_secs(5));
        assert_eq!(status, 409);
        assert!(body["error"].s().contains("stopped, so nothing happened"));
        assert_eq!(kept(&table.save), saved);
        model.hold_back(false);
        assert!(!player.state().on("turn_pending"));
        model.will_say([tells("Nothing stirs.", json!([]))]);
        let (status, state) = table.say("I wait");
        assert_eq!(status, 200, "{state}");
        assert!(said(&state).contains("Nothing stirs."));
    }
}

/// A host on the kept games, with a person as the GM.
fn by_hand(scenario: &Path, save: &Path) -> Program {
    older_host(save, scenario, &older_games(), &[]).unwrap_or_else(|why| panic!("{why}"))
}

#[test]
fn nobody_chose_a_model_so_a_person_runs_the_table() {
    let folder = Folder::new();
    let settings = [
        ("DM_PROVIDER", "auto"),
        ("DM_OLLAMA_URL", "http://127.0.0.1:9"),
    ];
    let scenario = written("ember_hollow", folder.path());
    let save = folder.path().join("table.sqlite");
    let program = older_host(&save, &scenario, &older_games(), &settings).expect("a table");
    assert_eq!(program.desk(HOST).state()["gm_mode"], "human");
}

#[test]
fn a_model_does_not_walk_a_player_who_only_looks() {
    for provider in ["ollama", "routed"] {
        for (words, kind) in [("I look around", "glance"), ("I wait", "")] {
            let _case = in_case([provider, words]);
            let table = ModelTable::new(provider, "nightmare_dicebound");
            let before = table.player.state();
            let walk = json!({"type": "move", "location": "the-causeway"});
            table.model.will_say([
                tells("You climb to the causeway.", json!([walk])),
                tells("The lamp swings over wet boards.", json!([])),
            ]);
            let (status, state) = table.say(words);
            assert_eq!(status, 200, "{state}");
            assert_eq!(state["location"]["id"], "the-dock");
            assert_eq!(before["location"]["id"], "the-dock");
            // The walk would have cost a round, and the fog there a point of Sanity and an omen.
            assert_eq!(state["pc"]["sanity"], before["pc"]["sanity"]);
            assert!(!state.on("last_omen"));
            assert!(said(&state).contains("The lamp swings"));
            assert!(!said(&state).contains("climb to the causeway"));
            let told = kinds(&state);
            assert!(
                !told.has("move") && (kind.is_empty() || told.has(kind)),
                "{told}"
            );

            table
                .model
                .will_say([tells("", json!([walk])), tells("Stone stairs.", json!([]))]);
            let (status, state) = table.say("I look around, then walk up to the causeway");
            assert_eq!(
                (status, state["location"]["id"].s()),
                (200, "the-causeway"),
                "{state}"
            );
        }
    }
}

/// What the model is told of the actions, before the state of the game.
fn told_first(table: &ModelTable) -> String {
    text(&table.model.asked()[0]["messages"][0]["content"])
}

#[test]
fn the_question_to_a_small_model_names_no_real_place() {
    let table = ModelTable::new("routed", "nightmare_dicebound");
    table.say("I wait");
    let told = told_first(&table);
    let shapes = told.split("GAME STATE\n").next().expect("the shapes");
    assert!(shapes.contains(r#"{"type":"glance""#));
    for real in [
        "the-causeway",
        "lantern",
        "barrel",
        "ashward",
        "jamersons-letter",
        "the-captain",
    ] {
        assert!(!shapes.contains(real), "{real}");
    }
}

const ROLLED: [&str; 18] = [
    "ember_hollow",
    "nightmare_dicebound",
    "the_haunting",
    "lattice_handshake",
    "vampire_smoke",
    "year_zero_smoke",
    "army-of-the-damned",
    "fixtures/brp_minimal",
    "fixtures/d20_minimal",
    "fixtures/fate_minimal",
    "fixtures/fifth_minimal",
    "fixtures/fitd_minimal",
    "fixtures/fourth_minimal",
    "fixtures/gurps_minimal",
    "fixtures/icrpg_minimal",
    "fixtures/ore_minimal",
    "fixtures/osr_minimal",
    "fixtures/storyteller_minimal",
];

fn the_sample_check_is_rolled(provider: &str) {
    for name in ROLLED {
        let _case = in_case(name);
        let table = ModelTable::new(provider, name);
        table.say("I wait");
        let told = told_first(&table);
        assert!(!told.contains("[check]"));
        let mut shapes = told.lines().filter(|line| line.contains(r#""check""#));
        let shape = shapes
            .next_back()
            .expect("a sample")
            .trim()
            .trim_end_matches(',');
        let mut shape: Value = serde_json::from_str(shape).expect("a sample");
        if name != "the_haunting" || provider == "routed" {
            let ability = shape["ability"]
                .s()
                .trim_start_matches("<one of: ")
                .trim_end_matches('>');
            let names: Vec<String> = ability.split(", ").map(String::from).collect();
            let looks = ["the_haunting", "fixtures/brp_minimal"].contains(&name);
            assert_eq!(names.iter().any(|name| name == "Spot Hidden"), looks);
            // A model that copies the brackets has asked for nothing.
            table.model.will_say([tells("", json!([shape]))]);
            let (status, state) = table.say("I try");
            assert_eq!(status, 200, "{state}");
            assert!(
                !said(&state).contains("one of") && !state.on("waiting"),
                "{}",
                said(&state)
            );
            shape["ability"] = json!(names[0]);
        }
        let mut replies = vec![tells("", json!([shape]))];
        replies.extend((0..4).map(|_| tells("So.", json!([]))));
        table.model.will_say(replies);
        let (status, state) = table.say("I try it");
        assert_eq!(status, 200, "{state}");
        assert_eq!(state["waiting"], "Waiting for the roll", "{}", said(&state));
        let state = finish_the_roll(&table.player);
        assert!(!kinds(&state).has("rejection"), "{}", said(&state));
    }
}

#[test]
fn the_sample_check_is_one_the_game_rolls() {
    the_sample_check_is_rolled("ollama");
}

#[test]
fn the_sample_check_is_one_the_game_rolls_when_routed() {
    the_sample_check_is_rolled("routed");
}

/// Where in a player's screen the private words are.
fn private(value: &Value, path: &str, found: &mut Vec<String>) {
    match value {
        Value::Object(rows) => rows
            .iter()
            .for_each(|(key, row)| private(row, &format!("{path}.{key}"), found)),
        Value::Array(rows) => {
            let rows = rows.iter().enumerate();
            rows.for_each(|(at, row)| private(row, &format!("{path}[{at}]"), found))
        }
        Value::String(text) if text.contains("PRIVATE") => found.push(format!("{path}: {text}")),
        _ => {}
    }
}

#[test]
fn what_an_author_tells_the_gm_stays_with_the_gm() {
    for name in [
        "ember_hollow",
        "nightmare_dicebound",
        "the_haunting",
        "army-of-the-damned",
        "lattice_handshake",
        "vampire_smoke",
        "year_zero_smoke",
    ] {
        let _case = in_case(name);
        let shipped = older_games().join("scenarios").join(format!("{name}.yaml"));
        let shipped = std::fs::read_to_string(shipped).expect("the scenario");
        let mut book: Value = serde_yaml::from_str(&shipped).expect("the scenario");
        book.drop_or("journal_file", Value::Null);
        let rows = |book: &mut Value, part: &str| -> Vec<Value> {
            book.get_or(part, json!([])).or(json!([])).rows().to_vec()
        };
        let mut meetings = rows(&mut book, "encounters");
        for (at, meeting) in meetings.iter_mut().enumerate() {
            meeting["note"] = json!(format!("PRIVATE meeting {at}"));
            meeting["reward"] = json!([format!("PRIVATE reward {at}")]);
        }
        book["encounters"] = json!(meetings);
        let mut people = rows(&mut book, "npcs");
        for (at, person) in people.iter_mut().enumerate() {
            person["motivations"] = json!(format!("PRIVATE wish {at}"));
            person["personality"] = json!(format!("PRIVATE manner {at}"));
        }
        book["npcs"] = json!(people);
        let mut facts = rows(&mut book, "facts");
        for fact in &mut facts {
            if fact.get_or("kind", Value::Null) == "gm_secret" {
                fact["text"] = json!("PRIVATE secret");
            }
        }
        book["facts"] = json!(facts);
        let folder = Folder::new();
        let written = folder.path().join("book.yaml");
        std::fs::write(&written, book.to_string()).expect("the scenario");
        let table = ModelTable::of("ollama", &written, folder);
        for place in book["locations"].rows() {
            let place = &place["id"];
            let step = json!({"type": "teleport", "op": "teleport", "location": place});
            let (status, body) = table.host.post("/api/gm/act", step);
            assert_eq!(status, 200, "{body}");
            table.model.will_say([tells("", json!([]))]);
            table.say("I look around");
            let state = table.player.state();
            assert_eq!(state["location"]["id"], *place);
            let mut found = vec![];
            private(&state, "", &mut found);
            assert!(found.is_empty(), "{place}: {found:?}");
        }
    }
}

#[test]
fn a_new_game_and_an_unknown_address() {
    for name in ["ember_hollow", "nightmare_dicebound", "signal_accord"] {
        let _case = in_case(name);
        let folder = Folder::new();
        let program = by_hand(
            &written(name, folder.path()),
            &folder.path().join("table.sqlite"),
        );
        let (gm, player, stranger) = (program.desk(HOST), program.desk(GUEST), program.desk(GUEST));
        let seat = gm.state()["party"][0]["id"].clone();
        assert_eq!(
            player.post("/api/seats/claim", json!({"seat": seat})).0,
            200
        );
        let first = gm.state()["campaign_id"].clone();
        let mut lost: Vec<(u16, Value)> = [&gm, &player, &stranger]
            .iter()
            .map(|who| who.get("/api/nothing"))
            .collect();
        lost.extend(
            [&gm, &player]
                .iter()
                .map(|who| who.post("/api/nothing", json!({}))),
        );
        for (status, reply) in lost {
            assert_eq!((status, reply["error"].s()), (404, "not found"));
        }
        gm.post(
            "/api/act",
            json!({"type": "check", "ability": "WIS", "dc": 10}),
        );
        for op in ["procedure_answer", "procedure_cancel"] {
            let (status, reply) = gm.post("/api/gm/act", json!({"op": op}));
            assert_eq!(
                (status, reply["error"].s()),
                (400, "That decision is no longer open")
            );
        }
        let (status, fresh) = gm.post("/api/reset", json!({}));
        assert_eq!(status, 200, "{fresh}");
        assert_ne!(fresh["campaign_id"], first);
        assert!(!fresh.on("waiting"));
        assert_eq!(gm.state()["campaign_id"], fresh["campaign_id"]);
        player.state();
    }
}

const ACTIONS: usize = 1000;
const TIMED: usize = 50;

/// How long an action takes at tables that have played this many, the oldest last.
///
/// They play in turn, press for press, so that a busy machine slows each alike. `play`
/// puts one numbered action to a player. The player of the oldest table comes back too,
/// whose browser holds its seat.
fn side_by_side(
    scenario: &Path,
    folder: &Path,
    seat: &str,
    mut play: impl FnMut(usize, &Desk),
    ages: &[usize],
) -> (Vec<f64>, Desk) {
    let mut tables = vec![];
    for age in ages {
        let place = folder.join(age.to_string());
        std::fs::create_dir(&place).expect("a folder");
        let program = by_hand(scenario, &place.join("table.sqlite"));
        let player = program.seat(seat);
        (0..*age).for_each(|turn| play(turn, &player));
        tables.push((*age, player, program, vec![]));
    }
    for turn in 0..TIMED {
        for (age, player, _, took) in &mut tables {
            let began = Instant::now();
            play(*age + turn, player);
            took.push(began.elapsed().as_secs_f64());
        }
    }
    let middles = tables.iter_mut().map(|(_, _, _, took)| {
        took.sort_by(f64::total_cmp);
        (took[TIMED / 2 - 1] + took[TIMED / 2]) / 2.0
    });
    let middles = middles.collect();
    (middles, tables.pop().expect("a table").1)
}

#[test]
fn action_1000_takes_about_as_long_as_action_50() {
    let folder = Folder::new();
    let scenario = written("d20", folder.path());
    let mut last = Value::Null;
    let play = |turn: usize, player: &Desk| {
        // A check, then its dice, so that every second action adds to the roll log.
        let body = match turn % 2 {
            1 => json!({"type": "continue_roll"}),
            _ => json!({"type": "check", "ability": "STR", "dc": 12}),
        };
        let command = json!({"command_id": format!("c-{turn}")});
        let (status, reply) = player.post("/api/act", merged(body, command));
        assert_eq!(status, 200, "{reply}");
        last = reply;
    };
    let took = side_by_side(&scenario, folder.path(), "pc", play, &[50, 450, ACTIONS]).0;
    let (early, middle, late) = (took[0], took[1], took[2]);
    let shown = last["transcript"].len();
    assert!(last["transcript_before"].n() as usize + shown > ACTIONS / 2);
    assert!(ACTIONS / 2 > shown);
    // The screen fills up over the first few hundred actions. After that nothing grows.
    assert!(late < middle * 1.5, "{took:?}");
    assert!(late < early * 2.5, "{took:?}");
    // The save still has all of it.
    let thrown = ((ACTIONS + TIMED) / 2) as i64;
    let save = folder
        .path()
        .join(format!("{ACTIONS}/table.sqlite.catalog.sqlite"));
    let save = Connection::open(save).expect("the save");
    let count = |ask: &str| {
        save.query_row(ask, [], |row| row.get::<_, i64>(0))
            .expect("a number")
    };
    assert_eq!(count("SELECT COUNT(*) FROM roll_log"), thrown);
    assert_eq!(count("SELECT COUNT(*) FROM action_log"), thrown);
    let ask = "SELECT state ->> 'rolls_before' FROM action_log ORDER BY seq DESC LIMIT 1";
    assert_eq!(count(ask), thrown - 1);
    assert!(count("SELECT MAX(LENGTH(state)) FROM action_log") < 20_000);
}

const DOCK: &str = "id: dock
title: Dock
starting_location: dock
party:
- {id: ada, name: Ada}
procedures:
- id: mark
  player_action: true
  steps:
  - {op: set, name: note, type: boolean, value: {lit: true}}
";

#[test]
fn a_written_game_answers_as_fast_after_a_thousand_actions() {
    let folder = Folder::new();
    let scenario = folder.path().join("dock.yaml");
    let save = folder.path().join(format!("{ACTIONS}/table.sqlite"));
    std::fs::write(&scenario, DOCK).expect("the scenario");
    let play = |turn: usize, player: &Desk| {
        let (status, reply) = player.press("mark", &format!("c-{turn}"), json!({"actor": "ada"}));
        assert_eq!(status, 200, "{reply}");
    };
    let (took, player) = side_by_side(&scenario, folder.path(), "ada", play, &[50, ACTIONS]);
    assert!(took[1] < took[0] * 1.5, "{took:?}");
    let played = ACTIONS + TIMED;

    let commands = || {
        let rows = kept(&save)["session_command"].clone();
        let count = |kind: &str| {
            let rows = rows.rows().iter();
            rows.filter(|row| row.rows().iter().any(|cell| cell == kind))
                .count()
        };
        assert_eq!(count("receipts") + count("log:table"), rows.len());
        (count("receipts"), count("log:table"))
    };
    let state = "SELECT LENGTH(state) FROM session_host WHERE campaign_id='table'";
    let file = Connection::open(&save).expect("the save");
    let long: i64 = file
        .query_row(state, [], |row| row.get(0))
        .expect("the campaign");
    assert!(long < 50_000);
    assert_eq!(commands(), (played, played));
    // A command from the start of the game is still known after a restart, and not played twice.
    let program = by_hand(&scenario, &save);
    player.moved_to(&program.address);
    assert_eq!(
        player.post("/api/seats/claim", json!({"seat": "ada"})).0,
        200
    );
    play(0, &player);
    assert_eq!(commands(), (played, played));
    play(played, &player);
    let ask = "SELECT MAX(body ->> 'seq') FROM session_command WHERE kind='log:table'";
    let last: i64 = file.query_row(ask, [], |row| row.get(0)).expect("a number");
    assert_eq!(last, played as i64 + 1);
}

#[test]
fn a_rulebook_that_cannot_be_played_is_refused() {
    let no_engine = "no engine for its family";
    let emptied = r#"{"family": "dicebound", "sheet": "dice", "forked_from": "dicebound", "creation": {"sections": []}}"#;
    for (case, ruleset, book, why) in [
        ("deleted", "my-game", "", "not on this computer"),
        ("cut off", "my-game", r#"{"family": "#, "could not be read"),
        ("no family", "my-game", r#"{"name": "Mine"}"#, no_engine),
        (
            "unknown family",
            "my-game",
            r#"{"family": "nobody-has-this"}"#,
            no_engine,
        ),
        (
            "written",
            "my-game",
            r#"{"family": "blank", "sheet": "written"}"#,
            no_engine,
        ),
        (
            "plain copy",
            "my-game",
            r#"{"family": "dicebound", "sheet": "dice", "forked_from": "dicebound"}"#,
            no_engine,
        ),
        ("emptied copy", "my-game", emptied, "It has no actions left"),
        (
            "endless die",
            "dicebound",
            r#"{"rules": {"die_sides": 1000000000000}}"#,
            "It has over 1,000",
        ),
    ] {
        let _case = in_case(case);
        let folder = Folder::new();
        let books = folder.path().join("rulesets");
        std::fs::create_dir(&books).expect("a shelf");
        if !book.is_empty() {
            std::fs::write(books.join(format!("{ruleset}.json")), book).expect("the rulebook");
        }
        let scenario = folder.path().join("yard.yaml");
        std::fs::write(&scenario, fight(ruleset)).expect("the scenario");
        let save = folder.path().join("table.sqlite");
        let told = older_host(&save, &scenario, folder.path(), &[])
            .err()
            .expect("a refusal");
        assert!(
            matches(&format!("{ruleset}. cannot be played.*{why}"), &told),
            "{told}"
        );
    }
}

#[test]
fn a_file_with_rules_and_no_places_is_refused() {
    let folder = Folder::new();
    let scenario = folder.path().join("rules.yaml");
    std::fs::write(&scenario, "ruleset: d20\nsecret: hush\n").expect("the scenario");
    let save = folder.path().join("table.sqlite");
    let told = older_host(&save, &scenario, &older_games(), &[])
        .err()
        .expect("a refusal");
    assert!(told.contains("This file has rules and no places"), "{told}");
}
