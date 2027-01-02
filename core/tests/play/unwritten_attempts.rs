//! M16. A player tries something nobody wrote a rule for, and somebody rules on it.

use serde_json::{json, Value};

use crate::journeys::journey_book;
use crate::table::*;
use crate::written::*;

/// Two tests, two difficulties and two sets of stakes. One set has a price.
fn attempt(ruled: &str) -> Value {
    json!({
        "id": "improvise", "label": "Try something else", "ruled": ruled, "kept": true,
        "tests": [
            {"id": "nerve", "label": "Nerve",
             "check": {"dice": {"count": 1, "sides": 6}, "plus": ["grit"], "against": 1}},
            {"id": "luck", "label": "Luck", "check": {"dice": {"count": 1, "sides": 6}, "against": 1}}
        ],
        "levels": [
            {"id": "fair", "label": "Fair", "against": 4}, {"id": "cruel", "label": "Cruel", "against": 20}
        ],
        "stakes": [
            {"id": "time", "label": "If you fail, the tide rises",
             "success": [{"do": "learn", "fact": "gate-word"}],
             "failure": [{"do": "clock", "track": "tide", "by": 1}]},
            {"id": "pay", "label": "You win two coins or lose your nerve",
             "cost": [{"resource": "coin", "amount": 3}],
             "success": [{"do": "change", "resource": "coin", "by": 5}],
             "failure": [{"do": "change", "resource": "grit", "by": -1}]}
        ]
    })
}

fn book(ruled: &str) -> Value {
    let ways = json!({"travel": {"start": "quay"}, "attempts": [attempt(ruled)]});
    journey_book(&ways, json!({}))
}

fn world() -> Value {
    json!({"places": {
        "quay": {"name": "The quay", "connections": [{"to": "tower", "label": "Climb"}]},
        "tower": {"name": "The tower"}
    }})
}

fn table(ruled: &str, dice: Dice) -> Table {
    let shelf = Shelf::new();
    let id = publish(&shelf, "book", &book(ruled), json!({"world": world()}));
    at_quay(&shelf, &id, json!({}), dice)
}

const TRY: &str = "attempt-improvise";
const AGAIN: &str = "again-improvise";

fn asked(table: &Table) -> Value {
    table.ask("gm", "/api/state")["procedure_prompt"].clone()
}

/// The last line that the table heard, as one seat reads it.
fn heard(table: &Table, seat: &str) -> String {
    let state = table.ask(seat, "/api/state");
    let last = state["transcript"].rows().last().cloned();
    last.map_or(String::new(), |row| text(&row["text"]))
}

fn rules(table: &Table, value: &str) {
    let asked = asked(table);
    let allowed = text(&asked["allowed"]);
    assert!(allowed.contains(value), "{value} is not among {allowed}");
    table.post(
        "gm",
        "/api/gm/act",
        json!({
            "op": "procedure_answer", "decision": asked["decision"], "value": value,
            "command_id": format!("gm-{}-{value}", asked["decision"].s()),
        }),
    );
}

/// The open action that a seat reads under this label.
fn labelled(table: &Table, seat: &str, label: &str) -> Value {
    let panel = table.panel(seat);
    let row = panel["actions"]
        .rows()
        .iter()
        .find(|row| row["label"] == label);
    row.unwrap_or_else(|| panic!("{label} is not among {}", labels(table, seat)))["id"].clone()
}

fn labels(table: &Table, seat: &str) -> Value {
    let rows = table.panel(seat)["actions"].clone();
    let rows = rows.rows().iter().filter(|row| row.off("blocked"));
    list(rows.map(|row| &row["label"]))
}

#[test]
fn a_gm_rules_and_the_player_hears_the_terms_before_paying() {
    let table = table("gm", Dice::from([6]));
    table.play("ada", TRY, &["I swing across on the lamp chain"]);
    let first = asked(&table);
    assert!(first["prompt"].s().contains("lamp chain"), "{first}");
    // The player does not rule, and neither does a neighbour.
    assert_eq!(table.offer("ada", TRY)["blocked"], "Waiting for the GM");
    let seen = text(table.ask("bo", "/api/state"));
    assert!(!seen.contains("Which test fits"), "{seen}");
    let outside = json!({"op": "procedure_answer", "value": "fly", "command_id": "x"});
    table.refuses(|| table.post("gm", "/api/gm/act", outside));
    rules(&table, "nerve");
    table.reload();
    rules(&table, "cruel");
    rules(&table, "pay");

    let says = table.offer("ada", TRY)["blocked"].clone();
    for part in ["Nerve", "Cruel (20)", "two coins", "3 Coin"] {
        assert!(says.s().contains(part), "{says}");
    }
    assert_eq!(table.value("ada", "coin"), 3);
    table.play("ada", labelled(&table, "ada", "Leave it").s(), &[]);
    assert_eq!(
        json!([table.value("ada", "coin"), table.value("ada", "grit")]),
        json!([3, 6])
    );
    assert_eq!(table.thrown().len(), 0);
    assert!(
        table.offer("ada", AGAIN).is_null(),
        "a ruling nobody took is not kept"
    );

    table.play("ada", TRY, &["I swing again"]);
    for word in ["nerve", "cruel", "pay"] {
        rules(&table, word);
    }
    table.play("ada", labelled(&table, "ada", "Try it").s(), &[]);
    assert_eq!(
        heard(&table, "bo"),
        "\u{201c}I swing again\u{201d} Nerve, Cruel (20). You win two coins or lose your nerve."
    );
    // Six and six of grit are not twenty.
    assert_eq!(
        json!([table.value("ada", "coin"), table.value("ada", "grit")]),
        json!([0, 5])
    );
    table.replays();
}

