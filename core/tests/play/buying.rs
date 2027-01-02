//! M18 part 2. Markets: stock that runs out, prices that move, things that are
//! bought, readied and stowed, and a choice that shuts its sibling out.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, lit, published, ref_to, refused_publication, resource, Project,
};
use crate::table::*;
use crate::written::in_case;

fn of(resource: &str, amount: i64) -> Value {
    json!({"resource": resource, "amount": lit(amount)})
}

fn trade(more: Value) -> Value {
    merged(
        json!({"op": "market", "market": "harbour", "do": "buy", "as": "bought"}),
        more,
    )
}

fn stock(goods: Value) -> Value {
    json!({
        "resources": [
            resource("coin", 9, 99, "personal", json!({})),
            resource("ore", 0, 9, "personal", json!({})),
            resource("fame", 0, 99, "personal", json!({})),
            resource("pit", 2, 3, "shared", json!({})),
            resource("rate", 0, 2, "shared", json!({})),
            resource("lamps", 1, 1, "shared", json!({})),
        ],
        "markets": [{"id": "harbour", "label": "Harbour", "pays": "coin", "goods": goods}],
    })
}

fn seated(acts: Value, parts: Value) -> Project {
    published(
        &book("trade", acts, parts),
        Dice::Seed(1),
        &json!(["ada", "bo"].map(|seat| json!({"id": seat, "name": capital(seat)}))),
        &Value::Null,
    )
}

fn labels(table: &Project, seat: &str) -> Vec<String> {
    table.answers(seat).pairs().keys().cloned().collect()
}

fn has(table: &Project, seat: &str) -> [i64; 2] {
    ["coin", "ore"].map(|name| table.balance(name, seat).as_i64().unwrap())
}

/// The last lamp is bought, readied and stowed. Its action is there only while it
/// is ready, and nobody else can buy a lamp.
#[test]
fn the_last_one_is_bought_readied_and_loses_its_action_when_stowed() {
    let mut parts = stock(json!([
        {"id": "lamp", "label": "Lamp", "gives": [{"item": "lamp"}], "stock": "lamps",
         "costs": [of("coin", 4)], "back": true},
        {"id": "ore", "label": "Ore", "gives": [{"resource": "ore"}], "costs": [of("coin", 2)]},
    ]));
    parts["journeys"] = json!({"version": 1, "slots": [{"id": "hand", "label": "Hand", "holds": 1}],
        "items": [{"id": "lamp", "label": "Lamp", "slot": "hand", "grants": ["shine"]}]});
    let acts = json!([
        action("shop", json!([trade(json!({}))]), json!({})),
        action(
            "pawn",
            json!([trade(json!({"do": "sell", "goods": ["lamp"]}))]),
            json!({})
        ),
        action("shine", json!([adjust("fame", 1, json!({}))]), json!({})),
    ]);
    let table = seated(acts, parts);
    assert!(table
        .refuse("pawn", "ada", json!({}))
        .contains("nothing to sell"));
    table.play("shop", "ada", json!({}));
    assert_eq!(labels(&table, "ada"), ["Lamp (4 Coin)", "Ore (2 Coin)"]);
    assert!(labels(&table, "bo").is_empty());
    table.reload();
    table.answer("Lamp (4 Coin)", "ada");
    assert_eq!(has(&table, "ada"), [5, 0]);
    assert_eq!(table.balance("lamps", "ada"), 0);

    // It is the only one there was.
    table.play("shop", "bo", json!({}));
    assert_eq!(labels(&table, "bo"), ["Ore (2 Coin)"]);
    table.answer("Ore (2 Coin)", "bo");

    table.refuse("shine", "ada", json!({}));
    table.play("equip-lamp", "ada", json!({}));
    table.play("shine", "ada", json!({}));
    table.refuse("shine", "bo", json!({}));
    table.play("stow-lamp", "ada", json!({}));
    table.refuse("shine", "ada", json!({}));
    assert_eq!(table.balance("fame", "ada"), 1);

    table.play("pawn", "ada", json!({}));
    assert_eq!(has(&table, "ada"), [9, 0]);
    table.refuse("equip-lamp", "ada", json!({}));
    table.proof();
}

