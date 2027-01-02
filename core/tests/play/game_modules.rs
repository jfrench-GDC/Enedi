//! M19, row 8i. Parts of a game that a table plays with or leaves in the box: what
//! goes together is checked before anything is dealt.

use enedi_core::journeys::desk::{Desk, Person};
use serde_json::{json, Value};

use crate::projects::{action, book, published, refused_publication, Project};
use crate::table::*;

/// A game of cards. The box alone is not enough: it needs one scenario.
fn voyage(words: [&str; 3]) -> Value {
    let cards = |stem: &str, count: usize| -> Vec<String> {
        (0..count).map(|n| format!("{stem}-{n}")).collect()
    };
    let (deck, extra) = (cards("plain", 8), cards("extra", 4));
    let all: Vec<Value> = deck
        .iter()
        .chain(&extra)
        .map(|id| json!({"id": id, "label": id}))
        .collect();
    let [calm, storm, crew] = words;
    let storm_only = json!({"available": {"calc": "eq", "of": [
        {"ref": format!("module.{storm}")}, {"lit": 1}]}});
    let coin = json!([{"op": "adjust", "resource": "coin", "amount": {"lit": 1}}]);
    book(
        "voyage",
        json!([
            action("row", coin.clone(), json!({})),
            action("bail", coin, storm_only)
        ]),
        json!({
            "presents": {"studio_piles": {"deck": "Deck", "box": "Box", "hand": "Hand"}},
            "resources": [{"id": "coin", "label": "Coin", "initial": 0, "min": 0, "max": 9}],
            "cards": all,
            "zones": [
                {"id": "deck", "owner": "shared", "initial": deck},
                {"id": "box", "owner": "shared", "initial": extra},
                {"id": "hand", "owner": "personal", "initial": []},
            ],
            "setup": {
                "players": {"min": 2, "max": 3},
                "groups": [{"id": "scenario", "label": "Scenario", "least": 1, "most": 1}],
                "modules": [
                    {"id": calm, "label": capital(calm), "group": "scenario"},
                    {"id": storm, "label": capital(storm), "group": "scenario",
                        "needs": [crew]},
                    {"id": crew, "label": capital(crew), "pile": "box", "into": "deck"},
                ],
            },
            "journeys": {"version": 1, "cards": {"shuffled": ["deck"], "deals": [
                {"from": "deck", "to": "hand", "count": 3},
                {"from": "deck", "to": "hand", "count": 1, "module": storm},
            ]}},
        }),
    )
}

const SEA: [&str; 3] = ["calm", "storm", "crew"];

fn table(book: &Value, players: usize, modules: &[&str]) -> Project {
    let party: Vec<Value> = ["ada", "bo", "cy"][..players]
        .iter()
        .map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}))
        .collect();
    let scene = match modules {
        [] => Value::Null,
        held => json!({"modules": held}),
    };
    published(book, Dice::Seed(4), &json!(party), &scene)
}

fn held(table: &Project, zone: &str, seat: &str) -> u64 {
    by_id(&table.view(seat)["zones"], zone)["count"]
        .as_u64()
        .unwrap_or(99)
}

#[test]
fn a_table_without_a_needed_piece_never_starts() {
    for words in [SEA, ["winter", "summer", "guests"]] {
        let book = voyage(words);
        let [calm, storm, crew] = words;
        let name = capital;
        let why = denied(|| table(&book, 2, &[]));
        assert!(why.contains("Scenario: choose at least 1"), "{why}");
        let why = denied(|| table(&book, 2, &[storm]));
        let needs = format!("{} needs {} as well", name(storm), name(crew));
        assert!(why.contains(&needs), "{why}");
        let why = denied(|| table(&book, 2, &[calm, storm, crew]));
        assert!(why.contains("at most 1"), "{why}");
        assert!(denied(|| table(&book, 2, &["fog"])).contains("no module"));
        // Repaired with the piece it named.
        table(&book, 2, &[storm, crew]).proof();
    }
}

#[test]
fn cards_are_counted_for_the_players_and_the_modules_chosen() {
    // Three players take nine cards, and the deck alone has eight.
    let book = voyage(SEA);
    let why = denied(|| table(&book, 3, &["calm"]));
    assert!(why.contains("Deck has"), "{why}");
    let more = table(&book, 3, &["calm", "crew"]);
    assert_eq!(held(&more, "hand", "cy"), 3);
    assert_eq!(
        (held(&more, "deck", "cy"), held(&more, "box", "cy")),
        (3, 0)
    );
}

#[test]
fn what_a_module_gives_is_only_where_it_is_played() {
    let book = voyage(SEA);
    let storm = table(&book, 2, &["storm", "crew"]);
    let calm = table(&book, 2, &["calm"]);
    for _ in 0..2 {
        assert_eq!(held(&storm, "hand", "bo"), 4);
        assert_eq!(
            (held(&storm, "deck", "bo"), held(&storm, "box", "bo")),
            (4, 0)
        );
        assert_eq!(held(&calm, "hand", "bo"), 3);
        assert_eq!(
            (held(&calm, "deck", "bo"), held(&calm, "box", "bo")),
            (2, 4)
        );
        // Both open again as they were, each with its own modules.
        storm.reload();
        calm.reload();
    }
    storm.play("bail", "ada", json!({}));
    assert_eq!(storm.balance("coin", "ada"), 1);
    calm.refuse("bail", "ada", json!({}));
    calm.play("row", "ada", json!({}));
    storm.proof();
    calm.proof();
}

