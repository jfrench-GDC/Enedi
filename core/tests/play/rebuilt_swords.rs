//! The three d20 books, rebuilt from the steps any book can use: one blow each
//! way, then a new turn, against what their earlier rules answered.

use serde_json::{json, Value};

use crate::earlier_rules::*;
use crate::table::*;
use crate::written::*;

struct Swords(Hero);

impl Swords {
    fn fight(game: &str, ada: Value) -> Swords {
        let usual = json!({
            "hp": 900, "max_hp": 900, "ac": 15, "to_hit": 4, "damage": "2d6+3"
        });
        let bo = json!({"id": "bo", "name": "Bo", "hp": 5, "max_hp": 9});
        let thing = foe(json!({"hp": 990, "ac": 16, "to_hit": 2, "damage": "1d8+1"}));
        Swords(Hero::sit(
            game,
            merged(usual, ada),
            json!([bo]),
            json!([thing]),
        ))
    }

    /// The harm one attack does, with both damage dice showing 2 and 5.
    fn blow(&self, dice: &[i64], answers: &[&str]) -> i64 {
        let table = &self.0.table;
        let held = self.0.foe().expect("a foe");
        table.set_out([dice, &[2, 5]].concat());
        table.play_at("ada", "attack-strike", "thing", answers);
        held - self.0.foe().expect("a foe")
    }

    /// The harm the foe does back, with its die showing 6. A new turn follows.
    fn struck(&self, dice: &[i64]) -> i64 {
        let table = &self.0.table;
        let held = self.0.sheet("hp").n();
        table.set_out([dice, &[6]].concat());
        table.play("ada", "foe-turn", &[]);
        table.end_turn();
        held - self.0.sheet("hp").n()
    }
}

/// This much harm, if the earlier roll was a success.
fn harm(old: &Value, much: i64) -> i64 {
    if old.on("success") {
        much
    } else {
        0
    }
}

#[test]
fn every_fifth_edition_roll_ends_as_it_did_before() {
    let fight = Swords::fight(
        "fifth",
        json!({"skills": {"Stealth": 5}, "saves": {"Constitution save": 3}}),
    );
    let odds = [
        ("Neither, or both", None),
        ("Advantage: keep the higher of two dice", Some("advantage")),
        (
            "Disadvantage: keep the lower of two dice",
            Some("disadvantage"),
        ),
    ];
    let damage = |face: i64, more: i64, old: &Value| {
        let how = json!({"modifier": more, "critical": old["level"] == "critical"});
        harm(
            old,
            before_with("engines.fifth.damage", json!([face]), how)["total"].n(),
        )
    };
    // Each target is just missed and just met, and both ends of the die are here.
    for natural in [1, 8, 9, 10, 11, 12, 13, 20] {
        for (words, edge) in odds {
            let _case = in_case(json!([words, natural]));
            let mut dice = vec![natural];
            let mut how = json!({"other": null});
            if let Some(edge) = edge {
                dice.push(11);
                how = json!({"other": 11, edge: true});
            }
            let old = |name: &str, args: Value| {
                before_with(&format!("engines.fifth.{name}"), args, how.clone())
            };
            let was = old("check", json!([natural, 5, 15]));
            assert_eq!(
                fight
                    .0
                    .ends("check", &["Stealth", "Moderate (15)", words], &dice),
                json!({"success": was["success"], "total": was["total"]})
            );
            let was = old("concentration", json!([natural, 3, 24]));
            let now = fight.0.ends("concentrate", &["24 or 25", words], &dice);
            assert_eq!(now["success"], was["success"]);
            let was = old("attack", json!([natural, 4, 16]));
            assert_eq!(fight.blow(&dice, &[words]), damage(7, 3, &was));
            let was = before("engines.fifth.attack", json!([natural, 2, 15]));
            assert_eq!(fight.struck(&[natural]), damage(6, 1, &was));
        }
    }
    fight.0.refused("death-save");
}

#[test]
fn the_fallen_of_the_fifth_edition_hold_on_or_slip_away() {
    let hero = Swords::fight("fifth", json!({"hp": 0})).0;
    hero.table
        .refuses(|| hero.table.play_at("ada", "attack-strike", "thing", &[]));
    hero.refused("revive");
    for natural in [10, 1, 20] {
        let was = before("engines.fifth.death_save", json!([natural]));
        let held = (hero.held("death-saves"), hero.held("death-fails"));
        assert_eq!(
            hero.ends("death-save", &[], &[natural])["success"],
            was["success"]
        );
        if natural < 20 {
            let now = json!([
                hero.held("death-saves") - held.0,
                hero.held("death-fails") - held.1
            ]);
            assert_eq!(
                now,
                json!([was["detail"]["successes"], was["detail"]["failures"]])
            );
        }
    }
    let now = (
        hero.held("hp"),
        hero.held("death-saves"),
        hero.held("death-fails"),
    );
    assert_eq!(now, (1, 0, 0));
}

