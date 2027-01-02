//! What a player is asked for and what comes of it: their own words, a card
//! from a pile, a face of their own dice.
use enedi_core::journeys::desk::{Desk, Person};
use enedi_core::procedure_diagnose::diagnose;
use serde_json::{json, Value};

fn book(steps: Value, more: Value) -> Value {
    let mut doc = json!({
        "version": 1, "binding_version": 2, "revision": "asked-1",
        "resources": [
            {"id": "sun", "label": "Suns", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
            {"id": "moon", "label": "Moons", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
            {"id": "luck", "label": "Luck", "min": 0, "max": 9, "initial": 5, "owner": "personal"}],
        "cards": [{"id": "map", "label": "A torn map"}, {"id": "key", "label": "A brass key"}],
        "zones": [{"id": "desk", "visibility": "public", "initial": ["map", "key"]},
                  {"id": "wall", "visibility": "public", "initial": []}],
        "procedures": [{"id": "go", "label": "Go", "actor": "self", "inputs": [], "outputs": [],
                        "player_action": true, "steps": steps}],
        "journeys": {"version": 1, "cards": {"face_down": []}}
    });
    for (key, value) in more.as_object().into_iter().flatten() {
        doc[key] = value.clone();
    }
    doc
}

fn faults(doc: &Value) -> Vec<String> {
    diagnose(doc)
        .iter()
        .map(|row| format!("{}: {}", row.path, row.message))
        .collect()
}

fn sit(doc: &Value) -> Desk {
    assert_eq!(faults(doc), Vec::<String>::new());
    let ada = Person {
        id: "ada".into(),
        name: "Ada".into(),
        kind: "pc".into(),
        ..Person::default()
    };
    Desk::new(doc, vec![ada], "seed").unwrap()
}

fn offers(desk: &Desk) -> Vec<Value> {
    desk.panel("ada").unwrap()["actions"]
        .as_array()
        .unwrap()
        .clone()
}

/// Press whatever is offered under this label.
fn press(desk: &mut Desk, label: &str) {
    let row = offers(desk).into_iter().find(|row| row["label"] == label);
    let id = row.unwrap_or_else(|| panic!("no offer {label}: {:?}", offers(desk)))["id"].clone();
    desk.press("ada", id.as_str().unwrap(), None).unwrap();
}

fn pile(desk: &Desk, id: &str) -> Vec<String> {
    let panel = desk.panel("ada").unwrap();
    let zone = panel["zones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id)
        .unwrap()
        .clone();
    let cards = zone["cards"].as_array().unwrap().iter();
    cards
        .map(|card| card["label"].as_str().unwrap_or("?").to_string())
        .collect()
}

fn number(desk: &Desk, id: &str) -> i64 {
    let panel = desk.panel("ada").unwrap();
    let rows = panel["resources"].as_array().unwrap().clone();
    rows.iter().find(|row| row["id"] == id).unwrap()["current"]
        .as_i64()
        .unwrap()
}

#[test]
fn a_player_writes_a_card_and_backs_it_with_one_from_a_pile() {
    let doc = book(
        json!([
            {"op": "choice", "as": "words", "type": "text", "write": 20, "prompt": "What do you say?"},
            {"op": "choice", "as": "proof", "type": "card", "prompt": "What shows it?",
             "options": [{"id": "any", "each": "zone.desk"}]},
            {"op": "place", "new": true, "as": "claim", "zone": "wall", "label": {"ref": "words"},
             "cites": [{"ref": "proof"}]},
            {"op": "move", "card": {"ref": "proof"}, "to": "wall"}
        ]),
        json!({}),
    );
    let mut desk = sit(&doc);
    press(&mut desk, "Go");
    let asked = offers(&desk);
    let row = asked
        .iter()
        .find(|row| row["write"] == 20)
        .expect("a box to write in");
    assert_eq!(row["label"], "What do you say?");
    let id = row["id"].as_str().unwrap().to_string();
    let long = "x".repeat(21);
    for (words, why) in [
        ("  ", "Write something first"),
        (long.as_str(), "Write at most 20 characters"),
    ] {
        assert_eq!(desk.answer("ada", &id, None, words).unwrap_err(), why);
    }
    desk.answer("ada", &id, None, "The bearing holds").unwrap();
    press(&mut desk, "A torn map");
    assert_eq!(pile(&desk, "desk"), ["A brass key"]);
    assert_eq!(pile(&desk, "wall"), ["The bearing holds", "A torn map"]);
    // A second claim is another card, not the same one again.
    press(&mut desk, "Go");
    desk.answer("ada", &id, None, "It turns").unwrap();
    press(&mut desk, "A brass key");
    assert_eq!(pile(&desk, "wall").len(), 4);
    assert!(pile(&desk, "desk").is_empty());
}

#[test]
fn nothing_is_asked_when_a_pile_is_empty() {
    let doc = book(
        json!([
            {"op": "choice", "as": "proof", "type": "card", "options": [{"id": "any", "each": "zone.wall"}]}
        ]),
        json!({}),
    );
    let mut desk = sit(&doc);
    let before = desk.clone();
    assert_eq!(
        desk.press("ada", "go", None).unwrap_err(),
        "No answer is open here"
    );
    assert_eq!(desk, before);
}

fn dice_book(steps: Value) -> Value {
    book(
        steps,
        json!({"dice": [{"id": "own", "cap": 1, "sheet": "dice"}]}),
    )
}

#[test]
fn own_dice_are_counted_by_what_they_show_and_faces_change_for_good() {
    let doc = dice_book(json!([
        {"op": "pool", "gives": {"Sun": "sun", "Moon": "moon"}},
        {"op": "choice", "as": "spot", "type": "face", "prompt": "Which face?",
         "options": [{"id": "sun", "each": "dice", "shows": ["Sun"]}]},
        {"op": "face", "picked": {"ref": "spot"}, "clear": true},
        {"op": "choice", "as": "room", "type": "face", "prompt": "Where?", "options": [{"id": "any", "each": "dice"}]},
        {"op": "face", "picked": {"ref": "room"}, "attribute": "Moon"},
        {"op": "face", "new": true, "label": "Ember", "sides": 4}
    ]));
    let mut desk = sit(&doc);
    let told = desk.press("ada", "go", None).unwrap();
    let rolled: Vec<i64> = told
        .rolls
        .iter()
        .flat_map(|row| row.as_array().unwrap().clone())
        .map(|face| face.as_i64().unwrap())
        .collect();
    assert_eq!(rolled.len(), 4);
    let suns = offers(&desk);
    let open: Vec<&str> = suns
        .iter()
        .filter_map(|row| row["label"].as_str())
        .filter(|label| label.contains("Sun"))
        .collect();
    assert_eq!(open.len(), 4, "only faces that show a sun: {open:?}");
    press(&mut desk, "Die 2, face 2: Sun");
    let blank: Vec<Value> = offers(&desk)
        .into_iter()
        .filter(|row| row["label"].as_str().unwrap().ends_with("blank"))
        .collect();
    assert_eq!(blank.len(), 9, "two on each die, and the one just blanked");
    press(&mut desk, "Die 2, face 2: blank");
    let shown = |face: i64| rolled.iter().filter(|rolled| **rolled == face).count() as i64;
    assert_eq!(
        (number(&desk, "moon"), number(&desk, "sun")),
        (shown(1), shown(2))
    );
    // The new die joins the next roll, and the raised face is now a moon.
    let told = desk.press("ada", "go", None).unwrap();
    assert_eq!(told.rolls[0].as_array().unwrap().len(), 5);
    let suns = offers(&desk)
        .iter()
        .filter(|row| row["label"].as_str().unwrap().ends_with("Sun"))
        .count();
    assert_eq!(suns, 3);
}

#[test]
fn an_author_is_told_what_each_new_field_needs() {
    let wrong = |step: Value| faults(&dice_book(json!([step])));
    for (step, at) in [
        (
            json!({"op": "choice", "as": "a", "type": "number", "write": 5}),
            "write",
        ),
        (
            json!({"op": "choice", "as": "a", "type": "text", "write": 5000}),
            "write",
        ),
        (
            json!({"op": "choice", "as": "a", "type": "number", "options": [{"id": "x", "each": "zone.desk"}]}),
            "each",
        ),
        (
            json!({"op": "choice", "as": "a", "type": "card", "options": [{"id": "x", "each": "zone.attic"}]}),
            "each",
        ),
        (
            json!({"op": "choice", "as": "a", "type": "card", "options": [{"id": "x", "each": "dice"}]}),
            "type",
        ),
        (
            json!({"op": "place", "new": true, "card": "map", "zone": "desk"}),
            "card",
        ),
        (
            json!({"op": "pool", "gives": {"Sun": "stars"}}),
            "gives.Sun",
        ),
        (
            json!({"op": "face", "picked": {"ref": "resource.sun"}, "clear": true}),
            "picked",
        ),
    ] {
        let found = wrong(step.clone());
        assert!(
            found
                .iter()
                .any(|row| row.split(": ").next().unwrap().ends_with(at)),
            "{step}: {found:?}"
        );
    }
}

#[test]
fn an_offer_reads_the_same_arithmetic_as_the_rule() {
    let twice = json!({"calc": "gte", "of": [{"calc": "mul", "of": [{"ref": "resource.luck"}, {"lit": 2}]}, {"lit": 10}]});
    let halved = json!({"calc": "gte", "of": [{"calc": "half", "round": "ceil", "of": [{"ref": "resource.luck"}]}, {"lit": 4}]});
    for (when, open) in [(twice, true), (halved, false)] {
        let mut doc = book(
            json!([{"op": "adjust", "resource": "luck", "amount": {"lit": 1}}]),
            json!({}),
        );
        doc["procedures"][0]["available"] = when;
        let mut desk = sit(&doc);
        let blocked =
            offers(&desk).iter().find(|row| row["id"] == "go").unwrap()["blocked"].clone();
        assert_eq!(blocked == "" || blocked.is_null(), open, "{blocked}");
        assert_eq!(desk.press("ada", "go", None).is_ok(), open);
    }
}

#[test]
fn an_adventure_deals_its_own_cards_into_the_books_piles() {
    let doc = book(json!([{"op": "commit"}]), json!({}));
    let play = |piles: Value| json!({"play": {"piles": piles}});
    let own = enedi_core::journeys::bring(
        &doc,
        &play(json!({"wall": [{"id": "note", "label": "A wet note"}, "map"]})),
    )
    .unwrap();
    assert_eq!(pile(&sit(&own), "wall"), ["A wet note", "A torn map"]);
    assert!(
        enedi_core::journeys::bring(&doc, &play(json!({"attic": ["map"]})))
            .unwrap_err()
            .contains("attic")
    );
    assert!(!enedi_core::journeys::misshapen(&play(json!({"wall": "map"}))).is_empty());
}

#[test]
fn what_a_rule_opens_is_told_at_once_and_only_once() {
    let doc = book(
        json!([
            {"op": "choice", "as": "plan", "type": "text", "prompt": "Plan", "ask": {"who": "everyone"},
             "options": [{"id": "up", "label": "Up"}, {"id": "down", "label": "Down"}],
             "sealed": {}},
            {"op": "choice", "as": "next", "type": "text", "prompt": "What now",
             "options": [{"id": "stay", "label": "Stay"}, {"id": "leave", "label": "Leave"}]}]),
        json!({}),
    );
    assert_eq!(faults(&doc), Vec::<String>::new());
    let people = ["Ada", "Bo"].map(|name| Person {
        id: name.to_lowercase(),
        name: name.into(),
        kind: "pc".into(),
        ..Person::default()
    });
    let mut desk = Desk::new(&doc, people.into(), "seed").unwrap();
    let mut press = |who: &str, label: &str| {
        let panel = desk.panel(who).unwrap();
        let rows = panel["actions"].as_array().unwrap().clone();
        let row = rows.iter().find(|row| row["label"] == label);
        let id = row.unwrap_or_else(|| panic!("no offer {label}: {rows:?}"))["id"].clone();
        desk.press(who, id.as_str().unwrap(), None).unwrap().says
    };
    let quiet = Vec::<String>::new();
    assert_eq!(press("ada", "Go"), quiet);
    assert_eq!(press("bo", "Up"), quiet);
    assert_eq!(press("ada", "Down"), ["Ada: Down. Bo: Up."]);
    assert_eq!(press("ada", "Stay"), quiet);
}

#[test]
fn a_hand_that_starts_empty_can_be_dealt_to_at_once() {
    let steps = json!([{"op": "draw", "from": "desk", "to": "hand", "count": 1}]);
    let mut doc = book(
        steps,
        json!({"zones": [
            {"id": "desk", "visibility": "public", "initial": ["map", "key"]},
            {"id": "hand", "visibility": "owner", "owner": "personal", "initial": []}]}),
    );
    doc.as_object_mut().unwrap().remove("journeys");
    let mut desk = sit(&doc);
    assert_eq!(offers(&desk)[0]["blocked"], "", "{:?}", offers(&desk));
    press(&mut desk, "Go");
    let panel = desk.panel("ada").unwrap();
    let left = panel["zones"].as_array().unwrap().iter();
    let left: Vec<&Value> = left.map(|row| &row["count"]).collect();
    assert_eq!(left, [1, 1], "{panel}");
}

#[test]
fn a_hand_used_for_playing_groups_is_shown_to_its_player() {
    let steps = json!([
        {"op": "select", "as": "cards", "prompt": "Which?", "from": "zone.hand"},
        {"op": "climb", "of": "round", "cards": {"picked": "cards"}}]);
    let mut doc = book(
        steps,
        json!({
            "cards": [{"id": "map", "label": "A torn map", "icons": {"rank": 1}}],
            "zones": [
                {"id": "desk", "visibility": "public", "owner": "shared", "initial": []},
                {"id": "won", "visibility": "public", "owner": "personal", "initial": []},
                {"id": "hand", "visibility": "owner", "owner": "personal", "initial": ["map"]}],
            "groups": [{"id": "one", "like": "same", "rank": "rank", "most": 1}],
            "climbs": [{"id": "round", "hand": "hand", "table": "desk", "taken": "won",
                "groups": ["one"]}]}),
    );
    doc.as_object_mut().unwrap().remove("journeys");
    assert_eq!(pile(&sit(&doc), "hand"), ["A torn map"]);
}
