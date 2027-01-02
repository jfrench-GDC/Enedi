//! M19. What goes on from one scenario to the next, by the way the table chose.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, published, ref_to, refused_publication, resource, Project,
};
use crate::table::*;

/// A trading company. Coin, a kept deck and a learned trade last, and ore does not.
fn company() -> Value {
    let gain = |name: &str| json!([adjust(name, 1, json!({}))]);
    let card = |id: &str| json!({"id": id, "label": capital(id)});
    let personal = |id: &str, more: Value| merged(json!({"id": id, "owner": "personal"}), more);
    let buy = json!([{"op": "move", "card": {"lit": "mule"}, "from": "market", "to": "spent"}]);
    let burn = json!([{"op": "move", "card": {"lit": "rag"}, "from": "hand", "to": "ashes"}]);
    book(
        "company",
        json!([
            action("trade", gain("coin"), json!({})),
            action("dig", gain("ore"), json!({})),
            action("plot", gain("grudge"), json!({})),
            action("found", gain("camp"), json!({})),
            action("buy", buy, json!({})),
            action("burn", burn, json!({})),
            action("close", json!([{"op": "end", "outcome": "won"}]), json!({})),
            action("fail", json!([{"op": "end", "outcome": "lost"}]), json!({})),
        ]),
        json!({
            "resources": [
                resource("coin", 0, 9, "personal", json!({})),
                resource("ore", 0, 9, "personal", json!({})),
                resource("grudge", 0, 9, "personal", json!({"visibility": "gm"})),
                resource("camp", 0, 9, "shared", json!({})),
            ],
            "cards": [card("rag"), card("map"), card("mule")],
            "zones": [
                personal("deck", json!({"initial": ["map"]})),
                personal("hand", json!({"initial": ["rag"]})),
                personal("spent", json!({"initial": []})),
                personal("ashes", json!({"initial": []})),
                {"id": "market", "initial": ["mule"], "visibility": "public"},
            ],
            "lasting": {"numbers": ["coin", "grudge", "camp"],
                "piles": [{"pile": "deck", "from": ["hand", "spent"]}]},
        }),
    )
}

fn scene(next: Value) -> Value {
    let fact = |id: &str, known: Value| json!({"id": id, "text": format!("About {id}"), "known_by": known});
    json!({"play": {"next": next}, "facts": [fact("tunnel", json!(["ada"])), fact("wolf", json!(["bo"]))]})
}

/// Put another scenario of this book in the same library.
fn shelve(table: &Project, name: &str, more: Value) {
    let place = json!({
        "id": name, "title": capital(name), "ruleset": "company",
        "starting_location": "gate", "locations": [{"id": "gate", "name": "Gate"}],
        "party": table.engine.scene["party"],
    });
    let file = table
        .engine
        .shelf
        .path()
        .join("scenarios")
        .join(format!("{name}.yaml"));
    std::fs::write(file, merged(place, more).to_string()).expect("the scenario");
}

fn valley() -> Project {
    let rich = json!([{"count": ref_to("resource.coin"), "is": "at_least", "than": 2}]);
    let next = json!([
        {"id": "up", "to": "hills", "label": "Into the hills", "after": ["won"]},
        {"id": "down", "to": "river", "label": "Down the river", "after": ["won"], "needs": rich},
        {"id": "home", "to": "river", "label": "Back home", "after": ["lost"]},
        {"id": "lost", "to": "nowhere", "label": "Nowhere", "after": ["won"]},
    ]);
    let table = published(&company(), Dice::Seed(1), &Value::Null, &scene(next));
    let tunnel =
        json!([{"id": "tunnel", "text": "About tunnel"}, {"id": "ford", "text": "A ford"}]);
    shelve(&table, "hills", json!({"facts": tunnel}));
    shelve(&table, "river", json!({}));
    table
}

fn ways(table: &Project) -> Value {
    let state = table.engine.ask("gm", "/api/state");
    list(state["next"].rows().iter().map(|row| &row["id"]))
}