#[test]
fn every_fourth_edition_roll_ends_as_it_did_before() {
    let fight = Swords::fight("fourth", json!({"skills": {"Arcana": 6}}));
    for natural in 1..=20 {
        let _case = in_case(json!({"natural": natural}));
        let was = before("engines.fourth.skill", json!([natural, 6, 15]));
        assert_eq!(
            fight
                .0
                .ends("skill", &["Arcana", "Tricky (15)"], &[natural]),
            json!({"success": was["success"], "critical": was["level"] == "critical"})
        );
        // A critical hit does the most its dice can.
        let was = before("engines.fourth.attack", json!([natural, 4, 16]));
        let most = was["level"] == "critical";
        assert_eq!(
            fight.blow(&[natural], &[]),
            harm(&was, if most { 12 } else { 7 } + 3)
        );
        let was = before("engines.fourth.attack", json!([natural, 2, 15]));
        let most = was["level"] == "critical";
        assert_eq!(
            fight.struck(&[natural]),
            harm(&was, if most { 8 } else { 6 } + 1)
        );
    }
}

#[test]
fn a_surge_heals_a_quarter_and_runs_out() {
    let hero = Swords::fight(
        "fourth",
        json!({"hp": 5, "max_hp": 30, "surge_value": 7, "surges": 2, "max_surges": 2}),
    )
    .0;
    let was = before("engines.fourth.spend_surge", json!([5, 30, 2]));
    hero.ends("second-wind", &[], &[]);
    assert_eq!(hero.sheet("hp"), was["detail"]["hp"]);
    assert_eq!(hero.sheet("surges"), was["detail"]["surges"]);
    for action in ["second-wind", "breather", "camp"] {
        let _case = in_case(action);
        hero.refused(action);
    }
}

#[test]
fn every_d20_roll_ends_as_it_did_before() {
    let fight = Swords::fight(
        "d20",
        json!({"skills": {"Climb": 5}, "saves": {"Will": 2}, "threat": 19, "multiplier": 3}),
    );
    // The harm of a blow, and the second die that a threat of a critical hit throws.
    let blow = |natural: i64, bonus: i64, armour: i64, how: Value, dice: [i64; 2], worst: i64| {
        let was = before_with(
            "engines.d20sys.attack",
            json!([natural, bonus, armour]),
            how.clone(),
        );
        let threat = was.on("success") && was["detail"].on("threat");
        let multiply = json!({"multiply": if was["level"] == "critical" { worst } else { 1 }});
        let much = before_with("engines.d20sys.damage", json!(dice), multiply)["total"].n();
        let mut thrown = vec![natural];
        thrown.extend(threat.then(|| how["confirm"].n()));
        (thrown, harm(&was, much))
    };
    for natural in [1, 2, 9, 10, 11, 12, 13, 18, 19, 20] {
        let _case = in_case(json!({"natural": natural}));
        let was = before("engines.d20sys.check", json!([natural, 5, 15]));
        let now = fight.0.ends("check", &["Climb", "Tough (15)"], &[natural]);
        assert_eq!(now["success"], was["success"]);
        let was = before("engines.d20sys.save", json!([natural, 2, 15]));
        let now = fight.0.ends("save", &["Will", "Tough (15)"], &[natural]);
        assert_eq!(now["success"], was["success"]);
        for again in [1, 11, 12, 20] {
            let _case = in_case(json!({"again": again}));
            let how = json!({"confirm": again, "threat": 19});
            let (dice, much) = blow(natural, 4, 16, how, [7, 3], 3);
            assert_eq!(fight.blow(&dice, &[]), much);
            let (dice, much) = blow(natural, 2, 15, json!({"confirm": again}), [6, 1], 2);
            assert_eq!(fight.struck(&dice), much);
        }
    }
    let steady = [
        (10, "Take 10: nobody is rushing you"),
        (20, "Take 20: you try until it works"),
    ];
    for (face, words) in steady {
        let was = before("engines.d20sys.take", json!([face, 5, 20]));
        let now = fight
            .0
            .ends("take", &["Climb", words, "Challenging (20)"], &[]);
        assert_eq!(now["success"], was["success"]);
    }
    // Nobody tries a trained skill they never learned.
    fight.0.table.play("ada", "check", &[]);
    let offered = fight.0.labels();
    assert!(offered.has("Hide") && !offered.has("Tumble"), "{offered}");
}

#[test]
fn only_a_quiet_night_heals_in_the_d20_book() {
    let ada = json!({"hp": 5, "max_hp": 9, "level": 3});
    Swords::fight("d20", ada.clone()).0.refused("rest");
    let hero = Hero::alone("d20", ada);
    for hp in [8, 9] {
        hero.ends("rest", &[], &[]);
        assert_eq!(hero.sheet("hp"), hp);
    }
}
