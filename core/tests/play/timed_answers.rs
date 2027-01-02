//! M20. Questions that have to be answered in time. The host keeps the clock, a
//! lost connection is not a forfeit, and a game played again ends the same way.

use enedi_core::native_host::{serve, serve_forever, NativeHost};
use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, lit, published, ref_to, refused_publication, resource,
    Project,
};
use crate::table::*;

const THREE: [&str; 3] = ["ada", "bo", "cy"];
const START: i64 = 1_000_000;

fn seated(book: &Value) -> Project {
    let seats = THREE.map(|seat| json!({"id": seat, "name": capital(seat), "hp": 10}));
    let table = published(book, Dice::Seed(1), &json!(seats), &Value::Null);
    at(&table, 0, &THREE);
    table
}

/// Set the clock to this long after the start, in milliseconds, and let these
/// seats' screens ask for news.
fn at(table: &Project, ms: i64, here: &[&str]) {
    table.engine.clock(START + ms);
    for seat in here {
        table.view(seat);
    }
}

/// Let time pass up to a moment, with screens that ask for news all the while.
fn pass(table: &Project, from: i64, to: i64, here: &[&str]) {
    (from..to)
        .step_by(4_000)
        .skip(1)
        .for_each(|ms| at(table, ms, here));
    at(table, to, here);
}

fn is(name: &str, value: impl serde::Serialize) -> Value {
    calc("eq", json!([ref_to(name), lit(value)]), json!({}))
}

fn numbers() -> Value {
    let row = |id: &str, from: i64| resource(id, from, 999, "personal", json!({}));
    json!({"resources": [row("held", 0), row("fell", 0), row("took", 0), row("clock", 30)]})
}

fn asked(name: &str, who: &str, time: Value) -> Value {
    let mut step = json!({"op": "choice", "as": name, "prompt": "Catch it?", "type": "text",
        "options": [{"id": "catch", "label": "Catch"}, {"id": "drop", "label": "Drop"}],
        "time": time});
    if !who.is_empty() {
        step["ask"] = json!({"who": who});
    }
    step
}

/// One player has ten seconds, and lets go when they are over.
fn vase(more: Value) -> Value {
    let time = merged(json!({"limit": lit(10), "out": "drop"}), more);
    let then = json!([
        asked("grip", "", time),
        branch(
            json!({"all": [is("grip", "catch"), is("grip.late", false)]}),
            json!([adjust("held", 1, json!({}))]),
            json!([adjust("fell", 1, json!({}))]),
        ),
        adjust("took", ref_to("grip.seconds"), json!({})),
    ]);
    book("vase", json!([action("reach", then, json!({}))]), numbers())
}

fn end(table: &Project, seat: &str) -> [i64; 3] {
    ["held", "fell", "took"].map(|name| table.balance(name, seat).as_i64().unwrap())
}

fn waits(table: &Project) -> bool {
    table.state()["pause"].truthy()
}

#[test]
fn an_answer_counts_up_to_the_last_moment_and_not_after_it() {
    for (reached, ends) in [
        (9_999, [1, 0, 10]),
        (10_000, [1, 0, 10]),
        (10_001, [0, 1, 10]),
    ] {
        let _case = crate::written::in_case(json!({"reached": reached}));
        let table = seated(&vase(json!({})));
        table.play("reach", "ada", json!({}));
        let clock = table.view("ada")["timer"].clone();
        assert_eq!(
            (&clock["left"], &clock["own"]),
            (&json!(10_000), &json!(true))
        );
        pass(&table, 0, 9_000, &THREE);
        assert_eq!(table.view("bo")["timer"]["left"], 1_000);
        let catch = text(&table.answers("ada")["Catch"]);
        table.engine.clock(START + reached);
        if reached > 10_000 {
            denied(|| table.play(&catch, "ada", json!({})));
        } else {
            table.play(&catch, "ada", json!({}));
        }
        assert!(!waits(&table));
        assert_eq!(end(&table, "ada"), ends);
        table.proof();
    }
}

#[test]
fn a_press_that_reached_the_host_in_time_beats_the_clock() {
    let table = seated(&vase(json!({})));
    table.play("reach", "ada", json!({}));
    pass(&table, 0, 9_500, &THREE);
    let catch = text(&table.answers("ada")["Catch"]);
    // The host was busy, and turns to the press when the time is long over.
    table.engine.clock(START + 12_000);
    table.play(&catch, "ada", json!({"reached": START + 9_900}));
    assert_eq!(end(&table, "ada"), [1, 0, 10]);
    table.proof();
}

