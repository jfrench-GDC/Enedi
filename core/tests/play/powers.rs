//! M16. Powers that are learned, made ready, gathered and held, and powers
//! that players put together from parts.

use serde_json::{json, Value};

use crate::journeys::journey_book;
use crate::table::*;
use crate::written::*;

fn open(section: Value, dice: Dice) -> Table {
    let shelf = Shelf::new();
    let world = json!({"places": {"quay": {"name": "The quay"}}});
    let all = merged(json!({"travel": {"start": "quay"}}), section);
    let document = journey_book(&all, json!({}));
    let id = publish(&shelf, "book", &document, json!({"world": world}));
    at_quay(&shelf, &id, json!({}), dice)
}

fn shown(table: &Table, seat: &str, key: &str) -> Value {
    table.panel(seat)["journey"][key].clone()
}

fn turn(table: &Table) {
    table.end_turn();
}

fn change(resource: &str, by: i64, who: &str) -> Value {
    json!({"do": "change", "resource": resource, "by": by, "who": who})
}

/// `coin` opens at 3, `store` at 5 and `grit` at 6.
#[test]
fn what_was_made_ready_stays_when_its_book_is_lost() {
    let table = open(
        json!({
            "items": [{"id": "book", "label": "The old book"}],
            "powers": [{"id": "light", "label": "Light", "taught": true, "room": "coin",
                "learns": {"label": "Study light", "needs": [{"is": "item", "item": "book"}]},
                "prepares": {"label": "Ready a light", "needs": [{"is": "item", "item": "book"}]},
                "gives": [change("store", 1, "self")]}],
            "doings": [{"id": "find", "label": "Find the book", "gives": [{"do": "gain", "item": "book"}]},
                       {"id": "burn", "label": "Burn the book", "gives": [{"do": "lose", "item": "book"}]}]
        }),
        Dice::from([]),
    );
    assert!(table.offer("ada", "power-light").is_null());
    assert!(table.blocked("ada", "learn-light"));
    table.play("ada", "do-find", &[]);
    table.play("ada", "learn-light", &[]);
    assert!(table.offer("ada", "learn-light").is_null());
    assert_eq!(
        table.offer("ada", "power-light")["blocked"],
        "You have none of these ready"
    );
    table.play("ada", "ready-light", &[]);
    table.play("ada", "ready-light", &[]);
    table.play("ada", "do-burn", &[]);
    table.reload();
    table.refuses(|| table.play("ada", "ready-light", &[]));
    table.play("ada", "power-light", &[]);
    assert_eq!(shown(&table, "ada", "powers"), json!(["Light, 1 ready"]));
    table.play("ada", "power-light", &[]);
    table.refuses(|| table.play("ada", "power-light", &[]));
    assert_eq!(table.value("ada", "store"), 7);
    // There is only so much room.
    table.play("ada", "do-find", &[]);
    for _ in 0..3 {
        table.play("ada", "ready-light", &[]);
    }
    assert_eq!(
        table.offer("ada", "ready-light")["blocked"],
        "You can make no more ready"
    );
    assert!(shown(&table, "bo", "powers").is_null());
    table.replays();
}

fn answer(table: &Table, seat: &str, label: &str) {
    let panel = table.panel(seat);
    let rows = panel["actions"].rows();
    let row = rows.iter().find(|row| row["label"] == label);
    let row = row.unwrap_or_else(|| panic!("{label} is not among {}", panel["actions"]));
    table.play(seat, row["id"].s(), &[]);
}

fn ward() -> Value {
    json!({
        "powers": [
            {"id": "ward", "label": "Ward", "onto": "party", "focus": true,
             "cost": [{"resource": "coin", "amount": 1}],
             "holds": {"turns": 3, "bonuses": [{"by": 2}],
                 "falls": [change("grit", -1, "target")]}},
            {"id": "storm", "label": "Storm", "charge": 2, "rests": 2, "focus": true,
             "cost": [{"resource": "coin", "amount": 2, "refund": true}],
             "broken": [change("grit", -1, "self")],
             "gives": [change("store", 3, "self")]},
            {"id": "hum", "label": "Hum", "onto": "party",
             "holds": {"upkeep": [{"resource": "coin", "amount": 2}],
                 "each_turn": [change("grit", 1, "target")]}}
        ],
        "doings": [{"id": "shout", "label": "Shout them down", "gives": [{"do": "break", "who": "party"}]}]
    })
}

