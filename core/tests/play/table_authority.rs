//! A live table and the Rust rules: what is stored, refused, answered and played again.

use rusqlite::Connection;
use serde::Serialize;
use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

fn book_of() -> Value {
    let mut mark = construct(
        "mark",
        "Mark",
        json!([
            {"op": "condition", "id": "frightened", "target": "self", "duration": {"turns": 2}}
        ]),
        json!({}),
    );
    mark["player_action"] = json!(true);
    let mut spend = construct(
        "spend",
        "Spend",
        json!([
            {"op": "set", "name": "note", "type": "boolean", "value": {"lit": true}}
        ]),
        json!({"cost": [{"resource": "light", "amount": 1}]}),
    );
    spend["player_action"] = json!(true);
    document(
        json!([mark, spend]),
        json!({
            "revision": "authority",
            "resources": [
                {"id": "light", "label": "Light", "initial": 0, "max": 2, "owner": "personal"}
            ],
            "conditions": [
                {
                    "id": "frightened",
                    "label": "Frightened",
                    "modifiers": [{"target": "mark", "delta": -2}]
                }
            ]
        }),
    )
}

/// The action reads the current Light balance and then spends one.
fn reading_light_book() -> Value {
    let mut spend = construct(
        "spend",
        "Spend",
        json!([
            {"op": "set", "name": "seen", "type": "number", "value": {"ref": "input.light"}}
        ]),
        json!({
            "inputs": [{"name": "light", "type": "number"}],
            "cost": [{"resource": "light", "amount": 1}]
        }),
    );
    spend["player_action"] = json!(true);
    let mut mark = construct(
        "mark",
        "Mark",
        json!([
            {"op": "set", "name": "note", "type": "boolean", "value": {"lit": true}}
        ]),
        json!({}),
    );
    mark["player_action"] = json!(true);
    document(
        json!([spend, mark]),
        json!({
            "revision": "read-light",
            "resources": [
                {"id": "light", "label": "Light", "initial": 2, "max": 2, "owner": "personal"}
            ]
        }),
    )
}

fn light_book() -> Value {
    let mut book = book_of();
    let mut gain = construct(
        "gain",
        "Gain",
        json!([
            {"op": "adjust", "resource": "light", "amount": {"lit": 1}}
        ]),
        json!({}),
    );
    gain["player_action"] = json!(true);
    book["procedures"].push(&gain);
    book.clone()
}

fn die_book() -> Value {
    let mut cast = construct(
        "cast",
        "Cast",
        json!([
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "against": {"lit": 4}},
            {
                "op": "set",
                "name": "face",
                "type": "number",
                "value": {"read": "die", "reading": "sum"}
            }
        ]),
        json!({}),
    );
    cast["player_action"] = json!(true);
    document(json!([cast]), json!({"revision": "dice"}))
}

fn nested_book() -> Value {
    let helper = construct(
        "helper",
        "Helper",
        json!([
            {"op": "set", "name": "n", "type": "number", "value": {"lit": 2}}
        ]),
        json!({"outputs": [{"name": "n", "type": "number"}]}),
    );
    let mut ask = construct(
        "ask",
        "Ask",
        json!([
            {"op": "call", "procedure": "helper", "as": "part"},
            {"op": "advance", "track": "clues", "amount": {"ref": "part"}}
        ]),
        json!({}),
    );
    ask["player_action"] = json!(true);
    document(
        json!([ask, helper]),
        json!({
            "revision": "nested",
            "tracks": [{"id": "clues", "label": "Clues", "initial": 0, "max": 5}]
        }),
    )
}

fn card_book() -> Value {
    let mut draw = construct(
        "draw",
        "Draw",
        json!([
            {"op": "draw", "from": "deck", "to": "hand", "as": "drawn"}
        ]),
        json!({}),
    );
    draw["player_action"] = json!(true);
    let mut use_ = construct(
        "use",
        "Use",
        json!([
            {"op": "set", "name": "used", "type": "boolean", "value": {"lit": true}}
        ]),
        json!({"available": {"after": "draw"}}),
    );
    use_["player_action"] = json!(true);
    document(
        json!([draw, use_]),
        json!({
            "revision": "cards",
            "zones": [{"id": "deck", "initial": ["lantern"]}, {"id": "hand", "initial": []}]
        }),
    )
}