fn go(table: &Project, path: &str) -> Value {
    table.engine.post("gm", "/api/next", json!({"path": path}))
}

fn title(table: &Project) -> String {
    table.engine.campaign()["title"].s().to_string()
}

#[test]
fn chosen_things_go_on_and_the_rest_begins_again() {
    let table = valley();
    for name in ["trade", "trade", "dig", "plot", "buy", "burn"] {
        table.play(name, "ada", json!({}));
    }
    table.play("found", "bo", json!({}));
    assert_eq!(ways(&table), json!([]));
    assert!(denied(|| go(&table, "up")).contains("not over"));
    table.play("close", "ada", json!({}));
    assert_eq!(ways(&table), json!(["up", "down", "lost"]));
    let told = table.engine.ask("ada", "/api/state");
    assert!(
        told["next"].is_null(),
        "only whoever runs the table chooses"
    );

    go(&table, "up");
    assert_eq!(title(&table), "Hills");
    for _ in 0..2 {
        assert_eq!(table.balance("coin", "ada"), 2);
        assert_eq!(table.balance("ore", "ada"), 0);
        assert_eq!(table.balance("coin", "bo"), 0);
        assert_eq!(table.balance("camp", "bo"), 1);
        // The mule was bought, and the burnt rag is gone for good.
        let mut deck: Vec<String> = table
            .zone("deck", "ada")
            .rows()
            .iter()
            .map(|card| card.s().into())
            .collect();
        deck.sort();
        assert_eq!(deck, ["map", "mule"]);
        assert_eq!(table.zone("market", "ada"), json!([]));
        assert!(table.engine.knows("ada", "tunnel") && !table.engine.knows("bo", "tunnel"));
        assert!(!table.engine.knows("ada", "ford"));
        table.reload();
        assert_eq!(title(&table), "Hills", "the same save goes on");
    }
    // Nobody is told about the grudge that came along, or what else is kept.
    for seat in ["ada", "bo"] {
        let sent = table.engine.ask(seat, "/api/state").to_string();
        assert!(
            !sent.contains("\"bag\"") && !sent.contains("\"trail\""),
            "{sent}"
        );
    }
    assert!(
        denied(|| go(&table, "up")).contains("not over"),
        "a repeated press goes nowhere"
    );
    table.play("trade", "ada", json!({}));
    assert_eq!(table.balance("coin", "ada"), 3);
    table.engine.post("gm", "/api/reset", json!({}));
    assert_eq!(title(&table), "Hills");
    assert_eq!(
        table.balance("coin", "ada"),
        2,
        "this scenario begins as it did"
    );
}

#[test]
fn another_branch_and_a_new_campaign_stay_as_they_were() {
    let table = valley();
    let start = table.engine.campaign()["path"].clone();
    assert!(start.is_null(), "a new campaign has come from nowhere");
    for name in ["trade", "trade", "buy", "close"] {
        table.play(name, "ada", json!({}));
    }
    let over = table.engine.campaign();
    let file = table.engine.scenario_name();
    go(&table, "up");
    table.play("trade", "ada", json!({}));
    table.play("trade", "ada", json!({}));

    // Back to where the ways part, and down the other one.
    table.engine.launch(&file, false);
    let back = table.engine.campaign();
    assert_eq!(
        (&back["session"], &back["status"]),
        (&over["session"], &over["status"])
    );
    go(&table, "down");
    assert_eq!(
        (title(&table), table.balance("coin", "ada")),
        ("River".into(), json!(2))
    );
    table.engine.launch("hills", false);
    assert_eq!(table.balance("coin", "ada"), 4);

    // A new game of the same scenario knows nothing of the campaign.
    table.engine.launch("hills", true);
    assert_eq!(table.balance("coin", "ada"), 0);
    let fresh = table.engine.campaign();
    assert!(fresh["path"].is_null() && fresh["session"]["zones"].is_null());
}