#[test]
fn a_gathering_power_is_broken_and_gives_back_what_the_author_says() {
    let table = open(ward(), Dice::from([]));
    table.play("ada", "power-storm", &[]);
    assert_eq!(table.value("ada", "coin"), 1);
    assert_eq!(shown(&table, "ada", "held"), json!(["Storm, in 2 turns"]));
    table.refuses(|| table.play("ada", "power-storm", &[]));
    turn(&table);
    table.reload();
    table.play("bo", "do-shout", &[]);
    assert_eq!(table.value("ada", "coin"), 3);
    assert_eq!(table.value("ada", "grit"), 5);
    assert_eq!(table.value("ada", "store"), 5);
    assert_eq!(
        table.offer("ada", "power-storm")["blocked"],
        "Ready again in 2 turns"
    );
    turn(&table);
    turn(&table);
    table.play("ada", "power-storm", &[]);
    turn(&table);
    assert_eq!(table.value("ada", "store"), 5);
    turn(&table);
    assert_eq!(table.value("ada", "store"), 8);
    assert!(shown(&table, "ada", "held").is_null());
    assert!(table.blocked("ada", "power-storm"));
    table.replays();
}

#[test]
fn one_held_power_ends_and_another_ones_goes_on() {
    let table = open(ward(), Dice::from([]));
    table.play("ada", "power-ward", &["Bo"]);
    table.play("bo", "power-ward", &["Bo"]);
    table.reload();
    assert_eq!(
        shown(&table, "bo", "held"),
        json!(["Ward, from Ada, 3 turns left", "Ward, 3 turns left"])
    );
    table.play("ada", "drop-ward", &[]);
    assert!(table.offer("ada", "drop-ward").is_null());
    assert_eq!(table.value("bo", "grit"), 5);
    assert_eq!(shown(&table, "bo", "held"), json!(["Ward, 3 turns left"]));
    // Beginning another that needs a whole mind ends the first.
    table.play("bo", "power-ward", &["Ada"]);
    assert_eq!(table.value("bo", "grit"), 4);
    assert_eq!(
        shown(&table, "bo", "held"),
        json!(["Ward, on Ada, 3 turns left"])
    );
    for _ in 0..3 {
        turn(&table);
    }
    assert!(shown(&table, "bo", "held").is_null());
    assert_eq!(table.value("ada", "grit"), 5);
    table.replays();
}

/// Harm breaks what takes a whole mind and leaves the rest, and a foe can be
/// held too.
#[test]
fn harm_breaks_a_focus_and_a_foe_can_be_held() {
    let shelf = Shelf::new();
    let world = json!({"places": {"quay": {"name": "The quay"}}});
    let all = json!({
        "travel": {"start": "quay"},
        "powers": [
            {"id": "ward", "label": "Ward", "focus": true, "holds": {}},
            {"id": "hum", "label": "Hum", "holds": {}},
            {"id": "drain", "label": "Drain", "onto": "foe",
             "holds": {"each_turn": [change("grit", -2, "target")], "falls": [change("coin", 1, "self")]}}
        ],
        "fight": {"foes": [{"id": "gull", "label": "Gull", "health": "grit",
            "starts": {"grit": 3}, "moves": [{"id": "peck", "label": "Pecks",
            "harm": {"resource": "coin", "amount": 1}}]}]}
    });
    let document = journey_book(&all, json!({}));
    let id = publish(&shelf, "book", &document, json!({"world": world}));
    let scene = json!({"encounters": [{"id": "roost", "name": "A roost", "location": "quay",
        "enemies": [{"id": "gull", "name": "A gull", "hp": 3}]}]});
    let table = at_quay(&shelf, &id, scene, Dice::from([]));
    table.play("ada", "power-ward", &[]);
    table.play("ada", "power-hum", &[]);
    table.refuses(|| table.play_at("ada", "power-drain", "bo", &[]));
    table.play_at("ada", "power-drain", "gull", &[]);
    table.play("ada", "foe-turn", &[]);
    assert_eq!(
        shown(&table, "ada", "held"),
        json!(["Hum", "Drain, on A gull"])
    );
    turn(&table);
    table.play("ada", "foe-turn", &[]);
    table.reload();
    turn(&table);
    // The gull is down, so nothing is left to hold.
    assert_eq!(shown(&table, "ada", "held"), json!(["Hum"]));
    table.replays();
}