fn number_book() -> Value {
    let mut ask = construct(
        "ask",
        "Ask",
        json!([
            {
                "op": "choice",
                "as": "n",
                "type": "number",
                "participant": "gm",
                "prompt": "How many?",
                "external": {
                    "domain": {"type": "integer", "min": 1, "max": 6},
                    "audience": "gm",
                    "timeout": "hold",
                    "continuation": "resume"
                }
            },
            {"op": "advance", "track": "clues", "amount": {"ref": "n"}}
        ]),
        json!({}),
    );
    ask["player_action"] = json!(true);
    document(
        json!([ask]),
        json!({
            "revision": "domain",
            "tracks": [{"id": "clues", "label": "Clues", "initial": 0, "max": 6}]
        }),
    )
}

fn held_of(level: &str) -> Value {
    let mut book = book_of();
    book["procedures"][0]["automation_level"] = json!(level);
    book["revision"] = json!(level);
    book.clone()
}

/// Page 109, as Studio writes it: a sum, then Insight, then a separate comparison.
///
/// The difficulty stays on `value.target`. It is not folded onto the roll.
fn search_book(target: i64, light: i64) -> Value {
    let mut search = construct(
        "search",
        "Search a room",
        json!([
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
            {
                "op": "set",
                "name": "total",
                "type": "number",
                "value": {
                    "calc": "add",
                    "of": [{"read": "die", "reading": "sum"}, {"ref": "resource.insight"}]
                }
            },
            {
                "op": "compare",
                "as": "margin",
                "left": {"ref": "total"},
                "right": {"ref": "value.target"}
            },
            {
                "op": "set",
                "name": "success",
                "type": "boolean",
                "value": {"calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}]}
            },
            {
                "op": "branch",
                "when": {"ref": "success"},
                "then": [{"op": "adjust", "resource": "clue", "amount": {"lit": 1}}]
            },
            {"op": "set", "name": "clues", "type": "number", "value": {"ref": "resource.clue"}},
            {"op": "commit"}
        ]),
        json!({
            "outputs": [
                {"name": "total", "type": "number"},
                {"name": "success", "type": "boolean"},
                {"name": "clues", "type": "number"}
            ],
            "cost": [{"resource": "light", "amount": 1}]
        }),
    );
    search["player_action"] = json!(true);
    document(
        json!([search]),
        json!({
            "revision": "paper-109",
            "resources": [
                {
                    "id": "light",
                    "label": "Light",
                    "min": 0,
                    "max": 6,
                    "initial": light,
                    "owner": "personal"
                },
                {
                    "id": "insight",
                    "label": "Insight",
                    "min": 0,
                    "max": 6,
                    "initial": 1,
                    "owner": "personal"
                },
                {
                    "id": "clue",
                    "label": "Clue",
                    "min": 0,
                    "max": 99,
                    "initial": 0,
                    "owner": "personal"
                }
            ],
            "values": [{"id": "target", "type": "number", "initial": target}]
        }),
    )
}

fn turns(engine: &Table) -> Value {
    let rows = engine.session()["conditions"].or(json!([]));
    if rows.truthy() {
        rows[0]["duration"]["turns"].clone()
    } else {
        Value::Null
    }
}

/// The commands that the save holds, in the order they were settled.
fn log(engine: &Table) -> Value {
    let file = Connection::open(&engine.file).expect("the save");
    let mut asked = file
        .prepare("select body from session_command where kind like 'log:%'")
        .expect("the log");
    let rows = asked
        .query_map([], |row| row.get::<_, String>(0))
        .expect("the log");
    let mut rows: Vec<Value> = rows
        .map(|body| serde_json::from_str(&body.expect("a row")).expect("a command"))
        .collect();
    rows.sort_by_key(|row| row["seq"].n());
    Value::Array(rows)
}

fn ids(engine: &Table) -> Value {
    list(log(engine).rows().iter().map(|row| &row["request"]["id"]))
}

/// Run `during` while the save file refuses this one command, as a full disk would.
fn with_no_room_for(engine: &Table, command: &str, during: impl FnOnce()) {
    let tell = |sql: &str| {
        Connection::open(&engine.file)
            .expect("the save")
            .execute_batch(sql)
            .expect("the trigger");
        engine.reload();
    };
    tell(&format!(
        "create table if not exists session_command (campaign_id text not null, kind text not null, \
         id text not null, body text not null, at text, primary key (campaign_id, kind, id)); \
         create trigger no_room before insert on session_command \
         when new.id = '{command}' begin select raise(abort, 'no space'); end;"
    ));
    during();
    tell("drop trigger no_room;");
    // That command never happened, so playing the campaign again leaves it out.
    engine.forget_command(command);
}

fn open(book: &Value, name: &str, dice: impl Into<Dice>) -> Table {
    one_room(book, name, Value::Null, dice.into())
}

fn two(book: &Value, name: &str, dice: impl Into<Dice>) -> Table {
    let party = json!([
        {"id": "ada", "name": "Ada", "hp": 10},
        {"id": "bo", "name": "Bo", "hp": 10}
    ]);
    one_room(book, name, party, dice.into())
}

/// Press an action. An empty command is a request without an id.
fn play(engine: &Table, action: &str, command: &str, actor: &str) -> Value {
    let id = if command.is_empty() {
        Value::Null
    } else {
        json!(command)
    };
    engine.act(actor, action, json!({"command_id": id}))
}

fn refused(engine: &Table, action: &str, command: &str, actor: &str) -> String {
    denied(|| play(engine, action, command, actor))
}

/// What waits for the GM, as the GM's own desk shows it.
fn asked(engine: &Table) -> Value {
    engine.ask("gm", "/api/state")["procedure_prompt"].clone()
}

/// The GM answers the open question, or the one that `decision` names.
fn answer(engine: &Table, value: impl Serialize, command: &str, decision: &Value) -> Value {
    let decision = decision.or(&asked(engine)["decision"]);
    let body = json!({
        "op": "procedure_answer", "decision": decision, "value": value, "command_id": command,
    });
    engine.post("gm", "/api/gm/act", body)
}

fn refused_answer(
    engine: &Table,
    value: impl Serialize,
    command: &str,
    decision: &Value,
) -> String {
    denied(|| answer(engine, &value, command, decision))
}

/// What Rust says of the same requests played again at a fresh table.
fn replays_as(engine: &Table, kept: &Value) -> Value {
    let close = |table: &Value| {
        let session = &table["session"];
        merged(
            table,
            json!({"fingerprint": call("fingerprint", json!([{"state": session}]))}),
        )
    };
    let again = engine.replay();
    let told = call(
        "replay_traverse",
        json!([[], {
            "divergences": [],
            "seated": true,
            "status": again["status"],
            "expected_status": kept["status"],
            "final_location": again["current_location"],
            "expected_location": kept["current_location"],
            "actual": close(&again),
            "recorded": close(kept),
        }]),
    );
    json!({"ok": told["ok"], "divergences": told["divergences"]})
}

fn replays(engine: &Table) -> Value {
    replays_as(engine, &engine.campaign())
}

// --- answers and receipts
/// 02. A pinned campaign plays on the Rust table, and a paused procedure resumes.
#[test]
fn a_suspended_action_survives_restart_and_a_repeated_answer() {
    let engine = open(&held_of("manual"), "manual", []);
    assert_eq!(
        play(&engine, "mark", "start", "pc")["outcome"]["id"],
        "waiting"
    );
    engine.reload();
    assert!(turns(&engine).is_null());
    let answer = engine.panel("pc")["actions"]
        .rows()
        .iter()
        .find(|row| row["id"].s().starts_with("answer-"))
        .map(|row| row["id"].clone())
        .unwrap();
    play(&engine, answer.s(), "hold", "pc");
    assert_eq!(turns(&engine), 2);
    assert!(play(&engine, answer.s(), "hold", "pc").on("duplicate"));
    assert_eq!(turns(&engine), 2);
    assert_eq!(ids(&engine), json!(["start", "hold"]));
    assert_eq!(replays(&engine), json!({"ok": true, "divergences": []}));
}

/// R2. The same id returns the stored refusal after the campaign changes.
#[test]
fn a_refused_command_keeps_its_id_when_the_table_changes() {
    let engine = open(&light_book(), "refused", []);
    let light = || engine.value("pc", "light");
    assert!(refused(&engine, "spend", "try", "pc").contains("Insufficient Light"));
    play(&engine, "gain", "gain", "pc");
    assert_eq!(light(), 1);
    assert!(refused(&engine, "spend", "try", "pc").contains("Insufficient Light"));
    engine.reload();
    assert!(refused(&engine, "spend", "try", "pc").contains("Insufficient Light"));
    assert_eq!(light(), 1);
    assert!(refused(&engine, "mark", "try", "pc").contains("already stored a different payload"));
    assert_eq!(light(), 1);
    play(&engine, "spend", "again", "pc");
    assert_eq!(light(), 0);
    assert_eq!(ids(&engine), json!(["try", "gain", "again"]));
    assert_eq!(
        list(log(&engine).rows().iter().map(|row| &row["status"])),
        json!(["refused", "completed", "completed"])
    );
}

/// R2. play, answer, cancel, and end_turn each return one receipt with schema, digest, and id.
#[test]
fn play_answer_cancel_and_end_turn_each_return_one_receipt() {
    let manual = open(&held_of("manual"), "receipt-manual", []);
    let judged = open(&held_of("adjudicated"), "receipt-answer", []);
    play(&manual, "mark", "play-1", "pc");
    play(&manual, "cancel", "cancel-1", "pc");
    play(&manual, "end-turn", "turn-1", "pc");
    play(&judged, "mark", "play-2", "pc");
    answer(&judged, "Approve", "answer-1", &Value::Null);
    let rows = joined(log(&manual), log(&judged));
    assert_eq!(
        list(
            rows.rows()
                .iter()
                .map(|row| json!([row["receipt"]["command"], row["receipt"]["id"]]))
        ),
        json!([
            ["play", "play-1"],
            ["cancel", "cancel-1"],
            ["end_turn", "turn-1"],
            ["play", "play-2"],
            ["answer", "answer-1"]
        ])
    );
    for row in rows.rows() {
        assert_eq!(row["receipt"]["schema"], 1);
        assert_eq!(row["receipt"]["digest"], row["digest"]);
        assert!(row.on("digest"));
    }
}

/// R4. The executor is recorded before the first seat projection, which comes from Rust.
#[test]
fn the_first_screen_comes_from_the_pinned_rules() {
    let mut book = held_of("adjudicated");
    book["tracks"] = json!([{"id": "tide", "label": "Tide", "initial": 1, "max": 4}]);
    let engine = open(&book, "first-screen", []);
    // The save names the rules before anyone has a screen.
    assert_eq!(engine.document(), call("lower", json!([book])));
    let panel = engine.panel("pc");
    let blocked = object(
        panel["actions"]
            .rows()
            .iter()
            .map(|row| (text(&row["id"]), row["blocked"].clone())),
    );
    assert_eq!(
        blocked,
        json!({"mark": "", "spend": "Insufficient Light", "end-turn": ""})
    );
    let found = panel["resources"].clone();
    assert_eq!(
        json!([found[0]["id"], found[0]["current"], found[0]["maximum"]]),
        json!(["light", 0, 2])
    );
    let found_2 = panel["tracks"].clone();
    assert_eq!(
        json!([
            found_2[0]["kind"],
            found_2[0]["current"],
            found_2[0]["maximum"]
        ]),
        json!(["clock", 1, 4])
    );
    play(&engine, "mark", "mark", "pc");
    let asked = asked(&engine);
    assert_eq!(
        json!([asked["allowed"], asked["actor"]]),
        json!([["Approve"], "pc"])
    );
    assert!(asked.on("decision"));
}

#[test]
fn the_gm_answer_keeps_its_id_across_a_restart() {
    let engine = open(&held_of("adjudicated"), "gm-answer", []);
    play(&engine, "mark", "mark", "pc");
    let decision = asked(&engine)["decision"].clone();
    answer(&engine, "Approve", "gm-1", &decision);
    assert_eq!(turns(&engine), 2);
    engine.reload();
    answer(&engine, "Approve", "gm-1", &decision);
    assert_eq!(turns(&engine), 2);
    assert_eq!(ids(&engine), json!(["mark", "gm-1"]));
}

#[test]
fn a_stale_gm_answer_settles_no_later_question() {
    let engine = open(&held_of("adjudicated"), "stale-answer", []);
    play(&engine, "mark", "mark-1", "pc");
    let first = asked(&engine)["decision"].clone();
    answer(&engine, "Approve", "gm-1", &first);
    play(&engine, "mark", "mark-2", "pc");
    assert_ne!(asked(&engine)["decision"], first);
    let before = engine.game();
    assert!(refused_answer(&engine, "Approve", "gm-2", &first).contains("no longer open"));
    assert_eq!(engine.game(), before);
}

#[test]
fn a_gm_word_and_a_gm_number_are_refused() {
    let engine = open(&held_of("adjudicated"), "gm-word", []);
    play(&engine, "mark", "mark", "pc");
    let decision = asked(&engine)["decision"].clone();
    assert!(refused_answer(&engine, "nope", "gm-word", &Value::Null).contains("Approve the action"));
    assert_eq!(asked(&engine)["decision"], decision);
    assert!(turns(&engine).is_null());
    let numbered = open(&number_book(), "gm-number", []);
    play(&numbered, "ask", "ask", "pc");
    for (value, command) in [(json!(9), "gm-high"), (json!(true), "gm-bool")] {
        assert!(
            refused_answer(&numbered, &value, command, &Value::Null).contains("requested range")
        );
    }
    assert_eq!(numbered.track("pc", "clues"), 0);
    answer(&numbered, 4, "gm-ok", &Value::Null);
    numbered.reload();
    assert_eq!(numbered.track("pc", "clues"), 4);
    assert!(replays(&numbered).on("ok"));
}

// --- a save that fails, and playing the same commands again
/// R5. Replay of the supported lifecycle passes in Rust alone. Rust builds the fingerprint and returns the verdict. A rolled-back save is not a replay step, a stale decision ticket is rejected again, and the saved roller stream stays intact.
#[test]
fn replay_keeps_the_roller_stream_and_refuses_a_stale_ticket_again() {
    let cast = die_book()["procedures"][0].clone();
    let mut book = held_of("adjudicated");
    book["procedures"].push(&cast);
    // The table throws its own dice here, so what they show comes from its saved stream.
    let (engine, other) = (
        open(&book, "stream", Dice::Own),
        open(&book, "stream", Dice::Own),
    );
    let face = |table: &Table| table.session()["tape"][0]["faces"].clone();
    play(&other, "cast", "cast-1", "pc");
    let first = face(&other);
    play(&other, "cast", "cast-2", "pc");
    let second = face(&other);

    let before = engine.game();
    with_no_room_for(&engine, "rolled", || {
        assert!(refused(&engine, "cast", "rolled", "pc").contains("no space"));
        assert_eq!(engine.game(), before);
    });
    assert_eq!(log(&engine), json!([]));
    assert_eq!(engine.game(), before);
    play(&engine, "cast", "cast-1", "pc");
    assert_eq!(face(&engine), first);
    play(&engine, "mark", "mark", "pc");
    assert!(
        refused_answer(&engine, "Approve", "stale", &json!("d-gone.1")).contains("no longer open")
    );
    assert!(turns(&engine).is_null());
    answer(&engine, "Approve", "fresh", &Value::Null);
    assert_eq!(turns(&engine), 2);
    engine.reload();
    play(&engine, "cast", "cast-2", "pc");
    assert_eq!(face(&engine), second);
    assert_eq!(
        ids(&engine),
        json!(["cast-1", "mark", "stale", "fresh", "cast-2"])
    );
    assert_eq!(replays(&engine), json!({"ok": true, "divergences": []}));
    let stale = log(&engine)[2].clone();
    assert_eq!(
        json!([stale["status"], stale["reason"]]),
        json!(["refused", "That decision is no longer open"])
    );
}

/// 22. A seated id is stored once, including a refusal. The player desk and GM desk reuse it. A failed save leaves no replay entry, so the retry is the only step. A stale ticket is rejected on replay. Two seats keep their own ids across a reconnect. A command with no id is a separate submission.
#[test]
fn a_seated_id_is_stored_once_across_desks_seats_and_a_failed_save() {
    let mut book = light_book();
    book["resources"][0]["max"] = json!(9);
    book["procedures"][0]["automation_level"] = json!("adjudicated");
    let engine = two(&book, "seated-ids", Dice::Own);
    let light = |who: &str| engine.value(who, "light");
    with_no_room_for(&engine, "retry", || {
        assert!(refused(&engine, "gain", "retry", "ada").contains("no space"));
        assert_eq!(light("ada"), 0);
    });
    assert_eq!(log(&engine), json!([]));
    for _ in 0..2 {
        play(&engine, "gain", "retry", "ada");
        assert_eq!(light("ada"), 1);
    }
    for _ in 0..2 {
        assert!(refused(&engine, "spend", "refuse", "bo").contains("Insufficient Light"));
    }
    play(&engine, "gain", "bo-gain", "bo");
    assert_eq!(json!([light("ada"), light("bo")]), json!([1, 1]));
    assert_eq!(ids(&engine), json!(["retry", "refuse", "bo-gain"]));
    assert_eq!(log(&engine)[1]["status"], "refused");

    engine.reload();
    play(&engine, "gain", "retry", "ada");
    play(&engine, "gain", "bo-gain", "bo");
    assert!(refused(&engine, "spend", "refuse", "bo").contains("Insufficient Light"));
    assert_eq!(json!([light("ada"), light("bo")]), json!([1, 1]));

    play(&engine, "mark", "mark", "ada");
    let asked = asked(&engine)["decision"].clone();
    assert!(
        refused_answer(&engine, "Approve", "stale", &json!("d-gone.1")).contains("no longer open")
    );
    for _ in 0..2 {
        answer(&engine, "Approve", "approve", &asked);
    }
    assert_eq!(turns(&engine), 2);
    assert_eq!(
        ids(&engine),
        json!(["retry", "refuse", "bo-gain", "mark", "stale", "approve"])
    );

    for _ in 0..2 {
        engine.post(
            "ada",
            "/api/act",
            json!({"type": "kernel_action", "action": "gain"}),
        );
    }
    assert_eq!(light("ada"), 3);
    assert_eq!(log(&engine).len(), 8);
    assert_eq!(replays(&engine), json!({"ok": true, "divergences": []}));
}

/// 08. Seated replay keeps both players, the GM, and a reload, and a changed hit-point total is rejected.
#[test]
fn seated_replay_keeps_both_players_the_gm_and_a_reload() {
    let mut book = search_book(4, 1);
    book["procedures"][0]["automation_level"] = json!("assisted");
    let mut follow = construct(
        "follow",
        "Follow",
        json!([
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "against": {"lit": 4}},
            {"op": "adjust", "resource": "light", "amount": {"lit": 1}}
        ]),
        json!({"available": {"calc": "gte", "of": [{"ref": "resource.light"}, {"lit": 1}]}}),
    );
    follow.update(json!({"player_action": true, "automation_level": "adjudicated"}));
    book["procedures"].push(&follow);
    let engine = two(&book, "seated-replay", Dice::Own);
    assert_eq!(
        play(&engine, "search", "one", "ada")["outcome"]["id"],
        "waiting"
    );
    engine.reload();
    let proceed = engine.panel("ada")["actions"]
        .rows()
        .iter()
        .find(|row| row["label"] == "Continue")
        .map(|row| row["id"].clone())
        .unwrap();
    play(&engine, proceed.s(), "two", "ada");
    engine.reload();
    assert_eq!(
        play(&engine, "follow", "three", "bo")["outcome"]["id"],
        "waiting"
    );
    engine.reload();
    assert_eq!(asked(&engine)["actor"], "bo");
    answer(&engine, "Approve", "four", &Value::Null);
    engine.reload();
    assert_eq!(
        list(
            log(&engine).rows()[..3]
                .iter()
                .map(|row| &row["request"]["actor"])
        ),
        json!(["ada", "ada", "bo"])
    );
    assert_eq!(
        json!([engine.value("ada", "light"), engine.value("bo", "light")]),
        json!([0, 2])
    );
    assert_eq!(replays(&engine), json!({"ok": true, "divergences": []}));

    let mut hurt = engine.campaign();
    assert_eq!(hurt["scenario"]["party"][0]["hp"], 10);
    hurt["scenario"]["party"][0]["hp"] = json!(0);
    let told = replays_as(&engine, &hurt);
    assert!(told.off("ok"));
    assert!(
        told["divergences"]
            .rows()
            .iter()
            .any(|row| row["note"].s().contains("diverged")),
        "{}",
        told
    );
    let mut spent = engine.campaign();
    spent["session"]["values"]["[\"ada\", \"clue\"]"] = json!(9);
    assert!(replays_as(&engine, &spent).off("ok"));
}

