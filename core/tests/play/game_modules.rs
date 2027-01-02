//! M19, row 8i. Parts of a game that a table plays with or leaves in the box: what
//! goes together is checked before anything is dealt.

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

#[test]
fn the_next_hand_has_the_cards_that_a_module_brought() {
    // One level keeps nothing, one the emptied box, and one the deck with its cards.
    for (keeps, cards) in [(&[][..], 12), (&["box"][..], 12), (&["deck"][..], 10)] {
        let mut book = voyage(SEA);
        let game = &mut book["procedures"];
        let stop = json!([{"op": "adjust", "resource": "coin", "amount": {"lit": 9}}]);
        let list = game["procedures"].as_array_mut().unwrap();
        list.push(action("stop", stop, json!({})));
        let piles: Vec<Value> = keeps.iter().map(|id| json!({"pile": id})).collect();
        let full = json!({"count": {"ref": "resource.coin"}, "is": "at_least", "than": 9});
        game["scoring"] = json!({
            "lines": [{"id": "coin", "label": "Coins", "count": {"ref": "resource.coin"}}],
            "endings": [{"id": "rich", "label": "Somebody is rich", "needs": [full]}],
            "series": [{"goal": 3, "by": "wins", "keeps": {"piles": piles}}],
        });
        // Two players take two cards each from what is left.
        game["journeys"]["cards"]["deals"] = json!([{"from": "deck", "to": "hand", "count": 1}]);
        let table = table(&book, 2, &["storm", "crew"]);
        let all = || {
            let (hands, deck) = (["ada", "bo"], held(&table, "deck", "ada"));
            let hands: u64 = hands.iter().map(|seat| held(&table, "hand", seat)).sum();
            (hands + deck, held(&table, "box", "ada"))
        };
        assert_eq!(all(), (12, 0), "{keeps:?}");
        table.play("stop", "ada", json!({}));
        assert_eq!(table.balance("coin", "ada"), 0, "a new hand");
        assert_eq!(all(), (cards, 0), "{keeps:?}");
        table.proof();
    }
}

#[test]
fn every_variant_needs_a_choice_of_modules_that_has_cards_enough() {
    let mut book = voyage(SEA);
    let game = &mut book["procedures"];
    game["setup"]["variants"] = json!([{"id": "long", "label": "Long"}]);
    let deals = game["journeys"]["cards"]["deals"].as_array_mut().unwrap();
    deals.push(json!({"from": "deck", "to": "hand", "count": 4, "variant": "long"}));
    let said = text(refused_publication(&book));
    assert!(said.contains("no choice of modules"), "{said}");
}

#[test]
fn trying_a_game_shows_what_its_modules_bring() {
    use enedi_core::journeys::desk::{Desk, Person};
    let book = voyage(SEA);
    for modules in [&["storm", "crew"][..], &["calm"][..]] {
        let people = ["Ada", "Bo"].map(|name| Person {
            id: name.to_lowercase(),
            name: name.into(),
            kind: "pc".into(),
            ..Person::default()
        });
        let named: Vec<String> = modules.iter().map(|id| id.to_string()).collect();
        let desk = Desk::new(&book["procedures"], people.into(), "seed").unwrap();
        let panel = desk.set_up("", &named).unwrap().panel("ada").unwrap();
        let table = table(&book, 2, modules);
        for zone in ["deck", "box", "hand"] {
            let shown = by_id(&panel["zones"], zone)["count"].clone();
            assert_eq!(shown, held(&table, zone, "ada"), "{zone} {modules:?}");
        }
        let offered = |rows: &Value| {
            let rows = rows
                .rows()
                .iter()
                .filter(|row| row["blocked"].as_str().unwrap_or("").is_empty());
            list(rows.map(|row| &row["label"]))
        };
        let both = [&panel["actions"], &table.view("ada")["actions"]].map(offered);
        let bails = |rows: &Value| rows.to_string().contains("Bail");
        assert_eq!(
            both.each_ref().map(bails),
            [modules.len() == 2; 2],
            "{both:?}"
        );
    }
}
