//! What a table's screens ask for and get, from the table program itself.

use rusqlite::Connection;
use serde_json::{json, Value};

use crate::program::{Desk, Table, HOST};
use crate::table::{by_id, engine_folder, keys, list, merged, set, Read as _};
use crate::trap::Trap;

const DOCK: &str = "id: dock
title: Dock
starting_location: dock
locations:
- id: dock
  name: Dock
  description: Wet boards.
party:
- id: ada
  name: Ada
- id: bram
  name: Bram
procedures:
- id: mark
  player_action: true
  steps:
  - op: set
    name: note
    type: boolean
    value: {lit: true}
";
const BELL: &str = "nightmare_dicebound.yaml";

/// A shelf of its own, so an edit never reaches the shipped games. It opens on `file`.
fn shelf(file: &str) -> Table {
    let table = Table::on_a_shelf(file, &[]);
    let (engine, shelf) = (engine_folder(), table.shelf());
    for book in std::fs::read_dir(engine.join("rulesets")).expect("the shipped books") {
        let book = book.expect("a book");
        if !book.path().is_file() {
            continue;
        }
        std::fs::copy(book.path(), shelf.join("rulesets").join(book.file_name())).expect("a book");
    }
    for name in [BELL, "ember_hollow.yaml", "minster_journal.yaml"] {
        let name = format!("scenarios/{name}");
        std::fs::copy(engine.join(&name), shelf.join(&name)).expect("a scenario");
    }
    std::fs::write(shelf.join("scenarios/dock.yaml"), DOCK).expect("a scenario");
    table
}

fn bell() -> Table {
    shelf(BELL).started()
}

/// The same game as a copy of the GM's own, which may be edited.
fn copied() -> Table {
    let table = shelf("my_bell.yaml");
    let mut text =
        std::fs::read_to_string(table.scenario.with_file_name(BELL)).expect("the scenario");
    for (from, to) in [
        ("id: minster-requiem\n", "id: my-bell\n"),
        ("built_in: true\n", ""),
    ] {
        assert!(text.contains(from), "{from}");
        text = text.replacen(from, to, 1);
    }
    std::fs::write(&table.scenario, text).expect("the scenario");
    table.started()
}

/// A row of one page of the journal, by its title.
fn entry(state: &Value, page: &str, title: &str) -> Value {
    let rows = state["journal_codex"][page].rows();
    rows.iter()
        .find(|row| row["title"] == title)
        .cloned()
        .unwrap_or_default()
}

fn titles(state: &Value, page: &str) -> Value {
    list(
        state["journal_codex"][page]
            .rows()
            .iter()
            .map(|row| &row["title"]),
    )
}

#[test]
fn the_journal_files_what_the_player_meets_and_marks_what_is_new() {
    let mut bell = bell();
    let player = bell.seat("pc");
    let state = player.state();
    let pages = set(["scenario", "locations", "evidence", "enemies", "gear"]);
    assert_eq!(set(keys(&state["journal_codex"]).rows()), pages);
    let dock = entry(&state, "locations", "The Slipway");
    assert_eq!(dock["status"], "new");
    assert!(dock["text"].s().starts_with("Weathered planks"));
    assert_eq!(entry(&state, "scenario", "The Slipway")["status"], "new");
    assert!(!titles(&state, "gear").has("Dock Lantern"));
    for page in ["evidence", "enemies"] {
        assert_eq!(titles(&state, page), json!([]));
    }

    let looked = player.post("/api/examine", json!({"feature": "barrel"})).1;
    let barrel = entry(&looked, "evidence", "Wax-sealed Barrel");
    assert_eq!(barrel["status"], "new");
    assert!(barrel["text"].s().contains("sealed with wax"));
    let taken = player.post("/api/take", json!({"item": "lantern"})).1;
    assert_eq!(entry(&taken, "gear", "Dock Lantern")["status"], "new");
    let read = player
        .post("/api/read", json!({"item": "jamersons-letter"}))
        .1;
    assert!(entry(&read, "evidence", "Jamerson's Letter").on("text"));

    let (status, opened) = player.post("/api/journal/review", json!({"id": barrel["id"]}));
    assert_eq!(status, 200, "{opened}");
    assert_eq!(
        entry(&opened, "evidence", "Wax-sealed Barrel")["status"],
        "reviewed"
    );
    assert_eq!(entry(&opened, "locations", "The Slipway")["status"], "new");
    let nothing = json!({"id": "evidence:nothing"});
    assert_eq!(player.post("/api/journal/review", nothing).0, 400);

    let walked = player
        .post("/api/move", json!({"location": "the-causeway"}))
        .1;
    assert_eq!(
        titles(&walked, "locations"),
        json!(["The Slipway", "The Causeway"])
    );
    bell.start();
    player.moved_to(bell.address());
    assert_eq!(
        entry(&player.state(), "evidence", "Wax-sealed Barrel")["status"],
        "reviewed"
    );
    // The GM's screen has no seat, so it has no journal of its own.
    let codex = bell.gm().state()["journal_codex"].clone();
    assert!(codex.pairs().values().all(|page| !page.truthy()), "{codex}");
}

