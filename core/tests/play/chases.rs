//! M16. Conflicts that run over several turns: a chase, an argument and a
//! battle, each with a way to win, a way to lose and a way out.

use serde_json::{json, Value};

use crate::journeys::journey_book;
use crate::table::*;
use crate::written::*;

fn open(section: Value, dice: Dice) -> Table {
    let shelf = Shelf::new();
    let way = |id: &str, to: &str| json!([{"id": id, "label": "Climb", "to": to}]);
    let places = json!({"places": {
        "quay": {"name": "The quay", "connections": way("up", "hill")},
        "hill": {"name": "The hill", "connections": way("down", "quay")}}});
    let base = json!({"travel": {"start": "quay"}});
    let document = journey_book(&merged(base, section), json!({}));
    let id = publish(&shelf, "book", &document, json!({"world": places}));
    at_quay(&shelf, &id, json!({}), dice)
}

fn told(table: &Table) -> Value {
    table.panel("ada")["journey"]["conflicts"].clone()
}

fn change(resource: &str, by: i64, who: &str) -> Value {
    json!({"do": "change", "resource": resource, "by": by, "who": who})
}

fn chase(more: Value) -> Value {
    let base = json!({"id": "chase", "label": "The chase", "begins": {"label": "Run for it"},
        "joins": {"label": "Run with them"},
        "win": {"label": "Ahead by", "from": 0, "to": 4},
        "lose": {"label": "Behind you", "from": 3, "to": 0},
        "moves": [
            {"id": "sprint", "label": "Sprint", "wins": 2, "loses": 1, "takes_lead": true,
             "check": {"dice": {"count": 1, "sides": 20}, "against": 10}},
            {"id": "alley", "label": "Pick an alley", "wins": 1, "lead": true},
            {"id": "bins", "label": "Tip over bins", "wins": 4, "loses": 3}],
        "once": true, "presses": 1,
        "leaves": {"label": "Hide", "gives": [change("grit", -1, "self")]},
        "won": [change("grit", 2, "self")], "lost": [change("coin", -2, "self")],
        "left": [change("coin", -1, "self")]});
    json!({"conflicts": [merged(base, more)]})
}

#[test]
fn a_party_splits_and_each_group_runs_its_own_chase() {
    let table = open(chase(json!({})), Dice::from([15, 3, 15]));
    table.play("ada", "begin-chase", &[]);
    assert_eq!(
        told(&table),
        json!(["The chase: Ada. Ahead by 0, to 4. Behind you 3, to 0"])
    );
    // Nobody walks out of it, and nobody is in two.
    assert_eq!(
        table.offer("ada", "travel-quay-hill")["blocked"],
        "You are in the middle of this: The chase"
    );
    table.refuses(|| table.play("ada", "begin-chase", &[]));
    assert!(table.offer("bo", "move-chase-sprint").is_null());
    table.play("bo", "begin-chase", &[]);

    table.play("ada", "move-chase-sprint", &[]);
    table.reload();
    assert_eq!(
        table.offer("ada", "move-chase-alley")["blocked"],
        "You have made your move this turn"
    );
    table.play("bo", "move-chase-sprint", &[]);
    assert_eq!(
        told(&table),
        json!([
            "The chase: Ada. Ahead by 2, to 4. Behind you 3, to 0",
            "The chase: Bo. Ahead by 0, to 4. Behind you 2, to 0"
        ])
    );
    table.end_turn();
    table.play("ada", "move-chase-sprint", &[]);
    // Ada is away. Bo is still running, and only Ada's purse of grit grew.
    assert_eq!(table.value("ada", "grit"), 8);
    assert_eq!(table.value("bo", "grit"), 6);
    assert_eq!(
        told(&table),
        json!(["The chase: Bo. Ahead by 0, to 4. Behind you 1, to 0"])
    );
    table.play("ada", "travel-quay-hill", &[]);
    assert!(table.offer("ada", "enter-chase").is_null());
    table.end_turn();
    assert!(told(&table).is_null());
    assert_eq!(table.value("bo", "coin"), 1);
    assert_eq!(table.value("ada", "coin"), 3);
    table.replays();
}

