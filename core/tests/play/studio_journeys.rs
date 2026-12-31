//! Live play of the two books that Studio's Play tab authors by clicks alone.
//!
//! studio/src/tests/play_rules.rs writes each book with the page's own controls and
//! sends the saved result here on standard input:
//!
//!     python -m tests.test_m2_studio_journeys harbour < book.json
//!
//! Nothing in this file writes a rule. It publishes the book, seats Ada and Bo,
//! plays them, changes one authored value at a time and replays. Ids are found through the names the author typed.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

/// The same book with one authored value changed, published on its own.
fn changed(shelf: &Shelf, kept: &Value, name: &str, edit: fn(&mut Value)) -> String {
    let mut other = merged(kept, json!({"id": name, "name": name}));
    other.drop_key("revision");
    edit(&mut other);
    shelf.save(other);
    name.into()
}

/// Try it opens on what the live seats see.
fn tried(table: &Table, start: &str) {
    let scene = &table.scene;
    let mut rows = joined(
        list(scene["party"].rows().iter().map(|row| json!(["pc", row]))),
        list(scene["npcs"].rows().iter().map(|row| json!(["npc", row]))),
    );
    rows.extend(list(
        scene["encounters"]
            .or(json!([]))
            .rows()
            .iter()
            .flat_map(|fight| {
                fight["enemies"]
                    .rows()
                    .iter()
                    .map(|row| json!(["enemy", row]))
            }),
    ));
    let people = list(rows.rows().iter().map(|row| {
        json!({
            "id": row[1]["id"],
            "name": row[1]["name"],
            "kind": row[0],
            "location": start,
            "template": text(row[1]["template_id"].or(""))
        })
    }));
    let shown = call(
        "try",
        json!([table.document(), {"people": people, "seed": "7"}]),
    );
    for actor in ["ada", "bo"] {
        for key in ["zones", "actions", "resources", "tracks", "journey"] {
            assert_eq!(
                shown[actor][key],
                table.panel(actor)[key],
                "{}",
                json!([actor, key])
            );
        }
    }
}

fn named(kept: &Value, kind: &str, label: &str) -> Value {
    kept["procedures"][kind]
        .rows()
        .iter()
        .find(|row| row["label"] == label)
        .map(|row| row["id"].clone())
        .unwrap()
}