#[test]
fn a_foe_is_filed_when_it_is_met_and_its_health_when_it_falls() {
    let bell = bell();
    let (player, gm) = (bell.seat("pc"), bell.gm());
    let townsman = || entry(&player.state(), "enemies", "Red Townsman");
    let does = |body: Value| {
        let (status, said) = gm.post("/api/gm/act", body);
        assert_eq!(status, 200, "{said}");
    };
    assert!(!player.state().to_string().contains("Red Townsman"));
    does(json!({"op": "travel", "location": "the-causeway"}));
    does(json!({"op": "see_enemy", "enemy": "Red Townsman"}));
    let foe = townsman();
    assert_eq!(foe["status"], "new");
    assert!(foe["text"].s().starts_with("One of the townsfolk"));
    assert!(!foe.has("hp") && !foe.on("expansions"), "{foe}");
    player.post("/api/journal/review", json!({"id": foe["id"]}));
    assert_eq!(townsman()["status"], "reviewed");
    does(json!({"op": "defeat", "enemy": "Red Townsman"}));
    assert!(townsman().on("hp"));
    assert_eq!(townsman()["status"], "updated");
}

#[test]
fn a_request_the_table_cannot_do_changes_nothing() {
    let bell = bell();
    let player = bell.player();
    let seat = player.state()["seats"][0]["id"].clone();
    for path in [
        "/api/examine",
        "/api/move",
        "/api/journal/review",
        "/api/turn",
    ] {
        let status = player
            .post(path, json!({"feature": "barrel", "text": "I look."}))
            .0;
        assert!([400, 403].contains(&status), "{path}: {status}");
    }
    assert_eq!(
        player.post("/api/seats/claim", json!({"seat": seat})).0,
        200
    );
    let before = player.state();
    for (path, body) in [
        ("/api/take", json!({})),
        ("/api/read", json!({})),
        ("/api/examine", json!({})),
        ("/api/talk", json!({})),
        ("/api/move", json!({})),
        ("/api/take", json!({"item": "nothing-here"})),
        ("/api/move", json!({"location": "nowhere"})),
        ("/api/turn", json!({})),
        ("/api/turn", json!({"text": "x".repeat(4001)})),
        ("/api/journal/review", json!({})),
        ("/api/act", json!({"type": "no-such-act"})),
        ("/api/character/choose", json!({"mode": "nobody"})),
        ("/api/no-such-request", json!({})),
    ] {
        let (status, reply) = player.post(path, body);
        assert!(
            status == 400 && reply.on("error"),
            "{path}: {status} {reply}"
        );
    }
    for (path, body) in [
        ("/api/scenario", json!({})),
        ("/api/scenario/assist", json!({})),
        ("/api/invite/rotate", json!({})),
        ("/api/launch", json!({"file": "ember_hollow.yaml"})),
        ("/api/reset", json!({})),
        ("/api/gm/act", json!({"op": "no-such-op"})),
    ] {
        assert_eq!(player.post(path, body).0, 403, "{path}");
    }
    let after = player.state();
    for part in ["pc", "journal_codex", "location", "transcript", "status"] {
        assert_eq!(after[part], before[part], "{part}");
    }
}