#[test]
fn the_lead_changes_and_somebody_gets_out() {
    let table = open(chase(json!({})), Dice::from([15]));
    table.play("ada", "begin-chase", &[]);
    table.play("bo", "enter-chase", &[]);
    assert_eq!(
        table.offer("bo", "move-chase-alley")["blocked"],
        "Ada leads this"
    );
    table.play("bo", "move-chase-sprint", &[]);
    table.end_turn();
    assert_eq!(
        table.offer("ada", "move-chase-alley")["blocked"],
        "Bo leads this"
    );
    table.play("bo", "quit-chase", &[]);
    assert_eq!(table.value("bo", "grit"), 5);
    assert_eq!(table.value("bo", "coin"), 3);
    table.play("ada", "move-chase-alley", &[]);
    // The last one out gives it up.
    table.play("ada", "quit-chase", &[]);
    assert!(told(&table).is_null());
    assert_eq!(table.value("ada", "coin"), 2);
    assert_eq!(table.value("bo", "coin"), 3);
    table.replays();
}

#[test]
fn a_catch_and_an_escape_at_once_go_as_the_author_says() {
    for (both, coin, grit) in [("won", 3, 8), ("lost", 1, 6)] {
        let table = open(chase(json!({"both": both})), Dice::from([]));
        table.play("ada", "begin-chase", &[]);
        table.play("ada", "move-chase-bins", &[]);
        assert!(told(&table).is_null());
        assert_eq!(table.value("ada", "coin"), coin);
        assert_eq!(table.value("ada", "grit"), grit);
        table.replays();
    }
}

/// An argument that everyone there is in, which ends where it began.
#[test]
fn an_argument_runs_out_of_time_and_everyone_goes_back() {
    let argument = json!({
        "conflicts": [{"id": "hearing", "label": "The hearing", "together": true, "returns": true,
            "win": {"label": "Persuaded", "from": 0, "to": 9}, "turns": 2, "late": "ahead",
            "lose": {"label": "Bored", "from": 0, "to": 6},
            "moves": [{"id": "plead", "label": "Plead", "adds": "coin",
                       "gives": [{"do": "go", "place": "hill"}]},
                      {"id": "rant", "label": "Rant", "loses": 1}],
            "yields": {"label": "Take what they offer"},
            "won": [change("store", 2, "self")], "left": [change("store", 1, "self")]}],
        "doings": [
            {"id": "summon", "label": "Be summoned", "gives": [{"do": "conflict", "conflict": "hearing", "begin": true}]},
            {"id": "bribe", "label": "Bribe", "needs": [{"is": "conflict", "conflict": "hearing"}],
             "gives": [{"do": "conflict", "conflict": "hearing", "wins": 2}]}]
    });
    let table = open(argument.clone(), Dice::from([]));
    assert_eq!(
        table.offer("ada", "do-bribe")["blocked"],
        "Only in the middle of this: The hearing"
    );
    table.play("ada", "do-summon", &[]);
    assert_eq!(
        told(&table),
        json!(["The hearing: Ada, Bo. Persuaded 0, to 9. Bored 0, to 6. 2 turns left"])
    );
    table.play("bo", "do-bribe", &[]);
    table.play("bo", "move-hearing-rant", &[]);
    table.play("ada", "move-hearing-plead", &[]);
    table.reload();
    assert_eq!(
        table.offer("bo", "yield-hearing")["blocked"],
        "Ada leads this"
    );
    table.end_turn();
    table.end_turn();
    // Nearer to winning than to losing, and what is shared comes once.
    assert!(told(&table).is_null());
    assert_eq!(table.value("ada", "store"), 7);
    assert!(
        !table.offer("ada", "travel-quay-hill").is_null(),
        "Ada is back"
    );
    table.replays();

    let table = open(argument, Dice::from([]));
    table.play("ada", "do-summon", &[]);
    table.play("ada", "yield-hearing", &[]);
    assert!(told(&table).is_null());
    assert_eq!(table.value("bo", "store"), 6);
    table.replays();
}