#[test]
fn a_lost_connection_is_not_a_forfeit() {
    let table = seated(&vase(json!({})));
    table.play("reach", "ada", json!({}));
    pass(&table, 0, 4_000, &THREE);
    // Ada's line drops for a minute. The others stay.
    pass(&table, 4_000, 64_000, &["bo", "cy"]);
    assert!(waits(&table));
    let clock = table.view("bo")["timer"].clone();
    assert_eq!(
        (&clock["left"], &clock["stopped"]),
        (&json!(6_000), &json!("away"))
    );
    let heard = text(table.engine.ask("bo", "/api/state"));
    assert!(heard.contains("Ada is away. The clock waits."), "{heard}");
    // Back again, with what was left, also after the table itself was closed.
    at(&table, 64_000, &THREE);
    assert_eq!(table.view("ada")["timer"]["left"], 6_000);
    pass(&table, 64_000, 66_000, &THREE);
    table.reload();
    at(&table, 300_000, &THREE);
    assert_eq!(table.view("ada")["timer"]["stopped"], Value::Null);
    let left = table.view("ada")["timer"]["left"].as_i64().unwrap();
    assert!((4_000..=6_000).contains(&left), "{left}");
    pass(&table, 300_000, 300_000 + left, &THREE);
    table.answer("Catch", "ada");
    assert_eq!(end(&table, "ada"), [1, 0, 10]);
    table.proof();
}

#[test]
fn the_author_can_let_the_clock_run_on() {
    let table = seated(&vase(json!({"away": "run"})));
    table.play("reach", "ada", json!({}));
    table.reload();
    at(&table, 11_000, &["bo"]);
    assert_eq!(end(&table, "ada"), [0, 1, 10]);
    table.proof();
}

#[test]
fn only_who_may_stops_the_clock() {
    let table = seated(&vase(json!({})));
    table.play("reach", "ada", json!({}));
    table.view("gm");
    at(&table, 3_000, &THREE);
    let press = |who: &str, does: &str| {
        let path = if who == "gm" {
            "/api/gm/act"
        } else {
            "/api/act"
        };
        table
            .engine
            .post(who, path, json!({"type": "clock", "do": does}))
    };
    assert_eq!(denied(|| press("ada", "hold")), "Only the GM can do that");
    for does in ["out", "left", "back"] {
        denied(|| press("gm", does));
    }
    press("gm", "hold");
    let catch = text(&table.answers("ada")["Catch"]);
    assert_eq!(
        table.refuse(&catch, "ada", json!({})),
        "The clock is stopped"
    );
    pass(&table, 3_000, 99_000, &["ada", "gm"]);
    assert_eq!(table.view("ada")["timer"]["left"], 7_000);
    press("gm", "go");
    at(&table, 101_000, &["ada"]);
    table.answer("Catch", "ada");
    assert_eq!(end(&table, "ada"), [1, 0, 5]);
}

#[test]
fn the_host_ends_a_question_when_nobody_sends_anything() {
    let table = seated(&vase(json!({"limit": lit(1), "away": "run"})));
    table.play("reach", "ada", json!({}));
    // The same file again, served as a real table is, by the real clock.
    let (file, id) = (table.engine.file.to_str().unwrap(), &table.engine.key);
    let host = NativeHost::open(file, id, json!({})).unwrap();
    let host = std::sync::Arc::new(host);
    let listener = serve(host.clone(), "127.0.0.1:0").unwrap();
    let served = host.clone();
    std::thread::spawn(move || serve_forever(served, listener));
    let over = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let held = host.table()["campaigns"][id]["session"].clone();
        held["values"][crate::table::cell("ada", "fell")] == 1
    });
    assert!(over, "{}", host.table()["campaigns"][id]);
}

#[test]
fn every_way_in_gets_the_hosts_time() {
    for op in ["submit", "apply"] {
        // Nobody has sat down yet, so Ada's seat is free for this connection.
        let seats = THREE.map(|seat| json!({"id": seat, "name": capital(seat), "hp": 10}));
        let table = published(&vase(json!({})), Dice::Seed(1), &json!(seats), &Value::Null);
        let (file, id) = (table.engine.file.to_str().unwrap(), &table.engine.key);
        let host = NativeHost::open(file, id, json!({})).unwrap();
        host.set_clock(Some(START));
        let join = json!({"op": "join", "connection_id": "ada", "seat": "ada", "claim_id": "a",
            "token": "guest-token"});
        let joined = host.request(join).unwrap();
        assert_eq!(joined["ok"], true, "{joined}");
        let send = |command: Value| {
            let request = json!({"op": op, "connection_id": "ada", "command": command,
                "connection_token": joined["connection_token"]});
            let said = host.client_request(request).unwrap();
            assert_eq!(said["code"], "APPLIED", "{op}: {said}");
        };
        send(
            json!({"schema": 1, "type": "play", "id": "one", "procedure": "reach",
            "actor": "ada", "inputs": {}}),
        );
        host.set_clock(Some(START + 4_000));
        // What the browser says about the time counts for nothing.
        send(
            json!({"schema": 1, "type": "answer", "id": "two", "actor": "ada", "now": 1,
            "choice": {"option": "catch"}}),
        );
        let held = host.snapshot()["campaigns"][id]["session"]["values"].clone();
        assert_eq!(held[crate::table::cell("ada", "took")], 4, "{op}: {held}");
    }
}