#[test]
fn the_gm_edits_the_scenario_and_a_stale_or_broken_edit_is_refused() {
    let table = copied();
    let gm = table.gm();
    let file = || std::fs::read(&table.scenario).expect("the scenario");
    let document = || gm.get("/api/scenario").1["document"].clone();
    let first = gm.get("/api/scenario").1;
    let edited = merged(&first["document"], json!({"title": "The Bell, Again"}));
    let edit = json!({"document": edited, "revision": first["revision"]});
    let kept = file();
    assert!(gm
        .post("/api/scenario", merged(&edit, json!({"dry": true})))
        .1
        .on("ok"));
    assert_eq!(file(), kept);
    let (status, saved) = gm.post("/api/scenario", edit.clone());
    assert_eq!(status, 200, "{saved}");
    assert_ne!(saved["revision"], first["revision"]);
    assert_eq!(gm.post("/api/scenario", edit).0, 409);
    assert_eq!(document()["title"], "The Bell, Again");

    let assist = |ops: Value, more: Value| {
        gm.post("/api/scenario/assist", merged(json!({"ops": ops}), more))
    };
    let commit = || json!({"commit": true});
    let kept = file();
    let astray = json!([{"op": "set", "path": "starting_location", "value": "nowhere"}]);
    let (status, reply) = assist(astray, commit());
    let why = reply["issues"][0].s();
    assert_eq!(status, 400);
    assert!(
        why.contains("starting_location") && why.contains("nowhere"),
        "{why}"
    );
    let nowhere =
        json!([{"op": "patch", "collection": "locations", "id": "nowhere", "fields": {}}]);
    assert_eq!(assist(nowhere, commit()).0, 400);
    for (wrong, why) in [
        (json!({"op": "sing"}), "op 0: unknown op 'sing'"),
        (json!("word"), "op 0: must be a mapping"),
    ] {
        let said = assist(json!([wrong]), json!({})).1;
        assert_eq!(json!([said["ok"], said["issues"]]), json!([false, [why]]));
    }
    assert_eq!(assist(json!([]), json!({"revision": "stale"})).0, 409);
    let asked = json!([{"op": "set", "path": "title", "value": "Only asked"}]);
    assert_eq!(
        assist(asked, json!({})).1["document"]["title"],
        "Only asked"
    );
    assert_eq!(file(), kept);
    let of = json!({"collection": "facts", "id": "bell"});
    let fact = merged(
        &of,
        json!({"op": "upsert", "value": {"text": "It is cracked."}}),
    );
    let mend = merged(
        &of,
        json!({"op": "patch", "fields": {"text": "It is whole."}}),
    );
    assert_eq!(assist(json!([fact, mend]), commit()).0, 200);
    assert_eq!(by_id(&document()["facts"], "bell")["text"], "It is whole.");
    assert_eq!(
        assist(json!([merged(&of, json!({"op": "remove"}))]), commit()).0,
        200
    );
    assert!(crate::table::maybe_by_id(&document()["facts"], "bell").is_none());
}

#[test]
fn a_shipped_game_is_copied_before_it_is_edited() {
    let bell = bell();
    let gm = bell.gm();
    let now = gm.get("/api/scenario").1;
    let kept = std::fs::read(&bell.scenario).expect("the scenario");
    let edit = json!({"document": now["document"], "revision": now["revision"]});
    let (status, said) = gm.post("/api/scenario", edit);
    assert_eq!(status, 400);
    assert!(said["error"].s().contains("make a copy to edit"), "{said}");
    assert_eq!(std::fs::read(&bell.scenario).expect("the scenario"), kept);
}

#[test]
fn sounds_reach_the_place_that_names_them() {
    let table = copied();
    let gm = table.gm();
    let add = |name: &str, bytes: &[u8]| {
        gm.raw("POST", &format!("/api/audio?name={name}"), &[], bytes)
            .status
    };
    assert_eq!(add("Slipway%20fog.wav", b"RIFF"), 200);
    let mut now = gm.get("/api/scenario").1;
    crate::table::by_id_mut(&mut now["document"]["locations"], "the-dock").update(json!({
        "ambience": "Slipway-fog.wav", "ambience_gain": 0.66, "music": "", "surface": "mud",
        "ambience_layers": [{"file": "creak.mp3", "gain": 0.28}],
    }));
    for name in ["creak.mp3", "footsteps-mud.mp3"] {
        assert_eq!(add(name, b"ID3"), 200);
    }
    let edit = json!({"document": now["document"], "revision": now["revision"]});
    assert_eq!(gm.post("/api/scenario", edit).0, 200);
    let place = table.seat("pc").state()["location"].clone();
    assert_eq!(place["ambience"], "/audio/Slipway-fog.wav");
    assert_eq!(place["ambience_gain"], 0.66);
    let layers = place["ambience_layers"].rows().iter();
    let layers = list(layers.map(|row| json!([row["url"], row["gain"]])));
    assert_eq!(
        layers,
        json!([["/audio/Slipway-fog.wav", 0.66], ["/audio/creak.mp3", 0.28]])
    );
    assert_eq!(place["surface"], "mud");
    assert_eq!(place["footsteps"], "/audio/footsteps-mud.mp3");
}

