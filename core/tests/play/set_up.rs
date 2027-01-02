//! M11 part B. How a game is set up: who can play, which variant, who starts, and
//! a table it cannot serve refused before anything is dealt.

use serde_json::{json, Value};

use crate::projects::{action, book, published, refused_publication, Project};
use crate::table::*;

const NAMES: [&str; 5] = ["ada", "bo", "cy", "dee", "eli"];

fn supper(cards: usize) -> Value {
    let deck: Vec<String> = (0..cards).map(|n| format!("dish-{n}")).collect();
    let dishes: Vec<Value> = deck
        .iter()
        .map(|id| json!({"id": id, "label": id}))
        .collect();
    book(
        "supper",
        json!([action(
            "eat",
            json!([{"op": "draw", "from": "larder", "to": "plate", "count": 1}]),
            json!({})
        )]),
        json!({
            "presents": {"studio_piles": {"larder": "Larder", "plate": "Plate"}},
            "cards": dishes,
            "zones": [
                {"id": "larder", "owner": "shared", "initial": deck},
                {"id": "plate", "owner": "personal", "initial": []},
                {"id": "bin", "owner": "shared", "initial": []},
            ],
            "turns": {"phases": [{"id": "eat", "label": "Eat", "who": "each"}]},
            "setup": {
                "players": {"min": 2, "max": 4}, "first": "random",
                "variants": [{"id": "lean", "label": "Lean year"}],
            },
            "journeys": {"version": 1, "cards": {"shuffled": ["larder"], "deals": [
                {"from": "larder", "to": "plate", "count": 4, "most": 2},
                {"from": "larder", "to": "plate", "count": 3, "least": 3},
                {"from": "larder", "to": "bin", "count": 2, "variant": "lean"},
            ]}},
        }),
    )
}

fn table(players: usize, seed: u32, scene: Value) -> Project {
    let party: Vec<Value> = NAMES[..players]
        .iter()
        .map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}))
        .collect();
    published(&supper(16), Dice::Seed(seed), &json!(party), &scene)
}

fn held(table: &Project, zone: &str, seat: &str) -> usize {
    let pile = by_id(&table.view(seat)["zones"], zone)["count"].as_u64();
    pile.unwrap_or(99) as usize
}

#[test]
fn the_deal_follows_the_number_of_players_and_the_variant() {
    for (players, hand, left) in [(2, 4, 8), (3, 3, 7), (4, 3, 4)] {
        let table = table(players, 3, Value::Null);
        for seat in &NAMES[..players] {
            assert_eq!(held(&table, "plate", seat), hand, "{players} players");
        }
        assert_eq!(held(&table, "larder", "ada"), left);
        assert_eq!(held(&table, "bin", "ada"), 0);
    }
    let lean = table(2, 3, json!({"variant": "lean"}));
    assert_eq!(held(&lean, "larder", "ada"), 6);
    assert_eq!(held(&lean, "bin", "ada"), 2);
    // A restart before and after the first action deals nothing twice.
    lean.reload();
    assert_eq!(held(&lean, "plate", "bo"), 4);
    let first = lean.view("ada")["turn"]["acting"][0]["id"].clone();
    lean.play("eat", first.s(), json!({}));
    lean.reload();
    assert_eq!(held(&lean, "larder", "ada"), 5);
    assert_eq!(held(&lean, "plate", first.s()), 5);
    lean.proof();
}

#[test]
fn chance_chooses_who_starts_and_keeps_to_it() {
    let mut firsts = Vec::new();
    for seed in 1..=8 {
        let table = table(3, seed, Value::Null);
        let first = table.view("ada")["turn"]["acting"][0]["id"].clone();
        table.reload();
        assert_eq!(table.view("bo")["turn"]["acting"][0]["id"], first);
        firsts.push(text(first));
    }
    firsts.sort();
    firsts.dedup();
    assert!(firsts.len() > 1, "{firsts:?}");
}

#[test]
fn a_table_the_rules_cannot_serve_never_starts() {
    let why = denied(|| table(1, 1, Value::Null));
    assert!(why.contains("2 to 4 players"), "{why}");
    let why = denied(|| table(5, 1, Value::Null));
    assert!(why.contains("this table has 5"), "{why}");
    let why = denied(|| table(2, 1, json!({"variant": "feast"})));
    assert!(why.contains("no such variant"), "{why}");
}

#[test]
fn a_game_with_too_few_cards_is_not_published() {
    let said = text(refused_publication(&supper(11)));
    assert!(said.contains("Larder has"), "{said}");
    assert!(said.contains("with 4 players"), "{said}");
}