/// Two in the pit, then a dearer source further off. The price is that of the unit
/// bought, and the next buyer sees the new one.
#[test]
fn a_supplier_runs_out_and_the_next_one_costs_more() {
    let ore = json!({"id": "ore", "label": "Ore", "gives": [{"resource": "ore"}],
        "stock": "pit", "by": "pit", "steps": [3, 2, 1], "beyond": lit(5)});
    let price = json!({"market": "harbour", "good": "ore"});
    let mut parts = stock(json!([ore]));
    parts["derived"] = json!([{"id": "next", "label": "Next ore", "type": "number",
        "base": price, "shown": true}]);
    let steps = json!([
        trade(json!({"amount": lit(4), "choose": true})),
        adjust("fame", ref_to("bought.paid"), json!({})),
    ]);
    let table = seated(json!([action("shop", steps, json!({}))]), parts.clone());
    let next = |seat: &str| by_id(&table.view(seat)["derived"], "next")["current"].clone();
    assert_eq!(next("bo"), 2);
    table.play("shop", "ada", json!({}));
    table.answer("Ore (2 Coin)", "ada");
    // 2, then 3, and nothing of the 5 that a fourth would bring it to over 9.
    assert_eq!(labels(&table, "ada"), ["1 (2 Coin)", "2 (5 Coin)"]);
    table.reload();
    table.answer("2 (5 Coin)", "ada");
    assert_eq!(has(&table, "ada"), [4, 2]);
    assert_eq!(table.balance("fame", "ada"), 5);
    assert_eq!(table.balance("pit", "ada"), 0);
    assert_eq!(next("bo"), 5);
    // She has 4 left, and only the dear one is there.
    assert!(table
        .refuse("shop", "ada", json!({}))
        .contains("nothing here you can buy"));
    table.play("shop", "bo", json!({}));
    table.answer("Ore (5 Coin)", "bo");
    assert_eq!(has(&table, "bo"), [4, 1]);
    table.proof();

    // With no other source there is nothing left to buy.
    parts["markets"][0]["goods"][0]["beyond"] = Value::Null;
    parts["derived"] = json!([]);
    let steps = json!([trade(json!({"amount": lit(3), "goods": ["ore"]}))]);
    let table = seated(json!([action("shop", steps, json!({}))]), parts);
    table.refuse("shop", "ada", json!({}));
}

/// A lot is paid at the price it was offered for, and the next lot pays the new one.
#[test]
fn a_finished_lot_keeps_its_price() {
    for (when, first, second, back) in [("all", 4, 10, 10), ("each", 5, 10, 5)] {
        let _case = in_case(json!(when));
        let ore = json!({"id": "ore", "label": "Ore", "gives": [{"resource": "ore"}],
            "by": "rate", "steps": [2, 3, 5], "reprice": when, "back": true});
        let lot = |does: &str| {
            let step = trade(json!({"do": does, "amount": lit(2), "goods": ["ore"]}));
            json!([step, adjust("fame", ref_to("bought.paid"), json!({}))])
        };
        let acts = json!([
            action("buy", lot("buy"), json!({})),
            action("sell", lot("sell"), json!({}))
        ]);
        let mut parts = stock(json!([ore]));
        parts["resources"][0] = resource("coin", 20, 99, "personal", json!({}));
        let table = seated(acts, parts);
        table.play("buy", "ada", json!({}));
        assert_eq!(table.balance("fame", "ada"), first);
        table.play("buy", "bo", json!({}));
        assert_eq!(table.balance("fame", "bo"), second);
        table.play("sell", "ada", json!({}));
        assert_eq!(table.balance("fame", "ada"), first + back);
        assert_eq!(table.balance("rate", "ada"), 0);
        table.proof();
    }
}

/// A player who may pick how many can pick every count the trade allows.
#[test]
fn a_chosen_count_is_not_capped_at_fifty() {
    let ore = json!({"id": "ore", "label": "Ore", "gives": [{"resource": "ore"}],
        "costs": [of("coin", 1)]});
    let mut parts = stock(json!([ore]));
    parts["resources"][0] = resource("coin", 99, 99, "personal", json!({}));
    parts["resources"][1] = resource("ore", 0, 99, "personal", json!({}));
    let steps = json!([trade(
        json!({"amount": lit(60), "choose": true, "goods": ["ore"]})
    )]);
    let table = seated(json!([action("shop", steps, json!({}))]), parts);
    table.play("shop", "ada", json!({}));
    let offered = labels(&table, "ada");
    assert!(
        offered.iter().any(|label| label.starts_with("50 ")),
        "{offered:?}"
    );
    assert!(
        offered.iter().any(|label| label.starts_with("51 ")),
        "{offered:?}"
    );
    assert!(
        offered.iter().any(|label| label.starts_with("60 ")),
        "{offered:?}"
    );
    assert!(
        !offered.iter().any(|label| label.starts_with("61 ")),
        "{offered:?}"
    );
    table.reload();
    table.answer(
        offered
            .iter()
            .find(|label| label.starts_with("51 "))
            .unwrap(),
        "ada",
    );
    assert_eq!(has(&table, "ada"), [48, 51]);
    table.proof();
}

