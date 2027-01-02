//! M16. Characters that one table makes together: dice that fall once, points
//! the whole party spends from, and what only one of them may have.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

fn open(section: Value, more: Value) -> Table {
    let shelf = Shelf::new();
    let world = json!({"places": {"quay": {"name": "The quay"}}});
    let document = merged(rules(), more);
    let parts = json!({"world": world, "creation": {"version": 1, "title": "A crew", "sections": section},
        "characters": [{"id": "mara", "name": "Mara", "role": "Pilot", "stores": {"Rope": 2}}]});
    let id = publish(&shelf, "crew", &document, parts);
    at_quay(&shelf, &id, json!({}), Dice::Own)
}

fn rules() -> Value {
    json!({"version": 1, "revision": "crew", "procedures": [
        {"id": "wait", "label": "Wait", "actor": "self", "player_action": true, "steps": [
            {"op": "emit", "event": "waited", "for": "narrative"}]}]})
}

fn crew() -> Value {
    json!([
        {"id": "who", "title": "Who they are", "kind": "fields", "fields": [
            {"key": "name", "label": "Name", "type": "text", "required": true},
            {"key": "role", "label": "Role", "type": "choice", "sole": true,
             "options": [{"id": "Pilot"}, {"id": "Cook"}]},
            {"key": "trusts", "label": "Trusts", "type": "choice", "from": "party", "required": false}]},
        {"id": "body", "title": "Body", "kind": "ratings", "key": "body", "once": true,
         "dice": {"count": 3, "sides": 6}, "items": [{"name": "Arm", "min": 3, "max": 18},
            {"name": "Eye", "min": 3, "max": 18}]},
        {"id": "stores", "title": "Ship's stores", "kind": "ratings", "key": "stores",
         "items": [{"name": "Rope", "min": 0, "max": 9}],
         "budget": {"label": "Stores", "total": 5, "party": true}}
    ])
}

fn ask(table: &Table, seat: &str, sheet: &Value, roll: &str) -> Value {
    let body = json!({"rev": 1, "sheet": sheet, "roll": roll});
    table.post(seat, "/api/character/check", body)["character_choice"]["draft"].clone()
}

fn choose(table: &Table, seat: &str, more: Value) -> Value {
    table.post(seat, "/api/character/choose", more)
}

fn build(sheet: &Value) -> Value {
    json!({"mode": "build", "sheet": sheet})
}

fn says(draft: &Value) -> String {
    draft["result"]["issues"].to_string()
}

fn part<'a>(draft: &'a Value, id: &str) -> &'a Value {
    let parts = draft["result"]["form"]["sections"].rows();
    parts.iter().find(|row| row["id"] == id).expect("the part")
}

#[test]
fn dice_fall_once_and_a_choice_that_no_longer_fits_is_put_right() {
    let table = open(crew(), json!({}));
    let blank = json!({"name": "Isa", "role": "Cook", "stores": {"Rope": 1}});
    assert!(says(&ask(&table, "ada", &blank, "")).contains("Roll for your body"));
    let first = ask(&table, "ada", &blank, "body");
    assert!(part(&first, "body")["roll"].is_null(), "{first}");
    table.reload();
    let again = ask(&table, "ada", &blank, "body");
    assert_eq!(first["sheet"], again["sheet"]);
    assert_eq!(says(&again), "[]");
    // Somebody else's dice are their own.
    let bo = ask(&table, "bo", &blank, "body");
    assert_ne!(bo["sheet"]["body"], first["sheet"]["body"]);

    // Numbers nobody threw are refused, whoever sends them.
    let mut better = first["sheet"].clone();
    better["body"] = json!({"Arm": 18, "Eye": 18});
    assert!(says(&ask(&table, "ada", &better, "")).contains("keep what the dice give"));
    table.refuses(|| choose(&table, "ada", build(&better)));
    choose(&table, "ada", build(&first["sheet"]));
    assert_eq!(table.sheet("ada")["body"], first["sheet"]["body"]);
}