/// The first of the others to answer takes it.
fn race() -> Value {
    let time = json!({"limit": lit(10), "first": 1});
    let wins = json!([branch(
        is("quick", "catch"),
        json!([
            adjust("held", 1, json!({})),
            adjust("took", ref_to("quick.seconds"), json!({})),
        ]),
        json!([]),
    )]);
    let each = json!({"op": "each_answer", "asked": "throw", "as": "quick", "order": "time",
        "steps": wins});
    let steps = json!([asked("throw", "others", time), each]);
    book("toss", json!([action("toss", steps, json!({}))]), numbers())
}

#[test]
fn the_first_answer_ends_a_race() {
    let table = seated(&race());
    table.play("toss", "ada", json!({}));
    at(&table, 2_500, &THREE);
    assert_eq!(table.answers("ada"), json!({}));
    let catch = text(&table.answers("cy")["Catch"]);
    table.refuse(&catch, "ada", json!({}));
    table.answer("Catch", "cy");
    assert!(!waits(&table));
    table.refuse(&catch, "bo", json!({}));
    assert_eq!(end(&table, "cy"), [1, 0, 3]);
    assert_eq!(end(&table, "bo"), [0, 0, 0]);
    table.proof();
    // Nobody is quick enough, and the game goes on.
    table.play("toss", "ada", json!({}));
    pass(&table, 2_500, 12_500, &THREE);
    assert!(waits(&table));
    at(&table, 12_501, &["ada"]);
    assert!(!waits(&table));
    assert_eq!(end(&table, "cy"), [1, 0, 3]);
    table.proof();
}

#[test]
fn time_can_come_from_a_balance_that_runs_down() {
    let mut whole = vase(json!({"bank": "clock"}));
    let time = &mut whole["procedures"]["procedures"][0]["steps"][0]["time"];
    time.drop_key("limit");
    let table = seated(&whole);
    table.play("reach", "ada", json!({}));
    pass(&table, 0, 11_200, &THREE);
    table.answer("Catch", "ada");
    assert_eq!(table.balance("clock", "ada"), 18);
    table.play("reach", "ada", json!({}));
    pass(&table, 11_200, 29_201, &THREE);
    assert_eq!(table.balance("clock", "ada"), 0);
    assert_eq!(end(&table, "ada"), [1, 1, 30]);
    table.proof();
}

#[test]
fn sealed_answers_run_out_one_by_one_without_telling_who_is_late() {
    let mut ask = asked("plan", "everyone", json!({"limit": lit(10)}));
    ask["sealed"] = json!({"tells": "nothing"});
    let counts = json!([adjust("held", 1, json!({}))]);
    let each = json!({"op": "each_answer", "asked": "plan", "as": "one", "steps": counts});
    let plan = book(
        "plan",
        json!([action("plan", json!([ask, each]), json!({}))]),
        numbers(),
    );
    let table = seated(&plan);
    table.play("plan", "ada", json!({}));
    at(&table, 1_000, &THREE);
    table.answer("Catch", "bo");
    for seat in ["ada", "cy"] {
        let sent = text(table.engine.ask(seat, "/api/state"));
        assert!(!sent.contains("\"used\""), "{seat}: {sent}");
    }
    pass(&table, 1_000, 10_001, &THREE);
    assert!(!waits(&table));
    assert_eq!(THREE.map(|seat| end(&table, seat)[0]), [0, 1, 0]);
    table.proof();
}

#[test]
fn a_clock_does_not_lock_a_sealed_list_short_of_least() {
    // Timeout locks incomplete sealed answers: later steps must not read a short list.
    let mut ask = asked("plan", "everyone", json!({"limit": lit(10), "out": "drop"}));
    ask["sealed"] = json!({"picks": 2, "repeat": true});
    let counts = json!([adjust("held", 1, json!({}))]);
    let each = json!({"op": "each_answer", "asked": "plan", "as": "one", "steps": counts});
    let plan = book(
        "plan",
        json!([action("plan", json!([ask, each]), json!({}))]),
        numbers(),
    );
    let table = seated(&plan);
    table.play("plan", "ada", json!({}));
    pass(&table, 0, 10_001, &THREE);
    assert!(!waits(&table));
    assert_eq!(THREE.map(|seat| end(&table, seat)[0]), [2, 2, 2]);
    table.proof();
}

#[test]
fn a_clock_that_cannot_end_is_not_published() {
    let faults = |more: Value| text(refused_publication(&vase(more)));
    assert!(faults(json!({"out": "nothing"})).contains("always offered"));
    assert!(faults(json!({"limit": lit("soon")})).contains("number of seconds"));
    assert!(faults(json!({"first": 1})).contains("several seats"));
    assert!(faults(json!({"bank": "clock"})).contains("the balance that holds them"));
}
