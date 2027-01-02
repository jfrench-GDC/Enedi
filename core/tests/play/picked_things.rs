//! M12. A rule picks from characters, cards or dice, a player shares points out
//! over them, and what was picked is checked again before it counts.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, lit, published, ref_to, refused_publication, resource,
    roll, Project,
};
use crate::table::*;

fn item(field: &str) -> Value {
    json!({"item": field})
}

fn vigour(more: Value) -> Value {
    merged(
        resource("vigour", 4, 9, "personal", json!({"other_write": true})),
        more,
    )
}

fn four_seats(book: &Value) -> Project {
    let seats =
        ["ada", "bo", "cy", "di"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 4}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

/// Five points go to two others who are still up.
fn share() -> Value {
    json!({"op": "select", "as": "split", "prompt": "Share out five", "from": "others",
        "where": calc("gt", json!([item("resource.vigour"), 0]), json!({})),
        "how": "share", "total": lit(5), "least": lit(2), "most": lit(2)})
}

fn hurt() -> Value {
    let loss = calc("sub", json!([0, item("amount")]), json!({}));
    adjust("vigour", loss, json!({"target": {"picked": "split"}}))
}

fn give(rows: &[(&str, i64)]) -> Value {
    let rows = rows
        .iter()
        .map(|(id, amount)| json!({"id": id, "amount": amount}));
    json!({"picked": list(rows)})
}

fn question(table: &Project, seat: &str) -> Value {
    let actions = table.view(seat)["actions"].clone();
    let found = actions.rows().iter().find(|row| row["pick"].is_object());
    found.cloned().unwrap_or(Value::Null)
}

fn things(row: &Value) -> Value {
    list(row["pick"]["things"].rows().iter().map(|row| &row["label"]))
}

#[test]
fn five_points_are_split_between_two_and_asked_again_when_one_is_gone() {
    let sheet = vigour(json!({"sheet": {"hp": true}, "read": "linked"}));
    let authored = book(
        "burst",
        json!([action("burst", json!([share(), hurt()]), json!({}))]),
        json!({"resources": [sheet]}),
    );
    let table = four_seats(&authored);
    table.play("burst", "ada", json!({}));
    let row = question(&table, "ada");
    assert_eq!(things(&row), json!(["Bo", "Cy", "Di"]), "{row}");
    assert_eq!(row["pick"]["total"], 5);
    let ask = row["id"].s();
    for (seat, rows, why) in [
        ("ada", give(&[("bo", 2), ("bo", 3)]), "only once"),
        ("ada", give(&[("bo", 3), ("cy", 3)]), "exactly 5"),
        ("ada", give(&[("bo", 5)]), "at least 2"),
        ("ada", give(&[("ada", 2), ("cy", 3)]), "no longer"),
        ("ada", json!({}), ""),
    ] {
        let own = json!({"command_id": format!("wrong-{rows}")});
        let said = table.refuse(ask, seat, merged(rows, own));
        assert!(said.contains(why), "{said}");
    }
    table.refuse(ask, "bo", give(&[("cy", 2), ("di", 3)]));
    assert_eq!(question(&table, "bo"), Value::Null);
    let seen = text(table.engine.ask("bo", "/api/state"));
    assert!(!seen.contains("Share out five"), "{seen}");

    table.reload();
    table.engine.edit_sheet("bo", json!({"hp": 0}));
    let row = question(&table, "ada");
    assert_eq!(things(&row), json!(["Cy", "Di"]), "{row}");
    let gone = table.refuse(ask, "ada", give(&[("bo", 2), ("cy", 3)]));
    assert!(gone.contains("no longer"), "{gone}");
    table.play(ask, "ada", give(&[("di", 2), ("cy", 3)]));
    assert_eq!(table.balance("vigour", "cy"), 1);
    assert_eq!(table.balance("vigour", "di"), 2);
}

#[test]
fn too_little_to_choose_from_goes_as_the_author_says() {
    let count = json!({"op": "set", "as": "hit", "type": "number", "value": {"picked": "split"}});
    let steps = |none: &str| json!([merged(share(), json!({"none": none})), count, hurt()]);
    let authored = book(
        "burst",
        json!([
            action("try", steps("skip"), json!({})),
            action("insist", steps("refuse"), json!({})),
        ]),
        json!({"resources": [vigour(json!({}))]}),
    );
    let two = json!([{"id": "ada", "name": "Ada", "hp": 9}, {"id": "bo", "name": "Bo", "hp": 9}]);
    let table = published(&authored, Dice::Seed(1), &two, &Value::Null);
    let why = table.refuse("insist", "ada", json!({}));
    assert!(why.contains("nothing to choose"), "{why}");
    table.play("try", "ada", json!({}));
    assert!(!table.state()["pause"].truthy());
    assert_eq!(table.balance("vigour", "bo"), 4);
    table.proof();
}

/// Somebody is picked, another seat answers, and the pick is looked at again.
fn answered(gone: &str) -> Value {
    let open = calc("gt", json!([item("resource.vigour"), 0]), json!({}));
    let coin = resource("coin", 3, 9, "personal", json!({}));
    book(
        "feint",
        json!([action(
            "mark",
            json!([
                adjust("coin", -1, json!({})),
                json!({"op": "select", "as": "split", "prompt": "Mark one", "from": "others",
                    "where": open, "least": lit(1), "most": lit(1)}),
                json!({"op": "choice", "as": "slip", "prompt": "Slip away?", "type": "boolean",
                    "ask": {"who": "next"},
                    "options": [{"id": "yes", "label": "Yes", "value": true},
                        {"id": "no", "label": "No", "value": false}]}),
                adjust(
                    "vigour",
                    -4,
                    json!({"target": {"asked": "slip", "gave": "yes"}})
                ),
                json!({"op": "recheck", "of": "split", "gone": gone}),
                adjust("vigour", 2, json!({"target": {"picked": "split"}})),
            ]),
            json!({})
        )]),
        json!({"resources": [vigour(json!({})), coin]}),
    )
}

#[test]
fn what_was_picked_is_checked_again_after_an_answer() {
    for (gone, answer, held) in [
        ("drop", "Yes", [0, 4, 2]),
        ("again", "Yes", [0, 6, 2]),
        ("stop", "Yes", [4, 4, 3]),
        ("stop", "No", [6, 4, 2]),
    ] {
        let _case = crate::written::in_case(json!({"gone": gone, "answer": answer}));
        let table = four_seats(&answered(gone));
        table.play("mark", "ada", json!({}));
        let first = question(&table, "ada")["id"].clone();
        table.play(first.s(), "ada", json!({"picked": [{"id": "bo"}]}));
        table.reload();
        table.answer(answer, "bo");
        let again = question(&table, "ada");
        assert_eq!(again.is_object(), gone == "again");
        if gone == "again" {
            assert_eq!(things(&again), json!(["Cy", "Di"]));
            table.reload();
            table.play(again["id"].s(), "ada", json!({"picked": ["cy"]}));
        }
        let now = [
            table.balance("vigour", "bo"),
            table.balance("vigour", "cy"),
            table.balance("coin", "ada"),
        ];
        assert_eq!(json!(now), json!(held));
        table.proof();
    }
}

#[test]
fn the_rules_find_who_has_the_most_and_settle_a_tie() {
    let richest = |ties: &str| {
        json!([
            json!({"op": "gather", "as": "top", "from": "everyone", "by": item("resource.coin"),
                "take": lit(1), "ties": ties}),
            adjust("coin", 1, json!({"target": {"picked": "top"}})),
        ])
    };
    let sum = json!({"picked": "pairs", "do": "sum", "of": item("resource.coin")});
    let parts = json!({"resources": [
        resource("coin", 2, 90, "personal", json!({"other_write": true})),
        resource("purse", 0, 90, "personal", json!({})),
    ]});
    let authored = book(
        "tithe",
        json!([
            action("all", richest("all"), json!({})),
            action("one", richest("first"), json!({})),
            action("nobody", richest("none"), json!({})),
            action(
                "pairs",
                json!([
                    json!({"op": "gather", "as": "pairs", "from": "everyone",
                        "same": item("resource.coin"), "size": lit(2)}),
                    adjust("purse", sum, json!({})),
                ]),
                json!({})
            ),
        ]),
        parts,
    );
    let table = four_seats(&authored);
    let held = || json!(["ada", "bo", "cy", "di"].map(|seat| table.balance("coin", seat)));
    table.play("nobody", "bo", json!({}));
    assert_eq!(held(), json!([2, 2, 2, 2]));
    table.play("one", "bo", json!({}));
    assert_eq!(held(), json!([2, 3, 2, 2]), "the one who acts comes first");
    table.play("pairs", "cy", json!({}));
    assert_eq!(
        table.balance("purse", "cy"),
        6,
        "three share two coins each"
    );
    table.play("one", "ada", json!({}));
    assert_eq!(held(), json!([2, 4, 2, 2]));
    table.play("all", "ada", json!({}));
    assert_eq!(held(), json!([2, 5, 2, 2]));
    table.proof();
}

#[test]
fn each_die_gets_one_job() {
    let steps = json!([
        roll("small", 6, 1, json!({})),
        roll("middle", 8, 1, json!({})),
        roll("large", 10, 1, json!({})),
        json!({"op": "select", "as": "jobs", "prompt": "Give each die a job", "how": "assign",
            "from": ["roll.small", "roll.middle", "roll.large"],
            "slots": [{"id": "total", "label": "Total", "least": 1, "most": 2},
                {"id": "effect", "label": "Effect", "most": 1}]}),
        adjust(
            "score",
            json!({"picked": "jobs", "slot": "total", "do": "sum", "of": item("face")}),
            json!({})
        ),
        adjust(
            "harm",
            json!({"picked": "jobs", "slot": "effect", "do": "highest", "of": item("sides")}),
            json!({})
        ),
    ]);
    let authored = book(
        "dicework",
        json!([action("try", steps, json!({}))]),
        json!({"resources": [resource("score", 0, 99, "personal", json!({})),
            resource("harm", 0, 99, "personal", json!({}))]}),
    );
    for (effect, score, harm) in [("large-1", 10, 10), ("small-1", 5, 6)] {
        let _case = crate::written::in_case(json!({"effect": effect}));
        let table = published(&authored, [5, 5, 2].into(), &Value::Null, &Value::Null);
        table.play("try", "ada", json!({}));
        let row = question(&table, "ada");
        assert_eq!(
            things(&row),
            json!(["5 on a d6", "5 on a d8", "2 on a d10"])
        );
        table.reload();
        assert_eq!(
            question(&table, "ada"),
            row,
            "the same dice after a restart"
        );
        let put = |id: &str, slot: &str| json!({"id": id, "slot": slot});
        let twice = json!([put("small-1", "total"), put("small-1", "effect")]);
        table.refuse(row["id"].s(), "ada", json!({"picked": twice}));
        let mut jobs = vec![put("middle-1", "total"), put(effect, "effect")];
        if effect == "large-1" {
            jobs.push(put("small-1", "total"));
        }
        table.play(row["id"].s(), "ada", json!({"picked": jobs}));
        assert_eq!(table.balance("score", "ada"), score);
        assert_eq!(table.balance("harm", "ada"), harm);
    }
}

/// Keep some dice and throw the others again, as many times as the author allows.
#[test]
fn the_dice_a_player_picks_are_thrown_again() {
    let again = json!([
        {"op": "select", "as": "loose", "prompt": "Throw which again?", "from": "roll.hand",
            "least": lit(0), "most": lit(3)},
        {"op": "reroll", "roll": "hand", "sides": 6, "picked": "loose"},
    ]);
    let steps = json!([
        roll("hand", 6, 3, json!({})),
        {"op": "repeat", "max": 2, "steps": again},
        adjust("score", json!({"read": "hand", "reading": "sum"}), json!({})),
    ]);
    let authored = book(
        "handful",
        json!([action("try", steps, json!({}))]),
        json!({"resources": [resource("score", 0, 99, "personal", json!({}))]}),
    );
    let table = published(
        &authored,
        [6, 1, 2, 5, 4].into(),
        &Value::Null,
        &Value::Null,
    );
    table.play("try", "ada", json!({}));
    let first = question(&table, "ada");
    table.refuse(first["id"].s(), "ada", json!({"picked": ["hand-4"]}));
    table.play(
        first["id"].s(),
        "ada",
        json!({"picked": ["hand-2", "hand-3"]}),
    );
    let second = question(&table, "ada");
    assert_eq!(
        things(&second),
        json!(["6 on a d6", "5 on a d6", "4 on a d6"])
    );
    table.reload();
    assert_eq!(question(&table, "ada"), second);
    table.play(second["id"].s(), "ada", json!({"picked": []}));
    assert_eq!(table.balance("score", "ada"), 15);
    table.proof();
}

#[test]
fn another_seat_picks_from_its_own_cards() {
    let authored = book(
        "tribute",
        json!([action(
            "demand",
            json!([
                json!({"op": "select", "as": "gift", "prompt": "Give two up",
                    "from": "zone.satchel", "least": lit(1), "most": lit(2),
                    "ask": {"who": "next"}, "none": "skip"}),
                json!({"op": "repeat", "as": "one", "over": ref_to("gift"), "max": 4,
                    "steps": [adjust("tally", 1, json!({}))]}),
                branch(
                    calc(
                        "gt",
                        json!([{"picked": "gift", "do": "sum", "of": item("icon.sun")}, 1]),
                        json!({})
                    ),
                    json!([adjust("tally", 5, json!({}))]),
                    json!([])
                ),
            ]),
            json!({})
        )]),
        json!({"resources": [resource("tally", 0, 99, "personal", json!({}))],
            "cards": [{"id": "ash", "label": "Ash", "icons": {"sun": 1}}, {"id": "elm", "label": "Elm"}],
            "zones": [{"id": "satchel", "owner": "personal",
                "visibility": "owner", "initial": ["ash", "elm", "ash"]}]}),
    );
    let table = four_seats(&authored);
    table.play("demand", "ada", json!({}));
    assert_eq!(question(&table, "ada"), Value::Null);
    let row = question(&table, "bo");
    assert_eq!(things(&row), json!(["Ash", "Elm", "Ash"]), "{row}");
    for seat in ["ada", "cy"] {
        let seen = text(table.engine.ask(seat, "/api/state"));
        assert!(
            !seen.contains("Give two up"),
            "{seat} was shown the question"
        );
        table.refuse(row["id"].s(), seat, json!({"picked": ["ash"]}));
    }
    table.reload();
    table.play(row["id"].s(), "bo", json!({"picked": ["ash", "ash#2"]}));
    assert_eq!(table.balance("tally", "ada"), 7);
    table.proof();
}

#[test]
fn a_pick_that_cannot_work_is_not_published() {
    let said = |steps: Value| {
        text(refused_publication(&book(
            "broken",
            json!([action("try", steps, json!({}))]),
            json!({"resources": [resource("coin", 2, 9, "personal", json!({}))]}),
        )))
    };
    let pick = |more: Value| merged(json!({"op": "select", "as": "one", "from": "others"}), more);
    for (steps, why) in [
        (
            json!([pick(json!({"from": "zone.attic"}))]),
            "missing reference zone.attic",
        ),
        (
            json!([pick(json!({"how": "share"}))]),
            "how much is shared out",
        ),
        (json!([pick(json!({"how": "assign"}))]), "name of its own"),
        (
            json!([pick(json!({"ask": {"who": "others"}}))]),
            "one player picks",
        ),
        (
            json!([pick(json!({"where": item("icon.sun")}))]),
            "each of these has",
        ),
        (
            json!([json!({"op": "recheck", "of": "one"})]),
            "an earlier step picked",
        ),
        (
            json!([
                pick(json!({})),
                adjust("coin", 1, json!({"target": {"picked": "one"}}))
            ]),
            "allow another seat",
        ),
        (
            json!([adjust("coin", json!({"picked": "one"}), json!({}))]),
            "an earlier step picked",
        ),
    ] {
        let found = said(steps.clone());
        assert!(found.contains(why), "{steps}: {found}");
    }
}