/// P0-A. A failed turn log leaves the condition in place, and the logged turn replays.
#[test]
fn a_logged_turn_replays_after_a_condition_expires() {
    let mut book = book_of();
    book["procedures"][0]["steps"][0]["duration"] = json!({"turns": 1});
    let engine = open(&book, "turn-replay", []);
    play(&engine, "mark", "mark", "pc");
    with_no_room_for(&engine, "turn", || {
        assert!(refused(&engine, "end-turn", "turn", "pc").contains("no space"));
        assert_eq!(engine.session()["conditions"][0]["id"], "frightened");
        assert_eq!(ids(&engine), json!(["mark"]));
    });
    assert_eq!(engine.session()["conditions"][0]["id"], "frightened");
    play(&engine, "end-turn", "turn", "pc");
    assert_eq!(engine.session()["conditions"], json!([]));
    assert_eq!(ids(&engine), json!(["mark", "turn"]));
    assert_eq!(log(&engine)[1]["command"], "end_turn");
    assert!(replays(&engine).on("ok"));
}

/// P0-B and 03. Replay keeps the saved campaign after the authoring profile is gone.
#[test]
fn a_campaign_outlives_the_book_it_began_from() {
    let engine = open(&book_of(), "pinned-book", []);
    play(&engine, "mark", "mark", "pc");
    let (kept, held) = (engine.document(), engine.shelf.book_file("pinned-book"));
    let mut rewritten = read_json(&held);
    rewritten["procedures"]["procedures"] = list(
        rewritten["procedures"]["procedures"]
            .rows()
            .iter()
            .filter(|row| row["id"] == "spend"),
    );
    std::fs::write(&held, rewritten.to_string()).expect("the book");
    for gone in [false, true] {
        {
            let _case = in_case(json!({"gone": gone}));
            if gone {
                std::fs::remove_file(&held).expect("the book");
            }
            engine.reload();
            assert_eq!(engine.document(), kept);
            assert_eq!(turns(&engine), 2);
            assert_eq!(engine.offers("pc")["mark"], "");
        }
    }
    play(&engine, "mark", "again", "pc");
    assert_eq!(ids(&engine), json!(["mark", "again"]));
    assert!(replays(&engine).on("ok"));
}

