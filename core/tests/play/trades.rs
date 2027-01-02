//! M14 part B. Seats haggle, settle everything at once, and owe each other.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, calc, lit, published, ref_to, refused_publication, resource, Project,
};
use crate::table::*;
use crate::written::in_case;

const THREE: [&str; 3] = ["ada", "bo", "cy"];

fn seated(book: &Value) -> Project {
    let seats = THREE.map(|seat| json!({"id": seat, "name": capital(seat), "hp": 10}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

/// Everyone has 5 coins and 2 wood. A broken promise costs a point of trust and
/// gives whoever was let down a claim.
fn market(words: [&str; 2], more: Value, call: Value) -> Value {
    let [coin, wood] = words;
    let other = json!({"other_write": true});
    let trade = merged(
        json!({"op": "trade", "as": "pact", "prompt": "Trade", "ask": {"who": "next"},
            "goods": [coin, wood]}),
        more,
    );
    let collect = merged(
        json!({"op": "collect", "asked": "pact", "as": "debt", "steps": [
            adjust("trust", -1, json!({})),
            adjust("claims", ref_to("debt"), json!({"target": {"asked": "debt", "gave": "owed"}})),
        ]}),
        call,
    );
    let mut actions = vec![
        action("haggle", json!([trade]), json!({})),
        action("spend", json!([adjust(coin, -5, json!({}))]), json!({})),
        action("earn", json!([adjust(coin, 1, json!({}))]), json!({})),
        action("trusted", json!([adjust("trust", 1, json!({}))]), json!({})),
        action(
            "bless",
            json!([{"op": "effect", "id": "luck", "listen": "adjust",
            "resource": coin, "add": 2, "duration": {"rounds": 9}}]),
            json!({}),
        ),
    ];
    if trade_owes(&actions[0]) {
        actions.push(action("call-in", json!([collect]), json!({})));
    }
    book(
        "market",
        json!(actions),
        json!({"resources": [
            resource(coin, 5, 9, "personal", json!({})),
            resource(wood, 2, 9, "personal", json!({})),
            resource("trust", 3, 9, "personal", json!({})),
            resource("claims", 0, 9, "personal", other),
        ]}),
    )
}

fn trade_owes(action: &Value) -> bool {
    action["steps"][0]["later"].is_string()
}

fn plain() -> Value {
    market(["coin", "wood"], json!({}), json!({}))
}

fn owing(later: &str) -> Value {
    market(["coin", "wood"], json!({"later": later}), json!({}))
}

/// The row this seat is offered whose words begin so.
fn row(table: &Project, seat: &str, words: &str) -> Value {
    let rows = table.view(seat)["actions"].clone();
    let found = rows
        .rows()
        .iter()
        .find(|row| text(&row["label"]).starts_with(words))
        .cloned();
    found.unwrap_or_else(|| panic!("{seat} has no {words}: {rows}"))
}

fn press(table: &Project, seat: &str, words: &str) {
    table.play(row(table, seat, words)["id"].s(), seat, json!({}));
}

fn write(table: &Project, seat: &str, words: &str, number: &str) {
    table.play(
        row(table, seat, words)["id"].s(),
        seat,
        json!({"text": number}),
    );
}

fn has(table: &Project, name: &str) -> Value {
    json!(THREE.map(|seat| table.balance(name, seat)))
}

fn sent(table: &Project, seat: &str) -> String {
    text(table.engine.ask(seat, "/api/state")) + &text(table.view(seat))
}

#[test]
fn a_counter_offer_replaces_the_first_and_all_of_it_moves_at_once() {
    let table = seated(&plain());
    table.play("haggle", "ada", json!({}));
    write(&table, "ada", "Ada gives Bo: Coin", "3");
    // Nobody hears of an offer before it is made.
    assert!(!sent(&table, "bo").contains("\"draft\":[{"));
    press(&table, "ada", "Offer this: Ada gives Bo 3 Coin");
    table.reload();
    let first = row(&table, "bo", "Agree: Ada gives Bo 3 Coin")["id"].clone();
    table.refuse(first.s(), "ada", json!({}));
    table.refuse(first.s(), "cy", json!({}));
    write(&table, "bo", "Bo gives Ada: Wood", "2");
    write(&table, "bo", "Ada gives Bo: Coin", "4");
    press(
        &table,
        "bo",
        "Offer this: Ada gives Bo 4 Coin, Bo gives Ada 2 Wood",
    );
    // The offer it replaced cannot be taken any more, by either of them.
    table.refuse(first.s(), "bo", json!({}));
    table.refuse(first.s(), "ada", json!({}));
    assert_eq!(has(&table, "coin"), json!([5, 5, 5]));
    table.reload();
    press(
        &table,
        "ada",
        "Agree: Ada gives Bo 4 Coin, Bo gives Ada 2 Wood",
    );
    assert_eq!(has(&table, "coin"), json!([1, 9, 5]));
    assert_eq!(has(&table, "wood"), json!([4, 0, 2]));
    let heard = sent(&table, "cy");
    for words in [
        "Ada makes an offer: Ada gives Bo 3 Coin.",
        "The trade is made: Ada gives Bo 4 Coin, Bo gives Ada 2 Wood.",
    ] {
        assert!(heard.contains(words), "{words}: {heard}");
    }
    table.proof();
}

#[test]
fn nobody_gives_what_they_do_not_have_or_learns_what_another_has() {
    let table = seated(&plain());
    table.play("haggle", "ada", json!({}));
    let coin = row(&table, "ada", "Ada gives Bo: Coin")["id"].clone();
    assert!(table
        .refuse(coin.s(), "ada", json!({"text": "6"}))
        .contains("from 0 to 5"));
    table.refuse(coin.s(), "ada", json!({"text": "-1"}));
    write(&table, "ada", "Bo gives Ada: Wood", "7");
    press(&table, "ada", "Offer this");
    let agree = row(&table, "bo", "Agree")["id"].clone();
    table.refuse(agree.s(), "bo", json!({}));
    press(&table, "bo", "No deal");
    assert_eq!(has(&table, "wood"), json!([2, 2, 2]));
    // What one of them has is not in what the others are sent while they talk.
    table.play("haggle", "ada", json!({}));
    let state = table.engine.campaign();
    let mut seen = state.clone();
    enedi_core::commitments::hide(&mut seen, "bo");
    assert!(seen["pending"]["session"]["pause"]["trade"]["stock"]["ada"].is_null());
    table.proof();
}

#[test]
fn three_seats_swap_in_a_ring_and_one_no_ends_it() {
    let table = seated(&market(
        ["coin", "wood"],
        json!({"ask": {"who": "others"}}),
        json!({}),
    ));
    let ring = |table: &Project| {
        table.play("haggle", "ada", json!({}));
        write(table, "ada", "Ada gives Bo: Coin", "4");
        write(table, "ada", "Bo gives Cy: Wood", "2");
        write(table, "ada", "Cy gives Ada: Wood", "1");
        press(table, "ada", "Offer this");
        press(table, "bo", "Agree");
        table.reload();
        assert_eq!(has(table, "coin"), json!([5, 5, 5]), "before all agree");
    };
    ring(&table);
    press(&table, "cy", "No deal");
    assert_eq!(has(&table, "coin"), json!([5, 5, 5]));
    ring(&table);
    press(&table, "cy", "Agree");
    assert_eq!(has(&table, "coin"), json!([1, 9, 5]));
    assert_eq!(has(&table, "wood"), json!([3, 0, 3]));
    table.proof();
}

/// Ada gets 2 wood now and promises Bo 3 coins for it.
fn on_credit(table: &Project) {
    table.play("haggle", "ada", json!({}));
    write(table, "ada", "Bo gives Ada: Wood", "2");
    let words = row(table, "ada", "Ada p")["label"].s().to_string();
    write(table, "ada", words.split(" (").next().unwrap(), "3");
    press(table, "ada", "Offer this");
    press(table, "bo", "Agree");
}

#[test]
fn a_promise_outlives_its_action_and_breaking_it_has_a_price() {
    let table = seated(&owing("promise"));
    on_credit(&table);
    assert_eq!(has(&table, "coin"), json!([5, 5, 5]), "nothing is due yet");
    assert_eq!(has(&table, "wood"), json!([4, 0, 2]));
    table.reload();
    table.play("call-in", "cy", json!({}));
    assert_eq!(has(&table, "coin"), json!([2, 8, 5]));
    assert_eq!(has(&table, "trust"), json!([3, 3, 3]));
    // It was kept, so calling it in again takes nothing.
    table.play("call-in", "bo", json!({}));
    assert_eq!(has(&table, "coin"), json!([2, 8, 5]));

    let table = seated(&owing("promise"));
    on_credit(&table);
    table.play("spend", "ada", json!({}));
    table.reload();
    table.play("call-in", "cy", json!({}));
    assert_eq!(has(&table, "coin"), json!([0, 5, 5]));
    assert_eq!(has(&table, "trust"), json!([2, 3, 3]), "only Ada pays");
    assert_eq!(has(&table, "claims"), json!([0, 3, 0]), "only Bo gains");
    let heard = sent(&table, "cy");
    assert!(
        heard.contains("A promise is broken: Ada promises Bo 3 Coin."),
        "{heard}"
    );
    table.play("call-in", "cy", json!({}));
    assert_eq!(has(&table, "trust"), json!([2, 3, 3]), "and only once");
    table.proof();
}

#[test]
fn a_deposit_is_out_of_reach_until_it_is_settled() {
    let holds = calc("gt", json!([ref_to("resource.trust"), lit(2)]), json!({}));
    let terms = json!({"later": "deposit", "due": lit(2)});
    let authored = market(["coin", "wood"], terms, json!({"when": holds}));
    let table = seated(&authored);
    on_credit(&table);
    assert_eq!(has(&table, "coin"), json!([2, 5, 5]));
    table.play("call-in", "cy", json!({}));
    assert_eq!(has(&table, "coin"), json!([2, 5, 5]), "due the second time");
    table.reload();
    table.play("call-in", "cy", json!({}));
    assert_eq!(has(&table, "coin"), json!([2, 8, 5]));
    table.proof();

    // Where the condition no longer holds, whoever put it down gets it back.
    let never = calc("gt", json!([ref_to("resource.trust"), lit(8)]), json!({}));
    let back = market(
        ["coin", "wood"],
        json!({"later": "deposit"}),
        json!({"when": never}),
    );
    let table = seated(&back);
    on_credit(&table);
    table.play("call-in", "cy", json!({}));
    assert_eq!(has(&table, "coin"), json!([5, 5, 5]));
}

#[test]
fn what_is_not_paid_can_stay_owed() {
    let table = seated(&market(
        ["coin", "wood"],
        json!({"later": "promise"}),
        json!({"keep": true}),
    ));
    on_credit(&table);
    table.play("spend", "ada", json!({}));
    table.play("call-in", "cy", json!({}));
    for _ in 0..3 {
        table.play("earn", "ada", json!({}));
    }
    table.play("call-in", "cy", json!({}));
    assert_eq!(has(&table, "coin"), json!([0, 8, 5]));
    assert_eq!(has(&table, "trust"), json!([2, 3, 3]));
    table.proof();
}

#[test]
fn a_trade_is_offered_to_the_player_picked_for_it() {
    let ask = json!({"ask": {"who": "target"}});
    let table = seated(&market(["coin", "wood"], ask, json!({})));
    let why = table.refuse("haggle", "ada", json!({}));
    assert!(why.contains("no target"), "{why}");
    table.play("haggle", "ada", json!({"target": "cy"}));
    table.reload();
    write(&table, "ada", "Ada gives Cy: Coin", "2");
    press(&table, "ada", "Offer this");
    press(&table, "cy", "Agree");
    assert_eq!(has(&table, "coin"), json!([3, 5, 7]));
    table.proof();
}

#[test]
fn what_the_taker_has_no_room_for_stays_with_the_giver() {
    for (later, left) in [("promise", 5), ("deposit", 2)] {
        let _case = in_case(json!(later));
        let terms = json!({ "later": later });
        let table = seated(&market(["coin", "wood"], terms, json!({})));
        on_credit(&table);
        for _ in 0..3 {
            table.play("earn", "bo", json!({}));
        }
        assert_eq!(has(&table, "coin"), json!([left, 8, 5]));
        table.play("call-in", "cy", json!({}));
        assert_eq!(has(&table, "coin"), json!([4, 9, 5]));
        assert_eq!(has(&table, "trust"), json!([3, 3, 3]), "it was kept");
        table.proof();
    }
}

#[test]
fn a_deposit_nobody_has_room_for_stays_put_down() {
    let table = seated(&market(
        ["coin", "wood"],
        json!({"later": "deposit"}),
        json!({}),
    ));
    on_credit(&table);
    for (seat, times) in [("ada", 6), ("bo", 4)] {
        for _ in 0..times {
            table.play("earn", seat, json!({}));
        }
    }
    assert_eq!(has(&table, "coin"), json!([8, 9, 5]));
    table.play("call-in", "cy", json!({}));
    assert_eq!(has(&table, "coin"), json!([9, 9, 5]));
    table.reload();
    table.play("spend", "ada", json!({}));
    table.play("call-in", "cy", json!({}));
    assert_eq!(has(&table, "coin"), json!([6, 9, 5]), "two were left");
    table.play("call-in", "cy", json!({}));
    assert_eq!(has(&table, "coin"), json!([6, 9, 5]));
    table.proof();
}

#[test]
fn a_deposit_on_its_way_back_is_never_paid_out() {
    let holds = calc("gt", json!([ref_to("resource.trust"), lit(3)]), json!({}));
    let table = seated(&market(
        ["coin", "wood"],
        json!({"later": "deposit"}),
        json!({"when": holds}),
    ));
    on_credit(&table);
    for _ in 0..5 {
        table.play("earn", "ada", json!({}));
    }
    table.play("call-in", "cy", json!({}));
    assert_eq!(has(&table, "coin"), json!([9, 5, 5]), "one did not fit");
    // The condition holds again, but the trade is over.
    table.play("trusted", "ada", json!({}));
    table.play("spend", "ada", json!({}));
    table.reload();
    table.play("call-in", "cy", json!({}));
    assert_eq!(has(&table, "coin"), json!([5, 5, 5]));
    table.proof();
}

#[test]
fn a_fifth_player_is_refused_and_nobody_is_left_out_unsaid() {
    let mut book = market(
        ["coin", "wood"],
        json!({"ask": {"who": "everyone"}}),
        json!({}),
    );
    let coin = book["procedures"]["resources"][0].as_object_mut().unwrap();
    coin.remove("max");
    coin.insert("initial".into(), json!(5000));
    let table_of = |seats: &[&str]| {
        let seats = seats
            .iter()
            .map(|seat| json!({"id": seat, "name": capital(seat), "hp": 10}));
        let seats: Vec<Value> = seats.collect();
        published(&book, Dice::Seed(1), &json!(seats), &Value::Null)
    };
    let five = table_of(&["ada", "bo", "cy", "di", "el"]);
    five.refuse("haggle", "ada", json!({}));
    assert!(!five.state()["pause"].truthy());
    // What has no highest value can be given in any amount.
    let two = table_of(&["ada", "bo"]);
    two.play("haggle", "ada", json!({}));
    write(&two, "ada", "Ada gives Bo: Coin", "4000");
    press(&two, "ada", "Offer this");
    press(&two, "bo", "Agree");
    assert_eq!(two.balance("coin", "bo"), 9000);
    two.proof();
}

#[test]
fn an_effect_on_changes_makes_nothing_out_of_a_trade() {
    let table = seated(&market(["coin", "wood"], json!({}), json!({})));
    table.play("bless", "ada", json!({}));
    table.play("earn", "ada", json!({}));
    assert_eq!(has(&table, "coin"), json!([8, 5, 5]), "the effect is on");
    table.play("haggle", "ada", json!({}));
    write(&table, "ada", "Ada gives Bo: Coin", "3");
    press(&table, "ada", "Offer this");
    press(&table, "bo", "Agree");
    assert_eq!(has(&table, "coin"), json!([5, 8, 5]));
    table.proof();
}

#[test]
fn a_private_trade_is_heard_of_and_its_terms_are_not() {
    let table = seated(&market(
        ["grain", "salt"],
        json!({"private": true, "later": "promise", "rounds": 0}),
        json!({}),
    ));
    table.play("haggle", "ada", json!({}));
    write(&table, "ada", "Ada gives Bo: Grain", "4");
    write(&table, "ada", "Bo promises Ada: Salt", "1");
    press(&table, "ada", "Offer this");
    // There are no counter-offers here, so Bo says yes or no.
    let offered = table.view("bo")["actions"].clone();
    assert!(!offered.to_string().contains("-write"), "{offered}");
    let agree = row(&table, "bo", "Agree")["id"].clone();
    let hidden = |seat: &str| {
        let mut seen = table.engine.campaign();
        enedi_core::commitments::hide(&mut seen, seat);
        (
            seen["pending"]["session"]["pause"]["trade"]["terms"].clone(),
            seen["session"]["promises"].clone(),
        )
    };
    assert_eq!(hidden("cy").0, json!([]));
    assert_eq!(hidden("bo").0.rows().len(), 2);
    table.play(agree.s(), "bo", json!({}));
    assert_eq!(hidden("cy").1, json!([]));
    assert_eq!(hidden("bo").1.rows().len(), 1);
    let heard = sent(&table, "cy");
    assert!(heard.contains("The trade is made."), "{heard}");
    assert!(!heard.contains("gives Bo 4"), "{heard}");
    table.proof();
}

#[test]
fn a_trade_that_cannot_work_is_not_published() {
    let broken = [
        (json!({"goods": []}), "choose what can change hands"),
        (json!({"goods": ["coin", "coin"]}), "each of them once"),
        (json!({"goods": ["pot"]}), "values that each player has"),
        (json!({"rounds": 21}), "0 to 20 counter-offers"),
        (json!({"due": lit(2)}), "nothing is given later"),
        (json!({"as": ""}), "name this trade"),
    ];
    for (more, why) in broken {
        let refused = refused_publication(&market(["coin", "wood"], more, json!({})));
        assert!(refused.to_string().contains(why), "{why}: {refused}");
    }
    let mut odd = owing("promise");
    let steps = odd
        .to_string()
        .replace("\"asked\":\"pact\"", "\"asked\":\"other\"");
    odd = serde_json::from_str(&steps).unwrap();
    let refused = refused_publication(&odd).to_string();
    assert!(refused.contains("promise something for later"), "{refused}");
}
