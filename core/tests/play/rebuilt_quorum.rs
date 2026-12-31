//! Quorum and Relay Compact, rebuilt from the steps any book can use: claims in the
//! players' own words, proved from the Ledger and sealed by everyone who plays.

use serde_json::{json, Value};

use crate::earlier_rules::*;
use crate::table::*;
use crate::written::*;

const CARRIER: &str = "The carrier holds at 19.2 kHz";
const BEARING: &str = "The last bearing was 041";
const GUARD: &str = "The guard interval is 12 ms";
const GAP: &str = "Call it an honest gap";
const DRIFT: &str = "Nothing yet: Drift goes up";

/// Ada in the first of these roles, and a seat named for each of the others.
fn sit(game: &str, roles: &[&str]) -> Hero {
    let seat = |role: &str| {
        let is = |name: &str| i64::from(name == role);
        json!({
            "attention": 3, "abilities": {"WIS": 2},
            "composer": is("composer"), "critic": is("critic"), "scout": is("scout")
        })
    };
    let other = |role: &&str| merged(json!({"id": role, "name": title(role)}), seat(role));
    let others = list(roles[1..].iter().map(other));
    Hero::by_the_rules(game, &with_cards(game), seat(roles[0]), others, json!([]))
}

fn all_three() -> Hero {
    sit("quorum", &["composer", "critic", "scout"])
}

/// The book with an adventure's cards in its piles.
fn with_cards(game: &str) -> Value {
    let mut rules = shipped_book(game)["procedures"].clone();
    let piles = json!({"ledger": ["carrier"], "cache": ["bearing", "guard"]});
    for zone in rules["zones"].rows_mut() {
        zone["initial"] = piles.get_or(zone["id"].s(), json!([]));
    }
    rules["cards"] = json!([
        {"id": "carrier", "label": CARRIER},
        {"id": "bearing", "label": BEARING},
        {"id": "guard", "label": GUARD}
    ]);
    rules
}

/// The cards of a pile as Ada sees them, or how many there are.
fn pile(hero: &Hero, name: &str) -> Value {
    let panel = hero.table.panel("ada");
    let row = by_id(&panel["zones"], name);
    match row.get("cards") {
        Some(cards) => list(cards.rows().iter().map(|card| &card["label"])),
        None => row["count"].clone(),
    }
}

fn ends_as(hero: &Hero, who: &str, action: &str, answers: &[&str]) {
    hero.ends_as(who, action, answers, &[], json!({}));
}

#[test]
fn every_retrieve_ends_as_it_did_before() {
    for role in ["composer", "scout"] {
        for face in 1..=6 {
            let _case = in_case(json!([role, face]));
            let hero = sit("quorum", &[role]);
            let bonus = before("engines.quorum.retrieve_bonus", json!([role]));
            let was = before_with(
                "engines.quorum.retrieve",
                json!([face, 4]),
                json!({"bonus": bonus}),
            );
            let now = hero.ends("retrieve", &[], &[face]);
            assert_eq!(now["success"], was["success"]);
            assert_eq!(now["margin"], was["margin"]);
            let found = was.on("success");
            assert_eq!(hero.sheet("attention"), 2);
            assert_eq!(pile(&hero, "cache"), if found { 1 } else { 2 });
            assert_eq!(pile(&hero, "ledger").has(BEARING), found);
        }
    }
}

#[test]
fn everyone_seals_the_same_frame() {
    let hero = all_three();
    let holds = "The carrier still holds";
    let rest = "The rest is static";
    hero.ends(
        "propose",
        &[holds, "Cite a fact on the Ledger", CARRIER],
        &[],
    );
    assert_eq!(pile(&hero, "frame"), json!([holds]));
    assert_eq!(hero.sheet("attention"), 3, "free for the Composer");
    assert_eq!(hero.refused("pass"), "Insufficient Moves left this Pulse");
    ends_as(&hero, "critic", "propose", &[rest, DRIFT]);
    assert_eq!(hero.track("drift"), 1);
    assert_eq!(hero.sheet_of("critic", "attention"), 2);
    hero.table.refuses(|| hero.table.play("scout", "seal", &[]));
    ends_as(&hero, "scout", "cite", &[rest, CARRIER]);
    assert_eq!(hero.track("drift"), 0);
    hero.end_turn();
    hero.ends("seal", &[], &[]);
    ends_as(&hero, "critic", "seal", &[]);
    hero.reload();
    assert_eq!(hero.track("seals"), 2);
    assert!(hero.outcome().is_null());
    // A change to the Frame leaves the earlier seals on a Frame that is gone.
    ends_as(&hero, "scout", "revise", &[rest, "Strike it out"]);
    assert_eq!(hero.track("seals"), 0);
    hero.end_turn();
    for seat in ["ada", "critic", "scout"] {
        assert!(hero.outcome().is_null());
        ends_as(&hero, seat, "seal", &[]);
    }
    assert_eq!(hero.outcome(), "won");
}