// --- what a book's actions may do
#[test]
fn a_resource_input_refilled_after_a_spend_is_still_the_same_request() {
    let engine = open(&reading_light_book(), "read-light", []);
    for again in [false, true] {
        let told = play(&engine, "spend", "spend-1", "pc");
        assert_eq!(told.get_or("duplicate", false), again);
        assert_eq!(engine.value("pc", "light"), 1);
    }
    assert!(
        refused(&engine, "mark", "spend-1", "pc").contains("already stored a different payload")
    );
    assert_eq!(engine.value("pc", "light"), 1);
}

#[test]
fn an_action_on_yourself_cannot_be_aimed_at_someone_else() {
    let engine = two(&book_of(), "aimed", []);
    assert!(
        denied(|| engine.act("ada", "mark", json!({"command_id": "mark", "target": "bo"})))
            .contains("targets yourself")
    );
    engine.reload();
    assert!(turns(&engine).is_null());
}

#[test]
fn an_unbound_number_is_refused_before_it_can_spend() {
    let mut book = book_of();
    book["procedures"][0].update(json!({
        "inputs": [{"name": "stake", "type": "number"}],
        "cost": [{"resource": "light", "amount": 1}]
    }));
    book["resources"][0]["initial"] = json!(1);
    let engine = open(&book, "unbound-stake", []);
    assert_eq!(
        engine.offers("pc")["mark"],
        "Bind the input stake in Studio"
    );
    for _ in 0..2 {
        assert_eq!(
            refused(&engine, "mark", "stake-1", "pc"),
            "Bind the input stake in Studio"
        );
        engine.reload();
    }
    assert!(turns(&engine).is_null());
    assert_eq!(engine.value("pc", "light"), 1);
    assert_eq!(ids(&engine), json!(["stake-1"]));
}

