//! Two games of ratings and spent points, rebuilt from the steps any book can use:
//! three dice at or under a number, and one die with points behind it.

use serde_json::{json, Value};

use crate::earlier_rules::*;
use crate::table::*;
use crate::written::*;

fn three(others: Value, foes: Value) -> Hero {
    let ada = json!({
        "hp": 11, "max_hp": 11, "fp": 10, "max_fp": 10,
        "skills": {"Knife": 14, "Broadsword": 16, "Stealth": 9},
        "attributes": {"ST": 12, "DX": 13, "IQ": 10, "HT": 11}, "damage": "1d6",
        "stats": {"Will": 10, "Per": 12, "Dodge": 9, "Parry": 11, "DR": 2},
        "thrust_dice": 1, "thrust_more": -1, "swing_dice": 1, "swing_more": 2
    });
    Hero::sit("gurps", ada, others, foes)
}

const USUAL: &str = "As usual";

/// Three dice, by how much, and the levels between.
#[test]
fn every_gurps_roll_ends_as_it_did_before() {
    let levels = ["critical-fail", "fail", "success", "critical"];
    let hero = three(json!([]), json!([]));
    let throws = [
        [1, 1, 2],
        [1, 2, 2],
        [2, 2, 2],
        [3, 3, 3],
        [3, 3, 4],
        [4, 4, 6],
        [5, 6, 6],
        [6, 6, 6],
    ];
    for (skill, rating) in [("Stealth", 9), ("Knife", 14), ("Broadsword", 16)] {
        for dice in throws {
            for (ease, more) in [(USUAL, 0), ("Very hard (−6)", -6)] {
                let _case = in_case(json!([skill, dice, ease]));
                let was = before("engines.gurps.success_roll", json!([dice, rating + more]));
                let now = hero.ends("skill", &[skill, ease, "No"], &dice);
                assert_eq!(now["success"], was["success"]);
                assert_eq!(levels[now["level"].n() as usize], was["level"]);
                assert_eq!(now["margin"], was["margin"]);
            }
        }
    }
}

#[test]
fn a_gurps_contest_goes_to_the_larger_margin() {
    let bo = json!({"id": "bo", "name": "Bo", "hp": 9, "skills": {"Knife": 12}, "attributes": {}});
    let hero = three(json!([bo]), json!([]));
    let throws = [
        ([3, 3, 4], [3, 3, 3]),
        ([3, 3, 3], [3, 3, 4]),
        ([5, 5, 5], [6, 5, 5]),
        ([6, 5, 5], [3, 3, 3]),
    ];
    for (mine, theirs) in throws {
        let _case = in_case(json!([mine, theirs]));
        let was = before("engines.gurps.contest", json!([mine, 14, theirs, 12]));
        let dice = [mine, theirs].concat();
        let now = hero.ends("versus", &["Knife", "Trained (12)"], &dice);
        assert_eq!(now["success"], was["success"]);
        let now = hero.ends_at("bo", "oppose", &["Knife"], &dice);
        assert_eq!(now["success"], was["success"]);
    }
}

#[test]
fn extra_effort_costs_fatigue() {
    let hero = three(json!([]), json!([]));
    let now = hero.ends(
        "skill",
        &["Stealth", USUAL, "Spend 2 fatigue (+2)"],
        &[3, 4, 4],
    );
    assert_eq!(now["success"], true);
    assert_eq!(hero.sheet("fp"), 8);
}