#[test]
fn a_challenge_is_answered_or_the_claim_is_struck() {
    let hero = all_three();
    let known = "A, as far as anybody knows";
    hero.ends("propose", &["A", GAP], &[]);
    ends_as(&hero, "scout", "propose", &["B", GAP]);
    ends_as(&hero, "critic", "challenge", &["A"]);
    assert_eq!(pile(&hero, "frame"), json!(["B"]));
    assert_eq!(pile(&hero, "challenged"), json!(["A"]));
    assert_eq!(
        hero.sheet_of("critic", "attention"),
        3,
        "free for the Critic"
    );
    hero.end_turn();
    hero.ends("revise", &["A", "Write it again", known, GAP], &[]);
    assert_eq!(pile(&hero, "frame"), json!(["B", known]));
    ends_as(&hero, "critic", "challenge", &["B"]);
    hero.end_turn();
    let piles = || json!([pile(&hero, "answering"), pile(&hero, "struck")]);
    assert_eq!(piles(), json!([["B"], []]));
    hero.end_turn();
    assert_eq!(piles(), json!([[], ["B"]]));
}

#[test]
fn one_seat_can_play_alone_and_lose_to_drift_or_silence() {
    let hero = all_three();
    hero.ends("propose", &["The carrier still holds", GAP], &[]);
    hero.end_turn();
    hero.ends("seal", &[], &[]);
    assert_eq!(hero.outcome(), "won", "nobody else has taken a move");
    let hero = sit("quorum", &["scout"]);
    hero.ends("peek", &[], &[]);
    assert_eq!(hero.track("drift"), 2);
    assert_eq!(pile(&hero, "cache"), 0);
    assert!(hero.outcome().is_null());
    hero.end_turn();
    hero.ends("propose", &["It was never here", DRIFT], &[]);
    assert_eq!(hero.track("drift"), 3);
    assert_eq!(hero.outcome(), "lost");
    silent(&all_three(), 6);
}

/// Nobody does anything, and after this many Pulses the game is lost.
fn silent(hero: &Hero, pulses: usize) {
    for _ in 0..pulses {
        assert!(hero.outcome().is_null());
        hero.end_turn();
    }
    assert_eq!(hero.outcome(), "lost");
}

#[test]
fn words_are_asked_for_kept_and_measured() {
    let hero = all_three();
    hero.table.play("ada", "propose", &[]);
    let asks = |who: &str| -> Vec<Value> {
        let panel = hero.table.panel(who);
        panel["actions"]
            .rows()
            .iter()
            .filter(|row| row["write"].truthy())
            .cloned()
            .collect()
    };
    let asked = asks("ada")[0].clone();
    assert_eq!(asked["label"], "What do you claim?");
    assert_eq!(asked["write"], 200);
    assert_eq!(asks("critic"), Vec::<Value>::new());
    hero.table.reload();
    let send = |words: Value| {
        let more = json!({"text": words, "command_id": format!("said {words}")});
        hero.table.act("ada", asked["id"].s(), more)
    };
    let refused = [
        (Value::Null, "Write something first"),
        (json!("  "), "Write something first"),
        (json!("x".repeat(201)), "Write at most 200 characters"),
    ];
    for (words, reason) in refused {
        let _case = in_case(&words);
        assert_eq!(hero.table.refuses(|| send(words)), reason);
    }
    send(json!("  <b>Tide & time</b> "));
    let panel = hero.table.panel("ada");
    let gap = panel["actions"]
        .rows()
        .iter()
        .find(|row| row["label"] == GAP);
    hero.table.act(
        "ada",
        gap.expect("the gap")["id"].s(),
        json!({"command_id": "gap"}),
    );
    assert_eq!(pile(&hero, "frame"), json!(["<b>Tide & time</b>"]));
}

/// Relay Compact has the same moves with other prices, one seal to win, and
/// nothing left open.
#[test]
fn relay_compacts_prices_seals_and_limits_are_its_own() {
    let hero = sit("relay-compact", &["scout", "critic"]);
    let holds = "The bearing holds";
    hero.ends("propose", &[holds, GAP], &[]);
    assert_eq!(hero.sheet("attention"), 2, "3, and 2 less for the Scout");
    hero.refused("retrieve");
    hero.end_turn();
    hero.ends("retrieve", &[], &[2]);
    assert_eq!(hero.sheet("attention"), 0);
    assert_eq!(pile(&hero, "cache"), 1);
    ends_as(&hero, "critic", "challenge", &[holds]);
    hero.end_turn();
    ends_as(
        &hero,
        "critic",
        "propose",
        &["Nothing else is certain", GAP],
    );
    hero.refused("seal");
    hero.ends("cite", &[holds, BEARING], &[]);
    hero.end_turn();
    hero.ends("seal", &[], &[]);
    assert_eq!(hero.track("pulses"), 3);
    assert_eq!(hero.outcome(), "won");
}

#[test]
fn two_points_of_drift_or_four_pulses_lose_relay_compact() {
    let hero = sit("relay-compact", &["scout"]);
    hero.ends("peek", &[], &[]);
    assert_eq!(hero.outcome(), "lost");
    silent(&sit("relay-compact", &["scout"]), 4);
}
