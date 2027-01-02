//! M14 part B. Players put in more or less than each other, and only win what
//! they paid for. A list of duties is done in order until one cannot be.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, lit, published, ref_to, refused_publication, resource,
    Project,
};
use crate::table::*;

const THREE: [&str; 3] = ["ada", "bo", "cy"];

fn seated(book: &Value) -> Project {
    let seats = THREE.map(|seat| json!({"id": seat, "name": capital(seat), "hp": 10}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn has(table: &Project, name: &str) -> Value {
    json!(THREE.map(|seat| table.balance(name, seat)))
}

fn sent(table: &Project, seat: &str) -> String {
    text(table.engine.ask(seat, "/api/state")) + &text(table.view(seat))
}

/// Each player starts with their own number of coins. Actions set the strength
/// of their hand, hold a round of stakes and pay the pot.
fn stakes(words: [&str; 2], round: Value, pay: Value) -> Value {
    let [coin, hand] = words;
    let stake = merged(
        json!({"op": "stake", "as": "round", "pot": "middle", "resource": coin,
            "ask": {"who": "everyone"}}),
        round,
    );
    let pay = merged(
        json!({"op": "share_out", "as": "payout", "pot": "middle", "resource": coin,
            "by": ref_to(&format!("resource.{hand}"))}),
        pay,
    );
    book(
        "stakes",
        json!([
            action("bet", json!([stake]), json!({})),
            action("show", json!([pay]), json!({})),
            action("lose-one", json!([adjust(coin, -1, json!({}))]), json!({})),
            action("leave", json!([{"op": "seat", "do": "out"}]), json!({})),
            action("improve", json!([adjust(hand, 1, json!({}))]), json!({})),
        ]),
        json!({
            "resources": [
                resource(coin, 9, 27, "personal", json!({"visibility": "owner"})),
                resource(hand, 0, 9, "personal", json!({})),
            ],
            "pots": [{"id": "middle", "label": "The middle"}],
        }),
    )
}

fn plain() -> Value {
    stakes(["coin", "hand"], json!({}), json!({}))
}

fn times(table: &Project, action: &str, seat: &str, count: usize) {
    for _ in 0..count {
        table.play(action, seat, json!({}));
    }
}

fn row(table: &Project, seat: &str, words: &str) -> String {
    let rows = table.view(seat)["actions"].clone();
    let found = (rows.rows().iter()).find(|row| text(&row["label"]).starts_with(words));
    let found = found.unwrap_or_else(|| panic!("{seat} has no {words}: {rows}"));
    found["id"].s().to_string()
}

fn press(table: &Project, seat: &str, words: &str) {
    table.play(&row(table, seat, words), seat, json!({}));
}

fn raise(table: &Project, seat: &str, to: &str) {
    table.play(&row(table, seat, "Raise"), seat, json!({ "text": to }));
}

#[test]
fn whoever_put_in_less_wins_only_what_the_others_matched() {
    let table = seated(&plain());
    times(&table, "lose-one", "ada", 7);
    times(&table, "improve", "ada", 3);
    times(&table, "improve", "cy", 1);
    table.play("bet", "ada", json!({}));
    press(&table, "ada", "Put in no more");
    raise(&table, "bo", "5");
    let late = row(&table, "cy", "Raise");
    table.refuse(&late, "ada", json!({"text": "7"}));
    table.reload();
    press(&table, "cy", "Match it for 5");
    table.refuse(&late, "cy", json!({"text": "7"}));
    // What each has left is their own affair until they say so.
    assert!(!sent(&table, "bo").contains("\"has\":{\"ada\""));
    press(&table, "ada", "Put in your last 2");
    assert_eq!(has(&table, "coin"), json!([0, 4, 4]));
    assert!(sent(&table, "bo").contains("The middle"));
    table.reload();
    table.play("show", "ada", json!({}));
    assert_eq!(has(&table, "coin"), json!([6, 4, 10]));
    let heard = sent(&table, "bo");
    assert!(heard.contains("Ada wins 6. Cy wins 6."), "{heard}");
    // It pays once.
    table.refuse("show", "ada", json!({}));
    table.proof();
}

#[test]
fn dropping_out_leaves_the_stake_and_what_nobody_matched_comes_back() {
    let table = seated(&plain());
    times(&table, "lose-one", "ada", 7);
    times(&table, "improve", "bo", 9);
    table.play("bet", "ada", json!({}));
    raise(&table, "ada", "2");
    raise(&table, "bo", "5");
    press(&table, "cy", "Match it");
    // A second round adds to the same pot, and only two can still pay.
    table.play("bet", "bo", json!({}));
    press(&table, "bo", "Put in no more");
    raise(&table, "cy", "2");
    press(&table, "bo", "Drop out");
    assert_eq!(has(&table, "coin"), json!([0, 4, 2]));
    table.play("show", "bo", json!({}));
    // Ada and Cy share the first six. Cy alone is left for the other six, and
    // gets back the two nobody matched.
    assert_eq!(has(&table, "coin"), json!([3, 4, 13]));
    assert!(sent(&table, "ada").contains("Cy takes back 2."));
    table.proof();
}

#[test]
fn a_stake_of_something_else_lets_nobody_back_in() {
    let mut book = plain();
    let doc = &mut book["procedures"];
    let mut gems = doc["procedures"][0].clone();
    gems["id"] = json!("bet-gems");
    for step in gems["steps"].as_array_mut().unwrap() {
        if step["op"] == "stake" {
            step["resource"] = json!("gem");
        }
    }
    doc["procedures"].as_array_mut().unwrap().push(gems);
    let gem = resource("gem", 5, 9, "personal", json!({}));
    doc["resources"].as_array_mut().unwrap().push(gem);
    let table = seated(&book);
    for _ in 0..3 {
        table.play("improve", "bo", json!({}));
    }
    table.play("bet", "ada", json!({}));
    raise(&table, "ada", "4");
    press(&table, "bo", "Drop out");
    press(&table, "cy", "Match");
    table.play("bet-gems", "ada", json!({}));
    raise(&table, "ada", "1");
    press(&table, "cy", "Match");
    table.play("show", "ada", json!({}));
    assert_eq!(has(&table, "coin"), json!([9, 9, 9]), "Bo did not win");
    table.proof();
}

#[test]
fn whoever_leaves_the_game_cannot_win_what_they_put_in() {
    let table = seated(&plain());
    for _ in 0..3 {
        table.play("improve", "bo", json!({}));
    }
    table.play("improve", "cy", json!({}));
    table.play("bet", "ada", json!({}));
    raise(&table, "ada", "4");
    press(&table, "bo", "Match");
    press(&table, "cy", "Match");
    table.play("leave", "bo", json!({}));
    table.reload();
    table.play("show", "ada", json!({}));
    assert_eq!(has(&table, "coin"), json!([5, 5, 17]));
    table.proof();
}

#[test]
fn another_book_raises_by_more_each_time_and_keeps_what_does_not_divide() {
    let authored = stakes(
        ["grain", "need"],
        json!({"first": lit(1), "raise": lit(2), "grows": true, "most": lit(8)}),
        json!({"low": true, "keep": true}),
    );
    let table = seated(&authored);
    times(&table, "improve", "cy", 1);
    table.play("bet", "ada", json!({}));
    let low = row(&table, "ada", "Raise");
    table.refuse(&low, "ada", json!({"text": "2"}));
    table.refuse(&low, "ada", json!({"text": "9"}));
    raise(&table, "ada", "4");
    assert!(row(&table, "bo", "Raise your stake to (7 to 8)").contains("write"));
    press(&table, "bo", "Match it for 3");
    press(&table, "cy", "Drop out");
    table.play("show", "ada", json!({}));
    // Nine in all: four each, and one stays for the next time.
    assert_eq!(has(&table, "grain"), json!([9, 9, 8]));
    assert!(sent(&table, "bo").contains("Left from before"));
    table.play("bet", "ada", json!({}));
    for seat in THREE {
        press(&table, seat, "Put in no more");
    }
    table.play("show", "ada", json!({}));
    assert_eq!(has(&table, "grain"), json!([10, 10, 7]));
    table.proof();
}

/// Two columns of cards that a player must act on, and the strength to do it.
fn duties(more: Value) -> Value {
    let heavy = calc(
        "lte",
        json!([{"item": "icon.weight"}, ref_to("resource.strength")]),
        json!({}),
    );
    let obey = merged(
        json!({"op": "obey", "as": "duty", "from": ["zone.first", "zone.second"], "able": heavy,
            "steps": [adjust("strength", -1, json!({})), adjust("done", 1, json!({}))],
            "fails": [adjust("shame", 1, json!({}))]}),
        more,
    );
    let all = branch(
        ref_to("duty.kept"),
        json!([adjust("praise", 1, json!({}))]),
        json!([adjust("owed", ref_to("duty.left"), json!({}))]),
    );
    let own = |name: &str, first: i64| resource(name, first, 9, "personal", json!({}));
    let card = |id: &str, weight: i64| json!({"id": id, "label": capital(id), "icons": {"weight": weight}});
    let zone = |id: &str, held: Value| json!({"id": id, "owner": "personal", "initial": held});
    book(
        "duties",
        json!([
            action("serve", json!([obey, all]), json!({})),
            action("rest", json!([adjust("strength", 1, json!({}))]), json!({})),
        ]),
        json!({
            "resources": [own("strength", 3), own("done", 0), own("shame", 0), own("praise", 0),
                own("owed", 0)],
            "cards": [card("light", 1), card("middling", 2), card("heavy", 3)],
            "zones": [zone("first", json!(["light", "heavy"])), zone("second", json!(["light", "middling"]))],
        }),
    )
}

fn now(table: &Project) -> Value {
    json!(["strength", "done", "shame", "praise", "owed"].map(|name| table.balance(name, "ada")))
}

#[test]
fn what_was_done_stays_done_when_the_next_duty_cannot_be() {
    let table = seated(&duties(json!({})));
    table.play("serve", "ada", json!({}));
    // The light one is done, and that leaves too little for the heavy one.
    assert_eq!(now(&table), json!([2, 1, 1, 0, 3]));
    table.proof();
}

#[test]
fn the_player_orders_duties_of_one_kind_and_may_choose_badly() {
    let order = json!({"order": "chosen", "prompt": "What first?"});
    let table = seated(&duties(order));
    times(&table, "rest", "ada", 1);
    table.play("serve", "ada", json!({}));
    // Only the first pile is open until all of it is done.
    assert_eq!(table.answers("ada").pairs().len(), 2);
    table.reload();
    let heavy = table.answers("ada").at("Heavy").s().to_string();
    table.refuse(&heavy, "bo", json!({}));
    table.play(&heavy, "ada", json!({}));
    table.refuse(&heavy, "ada", json!({}));
    assert_eq!(table.answers("ada").pairs().len(), 2);
    table.answer("Middling", "ada");
    assert_eq!(now(&table), json!([0, 4, 0, 1, 0]));
    table.proof();
}

#[test]
fn a_pot_or_a_duty_that_cannot_work_is_not_published() {
    let said = |book: Value| text(refused_publication(&book));
    let words = ["coin", "hand"];
    for (book, why) in [
        (
            stakes(words, json!({"pot": "gone"}), json!({})),
            "choose a pot this book has",
        ),
        (
            stakes(words, json!({"resource": "gone"}), json!({})),
            "choose a value each player has",
        ),
        (
            stakes(words, json!({"grows": 3}), json!({})),
            "this is on or off",
        ),
        (
            stakes(words, json!({}), json!({"by": null})),
            "say which number decides who wins",
        ),
        (
            duties(json!({"steps": []})),
            "say what has to be done for each",
        ),
        (duties(json!({"order": "any"})), "choose who orders them"),
        (duties(json!({"able": lit(3)})), "say when it can be done"),
    ] {
        let found = said(book);
        assert!(found.contains(why), "{why}: {found}");
    }
}