/// Two hosts wear each other down. The counts fall where a chase's rise.
#[test]
fn a_battle_wears_two_hosts_down() {
    let table = open(
        json!({"conflicts": [{"id": "field", "label": "The field", "together": true,
            "begins": {"label": "Sound the horn"},
            "win": {"label": "Their ranks", "from": 10, "to": 0},
            "lose": {"label": "Our ranks", "from": 8, "to": 0},
            "moves": [{"id": "charge", "label": "Charge", "wins": 3, "loses": 2}],
            "each_turn": [change("grit", -1, "self")],
            "leaves": {"label": "Fall back"}}]}),
        Dice::from([]),
    );
    table.play("bo", "begin-field", &[]);
    for seat in ["ada", "bo", "ada"] {
        table.play(seat, "move-field-charge", &[]);
    }
    assert_eq!(
        told(&table),
        json!(["The field: Bo, Ada. Their ranks 1, to 0. Our ranks 2, to 0"])
    );
    table.end_turn();
    assert_eq!(table.value("ada", "grit"), 5);
    // Both would break at once, and level is lost unless the author says.
    table.play("bo", "move-field-charge", &[]);
    assert!(told(&table).is_null());
    table.replays();
}

#[test]
fn conflicts_that_cannot_work_are_not_published() {
    for (more, why) in [
        (json!({"begins": null}), "Nothing ever begins this"),
        (json!({"win": {"to": 0}}), "at its end before anyone moves"),
        (json!({"win": {"label": ""}}), "This count has no name"),
        (json!({"moves": []}), "Nobody in this can do anything"),
        (json!({"lose": null}), "no such count"),
        (
            json!({"leaves": null, "presses": 0}),
            "Nobody can get out of this",
        ),
        (
            json!({"presses": 0, "moves": [{"id": "a", "label": "A", "wins": 1}]}),
            "never lost",
        ),
        (
            json!({"moves": [{"id": "a", "label": "A", "loses": 1}]}),
            "never won",
        ),
        (
            json!({"won": [change("coin", 1, "target")]}),
            "Nothing here has a target",
        ),
    ] {
        let found = text(publication_errors(&journey_book(&chase(more), json!({}))));
        assert!(found.contains(why), "{why}: {found}");
    }
}

#[test]
fn a_shipped_game_has_a_chase_and_a_watchfire() {
    let shelf = Shelf::new();
    shelf.stock("lantern-struggle");
    let table = at_quay(&shelf, "lantern-struggle", json!({}), Dice::from([]));
    table.play("ada", "labour-watchfire", &[]);
    assert!(table.offer("ada", "move-dark-chase-burn").is_null());
    table.play("ada", "begin-dark-chase", &[]);
    table.play("bo", "enter-dark-chase", &[]);
    table.reload();
    table.play("ada", "move-dark-chase-burn", &[]);
    assert!(table.blocked("ada", "move-dark-chase-run"));
    table.play("bo", "move-dark-chase-run", &[]);
    assert!(table.offer("bo", "move-dark-chase-run").is_null());
    assert!(told(&table).is_null());
    table.replays();
}

fn together_hearing(more: Value) -> Value {
    let base = json!({
        "id": "hearing", "label": "The hearing", "together": true,
        "begins": {"label": "Open the hearing"},
        "joins": {"label": "Sit in"},
        "win": {"label": "Persuaded", "from": 0, "to": 9},
        "lose": {"label": "Bored", "from": 0, "to": 9},
        "moves": [{"id": "plead", "label": "Plead", "wins": 1}],
        "leaves": {"label": "Step out"},
        "presses": 1
    });
    json!({"conflicts": [merged(base, more)]})
}