#[test]
fn a_gm_can_turn_an_attempt_down() {
    let table = table("gm", Dice::from([]));
    let before = table.game()["session"]["journey"].clone();
    table.play("ada", TRY, &["I fly"]);
    rules(&table, "no");
    assert_eq!(
        heard(&table, "bo"),
        "\u{201c}I fly\u{201d} That cannot be tried."
    );
    assert!(!table.pending().truthy());
    assert_eq!(table.offer("ada", TRY)["blocked"], "");
    assert_eq!(table.value("ada", "grit"), 6);
    assert_eq!(
        table.game()["session"]["journey"]["rulings"],
        before["rulings"]
    );
}

#[test]
fn a_ruling_is_remembered_where_it_was_made() {
    let table = table("player", Dice::from([5, 5, 1]));
    let all = [
        "I read the chalk marks",
        "Luck",
        "Fair (4)",
        "If you fail, the tide rises",
        "Try it",
    ];
    table.play("ada", TRY, &all);
    assert!(table.knows("ada", "gate-word"));
    table.reload();
    // Anybody here can go by it, and nobody rules twice.
    assert_eq!(table.offer("bo", AGAIN)["blocked"], "");
    assert_eq!(
        table.panel("bo")["journey"]["rulings"][0]["tried"],
        "I read the chalk marks"
    );
    table.play("bo", AGAIN, &["Try it"]);
    assert_eq!(table.track("bo", "tide"), 0);
    table.play("ada", "travel-quay-tower", &[]);
    assert!(table.offer("ada", AGAIN).is_null());
    assert!(!table.offer("bo", AGAIN).is_null());
    table.play("bo", AGAIN, &["Try it"]);
    assert_eq!(table.track("bo", "tide"), 1);
    table.replays();
}

#[test]
fn the_next_player_rules_and_a_lone_player_rules_alone() {
    let table = table("next", Dice::from([5]));
    table.play("ada", TRY, &["I pick the lock with a fishbone"]);
    assert!(table.offer("bo", TRY)["blocked"].s().contains("fishbone"));
    assert!(text(labels(&table, "bo")).contains("That cannot be tried"));
    assert!(!text(labels(&table, "ada")).contains("Nerve"));
    for label in ["Luck", "Fair (4)", "If you fail, the tide rises"] {
        let id = labelled(&table, "bo", label);
        table.refuses(|| table.play("ada", id.s(), &[]));
        table.play("bo", id.s(), &[]);
    }
    table.play("ada", labelled(&table, "ada", "Try it").s(), &[]);
    assert!(table.knows("ada", "gate-word"));
    table.replays();

    let shelf = Shelf::new();
    let id = publish(&shelf, "book", &book("next"), json!({"world": world()}));
    let party = json!({"party": [{"id": "ada", "name": "Ada", "hp": 10}]});
    let alone = at_quay(&shelf, &id, party, Dice::from([5]));
    alone.play(
        "ada",
        TRY,
        &[
            "I hum",
            "Luck",
            "Fair (4)",
            "If you fail, the tide rises",
            "Try it",
        ],
    );
    assert!(alone.knows("ada", "gate-word"));
}

#[test]
fn chance_rules_without_a_gm_or_a_model() {
    let mut authored = book("dice");
    authored["journeys"]["attempts"][0]["stakes"][1]["cost"] = json!([]);
    let shelf = Shelf::new();
    let id = publish(&shelf, "book", &authored, json!({"world": world()}));
    let table = at_quay(&shelf, &id, json!({}), Dice::from([2, 1, 6]));
    table.play("ada", TRY, &["I shout at the sea", "Luck"]);
    assert!(table.offer("ada", TRY)["blocked"]
        .s()
        .contains("The dice decide"));
    assert_eq!(table.thrown().len(), 0);
    table.play("ada", labelled(&table, "ada", "Try it").s(), &[]);
    // A two makes it cruel, a one puts the tide at stake, and a six is not twenty.
    assert_eq!(table.track("ada", "tide"), 1);
    assert!(!table.knows("ada", "gate-word"));
    table.replays();
}