#[test]
fn a_game_no_choice_of_modules_can_play_is_not_published() {
    let mut book = voyage(SEA);
    book["procedures"]["setup"]["modules"][2]["most"] = json!(2);
    let said = text(refused_publication(&book));
    assert!(said.contains("no choice of modules"), "{said}");
    let mut book = voyage(SEA);
    book["procedures"]["journeys"]["cards"]["deals"][1]["module"] = json!("fog");
    let said = text(refused_publication(&book));
    assert!(said.contains("choose a module"), "{said}");
}

#[test]
fn a_rule_reads_the_modules_of_a_plain_book() {
    let pay = json!([{"op": "adjust", "resource": "coin", "amount": {"ref": "module.tide"}}]);
    let book = book(
        "plain",
        json!([action("pay", pay, json!({}))]),
        json!({
            "resources": [{"id": "coin", "label": "Coin", "initial": 0, "min": 0, "max": 9}],
            "setup": {"modules": [{"id": "tide", "label": "Tide"}]},
        }),
    );
    for (modules, coin) in [(&["tide"][..], 1), (&[][..], 0)] {
        let table = table(&book, 2, modules);
        table.play("pay", "ada", json!({}));
        assert_eq!(table.balance("coin", "ada"), coin);
        table.proof();
    }
}

fn sit(book: &Value, modules: &[&str]) -> Desk {
    let people = ["ada", "bo"]
        .into_iter()
        .map(|id| Person {
            id: id.into(),
            name: capital(id),
            kind: "pc".into(),
            ..Person::default()
        })
        .collect();
    let held: Vec<String> = modules.iter().map(|id| (*id).to_string()).collect();
    Desk::new(&book["procedures"], people, "4")
        .unwrap()
        .set_up("", &held)
        .unwrap()
}

fn pile(desk: &Desk, zone: &str) -> u64 {
    by_id(&desk.panel("ada").unwrap()["zones"], zone)["count"]
        .as_u64()
        .unwrap()
}

#[test]
fn try_it_opens_and_offers_the_modules_a_table_would() {
    let book = voyage(SEA);
    let storm = sit(&book, &["storm", "crew"]);
    let live = table(&book, 2, &["storm", "crew"]);
    assert_eq!(pile(&storm, "hand"), held(&live, "hand", "ada"));
    assert_eq!(pile(&storm, "deck"), held(&live, "deck", "ada"));
    assert_eq!(pile(&storm, "box"), held(&live, "box", "ada"));
    let dealt = storm.dealt().unwrap();
    let deck = dealt["zones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|zone| zone["id"] == "deck")
        .unwrap();
    assert_eq!(
        deck["initial"].as_array().unwrap().len() as u64,
        pile(&storm, "deck")
    );
    let offered = |desk: &Desk, id: &str| {
        desk.panel("ada").unwrap()["actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == id && row["blocked"].as_str().unwrap_or("").is_empty())
    };
    assert!(offered(&storm, "bail"));
    let calm = sit(&book, &["calm"]);
    assert!(!offered(&calm, "bail"));
    assert_eq!(
        pile(&calm, "hand"),
        held(&table(&book, 2, &["calm"]), "hand", "ada")
    );
    assert_eq!(pile(&calm, "box"), 4);
}

#[test]
fn a_variant_deal_that_runs_out_is_not_published_when_the_book_has_modules() {
    let mut book = voyage(SEA);
    book["procedures"]["setup"]["variants"] = json!([{"id": "lean", "label": "Lean"}]);
    book["procedures"]["journeys"]["cards"]["deals"]
        .as_array_mut()
        .unwrap()
        .push(json!({"from": "deck", "to": "box", "count": 20, "variant": "lean"}));
    let said = text(refused_publication(&book));
    assert!(said.contains("Deck has"), "{said}");
}

fn cards(table: &Project) -> Vec<String> {
    let mut ids = Vec::new();
    for seat in ["ada", "bo"] {
        for zone in ["deck", "box", "hand"] {
            let pile = table.view(seat)["zones"].clone();
            if seat == "bo" && zone != "hand" {
                continue;
            }
            ids.extend(
                by_id(&pile, zone)["cards"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|card| text(card["id"].clone())),
            );
        }
    }
    ids
}

fn scored(keeps: Value) -> Value {
    let mut book = voyage(SEA);
    book["procedures"]["scoring"] = json!({
        "lines": [{"id": "coin", "label": "Coin", "count": {"ref": "resource.coin"}}],
        "endings": [{"id": "rich", "label": "A coin is in",
            "needs": [{"count": {"ref": "resource.coin"}, "is": "at_least", "than": 1}]}],
        "series": [{"goal": 2, "by": "wins", "keeps": keeps}],
    });
    book
}

#[test]
fn the_next_hand_keeps_module_cards_with_the_piles_the_series_keeps() {
    let kept_deck = table(
        &scored(json!({"piles": [{"pile": "deck"}]})),
        2,
        &["storm", "crew"],
    );
    let left = held(&kept_deck, "deck", "ada");
    kept_deck.play("row", "ada", json!({}));
    assert_eq!(held(&kept_deck, "box", "ada"), 0);
    let now = cards(&kept_deck);
    assert_eq!(now.len() as u64, left);
    let mut unique = now.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), now.len());
    kept_deck.proof();

    let kept_box = table(
        &scored(json!({"piles": [{"pile": "box"}]})),
        2,
        &["storm", "crew"],
    );
    kept_box.play("row", "ada", json!({}));
    // The box was emptied into the deck, and keeping it empty must not drop those cards.
    assert_eq!(held(&kept_box, "box", "ada"), 0);
    assert_eq!(held(&kept_box, "hand", "ada"), 4);
    assert_eq!(held(&kept_box, "hand", "bo"), 4);
    let now = cards(&kept_box);
    assert_eq!(now.len(), 12);
    let mut unique = now.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 12);
    kept_box.proof();
}
