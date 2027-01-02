//! M11 part A. A rule puts a question to another seat, or to several at once.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, lit, published, ref_to, refused_publication, resource,
    Project,
};
use crate::table::*;
use crate::written::in_case;

fn coins(open_to_others: bool) -> Value {
    json!({"resources": [
        resource("coin", 2, 9, "personal", json!({"other_write": open_to_others})),
        resource("tally", 0, 9, "personal", json!({})),
    ]})
}

fn yes_or_no() -> Value {
    json!([{"id": "yes", "label": "Yes", "value": true}, {"id": "no", "label": "No", "value": false}])
}

fn asks(name: &str, who: Value, options: Value) -> Value {
    json!({"op": "choice", "as": name, "prompt": "Will you?", "type": "boolean",
        "ask": who, "options": options})
}

fn answered(name: &str, answer: &str) -> Value {
    json!({"asked": name, "gave": answer})
}

fn four_seats(book: &Value) -> Project {
    let seats =
        ["ada", "bo", "cy", "di"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 10}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn sale(price: i64) -> Value {
    let pays = json!([{"id": "yes", "label": "Yes", "value": true,
        "when": calc("gte", json!([ref_to("resource.coin"), price]), json!({}))},
        {"id": "no", "label": "No", "value": false}]);
    book(
        "sale",
        json!([action(
            "sell",
            json!([
                asks("deal", json!({"who": "target"}), pays),
                branch(
                    ref_to("deal"),
                    json!([
                        adjust("coin", -price, json!({"target": answered("deal", "yes")})),
                        adjust("coin", price, json!({})),
                    ]),
                    json!([adjust("tally", 1, json!({}))])
                ),
            ]),
            json!({})
        )]),
        coins(true),
    )
}

#[test]
fn only_the_seat_that_was_asked_can_answer() {
    let table = four_seats(&sale(2));
    table.play("sell", "ada", json!({"target": "cy"}));
    table.reload();
    for (seat, why) in [
        ("ada", "Waiting for Cy to answer"),
        ("bo", "Waiting for Cy to answer"),
        ("cy", "Will you?"),
    ] {
        assert_eq!(table.blocked("sell", seat), why);
    }
    assert_eq!(table.answers("ada"), json!({}));
    assert_eq!(table.answers("bo"), json!({}));
    let answers = table.answers("cy");
    assert_eq!(keys(&answers), json!(["Yes", "No"]));
    for seat in ["ada", "bo"] {
        table.refuse(answers["Yes"].s(), seat, json!({}));
        let seen = text(table.engine.ask(seat, "/api/state"));
        assert!(!seen.contains("Will you?"), "{seat} was shown the question");
    }
    table.answer("Yes", "cy");
    assert_eq!(table.balance("coin", "ada"), 4);
    assert_eq!(table.balance("coin", "cy"), 0);
    assert_eq!(table.balance("coin", "bo"), 2);
    // The one who was asked answers by what they have, not by what the asker has.
    table.play("sell", "ada", json!({"target": "cy"}));
    assert_eq!(keys(&table.answers("cy")), json!(["No"]));
    table.answer("No", "cy");
    assert_eq!(table.balance("tally", "ada"), 1);
    table.proof();
}

#[test]
fn a_rule_finds_the_seat_by_where_it_sits_and_what_it_has() {
    let has = calc("gte", json!([ref_to("resource.coin"), 2]), json!({}));
    let ask = |who: &str| {
        json!([
            asks(
                "deal",
                json!({"who": who, "when": has, "none": "no"}),
                yes_or_no()
            ),
            adjust("coin", -1, json!({"target": answered("deal", "yes")})),
            branch(
                ref_to("deal"),
                json!([]),
                json!([adjust("tally", 1, json!({}))])
            ),
        ])
    };
    let authored = book(
        "toll",
        json!([
            action("ahead", ask("next"), json!({})),
            action("behind", ask("previous"), json!({})),
        ]),
        coins(true),
    );
    let table = four_seats(&authored);
    for (pressed, seat) in [("ahead", "cy"), ("ahead", "di"), ("behind", "ada")] {
        table.play(pressed, "bo", json!({}));
        assert!(table.answers(seat).truthy(), "{seat} should be asked");
        table.answer("Yes", seat);
        assert_eq!(table.balance("coin", seat), 1);
    }
    // Nobody else has two coins left, so the authored answer stands.
    table.play("ahead", "bo", json!({}));
    assert!(!table.state()["pause"].truthy());
    assert_eq!(table.balance("tally", "bo"), 1);
    table.proof();
}

fn vote(who: &str) -> Value {
    book(
        "council",
        json!([action(
            "propose",
            json!([
                asks("ballot", json!({"who": who}), yes_or_no()),
                adjust("coin", -1, json!({"target": answered("ballot", "yes")})),
                adjust("tally", answered("ballot", "yes"), json!({})),
            ]),
            json!({})
        )]),
        coins(true),
    )
}

#[test]
fn several_seats_answer_one_question_in_any_order() {
    for order in [["bo", "cy", "di"], ["di", "bo", "cy"]] {
        let _case = in_case(json!({"order": order}));
        let table = four_seats(&vote("others"));
        table.play("propose", "ada", json!({}));
        assert_eq!(table.answers("ada"), json!({}));
        assert_eq!(
            table.blocked("propose", "ada"),
            "Waiting for the other seats"
        );
        let first = table.answers(order[0]);
        table.answer("Yes", order[0]);
        table.refuse(first["No"].s(), order[0], json!({}));
        // The others see that one seat has answered, and not what it said.
        let waits = table.engine.ask(order[1], "/api/state");
        assert!(!text(&waits).contains("\"yes\""), "{waits}");
        table.reload();
        assert_eq!(table.balance("tally", "ada"), 0);
        table.answer("No", order[1]);
        table.answer("Yes", order[2]);
        assert_eq!(table.balance("tally", "ada"), 2);
        for (seat, left) in [(order[0], 1), (order[1], 2), (order[2], 1), ("ada", 2)] {
            assert_eq!(table.balance("coin", seat), left, "{seat}");
        }
        table.proof();
    }
}

#[test]
fn a_seat_cannot_answer_in_the_name_of_another() {
    let table = json!({"document": vote("others")["procedures"], "seats": ["ada", "bo", "cy"],
        "seating": {"order": ["ada", "bo", "cy"]}});
    let send = |session: &Value, command: Value| {
        let sent = enedi_core::executor::apply_command(&text(session), &text(&command));
        sent.map(|body| serde_json::from_str::<Value>(&body).unwrap()["session"].clone())
    };
    let play = json!({"schema": 1, "type": "play", "procedure": "propose", "actor": "ada"});
    let open = send(&table, play).unwrap();
    let says = |choice: Value| {
        send(
            &open,
            json!({"schema": 1, "type": "answer", "actor": "bo", "choice": choice}),
        )
    };
    for field in ["actor", "seat"] {
        let refused = says(json!({"option": "yes", (field): "cy"}));
        assert_eq!(refused.unwrap_err(), "Wrong seat", "{field}");
    }
    let given = says(json!({"option": "yes", "actor": "bo"})).unwrap();
    assert_eq!(given["pause"]["answers"], json!({"bo": "yes"}));
}

#[test]
fn whoever_is_asked_cannot_get_out_of_answering() {
    for who in ["next", "others"] {
        let table = json!({"document": vote(who)["procedures"], "seats": ["ada", "bo"],
            "seating": {"order": ["ada", "bo"]}});
        let send = |session: &Value, command: Value| {
            let sent = enedi_core::executor::apply_command(&text(session), &text(&command));
            sent.map(|body| serde_json::from_str::<Value>(&body).unwrap()["session"].clone())
        };
        let play = json!({"schema": 1, "type": "play", "procedure": "propose", "actor": "ada"});
        let open = send(&table, play).unwrap();
        let call_off = json!({"schema": 1, "type": "cancel", "actor": "bo"});
        assert_eq!(
            send(&open, call_off).unwrap_err(),
            "This question needs an answer"
        );
        for given in ["cancel", "maybe"] {
            let answer = json!({"schema": 1, "type": "answer", "actor": "bo",
                "choice": {"option": given, "actor": "bo"}});
            assert_eq!(
                send(&open, answer).unwrap_err(),
                "Unknown option",
                "{given}"
            );
        }
    }
}

#[test]
fn the_answer_for_nobody_stands_whatever_the_asker_has() {
    let mut authored = vote("next");
    let step = &mut authored["procedures"]["procedures"][0]["steps"][0];
    let rich = calc("gte", json!([ref_to("resource.coin"), 9]), json!({}));
    step["ask"] = json!({"who": "next", "when": rich.clone(), "none": "yes"});
    step["options"][0]["when"] = rich;
    let table = four_seats(&authored);
    table.play("propose", "ada", json!({}));
    assert!(!table.state()["pause"].truthy());
    table.proof();
}

#[test]
fn everyone_includes_whoever_asks_and_a_lone_player_asks_nobody() {
    let table = four_seats(&vote("everyone"));
    table.play("propose", "ada", json!({}));
    for seat in ["cy", "ada", "di", "bo"] {
        table.answer("Yes", seat);
    }
    assert_eq!(table.balance("tally", "ada"), 4);
    assert_eq!(table.balance("coin", "ada"), 1);
    table.proof();

    let alone = json!([{"id": "ada", "name": "Ada", "hp": 10}]);
    let table = published(&vote("others"), Dice::Seed(1), &alone, &Value::Null);
    table.play("propose", "ada", json!({}));
    assert_eq!(table.balance("tally", "ada"), 0);
    let table = published(&vote("everyone"), Dice::Seed(1), &alone, &Value::Null);
    table.play("propose", "ada", json!({}));
    table.answer("Yes", "ada");
    assert_eq!(table.balance("tally", "ada"), 1);
}

#[test]
fn the_same_step_serves_a_game_with_other_words() {
    let authored = book(
        "gifts",
        json!([action(
            "offer-soup",
            json!([
                json!({"op": "choice", "as": "bowl", "prompt": "What do you say?", "type": "text",
                    "ask": {"who": "previous"}, "write": 20}),
                json!({"op": "advance", "track": "warmth", "amount": lit(1),
                    "target": {"asked": "bowl"}}),
            ]),
            json!({})
        )]),
        json!({"tracks": [{"id": "warmth", "label": "Warmth", "min": 0, "max": 5, "initial": 0,
            "owner": "personal", "other_write": true}]}),
    );
    let table = four_seats(&authored);
    table.play("offer-soup", "cy", json!({}));
    let row = table.view("bo")["actions"][0].clone();
    assert_eq!(row["write"], 20, "{row}");
    table.refuse(row["id"].s(), "cy", json!({"text": "Thanks"}));
    table.play(row["id"].s(), "bo", json!({"text": "Thanks"}));
    assert_eq!(table.engine.track("bo", "warmth"), 1);
    assert_eq!(table.engine.track("cy", "warmth"), 0);
    table.proof();
}

#[test]
fn a_question_that_cannot_work_is_not_published() {
    let said = |steps: Value, parts: Value| {
        text(refused_publication(&book(
            "broken",
            json!([action("try", steps, json!({}))]),
            parts,
        )))
    };
    let takes = |target: Value| adjust("coin", -1, json!({"target": target}));
    let ask = asks("deal", json!({"who": "next"}), yes_or_no());
    let closed = said(json!([ask, takes(answered("deal", "yes"))]), coins(false));
    assert!(closed.contains("allow another seat"), "{closed}");
    let unasked = said(json!([takes(answered("deal", "yes"))]), coins(true));
    assert!(unasked.contains("an earlier step asked"), "{unasked}");
    let nobody = said(
        json!([asks("deal", json!({"who": "somebody"}), yes_or_no())]),
        coins(true),
    );
    assert!(nobody.contains("choose which seat"), "{nobody}");
}
