//! M16. What characters hold over one another runs one way, is used on the one
//! it is about, and is worth nothing once it is over.

use serde_json::{json, Value};

use crate::journeys::journey_book;
use crate::table::*;
use crate::written::*;

const ASK: &str = "claim-ask";

/// Favours between players: one is made with agreement and spent on a request
/// the other answers.
fn favours(more: Value) -> Value {
    let all = json!({
        "travel": {"start": "quay"},
        "bonds": [{"id": "favour", "label": "A favour", "with": "players",
                   "made": {"label": "Do somebody a favour"}}],
        "claims": [{"id": "ask", "label": "Call in a favour", "bond": "favour", "spends": 1,
            "answers": [
                {"id": "help", "label": "I will", "gives": [
                    {"do": "change", "resource": "store", "by": 2, "who": "self"},
                    {"do": "change", "resource": "grit", "by": -1, "who": "target"}]},
                {"id": "no", "label": "Not this time", "gives": [
                    {"do": "change", "resource": "coin", "by": -1, "who": "target"}]}
            ]}],
        "doings": [
            {"id": "trust", "label": "Share a secret", "needs": [{"is": "bond", "bond": "favour", "at_least": 2}],
             "gives": [{"do": "change", "resource": "coin", "by": 1}]}
        ]
    });
    journey_book(&merged(all, more), json!({}))
}

fn open(document: &Value, dice: Dice) -> Table {
    let shelf = Shelf::new();
    let world = json!({"places": {"quay": {"name": "The quay"}}});
    let id = publish(&shelf, "book", document, json!({"world": world}));
    let party = ["ada", "bo", "cy"]
        .map(|seat| json!({"id": seat, "name": capital(seat), "hp": 10}))
        .to_vec();
    let scene = json!({"party": party,
        "npcs": [{"id": "keeper", "name": "The keeper", "location": "quay"},
                 {"id": "clerk", "name": "The clerk", "location": "quay"},
                 {"id": "other", "name": "The clerk", "location": "quay"}]});
    at_quay(&shelf, &id, scene, dice)
}

fn answer(table: &Table, seat: &str, label: &str) {
    let panel = table.panel(seat);
    let rows = panel["actions"].rows();
    let row = rows.iter().find(|row| row["label"] == label);
    let row = row.unwrap_or_else(|| panic!("{label} is not among {}", panel["actions"]));
    table.play(seat, row["id"].s(), &[]);
}

/// The bonds a seat can read, as who, whom and how much.
fn read(table: &Table, seat: &str) -> Value {
    let rows = table.panel(seat)["journey"]["bonds"].clone();
    list(rows.as_array().into_iter().flatten().map(|row| {
        let amount = match row["over"] == true {
            true => json!("over"),
            false => row["amount"].clone(),
        };
        json!([row["by"], row["about"], amount])
    }))
}

fn hand(table: &Table, by: &str, about: &str, more: Value, command: &str) -> Value {
    let base = json!({"op": "bond", "bond": "favour", "target": by, "about": about,
        "command_id": command});
    table.post("gm", "/api/gm/act", merged(base, more))
}

#[test]
fn a_favour_is_spent_on_the_one_who_owes_it() {
    let table = open(&favours(json!({})), Dice::from([]));
    hand(&table, "ada", "bo", json!({"amount": 2}), "h1");
    hand(&table, "ada", "cy", json!({"amount": 1}), "h2");
    assert_eq!(table.offer("ada", "do-trust")["blocked"], "");
    // Nobody holds anything over Ada.
    assert!(table.offer("bo", ASK).is_null());
    table.refuses(|| table.play("bo", ASK, &[]));

    table.play("ada", ASK, &["Bo"]);
    table.reload();
    // It is spent as it is asked for, and only Bo can answer.
    table.refuses(|| table.play("cy", "answer-0", &[]));
    table.refuses(|| table.play("ada", "answer-0", &[]));
    answer(&table, "bo", "I will");
    assert_eq!(table.value("ada", "store"), 7);
    assert_eq!(table.value("bo", "grit"), 5);
    assert_eq!(table.value("cy", "grit"), 6);
    assert_eq!(
        read(&table, "cy"),
        json!([["Ada", "Bo", 1], ["Ada", "Cy", 1]])
    );
    // The same bond decides what comes next.
    assert_eq!(
        table.offer("ada", "do-trust")["blocked"],
        "Needs 2 A favour"
    );
    table.refuses(|| table.play("bo", "answer-0", &[]));

    table.play("ada", ASK, &["Bo"]);
    answer(&table, "bo", "Not this time");
    assert_eq!(table.value("bo", "coin"), 2);
    // Only Cy still owes one, so nobody else can be named.
    table.play("ada", ASK, &[]);
    answer(&table, "cy", "I will");
    assert!(table.offer("ada", ASK).is_null());
    table.replays();
}