#[test]
fn a_gurps_blow_is_dodged_or_wounds_past_the_armour() {
    let numbers = json!({"skill-level": 12, "dodge": 9, "armour": 3});
    let thing = foe(json!({"hp": 60, "numbers": numbers, "damage": "1d6+2"}));
    let hero = three(json!([]), json!([thing]));
    let blows = [
        ("Knife, stabbing (thrust)", -1, "imp"),
        ("Sword or axe, cutting (swing +1)", 3, "cut"),
        ("Club or staff (swing +1)", 3, "cr"),
    ];
    let foe = || hero.foe().expect("a foe");
    for (weapon, more, wound) in blows {
        for face in [1, 4, 6] {
            let _case = in_case(json!([weapon, face]));
            let was = foe();
            hero.strikes(&[weapon, "Knife", USUAL], &[4, 4, 4, 5, 5, 5, face]);
            let old = before(
                "engines.gurps.damage_after_dr",
                json!([face + more, 3, wound]),
            );
            assert_eq!(was - foe(), old["total"].n());
            hero.table.set_out([6, 6, 6]);
            hero.table.play("ada", "foe-turn", &[]);
            hero.end_turn();
        }
    }
    let was = foe();
    hero.strikes(&["Rifle (5d)", "Untrained", USUAL], &[3, 3, 3, 3, 3, 3]);
    assert_eq!(foe(), was, "it steps aside");
    let answers: [(&[i64], &str, i64); 4] = [
        (&[4, 4, 4, 6], "Take it", 6),
        (&[4, 4, 4, 3, 3, 3], "Dodge", 0),
        (&[4, 4, 4, 5, 5, 5, 1], "Parry", 1),
        (&[1, 1, 1, 3, 3, 3, 5], "Dodge", 5),
    ];
    for (dice, answer, lost) in answers {
        let _case = in_case(json!([answer, dice]));
        let was = hero.sheet("hp").n();
        hero.ends("foe-turn", &[answer], dice);
        assert_eq!(was - hero.sheet("hp").n(), lost);
        hero.end_turn();
    }
}

#[test]
fn the_wounded_fight_on_below_nought_while_they_hold_on() {
    let thing = foe(json!({"hp": 60, "numbers": {"skill-level": 12}, "damage": "4d6"}));
    let hero = three(json!([]), json!([thing]));
    hero.ends("foe-turn", &["Take it"], &[4, 4, 4, 4, 4, 4, 3]);
    assert_eq!(hero.sheet("hp"), -2);
    assert_eq!(hero.ends("hold-on", &[], &[3, 4, 4])["success"], true);
    hero.reload();
    hero.end_turn();
    let now = hero.ends("skill", &["Stealth", USUAL, "No"], &[3, 3, 4]);
    assert_eq!(now["success"], false);
    assert!(hero.outcome().is_null());
}

#[test]
fn who_cannot_hold_on_is_out() {
    let hero = three(json!([]), json!([]));
    hero.table.edit_sheet("ada", json!({"hp": -11}));
    assert_eq!(hero.ends("hold-on", &[], &[4, 4, 4])["success"], false);
    assert_eq!(hero.outcome(), "lost");
    hero.refused("skill");
}

/// Clues without a roll, points spent on one die, and two tracks that run below nought.
fn detective(foes: Value) -> Hero {
    let general = json!({"Scuffling": 6, "First Aid": 3, "Filch": 4, "Health": 7, "Stability": 5});
    let clues = json!({"Law": 2, "Flattery": 1});
    let ada = json!({
        "hp": 7, "max_hp": 7, "stability": 5, "general": general, "general_pool": general,
        "investigative": clues, "clue_pool": clues, "damage": "1d6"
    });
    Hero::sit("gumshoe", ada, json!([]), foes)
}

fn points(paid: i64) -> String {
    if paid == 0 {
        "None".into()
    } else {
        paid.to_string()
    }
}

#[test]
fn a_clue_needs_no_dice_and_points_buy_more() {
    let hero = detective(json!([]));
    let now = hero.ends("clue", &["Law", "No, just what it shows"], &[]);
    assert_eq!(now, json!({"success": true, "extra": false}));
    let now = hero.ends("clue", &["Law", "Spend 2"], &[]);
    assert_eq!(now, json!({"success": true, "extra": true}));
    assert_eq!(hero.sheet("clue_pool")["Law"], 0);
    hero.table.play("ada", "clue", &["Law"]);
    assert!(!hero.labels().has("Spend 1"));
}