#[test]
fn a_helper_result_advances_the_callers_track() {
    let engine = open(&nested_book(), "nested", []);
    play(&engine, "ask", "", "pc");
    assert_eq!(engine.track("pc", "clues"), 2);
}

#[test]
fn a_drawn_card_grants_the_action_that_follows_it() {
    let engine = open(&card_book(), "cards", []);
    assert!(engine.offers("pc").on("use"));
    play(&engine, "draw", "", "pc");
    assert_eq!(engine.session()["zones"]["hand"], json!(["lantern"]));
    play(&engine, "use", "", "pc");
}

/// A table whose book says what is on each screen.
fn laid_out(document: &Value, name: &str, player: Value) -> Table {
    let shelf = Shelf::new();
    shelf.save(json!({
        "id": name, "name": name, "family": "blank", "procedures": document,
        "layout": {"gm": {"scene": ["actions", "advance"]}, "player": player},
    }));
    let scene = json!({
        "id": "room", "title": "Room", "ruleset": name, "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [{"id": "pc", "name": "Charles", "hp": 10}],
    });
    shelf.table(&scene, &format!("camp-{name}"), 7, Dice::from([]))
}

/// The saved player screen decides whether player procedures are offered.
#[test]
fn a_shelved_actions_control_is_not_offered_and_changes_nothing() {
    let mut engine = laid_out(
        &book_of(),
        "shelved",
        json!({
            "play": ["scene"],
            "off": ["actions", "authored_actions"]
        }),
    );
    for _ in 0..2 {
        assert_eq!(keys(&engine.offers("pc")), json!(["end-turn"]));
        assert!(refused(&engine, "mark", "", "pc").contains("Put Actions on the player screen"));
        engine.reload();
    }
    assert!(turns(&engine).is_null());
    engine = laid_out(
        &book_of(),
        "shown",
        json!({
            "play": ["actions", "authored_actions"],
            "off": []
        }),
    );
    assert!(engine.offers("pc").has("mark"));
    play(&engine, "mark", "mark", "pc");
    assert_eq!(turns(&engine), 2);
    let layout = engine.ask("pc", "/api/state")["system"]["layout"].clone();
    assert_eq!(
        layout["player"]["play"],
        json!(["actions", "authored_actions"])
    );
}