/// A together conflict is one row. Automatic wins land once, not once a member.
#[test]
fn a_shared_conflict_moves_once_when_the_table_acts() {
    let section = merged(
        together_hearing(json!({
            "each_turn": [{"do": "conflict", "conflict": "hearing", "wins": 1}]
        })),
        json!({
            "beats": [{"id": "bell", "label": "The bell", "turns": 1,
                       "gives": [{"do": "conflict", "conflict": "hearing", "wins": 1}]}],
            "climates": [{"id": "storm", "each_turn": [
                {"do": "conflict", "conflict": "hearing", "wins": 1}]}],
            "doings": [{"id": "summon", "label": "Be summoned",
                        "gives": [{"do": "conflict", "conflict": "hearing", "begin": true}]}]
        }),
    );
    let shelf = Shelf::new();
    let way = |id: &str, to: &str| json!([{"id": id, "label": "Climb", "to": to}]);
    let places = json!({"places": {
        "quay": {"name": "The quay", "climate": "storm", "connections": way("up", "hill")},
        "hill": {"name": "The hill", "climate": "storm", "connections": way("down", "quay")}}});
    let document = journey_book(
        &merged(json!({"travel": {"start": "quay"}}), section),
        json!({}),
    );
    let id = publish(&shelf, "book", &document, json!({"world": places}));
    let table = at_quay(&shelf, &id, json!({}), Dice::from([]));
    table.play("ada", "do-summon", &[]);
    assert_eq!(
        told(&table),
        json!(["The hearing: Ada, Bo. Persuaded 0, to 9. Bored 0, to 9"])
    );
    table.end_turn();
    // each_turn, the beat and the storm each add 1, once for the shared row.
    assert_eq!(
        told(&table),
        json!(["The hearing: Ada, Bo. Persuaded 3, to 9. Bored 1, to 9"])
    );
    table.replays();

    // Split groups still each take a personal beat.
    let split = open(
        merged(
            chase(json!({})),
            json!({"beats": [{"id": "gust", "label": "A gust", "turns": 1,
                              "gives": [{"do": "conflict", "conflict": "chase", "wins": 1}]}]}),
        ),
        Dice::from([]),
    );
    split.play("ada", "begin-chase", &[]);
    split.play("bo", "begin-chase", &[]);
    split.end_turn();
    assert_eq!(
        told(&split),
        json!([
            "The chase: Ada. Ahead by 1, to 4. Behind you 2, to 0",
            "The chase: Bo. Ahead by 1, to 4. Behind you 2, to 0"
        ])
    );
    split.replays();
}

/// A move that ends this conflict and begins another must not score on the new one.
#[test]
fn a_replaced_conflict_does_not_take_the_old_move() {
    let table = open(
        json!({"conflicts": [{
            "id": "chase", "label": "The chase",
            "begins": {"label": "Run for it"},
            "win": {"label": "Ahead by", "from": 0, "to": 2},
            "lose": {"label": "Behind you", "from": 4, "to": 0},
            "moves": [{"id": "burst", "label": "Burst", "wins": 1, "gives": [
                {"do": "conflict", "conflict": "chase", "wins": 2},
                {"do": "conflict", "conflict": "chase", "begin": true}]}],
            "leaves": {"label": "Hide"},
            "presses": 1,
            "won": [change("grit", 1, "self")]
        }]}),
        Dice::from([]),
    );
    table.play("ada", "begin-chase", &[]);
    table.play("ada", "move-chase-burst", &[]);
    assert_eq!(table.value("ada", "grit"), 7);
    assert_eq!(
        told(&table),
        json!(["The chase: Ada. Ahead by 0, to 2. Behind you 4, to 0"])
    );
    table.replays();
}