#[test]
fn what_cannot_be_kept_up_ends() {
    let table = open(ward(), Dice::from([]));
    table.play("ada", "power-hum", &["Bo"]);
    turn(&table);
    assert_eq!(table.value("bo", "grit"), 7);
    assert_eq!(table.value("ada", "coin"), 1);
    turn(&table);
    assert_eq!(table.value("bo", "grit"), 7);
    assert_eq!(table.value("ada", "coin"), 1);
    assert!(shown(&table, "ada", "held").is_null());
    table.replays();
}

fn spells() -> Value {
    json!({"crafts": [{
    "id": "spell", "label": "Work a spell", "onto": "party", "pays": "store", "easier": 3,
    "cost": [{"resource": "coin", "amount": 1}],
    "check": {"dice": {"count": 1, "sides": 20}, "against": 5},
    "failure": [change("grit", -2, "self")],
    "works_out": {"label": "Work one out", "cost": [{"resource": "coin", "amount": 1}]},
    "parts": [
        {"id": "art", "label": "Which art?", "options": [
            {"id": "mend", "label": "Mend", "adds": "grit", "gives": [change("grit", 1, "target")]},
            {"id": "call", "label": "Call", "price": 1, "asks": true, "gives": [change("coin", 1, "target")]},
            {"id": "lost", "label": "Unmake", "needs": [{"is": "resource", "resource": "coin", "at_least": 50}],
             "gives": [change("coin", -1, "target")]}]},
        {"id": "size", "label": "How much?", "options": [
            {"id": "little", "label": "A little"},
            {"id": "lot", "label": "A lot", "price": 2, "harder": 6, "times": 3, "never_with": ["call"]}]}
    ]}]})
}

#[test]
fn a_spell_is_put_together_and_its_price_heard_before_it_is_paid() {
    let table = open(spells(), Dice::from([5, 4, 6]));
    let asked = |seat: &str| table.panel(seat).to_string();
    table.play("ada", "craft-spell", &[]);
    // What nobody here could do is not offered.
    assert!(!asked("ada").contains("Unmake"));
    for label in ["Mend", "A lot", "Bo"] {
        answer(&table, "ada", label);
    }
    table.reload();
    let words = asked("ada");
    assert!(words.contains("It costs 1 Coin and 2 Store."), "{words}");
    assert!(words.contains("It has to reach 11, with +6."), "{words}");
    answer(&table, "ada", "Leave it");
    assert_eq!(table.value("ada", "coin"), 3);

    let all = ["Mend", "A lot", "Bo", "Do it"];
    table.play("ada", "craft-spell", &all);
    assert_eq!(table.value("bo", "grit"), 9);
    assert_eq!(
        (table.value("ada", "coin"), table.value("ada", "store")),
        (json!(2), json!(3))
    );
    // A failure is paid for, and comes back on whoever tried.
    table.play("ada", "craft-spell", &all);
    assert_eq!(table.value("bo", "grit"), 9);
    assert_eq!(table.value("ada", "grit"), 4);
    assert_eq!(
        (table.value("ada", "coin"), table.value("ada", "store")),
        (json!(1), json!(1))
    );
    table.replays();
}

#[test]
fn a_design_is_worked_out_once_and_used_again() {
    let table = open(spells(), Dice::from([2]));
    table.play("ada", "work-spell", &["Mend", "A lot", "Big mend"]);
    table.reload();
    assert_eq!(
        shown(&table, "ada", "designs"),
        json!(["Big mend: Mend, A lot"])
    );
    assert!(shown(&table, "bo", "designs").is_null());
    // 2 and 6 reach the 8 it takes now, where a new one would take 11.
    table.play("ada", "craft-spell", &["Big mend", "Ada", "Do it"]);
    assert_eq!(table.value("ada", "grit"), 9);
    table.replays();
}