/// Face 3 plus Insight 1 is 4: a tie against 4 gains the clue, and 5 does not.
#[test]
fn a_saved_search_is_played_and_reloaded() {
    for (name, target, light, clues) in [
        ("tie", 4, 1, json!(1)),
        ("miss", 5, 1, json!(0)),
        ("dark", 4, 0, Value::Null),
    ] {
        {
            let _case = in_case(json!({"case": name}));
            let engine = open(
                &search_book(target, light),
                &format!("{}{}", "paper-", name),
                [3],
            );
            let value = |key: &str| engine.value("pc", key);
            if clues.is_null() {
                for _ in 0..2 {
                    assert!(refused(&engine, "search", "s", "pc").contains("Insufficient Light"));
                    engine.reload();
                }
                assert_eq!(
                    json!([value("clue"), engine.session().get_or("tape", json!([]))]),
                    json!([0, []])
                );
                continue;
            }
            for _ in 0..2 {
                play(&engine, "search", "s", "pc");
                engine.reload();
                assert_eq!(
                    json!([value("light"), value("insight"), value("clue")]),
                    json!([0, 1, clues])
                );
            }
        }
    }
}

/// 10. Table layouts are played as seats, and the Studio report and the host plan name the same plays.
#[test]
fn the_studio_report_matches_the_host_plan_and_the_seat_offers() {
    let source = json!({
        "id": "authority",
        "name": "Lamp",
        "family": "blank",
        "sheet": "written",
        "characters": [{"id": "ada", "name": "Ada", "nerve": 2}],
        "kit": {
            "items": {
                "lamp": {
                    "id": "lamp",
                    "name": "Lamp",
                    "light": 2,
                    "plays": [
                        {
                            "name": "Shine",
                            "cost": {"resource": "light", "amount": 1},
                            "effect": {
                                "operation": "move",
                                "target": "ally",
                                "amount": 1,
                                "parameters": {}
                            }
                        }
                    ]
                }
            }
        },
        "world": {"climates": {"fog": {"label": "Fog", "severity": 1}}},
        "procedures": {
            "version": 1,
            "revision": "compare",
            "resources": [
                {
                    "id": "light",
                    "label": "Light",
                    "min": 0,
                    "max": 6,
                    "initial": 1,
                    "owner": "personal"
                }
            ],
            "procedures": [
                {
                    "id": "search",
                    "label": "Search",
                    "player_action": true,
                    "steps": [{"op": "adjust", "resource": "light", "amount": {"lit": -1}}]
                }
            ]
        },
        "layout": {"player": {"play": ["actions"]}, "gm": {"scene": ["actions"]}}
    });
    let bundle = call("bundle", json!([source]));
    let host = call("host_plan", json!([bundle["draft"]]));
    assert!(bundle.on("ok"), "{}", bundle["diagnostics"]);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let fields = object(bundle["draft"]["rules"]["fields"].rows().iter().map(|row| {
        (
            text(json!([row["owner"], row["id"]])),
            row["initial"]["number"].clone(),
        )
    }));
    let resources = object(
        host["plan"]["resources"]
            .rows()
            .iter()
            .map(|row| (text(&row["id"]), row["initial"].clone())),
    );
    assert_eq!(
        fields[text(json!(["ada", "nerve"])).as_str()],
        resources["ada.nerve"]
    );
    assert_eq!(
        fields[text(json!(["lamp", "light"])).as_str()],
        resources["lamp.light"]
    );
    assert_eq!(
        fields[text(json!(["fog", "severity"])).as_str()],
        resources["fog.severity"]
    );
    assert_eq!(resources["ada.nerve"], 2);
    assert_eq!(resources["lamp.light"], 2);
    assert_eq!(resources["fog.severity"], 1);
    let report = sorted(&list(bundle["actions"].rows().iter().map(|row| &row["id"])));
    assert_eq!(report, json!(["lamp-shine", "search"]));
    assert_eq!(
        sorted(&list(
            host["plan"]["procedures"]
                .rows()
                .iter()
                .filter(|row| row.on("player_action"))
                .map(|row| &row["id"])
        )),
        report
    );
    assert!(!bundle["report"]["actions"].has("table.seat.gm"));
    let seats = list(
        call("import_checks", json!([source]))["draft"]["rules"]["actions"]
            .rows()
            .iter()
            .map(|row| &row["seat"]),
    );
    assert!(seats.has("actor.seat.player"));
    assert!(!seats.has("table.seat.player"));

    let engine = laid_out(&host["plan"], "compare", json!({"play": ["actions"]}));
    assert_eq!(
        sorted(&keys(&engine.offers("pc"))),
        sorted(&joined(&report, json!(["end-turn"])))
    );
    let guide = engine.ask("gm", "/api/state")["authored"].clone();
    assert_eq!(
        list(guide["actions"].rows().iter().map(|row| &row["id"])),
        json!(["end-turn"])
    );
    assert_eq!(engine.value("pc", "actor.light"), 1);
    play(&engine, "search", "search", "pc");
    assert_eq!(engine.value("pc", "actor.light"), 0);
}