/// Joining still has to find the actor free, beside the same conflict.
#[test]
fn a_join_does_not_put_somebody_in_two_conflicts() {
    let table = open(
        json!({"conflicts": [
            {"id": "chase", "label": "The chase",
             "begins": {"label": "Run for it"},
             "joins": {"label": "Run with them", "gives": [
                 {"do": "conflict", "conflict": "hearing", "begin": true}]},
             "win": {"label": "Ahead by", "from": 0, "to": 4},
             "lose": {"label": "Behind you", "from": 3, "to": 0},
             "moves": [{"id": "sprint", "label": "Sprint", "wins": 1}],
             "leaves": {"label": "Hide"}, "presses": 1},
            {"id": "hearing", "label": "The hearing",
             "begins": {"label": "Open the hearing"},
             "win": {"label": "Persuaded", "from": 0, "to": 9},
             "lose": {"label": "Bored", "from": 0, "to": 9},
             "moves": [{"id": "plead", "label": "Plead", "wins": 1}],
             "leaves": {"label": "Step out"}, "presses": 1}
        ]}),
        Dice::from([]),
    );
    table.play("ada", "begin-chase", &[]);
    table.play("bo", "enter-chase", &[]);
    table.reload();
    assert_eq!(
        told(&table),
        json!([
            "The chase: Ada. Ahead by 0, to 4. Behind you 3, to 0",
            "The hearing: Bo. Persuaded 0, to 9. Bored 0, to 9"
        ])
    );
    table.play("bo", "quit-hearing", &[]);
    assert_eq!(table.offer("bo", "travel-quay-hill")["blocked"], "");
    table.replays();
}

/// Somebody who falls out of a returning conflict is sent back to where they entered.
#[test]
fn a_fallen_member_goes_back_when_the_conflict_returns() {
    let table = open(
        json!({
            "body": {"health": "coin", "turns": 2},
            "conflicts": [{
                "id": "hearing", "label": "The hearing", "together": true, "returns": true,
                "begins": {"label": "Open the hearing"},
                "win": {"label": "Persuaded", "from": 0, "to": 9},
                "lose": {"label": "Bored", "from": 0, "to": 9},
                "moves": [{"id": "plead", "label": "Plead", "wins": 1,
                           "gives": [{"do": "go", "place": "hill"}]}],
                "leaves": {"label": "Step out"},
                "presses": 1
            }],
            "doings": [{"id": "fall", "label": "Fall",
                        "gives": [{"do": "change", "resource": "coin", "by": -9}]}]
        }),
        Dice::from([]),
    );
    table.play("ada", "begin-hearing", &[]);
    table.play("ada", "move-hearing-plead", &[]);
    assert_eq!(table.panel("ada")["journey"]["place"]["id"], "hill");
    table.play("ada", "do-fall", &[]);
    table.end_turn();
    table.reload();
    assert_eq!(table.panel("ada")["journey"]["place"]["id"], "quay");
    assert_eq!(
        told(&table),
        json!(["The hearing: Bo. Persuaded 1, to 9. Bored 1, to 9"])
    );
    table.replays();
}

/// The last member succeeding leaves nobody in the conflict, so it ends at once.
#[test]
fn the_last_succession_ends_an_empty_conflict() {
    let table = open(
        json!({
            "body": {"health": "coin", "turns": 0},
            "heirs": [{"id": "child", "label": "Their child"}],
            "conflicts": [{
                "id": "chase", "label": "The chase",
                "begins": {"label": "Run for it"},
                "win": {"label": "Ahead by", "from": 0, "to": 4},
                "lose": {"label": "Behind you", "from": 3, "to": 0},
                "moves": [{"id": "sprint", "label": "Sprint", "wins": 1}],
                "leaves": {"label": "Hide"},
                "presses": 1,
                "left": [change("coin", -1, "self")]
            }],
            "doings": [{"id": "fall", "label": "Fall",
                        "gives": [{"do": "change", "resource": "coin", "by": -9}]}]
        }),
        Dice::from([]),
    );
    table.play("ada", "begin-chase", &[]);
    table.play("ada", "do-fall", &[]);
    table.play("ada", "follow-heir", &["Their child"]);
    table.reload();
    assert!(told(&table).is_null(), "{}", told(&table));
    table.play("ada", "begin-chase", &[]);
    assert_eq!(
        told(&table),
        json!(["The chase: Their child. Ahead by 0, to 4. Behind you 3, to 0"])
    );
    table.replays();
}