// -- a harbour -----------------------------------------------------------
#[test]
#[ignore = "Studio sends the book"]
fn harbour() {
    let shelf = &Shelf::new();
    let kept = sent_book(shelf, "harbour");
    let name = &kept["id"];
    let found = list(
        ["Coin", "Grit", "Store", "Lamp oil"]
            .into_iter()
            .map(|word| named(&kept, "resources", word)),
    );
    let tide = named(&kept, "tracks", "Tide");
    let fact = named(&kept, "facts", "The word at the gate");
    let scene = json!({
        "starting_location": "the-quay",
        "locations": [
            {"id": "the-quay", "name": "The quay", "exits": ["the-tower"]},
            {"id": "the-tower", "name": "The tower", "exits": ["the-quay"]}
        ],
        "npcs": [{"id": "keeper", "name": "Keeper", "location": "the-quay"}],
        "facts": [{"id": fact, "text": "The word is ash."}],
        "encounters": [
            {
                "id": "ambush",
                "name": "Ambush",
                "location": "the-quay",
                "enemies": [
                    {"id": "eel", "name": "Harbour eel", "template_id": "harbour-eel", "hp": 4}
                ]
            }
        ]
    });

    let play = |ruleset: &str| at_quay(shelf, ruleset, scene.clone(), Dice::Faces(vec![1]));

    let table = play(name.s());
    tried(&table, "the-quay");
    let (climb, ask, level) = (
        "travel-the-quay-the-tower",
        "talk-ask-about-the-lamp",
        "reward-second-circle",
    );
    table.refuses(|| table.play("ada", climb, &[]));
    table.refuses(|| table.play("ada", level, &[]));

    // Kit, and a fight with a tagged weapon, a paid defence and a foe deck.
    assert!(table.offer("ada", "attack-gaff").is_null());
    assert!(
        table.offer("bo", "equip-boat-hook").is_null(),
        "only Ada carries one"
    );
    table.play("ada", "equip-boat-hook", &[]);
    table.play_at("ada", "attack-gaff", "eel", &[]);
    table.reload();
    table.play("bo", "foe-turn", &[]);
    let waiting = table.panel("bo");
    table.reload();
    assert_eq!(table.panel("bo"), waiting);
    let duck = waiting["actions"]
        .rows()
        .iter()
        .find(|row| row["label"].s().starts_with("Duck"))
        .map(|row| row["id"].clone())
        .unwrap();
    table.play("bo", duck.s(), &[]);
    assert_eq!(
        json!([
            table.value("bo", found[1].s()),
            table.value("bo", found[0].s()),
            table.value("ada", found[0].s())
        ]),
        json!([6, 2, 3])
    );
    table.end_turn();
    table.play_at("ada", "attack-gaff", "eel", &[]);
    assert_eq!(
        json!([
            table.value("ada", found[2].s()),
            list(
                table.panel("ada")["journey"]["foes"]
                    .rows()
                    .iter()
                    .map(|foe| &foe["down"])
            )
        ]),
        json!([6, [true]])
    );

    // Talk opens the way. The place answers with water, and keeps its own oil.
    table.play("ada", ask, &[]);
    assert_eq!(
        json!([
            table.value("ada", found[3].s()),
            table.value("bo", found[3].s())
        ]),
        json!([1, 1])
    );
    let told = table.play_with("ada", climb, &[], json!({"command_id": "climb"}));
    assert!(told.to_string().contains("Water on the steps."));
    assert_eq!(
        json!([
            table.value("ada", found[0].s()),
            table.track("ada", tide.s())
        ]),
        json!([1, 2])
    );
    assert_eq!(
        json!([
            table.value("ada", found[3].s()),
            table.value("bo", found[3].s())
        ]),
        json!([4, 1])
    );
    table.play_with("ada", climb, &[], json!({"command_id": "climb"}));
    assert_eq!(
        json!([
            table.value("ada", found[0].s()),
            table.track("ada", tide.s())
        ]),
        json!([1, 2]),
        "a retry pays nothing twice"
    );

    // The tide opened a level. Each player takes their own.
    table.play("ada", level, &["Body"]);
    table.play("bo", level, &["Purse"]);
    assert_eq!(
        json!([
            table.value("ada", found[1].s()),
            table.value("bo", found[0].s())
        ]),
        json!([9, 5])
    );
    table.refuses(|| table.play("ada", level, &[]));
    table.end_turn();
    assert_eq!(
        json!([
            table.value("ada", found[1].s()),
            table.value("bo", found[1].s())
        ]),
        json!([8, 5]),
        "one turn of Soaked for everyone"
    );
    table.end_turn();
    assert_eq!(table.value("ada", found[1].s()), 8);
    let shown = object(
        ["ada", "bo"]
            .into_iter()
            .map(|actor| (actor.to_string(), table.panel(actor))),
    );
    table.reload();
    assert_eq!(
        object(
            ["ada", "bo"]
                .into_iter()
                .map(|actor| (actor.to_string(), table.panel(actor)))
        ),
        shown
    );
    table.replays();

    // One authored number moves its own consequence and nothing else.
    let dearer = |other: &mut Value| {
        other["world"]["places"]["the-quay"]["connections"][0]["cost"][0]["amount"] = json!(1);
    };
    let cheap = play(&changed(shelf, &kept, "cheaper", dearer));
    cheap.play("ada", ask, &[]);
    cheap.play("ada", climb, &[]);
    assert_eq!(
        json!([
            cheap.value("ada", found[0].s()),
            cheap.track("ada", tide.s()),
            cheap.value("ada", found[3].s())
        ]),
        json!([2, 2, 4])
    );

    let harder = |other: &mut Value| {
        other["procedures"]["journeys"]["topics"][0]["check"]["against"] = json!(8);
    };
    let hard = play(&changed(shelf, &kept, "harder", harder));
    hard.play("ada", ask, &[]);
    hard.refuses(|| hard.play("ada", climb, &[]));
    assert_eq!(hard.value("ada", found[0].s()), 3);
}

