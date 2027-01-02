//! M16. Blows land somewhere, the dying can be helped, and the dead are
//! followed by somebody who is given only what is handed on.

use serde_json::{json, Value};

use crate::journeys::journey_book;
use crate::table::*;
use crate::written::*;

const NEXT: &str = "follow-heir";

/// Two places a blow can land, and each one hurt in its own way. The health
/// is `coin`, which opens at 3.
fn harbour(more: Value) -> Value {
    let all = json!({
        "travel": {"start": "quay"},
        "spots": [{"id": "arm", "label": "left arm", "hurts": [{"at_least": 2, "injury": "broken"}]}],
        "injuries": [
            {"id": "broken", "label": "Broken", "bonuses": [{"by": -4}], "leaves": "stiff",
             "care": {"label": "Set the bone", "cost": [{"resource": "store", "amount": 1}]}},
            {"id": "fever", "label": "Fever", "bonuses": [{"by": -2}],
             "each_turn": [{"do": "change", "resource": "grit", "by": -1}]},
            {"id": "stiff", "label": "Stiff"}
        ],
        "body": {"health": "coin", "turns": 2, "keeps": ["grit"],
                 "help": {"label": "Stop the bleeding"}},
        "heirs": [
            {"id": "child", "label": "Their child", "gives": [{"do": "change", "resource": "grit", "by": 1}]},
            {"id": "rival", "label": "Their rival", "needs": [{"is": "hurt", "injury": "fever"}]}
        ],
        "doings": [
            {"id": "haul", "label": "Haul", "check": {"dice": {"count": 1, "sides": 20}, "against": 10}},
            {"id": "drink", "label": "Drink the bilge", "gives": [{"do": "injure", "injury": "fever"}]},
            {"id": "climb", "label": "Climb", "needs": [{"is": "hurt", "spot": "arm", "not": true}]},
            {"id": "fall", "label": "Fall", "gives": [{"do": "change", "resource": "coin", "by": -9}]},
            {"id": "eat", "label": "Eat", "gives": [{"do": "change", "resource": "coin", "by": 3}]},
            {"id": "feed", "label": "Share bread",
             "gives": [{"do": "change", "resource": "coin", "by": 1, "who": "party"}]}
        ],
        "fight": {
            "foes": [{"id": "gull", "label": "Gull", "others": true, "health": "grit",
                "starts": {"grit": 3}, "moves": [{"id": "peck", "label": "Pecks",
                "harm": {"resource": "coin", "amount": 2}}]}],
            "defeat": {"resource": "coin", "says": "Nobody is left."}
        }
    });
    journey_book(&merged(all, more), json!({}))
}

fn open(more: Value, dice: Dice) -> Table {
    let shelf = Shelf::new();
    let world = json!({"places": {"quay": {"name": "The quay"}}});
    let id = publish(&shelf, "book", &harbour(more), json!({"world": world}));
    let scene = json!({"encounters": [{"id": "roost", "name": "A roost", "location": "quay",
        "enemies": [{"id": "gull", "name": "A gull", "hp": 3}]}]});
    at_quay(&shelf, &id, scene, dice)
}

fn shown(table: &Table, seat: &str, key: &str) -> Value {
    table.panel(seat)["journey"][key].clone()
}

/// Whether a 15 is enough to haul, which asks for 10.
fn hauls(table: &Table, seat: &str) -> bool {
    table.play(seat, "do-haul", &[]).on("hit")
}

#[test]
fn two_injuries_are_kept_apart_and_one_is_tended() {
    let table = open(json!({}), Dice::from([15, 15, 15]));
    table.play("ada", "foe-turn", &[]);
    table.play("ada", "do-drink", &[]);
    // One blow took health and broke the arm it landed on.
    assert_eq!(table.value("ada", "coin"), 1);
    assert_eq!(
        shown(&table, "ada", "injuries"),
        json!(["Broken (left arm)", "Fever"])
    );
    assert_eq!(
        table.offer("ada", "do-climb")["blocked"],
        "Not with an injury (left arm)"
    );
    assert!(!hauls(&table, "ada"));

    table.reload();
    // Bo tends the arm. Nobody wrote a cure for the fever.
    table.play("bo", "care-broken", &[]);
    assert_eq!(table.value("bo", "store"), 4);
    assert!(table.offer("bo", "care-fever").is_null());
    assert_eq!(
        shown(&table, "ada", "injuries"),
        json!(["Fever", "Stiff (left arm)"])
    );
    assert!(hauls(&table, "ada"));
    table.refuses(|| table.play("bo", "care-broken", &[]));
    table.end_turn();
    assert_eq!(table.value("ada", "grit"), 5);
    table.replays();
}