#[test]
fn a_favour_broken_while_it_is_asked_for_goes_as_the_author_says() {
    for falls in [true, false] {
        let mut book = favours(json!({}));
        book["journeys"]["claims"][0]["falls"] = json!(falls);
        let table = open(&book, Dice::from([]));
        hand(&table, "ada", "bo", json!({"amount": 2}), "h1");
        table.play("ada", ASK, &[]);
        hand(&table, "ada", "bo", json!({"end": true}), "h2");
        // Losing some of what is over does not bring it back.
        let _ = table.reply(
            "gm",
            "/api/gm/act",
            Some(json!({"op": "bond", "bond": "favour",
            "target": "ada", "about": "bo", "amount": 0, "command_id": "h3"})),
        );
        assert_eq!(read(&table, "bo"), json!([["Ada", "Bo", "over"]]));
        table.reload();
        answer(&table, "bo", "I will");
        let store = if falls { 5 } else { 7 };
        assert_eq!(table.value("ada", "store"), store);
        assert_eq!(read(&table, "bo"), json!([["Ada", "Bo", "over"]]));
        assert!(table.offer("ada", ASK).is_null());
        // A new one begins again from nothing.
        table.play("ada", "bind-favour", &["Bo"]);
        assert_eq!(read(&table, "bo"), json!([["Ada", "Bo", 1]]));
    }
}

#[test]
fn a_bond_is_made_in_words_and_resolved_once() {
    let more = json!({
        "bonds": [{"id": "vow", "label": "A vow", "with": "players", "agreed": true, "lasts": 2,
            "asks": "What do you promise?", "seen": "both",
            "made": {"label": "Swear a vow", "cost": [{"resource": "store", "amount": 1, "refund": true}]}}],
        "claims": [{"id": "ask", "label": "Call the vow kept", "bond": "vow", "ends": true,
            "answers": [{"id": "yes", "label": "It was kept", "gives": [
                            {"do": "change", "resource": "coin", "by": 1, "who": "self"}]},
                        {"id": "no", "label": "It was broken"}]}],
        "doings": []
    });
    let table = open(&favours(more), Dice::from([]));
    table.play("ada", "bind-vow", &["Bo", "I will find your boat"]);
    answer(&table, "bo", "I do not");
    assert_eq!(table.value("ada", "store"), 5);
    assert_eq!(read(&table, "ada"), json!([]));

    table.play("ada", "bind-vow", &["Bo", "I will find your boat"]);
    table.reload();
    // The host leaves the words out for every other seat by these marks.
    let asked = table.session();
    assert_eq!(asked["pause"]["between"], json!(["ada", "bo"]));
    assert_eq!(
        asked["pause"]["without_words"],
        "A vow, with Ada. Do you agree?"
    );
    let meta = &asked["frames"][0]["locals_meta"]["words"];
    assert_eq!(meta["between"], json!(["ada", "bo"]));
    answer(&table, "bo", "I agree");
    let held = table.panel("bo")["journey"]["bonds"][0].clone();
    assert_eq!(held["words"], "I will find your boat");
    assert_eq!(held["left"], 2);
    // The two of them know of it, and nobody else.
    assert!(!text(table.panel("cy")).contains("vow with"));
    assert!(!text(table.ask("cy", "/api/state")).contains("find your boat"));

    table.play("ada", ASK, &[]);
    answer(&table, "bo", "It was kept");
    assert_eq!(table.value("ada", "coin"), 4);
    assert!(table.offer("ada", ASK).is_null());

    // Another runs out by itself, and then there is nothing to call in.
    table.play("bo", "bind-vow", &["Ada", "I will wait"]);
    answer(&table, "ada", "I agree");
    table.end_turn();
    assert!(!table.offer("bo", ASK).is_null());
    table.end_turn();
    assert!(table.offer("bo", ASK).is_null());
    table.refuses(|| table.play("bo", ASK, &[]));
    table.replays();
}