/// The names are written as they stand in an address. `bad` is a kind that is refused.
fn only_the_gm_adds(kind: &str, folder: &str, good: &str, bad: Option<&str>) {
    let bell = bell();
    let (gm, player, stranger) = (bell.gm(), bell.player(), bell.browser("wrong"));
    let get = |desk: &Desk, path: &str| desk.raw("GET", path, &[], b"");
    let add = |desk: &Desk, name: &str, bytes: &[u8]| {
        desk.raw("POST", &format!("/api/{kind}?name={name}"), &[], bytes)
    };
    assert_eq!(add(&player, good, b"bytes").status, 403);
    assert_eq!(add(&gm, good, b"").status, 400);
    if let Some(bad) = bad {
        assert_eq!(add(&gm, bad, b"bytes").status, 400);
    }
    let reply = add(&gm, good, b"bytes");
    assert_eq!(reply.status, 200);
    let kept = reply.json()["id"].s().replace(' ', "%20");
    let back = get(&player, &format!("/{folder}/{kept}"));
    assert_eq!((back.status, &back.bytes[..]), (200, &b"bytes"[..]));
    assert_eq!(get(&stranger, &format!("/{folder}/{kept}")).status, 403);
    assert_eq!(get(&stranger, &format!("/api/{kind}")).status, 403);
    let ending = good.rsplit('.').next().expect("an ending");
    for missing in [format!("none.{ending}"), format!("..%2Fsecret.{ending}")] {
        assert_eq!(
            get(&player, &format!("/{folder}/{missing}")).status,
            404,
            "{missing}"
        );
    }
    assert_eq!(get(&stranger, "/healthz").status, 200);
}

#[test]
fn only_the_gm_adds_a_sound() {
    only_the_gm_adds("audio", "audio", "fog.ogg", Some("fog.exe"));
}

#[test]
fn only_the_gm_adds_a_portrait() {
    only_the_gm_adds("portraits", "portrait", "quay%20side.png", None);
}

#[test]
fn a_freed_seat_and_a_new_invite() {
    let bell = bell();
    let (gm, player, other) = (bell.gm(), bell.player(), bell.player());
    let seat = player.state()["seats"][0]["id"].clone();
    let post = |desk: &Desk, path: &str| desk.post(path, json!({"seat": seat}));
    assert_eq!(post(&other, "/api/seats/release").0, 403);
    assert_eq!(post(&player, "/api/seats/claim").0, 200);
    assert_eq!(post(&other, "/api/seats/release").0, 403);
    let (status, freed) = post(&gm, "/api/seats/release");
    assert_eq!(status, 200, "{freed}");
    assert!(freed["seats"][0].on("open"));
    assert_eq!(post(&other, "/api/seats/claim").0, 200);

    assert_eq!(other.post("/api/invite/rotate", json!({})).0, 403);
    let (status, rotated) = gm.post("/api/invite/rotate", json!({}));
    assert_eq!(status, 200, "{rotated}");
    let fresh = rotated["guest_token"].s();
    assert!(rotated["join_url"].s().contains(fresh));
    // The old link and the desks it opened stop working, and so does the seat claim.
    assert_eq!(other.get("/api/state").0, 403);
    let cookies = other.cookie();
    let cookie = |name: &str| {
        let mut rows = cookies.split("; ").filter_map(|row| row.split_once('='));
        rows.find(|row| row.0 == name)
            .unwrap_or_else(|| panic!("no {name}"))
            .1
            .to_string()
    };
    let back = json!({
        "op": "reconnect", "connection_id": cookie("enedi_conn"), "seat": seat,
        "claim_id": cookie("dm_claim"),
    });
    assert!(!other.post("/", back).1.on("ok"));
    assert_eq!(bell.player().get("/api/state").0, 403);
    // The player who opens the new link still holds the seat.
    assert_eq!(
        other
            .raw("GET", &format!("/join?k={fresh}"), &[], b"")
            .status,
        200
    );
    assert_ne!(other.state().get_or("seated", Value::Null), false);
}