#[test]
fn the_dying_are_helped_in_time() {
    let table = open(json!({}), Dice::from([]));
    table.play("ada", "do-fall", &[]);
    assert_eq!(
        shown(&table, "bo", "fates"),
        json!(["Ada: dying, 2 turns left"])
    );
    assert_eq!(table.offer("ada", "do-drink")["blocked"], "You are dying");
    table.refuses(|| table.play("ada", "do-drink", &[]));
    table.play("bo", "foe-turn", &[]);
    table.end_turn();
    table.reload();
    assert_eq!(
        shown(&table, "bo", "fates"),
        json!(["Ada: dying, 1 turn left"])
    );
    table.play("bo", "help-dying", &[]);
    table.play("bo", "do-eat", &[]);
    table.play("bo", "foe-turn", &[]);
    table.end_turn();
    assert_eq!(
        shown(&table, "bo", "fates"),
        json!(["Ada: no longer dying"])
    );
    // Health is what gets them up.
    table.play("bo", "do-feed", &[]);
    assert!(shown(&table, "bo", "fates").is_null());
    assert_eq!(table.offer("ada", "do-drink")["blocked"], "");
    table.replays();
}

#[test]
fn the_dead_are_followed_once_with_what_is_handed_on() {
    let table = open(
        json!({"body": {"health": "coin", "keeps": ["grit"]}}),
        Dice::from([]),
    );
    table.play("ada", "do-drink", &[]);
    table.play("bo", "foe-turn", &[]);
    table.end_turn();
    table.play("ada", "do-fall", &[]);
    assert_eq!(shown(&table, "bo", "fates"), json!(["Ada: dead"]));
    // No healing brings back the dead, and nobody wrote another way.
    table.play("bo", "do-feed", &[]);
    assert_eq!(shown(&table, "bo", "fates"), json!(["Ada: dead"]));
    table.refuses(|| table.play("bo", "revive-dead", &[]));
    assert!(table.offer("bo", NEXT).is_null());

    table.play("ada", NEXT, &["Their child"]);
    table.reload();
    let line = table.panel("ada")["actions"].rows()[0]["id"].clone();
    table.act(
        "ada",
        line.s(),
        json!({"command_id": "named", "text": "Wren"}),
    );
    assert_eq!(shown(&table, "bo", "line"), json!(["Wren, after Ada"]));
    assert!(shown(&table, "ada", "injuries").is_null());
    assert_eq!(table.value("ada", "coin"), 3);
    assert_eq!(table.value("ada", "grit"), 6);
    assert!(table.offer("ada", NEXT).is_null());
    assert_eq!(table.offer("ada", "do-drink")["blocked"], "");

    // The child is gone from the line, and the rival does not qualify.
    table.play("ada", "do-fall", &[]);
    assert_eq!(table.offer("ada", NEXT)["blocked"], "Nobody can follow");
    assert!(table.session()["ended"].is_null());
    table.play("bo", "do-fall", &[]);
    table.play("bo", NEXT, &["Finch"]);
    table.play("bo", "do-fall", &[]);
    assert_eq!(table.session()["ended"], "lost");
    table.replays();
}

#[test]
fn only_a_written_way_brings_back_the_dead() {
    let body = json!({"body": {"health": "coin", "turns": 0, "rises": 2, "help": null,
        "revive": {"label": "Ring the drowned bell", "cost": [{"resource": "store", "amount": 5}]}}});
    let table = open(body, Dice::from([]));
    table.play("ada", "do-fall", &[]);
    table.play("bo", "revive-dead", &[]);
    assert_eq!(table.value("ada", "coin"), 2);
    assert_eq!(table.value("bo", "store"), 0);
    assert!(shown(&table, "ada", "fates").is_null());
    table.replays();
}

/// Another game with other words: years pass on an estate, and nobody fights.
#[test]
fn an_estate_passes_to_the_next_generation_with_its_debts() {
    let authored = journey_book(
        &json!({
            "tokens": [
                {"id": "debt", "label": "Debts", "bonuses": [{"by": -1}]},
                {"id": "honour", "label": "Honours", "bonuses": [{"by": 1}]}
            ],
            "items": [{"id": "ring", "label": "The family ring", "starts": [{"count": 1}]},
                      {"id": "cane", "label": "A cane", "starts": [{"count": 1}]}],
            "injuries": [{"id": "age", "label": "A year older"}],
            "beats": [{"id": "winter", "label": "Winter", "turns": 1,
                       "gives": [{"do": "injure", "injury": "age"}]}],
            "body": {"health": "grit", "keeps": ["coin", "debt", "ring"]},
            "heirs": [{"id": "niece", "label": "A niece"}, {"id": "ward", "label": "A ward"}],
            "doings": [
                {"id": "borrow", "label": "Borrow", "gives": [
                    {"do": "change", "resource": "coin", "by": 5},
                    {"do": "token", "token": "debt", "by": 2},
                    {"do": "token", "token": "honour", "by": 1}]},
                {"id": "retire", "label": "Hand over the keys", "quiet": true,
                 "needs": [{"is": "hurt", "injury": "age"}], "gives": [{"do": "die"}]}
            ]
        }),
        json!({}),
    );
    let table = one_room(&authored, "estate", Value::Null, Dice::from([]));
    assert!(table.offer("pc", "do-retire").is_null());
    table.play("pc", "do-borrow", &[]);
    table.play("pc", "end-turn", &[]);
    table.play("pc", "do-retire", &[]);
    assert_eq!(table.offer("pc", "signal")["blocked"], "You are dead");
    table.play("pc", NEXT, &["A ward", "Odile"]);
    let journey = table.panel("pc")["journey"].clone();
    assert_eq!(table.value("pc", "coin"), 8);
    assert_eq!(
        journey["tokens"],
        json!([{"id": "debt", "label": "Debts", "count": 2}])
    );
    assert_eq!(
        list(journey["items"].rows().iter().map(|row| &row["item"])),
        json!(["ring"])
    );
    assert!(journey["injuries"].is_null());
    assert!(table.offer("pc", "do-retire").is_null());
    table.replays();
}