#[test]
fn every_gumshoe_roll_ends_as_it_did_before() {
    for (words, target) in [
        ("Trivial (2)", 2),
        ("Usual (4)", 4),
        ("Nearly impossible (8)", 8),
    ] {
        let hero = detective(json!([]));
        for paid in [0, 2] {
            for face in [1, 2, 4, 6] {
                let _case = in_case(json!([words, paid, face]));
                if hero.sheet("general_pool")["Filch"].n() < paid {
                    hero.ends("fresh-start", &[], &[]);
                }
                let was = before("engines.gumshoe.test", json!([face, paid, target]));
                let now = hero.ends("test", &["Filch", words, &points(paid)], &[face]);
                assert_eq!(now["success"], was["success"]);
                assert_eq!(now["margin"], was["margin"]);
            }
        }
    }
}

#[test]
fn a_contest_goes_on_until_somebody_fails() {
    let hero = detective(json!([]));
    // Each throw with the points behind it: mine, then theirs.
    type Throws = &'static [[i64; 2]];
    let cases: [(Throws, Throws); 4] = [
        (&[[3, 0]], &[]),
        (&[[4, 0]], &[[2, 1]]),
        (&[[2, 2], [3, 0]], &[[3, 1]]),
        (&[[5, 0], [4, 0]], &[[6, 1], [1, 1]]),
    ];
    for (mine, theirs) in cases {
        let _case = in_case(json!([mine, theirs]));
        let was = before("engines.gumshoe.contest", json!([mine, theirs]));
        let turns = (0..mine.len()).flat_map(|at| [mine.get(at), theirs.get(at)]);
        let dice: Vec<i64> = turns.flatten().map(|[die, _]| *die).collect();
        let paid: Vec<String> = mine.iter().map(|[_, paid]| points(*paid)).collect();
        let mut answers = vec!["Filch", "They spend 1 each time"];
        answers.extend(paid.iter().map(String::as_str));
        let now = hero.ends("contest", &answers, &dice);
        assert_eq!(now["success"], was["level"] == "a");
    }
}

#[test]
fn a_shaken_mind_and_a_wounded_body_go_by_their_ladders() {
    let thing = foe(json!({"hp": 9, "numbers": {"threshold": 4, "fighting": 2}, "damage": "1d6"}));
    let hero = detective(json!([thing]));
    let level = |name: &str, now: i64| {
        before(&format!("engines.gumshoe.{name}"), json!([now]))["level"].clone()
    };
    for (now, mind) in [(-1, "shaken"), (-7, "blasted")] {
        hero.ends("steady", &["The unnatural, seen plainly (6)", "None"], &[1]);
        assert_eq!(hero.sheet("stability"), now);
        assert_eq!(level("stability_ladder", now), mind);
        assert!(hero.told().has(mind));
    }
    hero.ends("foe-turn", &[], &[2, 6]);
    hero.end_turn();
    hero.ends("foe-turn", &[], &[4, 6]);
    hero.end_turn();
    assert_eq!(hero.sheet("hp"), -5);
    assert_eq!(level("health_ladder", -5), "hurt");
    hero.strikes(&["Scuffling", "Heavy gun (+1)", "None"], &[4]);
    assert_eq!(hero.foe(), Some(9), "one harder while hurt");
    hero.ends("foe-turn", &[], &[5, 6]);
    assert_eq!(hero.sheet("hp"), -11);
    assert_eq!(level("health_ladder", -11), "seriously_wounded");
    hero.refused("test");
}

#[test]
fn a_blow_adds_what_the_weapon_does() {
    let thing = foe(json!({"hp": 9, "numbers": {"threshold": 4, "fighting": 0}, "damage": "1d6"}));
    let hero = detective(json!([thing]));
    let mut left = 9;
    let blows = [
        ("Heavy gun (+1)", 1, 6),
        ("Fist or foot (−2)", -2, 6),
        ("Knife or club (−1)", -1, 5),
    ];
    for (weapon, more, face) in blows {
        hero.strikes(&["Scuffling", weapon, "1"], &[3, face]);
        left -= before("engines.gumshoe.damage", json!([face, more]))["total"].n();
        assert_eq!(hero.foe(), (left > -6).then_some(left));
        if left > -6 {
            hero.table.set_out([1]);
            hero.table.play("ada", "foe-turn", &[]);
            hero.end_turn();
        }
    }
}