/// Each scenario keeps its own game, also across a restart.
#[test]
fn a_table_changes_scenario_and_goes_back() {
    let mut bell = bell();
    let gm = bell.gm();
    let says = |gm: &Desk, text: &str| {
        assert_eq!(
            gm.post("/api/turn", json!({"text": text, "as": "gm"})).0,
            200
        );
    };
    let said = |gm: &Desk, words: &str| gm.state()["transcript"].to_string().contains(words);
    says(&gm, "The bell rings once.");
    assert!(said(&gm, "rings once"));
    for wrong in ["../dock.yaml", "missing.yaml"] {
        assert_eq!(
            gm.post("/api/launch", json!({"file": wrong})).0,
            400,
            "{wrong}"
        );
    }
    let (status, library) = gm.post("/api/launch", json!({"file": "dock.yaml"}));
    assert_eq!((status, library["running_file"].s()), (200, "dock.yaml"));
    let player = bell.player();
    let seats = player.state()["seats"].clone();
    let seats = list(seats.rows().iter().map(|row| &row["id"]));
    assert_eq!(seats, json!(["ada", "bram"]));
    assert!(!said(&gm, "rings once"));
    assert_eq!(
        player.post("/api/seats/claim", json!({"seat": "ada"})).0,
        200
    );
    says(&gm, "Wet boards creak.");
    assert!(said(&gm, "Wet boards"));

    let back = json!({"file": BELL, "fresh": false});
    assert_eq!(gm.post("/api/launch", back).0, 200);
    assert!(said(&gm, "rings once"));
    // Nobody in this party is Ada, so that player is back in the lobby.
    assert_eq!(player.state()["seated"], false);

    bell.scenario.set_file_name("dock.yaml");
    bell.start();
    let gm = bell.gm();
    assert!(said(&gm, "Wet boards"));
    assert_eq!(gm.post("/api/reset", json!({})).0, 200);
    assert!(!said(&gm, "Wet boards"));
    assert_eq!(gm.get("/api/library").1["running_file"], "dock.yaml");
}

/// 26. The host decides the play, the GM desk and the save. Nothing calls Python.
#[test]
fn requirement_26_an_attached_rules_table_plays_saves_and_restarts_without_python() {
    let table = shelf("dock.yaml");
    let trap = Trap::in_folder(table.folder.path());
    trap.springs();
    let settings = trap.settings();
    let settings = [
        (settings[0].0.as_str(), settings[0].1.as_str()),
        (settings[1].0.as_str(), settings[1].1.as_str()),
    ];
    let program = table.try_start(&settings).expect("a table");
    let gm = program.desk(HOST);
    let players = ["ada", "bram"].map(|seat| program.seat(seat));
    let mark = json!({"type": "play", "procedure": "mark", "command_id": "mark-1"});
    let (status, played) = players[0].post("/api/act", mark);
    assert_eq!(status, 200, "{played}");
    for body in [
        json!({"op": "note_save", "title": "Tide", "body": "It turns."}),
        json!({"op": "show", "kind": "title", "title": "Low tide"}),
    ] {
        assert_eq!(gm.post("/api/gm/act", body).0, 200);
    }
    let before = players.each_ref().map(Desk::state);
    assert_eq!(before[1]["shown"]["show"]["title"], "Low tide");

    drop(program);
    let program = table.try_start(&settings).expect("a table");
    for (player, old) in players.iter().zip(&before) {
        player.moved_to(&program.address);
        let new = player.state();
        for part in ["seat", "shown", "authored"] {
            assert_eq!(new[part], old[part], "{part}");
        }
    }
    gm.moved_to(&program.address);
    let notes = gm.get("/api/gm/world").1["desk"]["notes"].clone();
    assert_eq!(
        list(notes.rows().iter().map(|note| &note["body"])),
        json!(["It turns."])
    );
    drop(program);
    trap.was_never_called();

    // A save that was started on the Python rules is refused and kept as it was, and
    // still nothing calls Python.
    pin_to(&table.save(), "dock", "", "dock", "python");
    let kept = std::fs::read(table.save()).expect("the save");
    let why = table.try_start(&settings).err().expect("a refusal");
    assert!(why.contains("older version of Enedi"), "{why}");
    assert_eq!(std::fs::read(table.save()).expect("the save"), kept);
    trap.was_never_called();
}

/// Leave only a campaign in the save that names `executor` for its rules.
pub fn pin_to(save: &std::path::Path, scenario: &str, ruleset: &str, place: &str, executor: &str) {
    let file = Connection::open(save).expect("the save");
    file.execute("DELETE FROM session_host", [])
        .expect("the save");
    let state = json!({"executor": executor}).to_string();
    file.execute(
        "INSERT INTO campaigns (id, scenario_id, ruleset, created_at, updated_at, \
         current_location, procedure_state) VALUES ('table', ?, ?, '', '', ?, ?)",
        [scenario, ruleset, place, &state],
    )
    .expect("the campaign");
}