// -- a deckbuilder -------------------------------------------------------
#[test]
#[ignore = "Studio sends the book"]
fn stalls() {
    let shelf = &Shelf::new();
    let kept = sent_book(shelf, "stalls");
    let name = &kept["id"];
    let found = list(
        ["Coin", "Store"]
            .into_iter()
            .map(|word| named(&kept, "resources", word)),
    );
    let opened = at_quay(shelf, name.s(), json!({}), Dice::Own);
    tried(&opened, "");

    let pile =
        |table: &Table, actor: &str, zone: &str| by_id(&table.panel(actor)["zones"], zone).clone();

    let cards = |table: &Table, actor: &str, zone: &str| {
        list(
            pile(table, actor, zone)["cards"]
                .or(json!([]))
                .rows()
                .iter()
                .map(|row| &row["label"]),
        )
    };

    let hidden = |table: &Table, more: &[&Value]| {
        for shown in joined(
            json!([table.panel("ada"), table.ask("ada", "/api/state")]),
            more,
        )
        .rows()
        {
            let text = shown.to_string();
            assert!(!text.contains("nspoken"));
        }
    };

    let table = opened.clone();
    assert_eq!(
        json!([cards(&table, "ada", "hand"), cards(&table, "bo", "hand")]),
        json!([vec!["Spark"; 2], vec!["Unspoken"; 2]])
    );
    hidden(&table, &[]);
    table.play("ada", "draw-draw", &[]);
    assert_eq!(
        table.refuses(|| table.play("ada", "draw-draw", &[])),
        "Hand is full"
    );
    table.play("ada", "play-light-a-spark", &[]);
    assert_eq!(
        json!([
            table.value("ada", found[0].s()),
            table.value("bo", found[0].s())
        ]),
        json!([4, 3])
    );
    table.play("ada", "buy-buy", &["Wave for 2 Coin"]);
    assert_eq!(
        json!([
            table.value("ada", found[0].s()),
            table.value("ada", found[1].s())
        ]),
        json!([2, 6]),
        "the wave set off its rule"
    );
    assert_eq!(
        json!([
            cards(&table, "bo", "stall"),
            pile(&table, "bo", "supply")["count"]
        ]),
        json!([["Wave"], 2])
    );

    // A commitment against a hand nobody else may see, retried and reloaded.
    let first = table.play_with(
        "ada",
        "commit-face-them",
        &["Spark, 2 sun"],
        json!({"target": "bo", "command_id": "face"}),
    );
    let again = table.play_with(
        "ada",
        "commit-face-them",
        &[],
        json!({"target": "bo", "command_id": "face"}),
    );
    assert_eq!(
        json!([first["outcome"]["id"], table.value("bo", found[1].s())]),
        json!(["failure", 6]),
        "two suns against Bo's two and one more"
    );
    hidden(&table, &[&first, &again]);
    table.reload();
    hidden(&table, &[]);
    let after = table.play_with(
        "ada",
        "commit-face-them",
        &[],
        json!({"target": "bo", "command_id": "face"}),
    );
    assert_eq!(table.value("bo", found[1].s()), 6);
    hidden(&table, &[&after]);

    // The deck comes back from the spent pile, and a hand changes owner.
    table.play("ada", "draw-draw", &[]);
    table.play("ada", "draw-draw", &[]);
    assert_eq!(pile(&table, "ada", "hand")["count"], 3);
    assert_eq!(
        pile(&table, "ada", "spent")["count"],
        0,
        "it went back into the deck"
    );
    table.refuses(|| table.play_at("ada", "pass-hand-over", "ada", &[]));
    table.replays();

    // The icon, the commitment and the price each move only their own result.
    let edit = |key: &str, change: fn(&mut Value)| {
        let other = at_quay(
            shelf,
            &changed(shelf, &kept, key, change),
            json!({}),
            Dice::Own,
        );
        assert_eq!(
            cards(&other, "ada", "hand"),
            json!(vec!["Spark"; 2]),
            "the deal is the same"
        );
        other
    };

    let bright = |other: &mut Value| {
        by_id_mut(&mut other["procedures"]["cards"], "spark")["icons"] = json!({"sun": 4});
    };
    let icon = edit("bright", bright);
    let mut won = icon.play_at("ada", "commit-face-them", "bo", &["Spark, 4 sun"]);
    assert_eq!(
        json!([
            won["outcome"]["id"],
            icon.value("ada", found[1].s()),
            icon.value("ada", found[0].s())
        ]),
        json!(["success", 6, 3])
    );

    let deeper = |other: &mut Value| {
        other["procedures"]["journeys"]["cards"]["commits"][0]["most"] = json!(2);
    };
    let easy = edit("deeper", deeper);
    won = easy.play_at(
        "ada",
        "commit-face-them",
        "bo",
        &["Spark, 2 sun", "Spark, 2 sun"],
    );
    assert_eq!(
        json!([
            won["outcome"]["id"],
            easy.value("ada", found[1].s()),
            easy.value("ada", found[0].s())
        ]),
        json!(["success", 6, 3])
    );

    let price = |other: &mut Value| {
        other["procedures"]["journeys"]["cards"]["markets"][0]["prices"]["wave"] = json!(3);
    };
    let dear = edit("dear", price);
    dear.play("ada", "buy-buy", &["Wave for 3 Coin"]);
    assert_eq!(
        json!([
            dear.value("ada", found[0].s()),
            dear.value("ada", found[1].s()),
            dear.value("bo", found[0].s())
        ]),
        json!([0, 6, 3])
    );
    dear.refuses(|| dear.play("ada", "buy-buy", &[]));
}