/// What was bought goes back when the action is called off, and so does the price.
#[test]
fn calling_it_off_gives_everything_back() {
    let mut parts = stock(
        json!([{"id": "lamp", "label": "Lamp", "gives": [{"item": "lamp"}],
        "stock": "lamps", "costs": [of("coin", 4)]}]),
    );
    parts["journeys"] =
        json!({"version": 1, "items": [{"id": "lamp", "label": "Lamp", "gift": true}]});
    let sure = json!({"op": "choice", "as": "sure", "type": "boolean", "prompt": "Keep it?",
        "options": [{"id": "yes", "label": "Yes", "value": true}, {"id": "no", "label": "No", "value": false}]});
    let steps = json!([
        trade(json!({"goods": ["lamp"]})),
        sure,
        branch(
            ref_to("sure"),
            json!([]),
            json!([{"op": "cancel", "refund": ["cost", "staged"]}])
        ),
    ]);
    let table = seated(json!([action("shop", steps, json!({}))]), parts);
    for (answer, coin, left) in [("No", 9, 1), ("Yes", 5, 0)] {
        table.play("shop", "ada", json!({}));
        table.reload();
        table.answer(answer, "ada");
        assert_eq!(table.balance("coin", "ada"), coin);
        assert_eq!(table.balance("lamps", "ada"), left);
        let give = table.offers("ada").to_string().contains("give-lamp");
        assert_eq!(give, left == 0);
        assert!(
            table.state()["values"].get("[]").is_none(),
            "{}",
            table.state()["values"]
        );
    }
    table.proof();
}

/// The same list is a building yard: one needs another first, and two upgrades
/// shut each other out.
#[test]
fn one_building_opens_two_and_either_of_them_shuts_the_other() {
    let built = |name: &str| resource(name, 0, 1, "personal", json!({}));
    let good = |id: &str, more: Value| {
        merged(
            json!({"id": id, "label": capital(id), "gives": [{"resource": id}],
                "costs": [of("coin", 2)]}),
            more,
        )
    };
    let mut parts = stock(json!([
        good("mill", json!({})),
        good("sails", json!({"needs": ["mill"], "not_with": ["wheel"]})),
        good(
            "wheel",
            json!({"needs": ["mill"], "when": {"calc": "gte",
            "of": [ref_to("resource.coin"), lit(3)]}})
        ),
    ]));
    let rows = parts["resources"].as_array_mut().unwrap();
    rows.extend(["mill", "sails", "wheel"].map(built));
    let build = trade(json!({"prompt": "Build what?"}));
    let table = seated(json!([action("build", json!([build]), json!({}))]), parts);
    let choose = |seat: &str, open: &[&str], take: &str| {
        table.play("build", seat, json!({}));
        assert_eq!(labels(&table, seat), open);
        table.answer(take, seat);
    };
    choose("ada", &["Mill (2 Coin)"], "Mill (2 Coin)");
    let both = ["Sails (2 Coin)", "Wheel (2 Coin)"];
    choose("ada", &both, "Sails (2 Coin)");
    table.refuse("build", "ada", json!({}));
    // What she built opens and shuts nothing for him.
    choose("bo", &["Mill (2 Coin)"], "Mill (2 Coin)");
    choose("bo", &both, "Wheel (2 Coin)");
    table.refuse("build", "bo", json!({}));
    table.proof();
}

#[test]
fn a_market_that_cannot_work_is_not_published() {
    let ore = |more: Value| {
        merged(
            json!({"id": "ore", "label": "Ore", "gives": [{"resource": "ore"}]}),
            more,
        )
    };
    let fine = json!([ore(json!({"costs": [of("coin", 1)]}))]);
    for (goods, step, why) in [
        (json!([]), trade(json!({})), "add something to buy here"),
        (
            json!([ore(json!({"stock": "secret"}))]),
            trade(json!({})),
            "players learn this number from the price",
        ),
        (
            json!([ore(json!({"needs": ["ore"]}))]),
            trade(json!({})),
            "nobody can ever have all that this needs first",
        ),
        (
            fine.clone(),
            trade(json!({"market": "gone"})),
            "choose a market this book has",
        ),
        (
            fine.clone(),
            trade(json!({"do": "sell"})),
            "nothing in this market can be sold back",
        ),
        (
            fine,
            adjust(
                "ore",
                json!({"market": "harbour", "good": "gone"}),
                json!({}),
            ),
            "something a market of this book has",
        ),
    ] {
        let _case = in_case(json!({ "why": why }));
        let mut parts = stock(goods);
        let secret = resource("secret", 1, 9, "shared", json!({"visibility": "gm"}));
        parts["resources"].as_array_mut().unwrap().push(secret);
        let acts = json!([action("try", json!([step]), json!({}))]);
        let said = text(refused_publication(&book("broken", acts, parts)));
        assert!(said.contains(why), "{said}");
    }
}