#[test]
fn a_shipped_game_hurts_and_holds_up_its_party() {
    let shelf = Shelf::new();
    shelf.stock("lantern-struggle");
    let scene = json!({"encounters": [{"id": "dark", "name": "The dark", "location": "quay",
        "enemies": [{"id": "shade", "name": "A shade", "hp": 5}]}]});
    let table = at_quay(&shelf, "lantern-struggle", scene, Dice::from([10; 3]));
    table.play("ada", "foe-turn", &[]);
    assert_eq!(table.value("ada", "guard"), 3);
    let hurt = shown(&table, "ada", "injuries")[0].clone();
    let care = match hurt.s() {
        "Numb (lantern hand)" => "care-numb",
        "Winded (side)" => "care-winded",
        other => panic!("{other}"),
    };
    table.reload();
    table.play("bo", care, &[]);
    assert!(shown(&table, "ada", "injuries").is_null());
    for _ in 0..2 {
        // A new turn waits for both of them.
        table.end_turn();
        table.play("bo", "end-turn", &[]);
        table.play("ada", "foe-turn", &[]);
    }
    assert_eq!(
        shown(&table, "bo", "fates"),
        json!(["Ada: dying, 2 turns left"])
    );
    // Somebody dying does not hold the others up.
    table.end_turn();
    table.play("bo", "end-turn", &[]);
    assert_eq!(
        shown(&table, "bo", "fates"),
        json!(["Ada: dying, 1 turn left"])
    );
    table.play("bo", "help-dying", &[]);
    assert_eq!(
        shown(&table, "bo", "fates"),
        json!(["Ada: no longer dying"])
    );
    table.replays();
}

#[test]
fn rules_about_lives_that_cannot_work_are_not_published() {
    for (more, why) in [
        (json!({"body": {"health": "gone", "turns": 1}}), "gone"),
        (
            json!({"body": null}),
            "which number is a character's health",
        ),
        (
            json!({"body": {"health": "coin", "help": {"label": "Help"}}}),
            "Nobody is ever dying",
        ),
        (
            json!({"body": {"health": "coin", "keeps": ["gone"]}}),
            "thing to hand on",
        ),
        (
            json!({"injuries": [
                {"id": "broken", "label": "Broken", "leaves": "fever"},
                {"id": "fever", "label": "Fever", "leaves": "broken"}]}),
            "leads back to it",
        ),
        (
            json!({"spots": [{"id": "arm", "label": "Arm", "hurts": [{"at_least": 1, "injury": "x"}]}]}),
            "injury this uses is gone",
        ),
    ] {
        let mut authored = harbour(more);
        authored["journeys"]
            .as_object_mut()
            .unwrap()
            .remove("travel");
        let found = text(publication_errors(&authored));
        assert!(found.contains(why), "{why}: {found}");
    }
}

/// A rule of the book's own keeps its need where nobody dying may act either.
#[test]
fn an_authored_need_is_told_beside_being_alive() {
    let need = |quiet: bool| json!({"journey": {"quiet": quiet, "needs": [{"is": "hurt", "injury": "fever"}]}});
    for quiet in [false, true] {
        let shelf = Shelf::new();
        let mut doc = harbour(json!({}));
        doc["procedures"][0]["available"] = need(quiet);
        let world = json!({"places": {"quay": {"name": "The quay"}}});
        let id = publish(&shelf, "book", &doc, json!({"world": world}));
        let table = at_quay(&shelf, &id, json!({}), Dice::from([]));
        let offer = table.offer("ada", "signal");
        assert_eq!(offer.is_null(), quiet, "{offer}");
        assert!(quiet || offer["blocked"].s().contains("Fever"), "{offer}");
        table.refuses(|| table.play("ada", "signal", &[]));
        table.play("ada", "do-drink", &[]);
        table.play("ada", "signal", &[]);
    }
}