/// Standing with factions, and a loss taken out on one tie of several.
#[test]
fn a_faction_and_a_friend_each_keep_their_own_standing() {
    let more = json!({
        "factions": [{"id": "guild", "label": "The salt guild"}, {"id": "watch", "label": "The watch"}],
        "bonds": [
            {"id": "standing", "label": "Standing", "with": "factions", "starts": 1, "most": 3},
            {"id": "friend", "label": "A friend", "with": "people", "starts": 2, "seen": "holder"}],
        "claims": [{"id": "ask", "label": "Lean on a friend", "bond": "friend", "spends": 1, "here": true,
            "adds": true, "check": {"dice": {"count": 1, "sides": 20}, "against": 12},
            "success": [{"do": "change", "resource": "grit", "by": 2}]}],
        "topics": [
            {"id": "tip", "label": "Ask for a tip", "person": "keeper",
             "needs": [{"is": "bond", "bond": "standing", "about": "guild", "at_least": 2}]},
            {"id": "pass", "label": "Ask for a pass", "person": "clerk",
             "needs": [{"is": "bond", "bond": "standing", "about": "watch", "at_least": 1}]}],
        "doings": [{"id": "smuggle", "label": "Smuggle salt", "gives": [
            {"do": "bond", "bond": "standing", "about": "guild", "by": 5},
            {"do": "bond", "bond": "standing", "about": "watch", "by": -1}]}]
    });
    let table = open(&favours(more), Dice::from([11, 11]));
    assert_eq!(
        table.offer("ada", "talk-tip")["blocked"],
        "Needs 2 Standing with The salt guild"
    );
    assert_eq!(table.offer("ada", "talk-pass")["blocked"], "");
    table.play("ada", "do-smuggle", &[]);
    assert_eq!(table.offer("ada", "talk-tip")["blocked"], "");
    assert!(table.blocked("ada", "talk-pass"));
    // Bo did nothing, so nothing changed for Bo.
    assert!(table.blocked("bo", "talk-tip"));

    // Two clerks share a name, and each is a friend of their own.
    table.play("ada", ASK, &[]);
    assert!(text(&table.panel("ada")["actions"]).contains("The clerk (2)"));
    answer(&table, "ada", "The clerk (1)");
    assert_eq!(table.value("ada", "grit"), 8);
    table.reload();
    let mine = text(read(&table, "ada"));
    assert!(mine.contains(r#"["Ada","The clerk",1]"#), "{mine}");
    assert!(mine.contains(r#"["Ada","The keeper",2]"#), "{mine}");
    assert!(mine.contains(r#"["Ada","The salt guild",3]"#), "{mine}");
    assert!(!text(read(&table, "bo")).contains(r#"["Ada","The clerk""#));
    table.replays();
}

/// The GM answers for a faction, which stands nowhere.
#[test]
fn a_faction_answers_through_the_gm() {
    let more = json!({
        "factions": [{"id": "guild", "label": "The salt guild"}],
        "bonds": [{"id": "pledge", "label": "A pledge", "with": "factions", "starts": 2}],
        "claims": [{"id": "ask", "label": "Ask for a berth", "bond": "pledge", "spends": 1,
            "answers": [
                {"id": "yes", "label": "They find one", "gives": [
                    {"do": "change", "resource": "store", "by": 1}]},
                {"id": "no", "label": "They turn you away", "gives": [
                    {"do": "bond", "bond": "pledge", "ends": true}]}]}],
        "doings": []
    });
    let table = open(&favours(more), Dice::from([]));
    let rules = |value: &str, command: &str| {
        let asked = table.ask("gm", "/api/state")["procedure_prompt"].clone();
        table.post(
            "gm",
            "/api/gm/act",
            json!({"op": "procedure_answer", "decision": asked["decision"], "value": value,
                "command_id": command}),
        );
    };
    table.play("ada", ASK, &[]);
    table.reload();
    rules("yes", "g1");
    assert_eq!(table.value("ada", "store"), 6);
    table.play("ada", ASK, &[]);
    rules("no", "g2");
    assert!(table.offer("ada", ASK).is_null());
    table.play("bo", ASK, &[]);
    rules("no", "g3");
    assert_eq!(
        read(&table, "cy"),
        json!([
            ["Cy", "The salt guild", 2],
            ["Ada", "The salt guild", "over"],
            ["Bo", "The salt guild", "over"]
        ])
    );
    table.replays();
}

/// What the party owes together, and whose is called in.
#[test]
fn a_debt_is_called_in_by_whose_numbers_come_up() {
    let more = json!({
        "factions": [{"id": "bank", "label": "The bank"}],
        "bonds": [{"id": "debt", "label": "Debt", "with": "factions"}],
        "claims": [],
        "dues": [{"id": "knock", "label": "A knock at the door", "bond": "debt", "sides": 20,
            "success": [{"do": "change", "resource": "coin", "by": -1, "who": "target"},
                        {"do": "change", "resource": "grit", "by": -1, "who": "party"}]}],
        "doings": [
            {"id": "borrow", "label": "Borrow", "gives": [
                {"do": "bond", "bond": "debt", "about": "bank", "by": 5}]},
            {"id": "repay", "label": "Pay it off", "needs": [
                {"is": "bond", "bond": "debt", "about": "bank", "who": "party", "at_least": 10}],
             "gives": [{"do": "bond", "bond": "debt", "about": "bank", "ends": true}]}]
    });
    let table = open(&favours(more), Dice::from([6, 6, 20]));
    assert!(table.offer("ada", "due-knock").is_null());
    table.play("ada", "do-borrow", &[]);
    assert!(table.blocked("ada", "do-repay"));
    table.play("bo", "do-borrow", &[]);
    assert_eq!(
        table.panel("cy")["journey"]["dues"][0]["parts"],
        json!([{"who": "Ada", "from": 1, "to": 5}, {"who": "Bo", "from": 6, "to": 10}])
    );
    table.play("cy", "due-knock", &[]);
    assert_eq!(
        ["ada", "bo", "cy"].map(|seat| table.value(seat, "coin")),
        [3, 2, 3]
    );
    table.play("ada", "do-repay", &[]);
    table.reload();
    // The six is nobody's now, and what it did before stands.
    table.play("cy", "due-knock", &[]);
    assert_eq!(table.value("bo", "coin"), 2);
    assert_eq!(table.value("cy", "grit"), 5);
    table.replays();
}

#[test]
fn bonds_that_cannot_work_are_not_published() {
    let claim = |more: Value| {
        let base = json!({"id": "ask", "label": "Ask", "bond": "favour"});
        json!({"claims": [merged(base, more)]})
    };
    let bond = |more: Value| {
        let base = json!({"id": "favour", "label": "A favour"});
        json!({"bonds": [merged(base, more)]})
    };
    for (more, why) in [
        (json!({"bonds": []}), "bond this uses is gone"),
        (bond(json!({"with": "factions"})), "no factions"),
        (bond(json!({"lasts": 2, "starts": 1})), "begins the count"),
        (bond(json!({"agreed": true})), "nobody is asked"),
        (claim(json!({"falls": true})), "Nothing is waited for"),
        (claim(json!({"adds": true})), "no roll for the bond"),
        (
            claim(json!({"answers": [{"id": "a", "label": "Yes"}]})),
            "choose between these answers",
        ),
        (
            json!({"doings": [{"id": "x", "label": "X", "gives": [
                {"do": "bond", "bond": "favour", "by": 1}]}]}),
            "whom the bond is with",
        ),
        (
            json!({"dues": [{"id": "x", "label": "X", "bond": "favour", "sides": 1}]}),
            "2 to 1000 sides",
        ),
    ] {
        let mut authored = favours(more);
        authored["journeys"]
            .as_object_mut()
            .unwrap()
            .remove("travel");
        let found = text(publication_errors(&authored));
        assert!(found.contains(why), "{why}: {found}");
    }
}

#[test]
fn a_shipped_game_remembers_who_owes_whom_a_light() {
    let shelf = Shelf::new();
    shelf.stock("lantern-struggle");
    let table = at_quay(&shelf, "lantern-struggle", json!({}), Dice::from([]));
    table.play("ada", "bind-light", &[]);
    assert!(table.offer("bo", "claim-call-light").is_null());
    let (ada, bo) = (table.value("ada", "actions"), table.value("bo", "effort"));
    table.play("ada", "claim-call-light", &[]);
    table.reload();
    answer(&table, "bo", "Hold it up for them");
    assert_eq!(table.value("ada", "actions"), ada.n() + 1);
    assert_eq!(table.value("bo", "effort"), bo.n() - 1);
    table.replays();
}