#[test]
fn a_price_the_player_cannot_pay_leaves_only_the_way_out() {
    let table = table("player", Dice::from([6]));
    let all = [
        "I bribe the gull",
        "Luck",
        "Fair (4)",
        "You win two coins or lose your nerve",
        "Try it",
    ];
    table.play("ada", TRY, &all);
    assert_eq!(table.value("ada", "coin"), 5);
    table.edit(|campaign| {
        let held = campaign["session"]["values"].as_object_mut().unwrap();
        held.insert(cell("ada", "coin"), json!(1));
    });
    table.play("ada", TRY, &all[..4]);
    assert!(table.offer("ada", TRY)["blocked"]
        .s()
        .contains("you do not have"));
    assert!(!text(labels(&table, "ada")).contains("Try it"));
    table.play("ada", labelled(&table, "ada", "Leave it").s(), &[]);
    assert_eq!(table.value("ada", "coin"), 1);
}

/// Another game, with other words and a check of its own from the Engine page.
#[test]
fn a_ruled_difficulty_reaches_a_check_the_author_wrote() {
    let check = construct(
        "feat",
        "Feat",
        json!([
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum",
             "against": {"ref": "input.target"}},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"calc": "gte", "of": [{"read": "die", "reading": "margin"}, {"lit": 0}]}}
        ]),
        json!({"inputs": [{"name": "target", "type": "number"}],
        "outputs": [{"name": "success", "type": "boolean"}]}),
    );
    let mut authored = journey_book(
        &json!({"attempts": [{
            "id": "stunt", "label": "Pull a stunt", "ruled": "player", "asks": "What is the stunt?",
            "tests": [{"id": "feat", "label": "Feat", "check": {"uses": "feat"}, "sets": "target"}],
            "levels": [{"id": "a", "label": "Bold", "against": 11}, {"id": "b", "label": "Mad", "against": 18}],
            "stakes": [{"id": "s", "label": "Glory", "success": [{"do": "change", "resource": "store", "by": 2}]}]
        }]}),
        json!({}),
    );
    authored["procedures"].as_array_mut().unwrap().push(check);
    for (level, left) in [("Bold (11)", 7), ("Mad (18)", 5)] {
        let table = one_room(&authored, "stunts", Value::Null, Dice::from([12]));
        table.play(
            "pc",
            "attempt-stunt",
            &["I ride the chandelier", level, "Try it"],
        );
        assert_eq!(table.value("pc", "store"), left, "{level}");
        assert!(table.offer("pc", "again-stunt").is_null());
    }
}

#[test]
fn an_attempt_that_cannot_be_ruled_is_not_published() {
    let said = |change: &dyn Fn(&mut Value)| {
        let mut authored = journey_book(&json!({"attempts": [attempt("dice")]}), json!({}));
        let row = &mut authored["journeys"]["attempts"][0];
        row["stakes"][1]["cost"] = json!([]);
        change(row);
        text(publication_errors(&authored))
    };
    assert_eq!(said(&|_| {}), "[]");
    for (change, why) in [
        (
            &(|row: &mut Value| row["tests"] = json!([])) as &dyn Fn(&mut Value),
            "no test is allowed",
        ),
        (&|row| row["stakes"] = json!([]), "Nothing is at stake"),
        (
            &|row| row["levels"][1]["label"] = json!("Fair"),
            "tell these apart",
        ),
        (
            &|row| row["tests"][0]["id"] = json!("no"),
            "tell these apart",
        ),
        (
            &|row| row["stakes"][0]["cost"] = json!([{"resource": "coin", "amount": 1}]),
            "cannot cost",
        ),
        (
            &|row| row["stakes"][0]["success"][0]["fact"] = json!("gone"),
            "fact",
        ),
        (
            &|row| row["tests"][0]["check"] = json!({"uses": "signal"}),
            "would not reach",
        ),
    ] {
        let found = said(change);
        assert!(found.contains(why), "{why}: {found}");
    }
}

/// A shipped game has one, which two players rule on for each other.
#[test]
fn a_shipped_game_lets_players_rule_for_each_other() {
    let shelf = Shelf::new();
    shelf.stock("lantern-struggle");
    let table = at_quay(&shelf, "lantern-struggle", json!({}), Dice::from([5]));
    table.play("ada", TRY, &["I whisper the mark its own name"]);
    for label in ["Nerve, with your resolve", "Desperate (7)"] {
        table.play("bo", labelled(&table, "bo", label).s(), &[]);
    }
    let stakes = "You settle the mark at once, or the alarm rises by two";
    table.play("bo", labelled(&table, "bo", stakes).s(), &[]);
    table.reload();
    table.play("ada", labelled(&table, "ada", "Try it").s(), &[]);
    // Five and two of resolve reach seven, and a settled mark ends the game.
    assert_eq!(table.track("ada", "settled"), 1);
    assert_eq!(table.value("ada", "effort"), 1);
    table.replays();
}