#[test]
fn a_way_that_is_closed_or_missing_changes_nothing() {
    let table = valley();
    table.play("close", "ada", json!({}));
    assert_eq!(ways(&table), json!(["up", "lost"]), "nobody has two coins");
    let before = table.engine.campaign();
    assert!(denied(|| go(&table, "down")).contains("not open"));
    assert!(denied(|| go(&table, "home")).contains("not open"));
    assert!(denied(|| go(&table, "lost")).contains("not in the library"));
    assert!(denied(|| table.engine.post("bo", "/api/next", json!({"path": "up"}))).contains("GM"));
    // A book that no longer has what goes along.
    shelve(&table, "hills", json!({"ruleset": "other"}));
    denied(|| go(&table, "up"));
    assert_eq!(table.engine.campaign(), before);

    let table = valley();
    table.play("fail", "bo", json!({}));
    assert_eq!(ways(&table), json!(["home"]));
    go(&table, "home");
    assert_eq!(title(&table), "River");
}

#[test]
fn the_same_characters_go_on_and_whoever_stays_behind_keeps_their_things() {
    let mut authored = company();
    authored["procedures"]["lasting"]["people"] = json!(true);
    let next = json!([{"id": "up", "to": "hills", "label": "Up"}]);
    let table = published(&authored, Dice::Seed(1), &Value::Null, &scene(next.clone()));
    shelve(
        &table,
        "hills",
        json!({"party": [{"id": "stranger", "name": "Stranger"}]}),
    );
    table.play("trade", "bo", json!({}));
    table.play("close", "ada", json!({}));
    go(&table, "up");
    assert_eq!(table.balance("coin", "bo"), 1);

    let table = published(&company(), Dice::Seed(1), &Value::Null, &scene(next));
    let back = json!([{"id": "on", "to": "river", "label": "On"}]);
    let alone = json!([{"id": "ada", "name": "Ada"}]);
    shelve(
        &table,
        "hills",
        json!({"party": alone, "play": {"next": back}}),
    );
    shelve(&table, "river", json!({}));
    table.play("trade", "bo", json!({}));
    table.play("close", "ada", json!({}));
    go(&table, "up");
    table.play("trade", "ada", json!({}));
    table.play("close", "ada", json!({}));
    go(&table, "on");
    // Bo's seat was given up in between, and the save still has their coin.
    let held = table.state()["values"].clone();
    assert_eq!(
        (
            held[cell("ada", "coin")].clone(),
            held[cell("bo", "coin")].clone()
        ),
        (json!(1), json!(1))
    );
}

#[test]
fn whoever_retires_stays_out_of_every_scenario_after_it() {
    let mut authored = company();
    authored["procedures"]["lasting"]["retired"] = json!(true);
    let leave = json!([{"op": "seat", "do": "out"}]);
    let list = authored["procedures"]["procedures"].as_array_mut().unwrap();
    list.push(action("retire", leave, json!({})));
    let on = |to: &str| json!([{"id": "on", "to": to, "label": "On"}]);
    let table = published(&authored, Dice::Seed(1), &Value::Null, &scene(on("hills")));
    shelve(&table, "hills", json!({"play": {"next": on("river")}}));
    shelve(&table, "river", json!({}));
    table.play("retire", "bo", json!({}));
    table.refuse("trade", "bo", json!({}));
    for name in ["Hills", "River"] {
        table.play("close", "ada", json!({}));
        go(&table, "on");
        table.reload();
        assert_eq!(title(&table), name);
        table.refuse("trade", "bo", json!({}));
        table.play("trade", "ada", json!({}));
    }
    // A fresh campaign of the same scenario has everybody in it.
    table.engine.launch("river", true);
    table.play("trade", "bo", json!({}));
}

#[test]
fn what_lasts_has_to_be_in_the_book() {
    let said = |lasting: Value| {
        let mut broken = company();
        broken["procedures"]["lasting"] = lasting;
        text(refused_publication(&broken))
    };
    assert!(said(json!({"numbers": ["gold"]})).contains("no such number"));
    assert!(said(json!({"piles": [{"pile": "cellar"}]})).contains("no such pile"));
    let shared = json!({"piles": [{"pile": "deck", "from": ["market"]}]});
    assert!(said(shared).contains("one player's pile"));
}
