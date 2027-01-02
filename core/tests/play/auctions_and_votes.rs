//! M14 part B. Seats bid and vote, and a rule settles what they said.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, lit, published, ref_to, refused_publication, resource,
    Project,
};
use crate::table::*;
use crate::written::in_case;

const FOUR: [&str; 4] = ["ada", "bo", "cy", "di"];

fn seated(book: &Value) -> Project {
    let seats = FOUR.map(|seat| json!({"id": seat, "name": capital(seat), "hp": 10}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn coins() -> Value {
    json!({"resources": [
        resource("coin", 7, 20, "personal", json!({})),
        resource("lot", 0, 9, "personal", json!({})),
        resource("shares", 1, 9, "personal", json!({})),
        resource("passed", 0, 9, "shared", json!({})),
        resource("tied", 0, 9, "shared", json!({})),
        resource("short", 0, 9, "shared", json!({})),
    ]})
}

/// Put one lot up. The winner gets it in a step that runs as them.
fn sale(more: Value) -> Value {
    let auction = merged(
        json!({"op": "auction", "as": "sale", "prompt": "Your bid", "ask": {"who": "everyone"},
            "resource": "coin"}),
        more,
    );
    let won = json!({"op": "each_answer", "asked": "sale", "as": "price",
        "steps": [adjust("lot", 1, json!({}))]});
    let unsold = branch(
        ref_to("sale.sold"),
        json!([]),
        json!([adjust("short", 1, json!({}))]),
    );
    book(
        "sale",
        json!([
            action("earn", json!([adjust("coin", 1, json!({}))]), json!({})),
            action("sell", json!([auction, won, unsold]), json!({})),
        ]),
        coins(),
    )
}

fn sent(table: &Project, seat: &str) -> String {
    text(table.engine.ask(seat, "/api/state")) + &text(table.view(seat))
}

/// The box a seat types its bid in.
fn bid(table: &Project, seat: &str, number: &str) {
    let rows = table.view(seat)["actions"].clone();
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["number"].is_object());
    let id = row.unwrap_or_else(|| panic!("{seat} cannot bid: {rows}"))["id"].s();
    table.play(id, seat, json!({"text": number}));
}

fn stands(table: &Project) -> Value {
    json!(FOUR.map(|seat| json!([table.balance("coin", seat), table.balance("lot", seat)])))
}

fn open(table: &Project) -> bool {
    table.state()["pause"].truthy()
}

#[test]
fn a_secret_auction_charges_what_the_author_chose() {
    for (price, paid) in [("own", 7), ("second", 5)] {
        for order in [["bo", "cy", "di", "ada"], ["ada", "di", "cy", "bo"]] {
            let _case = in_case(json!({"price": price, "order": order}));
            let table = seated(&sale(json!({"style": "sealed", "price": price})));
            table.play("sell", "ada", json!({}));
            for seat in order {
                let row = table.view(seat)["actions"][0].clone();
                // Nobody can bid what they do not have.
                table.refuse(row["id"].s(), seat, json!({"text": "8"}));
                let number = match seat {
                    "bo" => "7",
                    "cy" => "5",
                    _ => "0",
                };
                bid(&table, seat, number);
                table.reload();
            }
            assert!(!open(&table));
            assert_eq!(
                stands(&table),
                json!([[7, 0], [7 - paid, 1], [7, 0], [7, 0]])
            );
            assert!(sent(&table, "di").contains("Bo: 7. Cy: 5."));
            table.proof();
        }
    }
}

#[test]
fn what_a_seat_has_to_keep_cannot_be_bid() {
    let mut book = sale(json!({"style": "sealed"}));
    book["procedures"]["resources"][0]["min"] = json!(2);
    let table = seated(&book);
    table.play("sell", "ada", json!({}));
    let row = table.view("bo")["actions"][0].clone();
    table.refuse(row["id"].s(), "bo", json!({"text": "6"}));
    for (seat, number) in [("bo", "5"), ("ada", "0"), ("cy", "0"), ("di", "0")] {
        bid(&table, seat, number);
    }
    assert_eq!(table.balance("coin", "bo"), 2);
}

#[test]
fn a_tied_or_unwanted_lot_goes_where_the_author_says() {
    let run = |more: Value, bids: [&str; 4]| {
        let table = seated(&sale(merged(json!({"style": "sealed"}), more)));
        table.play("sell", "ada", json!({}));
        for (seat, number) in FOUR.iter().zip(bids) {
            bid(&table, seat, number);
        }
        table.proof();
        (stands(&table), table.balance("short", "ada").n())
    };
    let (kept, unsold) = run(json!({"tie": "nobody"}), ["0", "5", "5", "1"]);
    assert_eq!((kept, unsold), (json!([[7, 0], [7, 0], [7, 0], [7, 0]]), 1));
    let (first, unsold) = run(json!({}), ["0", "5", "5", "1"]);
    assert_eq!(
        (first, unsold),
        (json!([[7, 0], [2, 1], [7, 0], [7, 0]]), 0)
    );
    let (kept, unsold) = run(json!({"reserve": lit(6)}), ["0", "5", "5", "1"]);
    assert_eq!((kept, unsold), (json!([[7, 0], [7, 0], [7, 0], [7, 0]]), 1));
    let (all, _) = run(json!({"price": "all"}), ["0", "5", "4", "1"]);
    assert_eq!(all, json!([[7, 0], [2, 1], [3, 0], [6, 0]]));
    let unsold = json!({"price": "all", "reserve": lit(6)});
    let (kept, unsold) = run(unsold, ["0", "5", "4", "1"]);
    assert_eq!((kept, unsold), (json!([[7, 0], [7, 0], [7, 0], [7, 0]]), 1));
}

#[test]
fn an_effect_on_changes_leaves_the_price_as_it_was_bid() {
    let mut book = sale(json!({"style": "sealed"}));
    let bless = json!([{"op": "effect", "id": "luck", "listen": "adjust",
        "resource": "coin", "add": 2, "duration": {"rounds": 9}}]);
    let actions = book["procedures"]["procedures"].as_array_mut().unwrap();
    actions.push(action("bless", bless, json!({})));
    let table = seated(&book);
    table.play("bless", "bo", json!({}));
    table.play("sell", "ada", json!({}));
    for (seat, number) in [("bo", "5"), ("ada", "0"), ("cy", "0"), ("di", "0")] {
        bid(&table, seat, number);
    }
    assert_eq!(table.balance("coin", "bo"), 2);
    table.proof();
}

#[test]
fn bids_rise_round_the_table_until_all_but_one_pass() {
    let table = seated(&sale(json!({"from": lit(2), "raise": lit(2)})));
    table.play("sell", "bo", json!({}));
    // Whoever acts bids first, and the rest wait for their turn.
    for seat in ["ada", "cy", "di"] {
        assert_eq!(table.answers(seat), json!({}), "{seat}");
    }
    let stale = table.view("bo")["actions"][0]["id"].s().to_string();
    table.refuse(&stale, "cy", json!({"text": "3"}));
    table.refuse(&stale, "bo", json!({"text": "1"}));
    bid(&table, "bo", "2");
    let row = table.view("cy")["actions"][0].clone();
    assert_eq!(row["number"], json!({"from": 4, "to": 7}));
    assert!(row["label"].s().contains("The highest bid is 2"), "{row}");
    table.reload();
    bid(&table, "cy", "4");
    table.refuse(&stale, "bo", json!({"text": "6"}));
    table.answer("Pass", "di");
    table.answer("Pass", "ada");
    bid(&table, "bo", "7");
    // Nobody can raise a bid of seven, so Cy can only pass.
    assert_eq!(keys(&table.answers("cy")), json!(["Pass"]));
    table.answer("Pass", "cy");
    assert!(!open(&table));
    assert_eq!(stands(&table), json!([[7, 0], [0, 1], [7, 0], [7, 0]]));
    assert!(sent(&table, "ada").contains("Cy: 4."));
    table.proof();
}

#[test]
fn what_a_seat_could_pay_is_its_own_business() {
    let table = seated(&sale(json!({})));
    table.play("earn", "di", json!({}));
    table.play("sell", "ada", json!({}));
    let mut campaign = table.engine.campaign();
    enedi_core::commitments::hide(&mut campaign, "bo");
    let most = &campaign["pending"]["session"]["pause"]["auction"]["most"];
    assert_eq!(*most, json!({"bo": 7}));
    assert!(!sent(&table, "bo").contains("\"di\":8"));
}

#[test]
fn a_price_falls_until_somebody_takes_it() {
    let fall = json!({"style": "falling", "from": lit(9), "raise": lit(3), "reserve": lit(3)});
    let table = seated(&sale(fall.clone()));
    table.play("sell", "ada", json!({}));
    for seat in FOUR {
        assert_eq!(
            keys(&table.answers(seat)),
            json!(["Pass"]),
            "nobody has nine"
        );
        table.answer("Pass", seat);
    }
    table.answer("Pass", "ada");
    table.reload();
    table.answer("Take it for 6", "bo");
    assert_eq!(stands(&table), json!([[7, 0], [1, 1], [7, 0], [7, 0]]));
    table.proof();
    let table = seated(&sale(fall));
    table.play("sell", "ada", json!({}));
    for _ in 0..3 {
        for seat in FOUR {
            table.answer("Pass", seat);
        }
    }
    assert!(!open(&table));
    assert_eq!(table.balance("short", "ada"), 1, "the lot is not sold");
    table.proof();
}

/// A ballot on one motion, and what follows from it.
fn motion(ask: Value, tally: Value) -> Value {
    let ballot = merged(
        json!({"op": "choice", "as": "ballot", "prompt": "Do we march?", "type": "text",
            "ask": {"who": "everyone"}, "sealed": {"tells": "nothing", "keep": true},
            "options": [{"id": "march", "label": "March"}, {"id": "stay", "label": "Stay"},
                {"id": "skip", "label": "Abstain"}]}),
        ask,
    );
    let count = merged(
        json!({"op": "tally", "asked": "ballot", "as": "vote", "abstain": "skip"}),
        tally,
    );
    let marched = calc("eq", json!([ref_to("vote"), lit("march")]), json!({}));
    let when = |rule: Value, id: &str| branch(rule, json!([adjust(id, 1, json!({}))]), json!([]));
    let short = json!({"not": ref_to("vote.enough")});
    book(
        "council",
        json!([
            action("invest", json!([adjust("shares", 2, json!({}))]), json!({})),
            action(
                "vote",
                json!([
                    ballot,
                    count,
                    when(marched, "passed"),
                    when(ref_to("vote.tied"), "tied"),
                    when(short, "short")
                ]),
                json!({})
            ),
        ]),
        coins(),
    )
}

fn voted(table: &Project, votes: [&str; 4]) -> [i64; 3] {
    table.play("vote", "ada", json!({}));
    for (seat, vote) in FOUR.iter().zip(votes) {
        table.answer(vote, seat);
    }
    assert!(!open(table));
    table.proof();
    ["passed", "tied", "short"].map(|id| table.balance(id, "ada").n())
}

#[test]
fn a_tie_and_too_few_votes_are_told_apart() {
    let rules = json!({"at_least": lit(3)});
    let council = || seated(&motion(json!({}), rules.clone()));
    assert_eq!(
        voted(&council(), ["March", "March", "Stay", "Abstain"]),
        [1, 0, 0]
    );
    assert_eq!(
        voted(&council(), ["March", "Stay", "March", "Stay"]),
        [0, 1, 0]
    );
    assert_eq!(
        voted(&council(), ["March", "March", "Abstain", "Abstain"]),
        [0, 0, 1]
    );
    let chaired = seated(&motion(json!({}), json!({"tie": "self"})));
    assert_eq!(
        voted(&chaired, ["March", "Stay", "March", "Stay"]),
        [1, 1, 0]
    );
}

#[test]
fn votes_weigh_what_the_author_says() {
    let weighed = json!({"weight": ref_to("resource.shares"), "needs": "half"});
    let table = seated(&motion(json!({}), weighed));
    table.play("invest", "di", json!({}));
    assert_eq!(voted(&table, ["March", "March", "Stay", "Stay"]), [0, 0, 0]);
    assert_eq!(
        voted(&table, ["Stay", "Abstain", "March", "March"]),
        [1, 0, 0]
    );
}

#[test]
fn votes_that_were_counted_can_still_be_opened_later() {
    let mut book = motion(json!({}), json!({}));
    let open = json!([{"op": "unseal", "asked": "ballot"}]);
    let actions = book["procedures"]["procedures"].as_array_mut().unwrap();
    actions.push(action("reveal", open, json!({})));
    let table = seated(&book);
    assert_eq!(
        voted(&table, ["March", "Stay", "March", "March"]),
        [1, 0, 0]
    );
    assert!(!sent(&table, "ada").contains("Bo: Stay"));
    table.play("reveal", "ada", json!({}));
    assert!(sent(&table, "ada").contains("Bo: Stay"));
    table.proof();
}

#[test]
fn nobody_can_work_out_a_secret_ballot() {
    let table = seated(&motion(json!({}), json!({})));
    table.play("vote", "ada", json!({}));
    table.answer("Stay", "cy");
    table.reload();
    let campaign = |seat: &str| {
        let mut campaign = table.engine.campaign();
        enedi_core::commitments::hide(&mut campaign, seat);
        campaign["pending"]["session"]["pause"].clone()
    };
    assert_eq!(
        campaign("bo")["answers"],
        json!({}),
        "not even who has voted"
    );
    for seat in ["ada", "bo", "di"] {
        table.answer("March", seat);
    }
    for seat in FOUR {
        let seen = sent(&table, seat);
        assert!(seen.contains("March: 3. Stay: 1. Abstain: 0."), "{seen}");
        assert!(!seen.contains("Cy: Stay"), "{seen}");
        let linked = seat == "cy" || !seen.contains("\"stay\"");
        assert!(linked, "{seat}: {seen}");
    }
    table.proof();
}

#[test]
fn an_auction_or_a_vote_that_cannot_work_is_not_published() {
    let said = |book: &Value| text(refused_publication(book));
    let style = said(&sale(json!({"price": "second"})));
    assert!(style.contains("only a secret auction"), "{style}");
    let paid = said(&sale(json!({"resource": "passed"})));
    assert!(paid.contains("a value each player has"), "{paid}");
    let falling = said(&sale(json!({"style": "falling"})));
    assert!(falling.contains("give a number"), "{falling}");
    let lost = said(&motion(json!({"as": "other"}), json!({})));
    assert!(lost.contains("other seats answer"), "{lost}");
    let skip = said(&motion(json!({}), json!({"abstain": "sleep"})));
    assert!(skip.contains("one of the question's answers"), "{skip}");
}