#[test]
fn nobody_keeps_more_designs_than_there_is_room_for() {
    let mut section = spells();
    section["crafts"][0]["works_out"] = json!({"label": "Work one out"});
    let table = open(section, Dice::from([]));
    for n in 0..40 {
        table.play(
            "ada",
            "work-spell",
            &["Mend", "A lot", &format!("Mend {n}")],
        );
    }
    assert_eq!(
        table.offer("ada", "work-spell")["blocked"],
        "You can keep no more of these"
    );
    table.refuses(|| table.play("ada", "work-spell", &[]));
    assert!(!table.blocked("bo", "work-spell"));
}

#[test]
fn the_gm_has_to_agree_to_what_the_author_marked() {
    for yes in [true, false] {
        let table = open(spells(), Dice::from([20]));
        // The only size that goes with this is taken without asking.
        table.play("ada", "craft-spell", &["Call", "Bo"]);
        let asked = table.ask("gm", "/api/state")["procedure_prompt"].clone();
        assert!(
            asked["prompt"]
                .s()
                .contains("Ada, Work a spell: Call, A little."),
            "{asked}"
        );
        table.post(
            "gm",
            "/api/gm/act",
            json!({"op": "procedure_answer",
            "value": if yes { "yes" } else { "no" }, "decision": asked["decision"],
            "command_id": format!("gm-{yes}")}),
        );
        if yes {
            answer(&table, "ada", "Do it");
            assert_eq!(table.value("bo", "coin"), 4);
        }
        assert_eq!(table.value("ada", "coin"), if yes { 2 } else { 3 });
        table.replays();
    }
}

#[test]
fn powers_that_cannot_work_are_not_published() {
    let power = |more: Value| {
        let base = json!({"id": "a", "label": "A"});
        json!({"powers": [merged(base, more)]})
    };
    let craft = |parts: Value, more: Value| {
        let base = json!({"id": "a", "label": "A", "parts": parts});
        json!({"crafts": [merged(base, more)]})
    };
    let one = |more: Value| {
        let base = json!({"id": "x", "label": "X", "gives": [change("coin", 1, "self")]});
        json!([{"id": "p", "label": "P", "options": [merged(base, more)]}])
    };
    let none = json!({});
    for (more, why) in [
        (power(json!({"taught": true})), "ever learn this"),
        (power(json!({"learns": {"label": "L"}})), "has this already"),
        (power(json!({"room": "coin"})), "never made ready"),
        (power(json!({"focus": true})), "never held"),
        (
            power(json!({"broken": [change("coin", 1, "self")]})),
            "nothing can break it",
        ),
        (
            power(json!({"charge": 1, "choose": [{"id": "b", "label": "B"}]})),
            "nobody can be asked",
        ),
        (
            power(json!({"holds": {"falls": [change("coin", 1, "target")]}})),
            "Nothing here has a target",
        ),
        (craft(json!([]), none.clone()), "nothing to pick"),
        (
            craft(one(json!({"price": 2})), none.clone()),
            "nothing says what is paid",
        ),
        (
            craft(one(json!({"harder": 2})), none.clone()),
            "there is none to change",
        ),
        (
            craft(one(json!({"gives": []})), none.clone()),
            "Nothing here does anything",
        ),
        (
            craft(one(json!({"never_with": ["gone"]})), none.clone()),
            "does not go with is gone",
        ),
        (
            craft(
                json!([{"id": "p", "label": "P", "options": [{"id": "x", "label": "X",
                        "never_with": ["y"], "gives": [change("coin", 1, "self")]}]},
                       {"id": "q", "label": "Q", "options": [{"id": "y", "label": "Y"}]}]),
                none,
            ),
            "goes with nothing",
        ),
    ] {
        let found = text(publication_errors(&journey_book(&more, json!({}))));
        assert!(found.contains(why), "{why}: {found}");
    }
}
