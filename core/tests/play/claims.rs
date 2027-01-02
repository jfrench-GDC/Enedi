//! M14 part B. A player says what may not be so. Others may object, and the
//! proof shows no more than the one thing that settles it.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, lit, published, ref_to, refused_publication, resource,
    Project,
};
use crate::table::*;

const THREE: [&str; 3] = ["ada", "bo", "cy"];

fn seated(book: &Value) -> Project {
    let seats = THREE.map(|seat| json!({"id": seat, "name": capital(seat), "hp": 10}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn sent(table: &Project, seat: &str) -> String {
    text(table.engine.ask(seat, "/api/state")) + &text(table.view(seat))
}

fn tally() -> Value {
    json!([
        resource("gain", 0, 9, "personal", json!({})),
        resource("lives", 3, 9, "personal", json!({"other_write": true})),
    ])
}

/// A life goes from the liar, or from whoever doubted the truth. A claim that
/// stands earns its gain.
fn settle(proof: Value) -> Value {
    json!([branch(
        ref_to("doubt"),
        json!([
            proof,
            branch(
                ref_to("true-claim"),
                json!([
                    adjust(
                        "lives",
                        -1,
                        json!({"target": {"asked": "doubt", "gave": "objected"}})
                    ),
                    adjust("gain", 1, json!({})),
                ]),
                json!([adjust("lives", -1, json!({}))])
            ),
        ]),
        json!([adjust("gain", 1, json!({}))])
    )])
}

/// Everyone seals two roles. On their turn a player claims one of them.
fn masks(roles: [&str; 3], challenge: Value, proof: Value) -> Value {
    let options = json!(roles.map(|role| json!({"id": role, "label": capital(role)})));
    let deal = json!({"op": "choice", "as": "role", "prompt": "Take two roles", "type": "text",
        "options": options, "ask": {"who": "everyone"}, "sealed": {"picks": 2, "keep": true}});
    let claim = json!({"op": "choice", "as": "claim", "prompt": "Say who you are",
        "type": "text", "options": options});
    let doubt = merged(
        json!({"op": "challenge", "as": "doubt", "prompt": "Do you believe it?",
            "ask": {"who": "others"}}),
        challenge,
    );
    let proof = merged(
        json!({"op": "prove", "as": "true-claim", "asked": "role", "is": ref_to("claim")}),
        proof,
    );
    let mut steps = vec![claim, doubt];
    steps.extend(settle(proof).rows().iter().cloned());
    book(
        "masks",
        json!([
            action("deal", json!([deal]), json!({})),
            action("act", json!(steps), json!({})),
        ]),
        json!({"resources": tally()}),
    )
}

const ROLES: [&str; 3] = ["duke", "thief", "guard"];

/// Ada holds the duke and the guard, Bo and Cy the thief and the guard.
fn dealt(book: &Value, roles: [&str; 3]) -> Project {
    let table = seated(book);
    table.play("deal", "ada", json!({}));
    for (seat, held) in [("ada", 0), ("bo", 1), ("cy", 1)] {
        table.answer(&capital(roles[held]), seat);
        table.answer(&capital(roles[2]), seat);
    }
    table
}

fn has(table: &Project, name: &str) -> Value {
    json!(THREE.map(|seat| table.balance(name, seat)))
}

#[test]
fn a_false_claim_stands_until_somebody_objects() {
    let table = dealt(&masks(ROLES, json!({}), json!({})), ROLES);
    table.play("act", "ada", json!({}));
    table.answer("Thief", "ada");
    // Saying so changes nothing of what Ada has.
    assert_eq!(has(&table, "gain"), json!([0, 0, 0]));
    assert_eq!(table.answers("ada"), json!({}));
    table.answer("Let it stand", "bo");
    table.reload();
    let late = table.answers("cy").at("Challenge").s().to_string();
    table.answer("Let it stand", "cy");
    assert_eq!(has(&table, "gain"), json!([1, 0, 0]));
    assert_eq!(has(&table, "lives"), json!([3, 3, 3]));
    // The moment to object has gone.
    table.refuse(&late, "cy", json!({}));
    table.proof();
}

#[test]
fn a_caught_lie_shows_nothing_of_what_was_held() {
    let table = dealt(&masks(ROLES, json!({}), json!({})), ROLES);
    table.play("act", "ada", json!({}));
    table.answer("Thief", "ada");
    let late = table.answers("bo").at("Challenge").s().to_string();
    table.refuse(&late, "ada", json!({}));
    table.answer("Challenge", "cy");
    table.refuse(&late, "bo", json!({}));
    assert_eq!(has(&table, "lives"), json!([2, 3, 3]));
    assert_eq!(has(&table, "gain"), json!([0, 0, 0]));
    for seat in ["bo", "cy"] {
        let seen = sent(&table, seat);
        assert!(!seen.contains("Ada: Duke"), "{seat}: {seen}");
        assert!(!seen.contains("Ada: Guard"), "{seat}: {seen}");
        assert!(seen.contains("Cy: Challenge"), "{seat}: {seen}");
    }
    table.proof();
}

#[test]
fn a_true_claim_shows_only_the_role_that_proves_it() {
    let table = dealt(&masks(ROLES, json!({}), json!({})), ROLES);
    table.play("act", "ada", json!({}));
    table.answer("Duke", "ada");
    table.answer("Challenge", "bo");
    assert_eq!(has(&table, "lives"), json!([3, 2, 3]));
    assert_eq!(has(&table, "gain"), json!([1, 0, 0]));
    for seat in ["bo", "cy"] {
        let seen = sent(&table, seat);
        assert!(seen.contains("Ada: Duke"), "{seat}: {seen}");
        assert!(!seen.contains("Ada: Guard"), "{seat}: {seen}");
        let mut campaign = table.engine.campaign();
        enedi_core::commitments::hide(&mut campaign, seat);
        let kept = campaign["session"]["sealed"]["role"]["rows"].clone();
        assert!(kept.rows().iter().all(|row| row["seat"] == seat), "{kept}");
    }
    table.proof();
}

#[test]
fn another_book_asks_in_turn_and_says_only_whether_it_was_true() {
    let roles = ["fever", "chill", "ache"];
    let authored = masks(
        roles,
        json!({"order": "turn", "yes": "I doubt it", "no": "Fine"}),
        json!({"shows": "nothing"}),
    );
    let table = dealt(&authored, roles);
    table.play("act", "ada", json!({}));
    table.answer("Fever", "ada");
    assert_eq!(table.answers("cy"), json!({}));
    let early = table.answers("bo").at("I doubt it").s().to_string();
    table.refuse(&early, "cy", json!({}));
    table.answer("Fine", "bo");
    table.refuse(&early, "bo", json!({}));
    table.refuse(&early, "cy", json!({}));
    table.reload();
    table.answer("I doubt it", "cy");
    assert_eq!(has(&table, "lives"), json!([3, 3, 2]));
    assert!(!sent(&table, "bo").contains("Ada: Fever."));
    // Ada's own words when claiming are public, and the proof adds nothing.
    table.proof();
}

/// A player says they hold so many suns. The proof shows that many and no more.
fn hands(held: Value) -> Value {
    let claim = json!({"op": "choice", "as": "claim", "prompt": "How many suns?",
        "type": "number", "options": [{"id": "one", "label": "One", "value": 1},
            {"id": "two", "label": "Two", "value": 2}, {"id": "three", "label": "Three", "value": 3}]});
    let doubt = json!({"op": "challenge", "as": "doubt", "prompt": "Do you believe it?",
        "ask": {"who": "others"}});
    let suns = json!({"op": "gather", "as": "suns", "from": "zone.hand", "by": lit(0),
        "where": calc("gt", json!([{"item": "icon.sun"}, 0]), json!({}))});
    let proof =
        json!({"op": "prove", "as": "true-claim", "picked": "suns", "needs": ref_to("claim")});
    let mut steps = vec![claim, doubt, suns];
    steps.extend(settle(proof).rows().iter().cloned());
    book(
        "hands",
        json!([action("call", json!(steps), json!({}))]),
        json!({"resources": tally(),
            "cards": [{"id": "ash", "label": "Ash", "icons": {"sun": 1}},
                {"id": "oak", "label": "Oak", "icons": {"sun": 1}}, {"id": "elm", "label": "Elm"}],
            "zones": [{"id": "hand", "owner": "personal",
                "visibility": "owner", "initial": held}]}),
    )
}

#[test]
fn a_hand_is_proved_by_as_many_cards_as_were_claimed() {
    let table = seated(&hands(json!(["elm", "ash", "oak"])));
    table.play("call", "ada", json!({}));
    table.answer("One", "ada");
    table.answer("Challenge", "bo");
    assert_eq!(has(&table, "lives"), json!([3, 2, 3]));
    let seen = sent(&table, "bo");
    assert!(seen.contains("Ada: Ash."), "{seen}");
    table.play("call", "ada", json!({}));
    table.answer("Three", "ada");
    table.answer("Challenge", "cy");
    assert_eq!(has(&table, "lives"), json!([2, 2, 3]));
    for said in ["Ada: Oak", "Ada: Elm"] {
        assert!(!sent(&table, "bo").contains(said), "{said}");
    }
    table.proof();
}

#[test]
fn a_claim_that_cannot_be_checked_is_not_published() {
    let said =
        |challenge: Value, proof: Value| text(refused_publication(&masks(ROLES, challenge, proof)));
    for (challenge, proof, why) in [
        (json!({"ask": null}), json!({}), "choose who can object"),
        (
            json!({"order": "last"}),
            json!({}),
            "choose whose objection counts",
        ),
        (
            json!({}),
            json!({"asked": "claim"}),
            "choose a question whose answers stay sealed",
        ),
        (
            json!({}),
            json!({"is": null}),
            "say what the player claimed",
        ),
        (
            json!({}),
            json!({"asked": null}),
            "choose what the claim is held against",
        ),
        (
            json!({}),
            json!({"asked": null, "picked": "suns"}),
            "choose cards that an earlier step found",
        ),
        (
            json!({}),
            json!({"shows": "all"}),
            "choose what the table is shown",
        ),
    ] {
        let found = said(challenge, proof);
        assert!(found.contains(why), "{why}: {found}");
    }
}