#[test]
fn a_party_shares_its_stores_and_its_roles() {
    let table = open(crew(), json!({}));
    let sheet = |seat: &str, role: &str, rope: i64| {
        let draft = json!({"name": "Isa", "role": role, "stores": {"Rope": rope}});
        ask(&table, seat, &draft, "body")["sheet"].clone()
    };
    // Each could have all of it, until somebody takes some.
    assert_eq!(says(&ask(&table, "bo", &sheet("bo", "Pilot", 5), "")), "[]");
    choose(&table, "ada", build(&sheet("ada", "Pilot", 3)));
    let late = ask(&table, "bo", &sheet("bo", "Pilot", 5), "");
    assert!(says(&late).contains("Isa already has Pilot."), "{late}");
    assert!(says(&late).contains("the others have left 2 of 5"));
    let before = table.sheet("ada");
    table.refuses(|| choose(&table, "bo", build(&sheet("bo", "Pilot", 1))));
    table.refuses(|| choose(&table, "bo", build(&sheet("bo", "Cook", 3))));
    // A ready character is held to the same.
    table.refuses(|| choose(&table, "bo", json!({"mode": "premade", "premade": "mara"})));
    table.reload();
    let mut mended = sheet("bo", "Cook", 2);
    mended["trusts"] = json!("bo");
    table.refuses(|| choose(&table, "bo", build(&mended)));
    mended["trusts"] = json!("ada");
    choose(&table, "bo", build(&mended));
    assert_eq!(table.sheet("bo")["trusts"], "ada");
    assert_eq!(table.sheet("ada"), before);
}

/// Houses at a feast: no dice, a gift from a common chest, and a side to take.
#[test]
fn guests_pick_a_house_and_share_a_chest() {
    let form = json!([
        {"id": "guest", "title": "The guest", "kind": "fields", "fields": [
            {"key": "house", "label": "House", "type": "choice", "from": "factions"}]},
        {"id": "gifts", "title": "Gifts", "kind": "picks", "key": "gifts", "sole": true,
         "min": {"lit": 1}, "max": {"lit": 2}, "options": [{"id": "Cup"}, {"id": "Ring"}]}
    ]);
    let houses = json!({"journeys": {"version": 1, "factions": [
        {"id": "crow", "label": "House Crow"}, {"id": "elk", "label": "House Elk"}]}});
    let table = open(form, houses);
    let guest = |house: &str, gift: &str| json!({"name": "Isa", "house": house, "gifts": [gift]});
    table.refuses(|| choose(&table, "ada", build(&guest("owl", "Cup"))));
    choose(&table, "ada", build(&guest("crow", "Cup")));
    table.refuses(|| choose(&table, "bo", build(&guest("crow", "Cup"))));
    choose(&table, "bo", build(&guest("crow", "Ring")));
    assert_eq!(table.sheet("bo")["house"], "crow");
    table.replays();
}

#[test]
fn a_form_that_cannot_be_shared_is_not_published() {
    for (section, why) in [
        (
            json!({"id": "a", "title": "A", "kind": "ratings", "key": "a", "once": true,
                "items": [{"name": "X"}]}),
            "no dice here to roll once",
        ),
        (
            json!({"id": "a", "title": "A", "kind": "list", "key": "a", "sole": true}),
            "kept to one character",
        ),
        (
            json!({"id": "a", "title": "A", "kind": "fields", "fields": [
                {"key": "x", "label": "X", "type": "choice", "from": "moon"}]}),
            "the other characters or the factions",
        ),
    ] {
        let plan = json!({"version": 1, "title": "T", "sections": [section]});
        let found = format!("{:?}", enedi_core::creation_plan::faults(&plan));
        assert!(found.contains(why), "{why}: {found}");
    }
}

#[test]
fn a_shipped_game_asks_who_walks_beside_you() {
    let shelf = Shelf::new();
    shelf.stock("lantern-struggle");
    let table = at_quay(&shelf, "lantern-struggle", json!({}), Dice::from([]));
    let hero = |beside: &str| json!({"name": "Isa", "traits": ["Steady"], "trusts": beside});
    table.refuses(|| choose(&table, "ada", build(&hero("ada"))));
    choose(&table, "ada", build(&hero("bo")));
    assert_eq!(table.sheet("ada")["trusts"], "bo");
    table.replays();
}
