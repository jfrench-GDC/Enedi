//! The games that throw a handful of dice, rebuilt from the steps any book can use:
//! sixes counted and pushed, the best die of a few, matching dice, and ten-sided pools.

use serde_json::{json, Value};

use crate::earlier_rules::*;
use crate::table::*;
use crate::written::*;

const LET: &str = "No, let it stand";

/// Attribute and skill in six-sided dice, sixes counted, one push.
fn year_zero(others: Value, foes: Value) -> Hero {
    let ada = json!({
        "hp": 4, "max_hp": 4,
        "attributes": {"Strength": 3, "Agility": 2, "Wits": 3, "Empathy": 2},
        "skills": {"Fight": 2, "Move": 1, "Heal": 1, "Scout": 0}
    });
    Hero::sit("year-zero", ada, others, foes)
}

#[test]
fn every_year_zero_roll_ends_as_it_did_before() {
    let hero = year_zero(json!([]), json!([]));
    for faces in handfuls(&[1, 5, 6], 3) {
        for (words, need) in [("One", 1), ("Two", 2), ("Three", 3)] {
            let _case = in_case(json!([faces, need]));
            let was = before_with("engines.pool.roll", json!([faces]), json!({"need": need}));
            let mut answers = vec!["Move", "Agility", "Neither", words];
            if faces != [6, 6, 6] {
                answers.push(LET);
            }
            let now = hero.ends("test", &answers, &faces);
            assert_eq!(now["success"], was["success"]);
            assert_eq!(now["hits"], was["total"]);
        }
    }
}

const PUSH: &str = "Yes, roll every die that is not a 6 again";

#[test]
fn a_push_keeps_every_six_and_rolls_the_rest() {
    let hero = year_zero(json!([]), json!([]));
    let throws: [(&[i64], &[i64]); 3] = [
        (&[6, 2, 3], &[6, 1]),
        (&[1, 2, 3], &[1, 2, 4]),
        (&[6, 6, 1], &[6]),
    ];
    for (faces, again) in throws {
        let _case = in_case(json!([faces, again]));
        let sixes = faces.iter().filter(|face| **face == 6).count();
        let kept = [vec![6; sixes], again.to_vec()].concat();
        let was = before_with("engines.pool.roll", json!([kept]), json!({"need": 2}));
        let answers = ["Move", "Agility", "Neither", "Two", PUSH];
        let now = hero.ends("test", &answers, &[faces, again].concat());
        assert_eq!(now["success"], was["success"]);
        assert_eq!(now["hits"], was["total"]);
    }
    // Two dice taken from a pool of two leave nothing to roll, which is a failure.
    let answers = ["No skill fits", "Agility", "Very hard (−2 dice)", "One"];
    assert_eq!(hero.ends("test", &answers, &[])["success"], false);
}

#[test]
fn a_year_zero_fight_is_dodged_pushed_and_tended() {
    let bo = json!({"id": "bo", "name": "Bo", "hp": 4, "max_hp": 4});
    let hero = year_zero(
        json!([bo]),
        json!([foe(json!({"hp": 4, "numbers": {"dice": 3}}))]),
    );
    let blow = [
        "Up close: Strength and Fight",
        "A heavy weapon (2 harm)",
        PUSH,
    ];
    hero.strikes(&blow, &[1, 2, 3, 4, 6, 6, 1, 1, 1]);
    assert_eq!(hero.foe(), Some(1), "two sixes and a heavy weapon");
    hero.ends("foe-turn", &["Take it"], &[6, 6, 1]);
    assert_eq!(hero.sheet("hp"), 2);
    hero.end_turn();
    hero.ends("foe-turn", &["Dodge", LET], &[6, 1, 1, 6, 2, 3]);
    assert_eq!(hero.sheet("hp"), 2, "as many sixes as the blow");
    hero.end_turn();
    hero.ends("foe-turn", &["Dodge", LET], &[6, 6, 1, 6, 2, 3]);
    assert_eq!(hero.sheet("hp"), 0);
    hero.refused("test");
}

#[test]
fn wounds_are_tended_but_never_past_whole() {
    let bo = json!({
        "id": "bo", "name": "Bo", "hp": 3, "max_hp": 4, "attributes": {"Empathy": 2}, "skills": {}
    });
    let hero = year_zero(json!([bo]), json!([]));
    hero.ends_at("bo", "tend", &["Neither"], &[6, 6, 6]);
    assert_eq!(hero.sheet_of("bo", "hp"), 4);
}

/// The best die of a few, position and effect, and stress that buys nearly everything.
fn forged(stress: i64, others: Value, foes: Value) -> Hero {
    let ada = json!({
        "actions": {"Skirmish": 2, "Hunt": 1, "Prowl": 1, "Sway": 0},
        "attributes": {"Insight": 1, "Prowess": 2, "Resolve": 0},
        "stress": stress, "trauma": 0, "harm": {"Level 1": 0, "Level 2": 0, "Level 3": 0}
    });
    Hero::sit("fitd", ada, others, foes)
}

fn fitd(name: &str, args: Value, how: Value) -> Value {
    before_with(&format!("engines.fitd.{name}"), args, how)
}

const FORGED_LEVELS: [&str; 4] = ["failure", "partial", "success", "critical"];

#[test]
fn every_forged_roll_ends_as_it_did_before() {
    let hero = forged(0, json!([]), json!([]));
    let effects = [
        ("Limited effect", "limited"),
        ("Standard effect", "standard"),
        ("Great effect", "great"),
    ];
    for (skill, dots) in [("Skirmish", 2), ("Hunt", 1), ("Sway", 0)] {
        for (words, effect) in effects {
            for faces in handfuls(&[1, 3, 4, 6], if dots == 1 { 1 } else { 2 }) {
                let _case = in_case(json!([skill, faces, effect]));
                let how = json!({"rating": dots, "effect": effect});
                let was = fitd("action_roll", json!([faces]), how);
                let mut answers = vec![skill, "Risky", words, "No"];
                if was.on("success") {
                    answers.push("No, something else");
                }
                let now = hero.ends("act", &answers, &faces);
                assert_eq!(now["success"], was["success"]);
                assert_eq!(FORGED_LEVELS[now["level"].n() as usize], was["level"]);
                if was.on("success") {
                    assert_eq!(now["ticks"], was["detail"]["clock_ticks"]);
                }
            }
        }
    }
}

#[test]
fn resisting_and_pushing_cost_stress_until_a_trauma() {
    let hero = forged(6, json!([{"id": "bo", "name": "Bo"}]), json!([]));
    let now = || json!([hero.sheet("stress"), hero.sheet("trauma")]);
    let after = |stress: i64, cost: i64| {
        let held = fitd("apply_stress", json!([stress, cost]), json!({}));
        json!([held["stress"], held["trauma"]])
    };
    let mut stress = 6;
    let rolls: [(&str, i64, &[i64]); 4] = [
        ("Prowess", 2, &[6, 6]),
        ("Prowess", 2, &[2, 5]),
        ("Insight", 1, &[6]),
        ("Resolve", 0, &[5, 4]),
    ];
    for (name, rating, faces) in rolls {
        let _case = in_case(json!([name, faces]));
        let was = fitd("resistance_roll", json!([faces]), json!({"rating": rating}));
        let was = &was["detail"];
        let cost = if was.on("stress") {
            was["stress"].n()
        } else {
            -was["clear"].n()
        };
        hero.ends("resist", &[name], faces);
        let held = after(stress, cost);
        assert_eq!(now(), held);
        stress = held[0].n();
    }
    let answers = [
        "Hunt",
        "Desperate (you mark experience)",
        "Standard effect",
        "Push yourself (2 stress)",
    ];
    hero.ends("act", &answers, &[1, 2]);
    let cost = fitd("stress_cost", json!(["push"]), json!({})).n();
    assert_eq!(now(), after(stress, cost));
    assert_eq!(hero.sheet("trauma"), 1);
    hero.refused("act");
    hero.ends("return", &[], &[]);
    hero.ends("fortune", &["No dice"], &[4, 6]);
}

#[test]
fn harm_is_marked_at_its_level_or_worse() {
    let thing = foe(json!({"hp": 9, "numbers": {"hurts": 2}}));
    let hero = forged(0, json!([]), json!([thing]));
    hero.strikes(&["Skirmish", "Risky", "Great effect", "No"], &[6, 6]);
    assert_eq!(hero.foe(), Some(5), "a critical great effect fills four");
    let take: &[&str] = &["Take it"];
    let resist: &[&str] = &["Resist: the harm is one level less, for stress", "Prowess"];
    let blows: [(&[&str], &[i64], [i64; 3]); 4] = [
        (take, &[], [0, 1, 0]),
        (resist, &[6, 2], [1, 1, 0]),
        (take, &[], [1, 2, 0]),
        (take, &[], [1, 2, 1]),
    ];
    for (answers, dice, held) in blows {
        hero.ends("foe-turn", answers, dice);
        assert_eq!(list(hero.sheet("harm").pairs().values()), json!(held));
        hero.end_turn();
    }
    // Harm takes a die and a step of effect, and the third level needs help.
    hero.strikes(
        &["Skirmish", "Risky", "Standard effect", "A friend helps you"],
        &[4, 1],
    );
    assert_eq!(hero.foe(), Some(4));
    hero.table.play("ada", "foe-turn", take);
    assert_eq!(hero.outcome(), "lost");
}

/// Matching dice: how many is how hard, how high is where.
fn one_roll(foes: Value) -> Hero {
    let ada = json!({
        "hp": 34, "max_hp": 34,
        "skills": {"Fight": 5, "Parry": 4, "Sight": 1},
        "stats": {"Body": 3, "Coordination": 2},
        "locations": {
            "Head (10)": 4, "Torso (7–9)": 10, "Right arm (5–6)": 5, "Left arm (3–4)": 5,
            "Right leg (2)": 5, "Left leg (1)": 5
        }
    });
    Hero::sit("ore", ada, json!([]), foes)
}

#[test]
fn every_one_roll_ends_as_it_did_before() {
    let hero = one_roll(json!([]));
    let throws = [
        [1, 1, 1, 9, 9],
        [2, 2, 9, 9, 5],
        [1, 2, 3, 4, 5],
        [10, 10, 10, 10, 10],
        [3, 3, 5, 5, 5],
    ];
    for faces in throws {
        for (words, need) in [("Any set", 0), ("At least 5", 5), ("At least 9", 9)] {
            let _case = in_case(json!([faces, need]));
            let was = before_with(
                "engines.ore.resolve",
                json!([faces]),
                json!({"difficulty": need}),
            );
            let now = hero.ends("test", &["Fight", words, "No"], &faces);
            assert_eq!(now["success"], was["success"]);
            assert_eq!(now["width"], was["total"]);
            assert_eq!(now["height"], was["natural"]);
        }
    }
    let answers = ["Sight", "Any set", "Badly (three dice less)"];
    assert_eq!(hero.ends("test", &answers, &[])["success"], false);
}

#[test]
fn wounds_fill_boxes_as_they_did_before() {
    let blows = [("shock", 3), ("killing", 2), ("shock", 7)];
    for first in blows {
        for second in blows {
            let _case = in_case(json!([first, second]));
            let hero = one_roll(json!([]));
            let mut map = before("engines.ore.empty_locations", json!([]));
            for (kind, amount) in [first, second] {
                map = before(
                    &format!("engines.ore.apply_{kind}"),
                    json!([map, "Left leg", amount]),
                );
                let words = match kind {
                    "shock" => "Shock: bruises and lost breath",
                    _ => "Killing: blood and broken bones",
                };
                hero.ends("wound", &["Left leg", words, &amount.to_string()], &[]);
            }
            let leg = &map["Left leg"];
            let values = hero.table.session()["values"].clone();
            let kept = |kind: &str| values.get_or(&cell("ada", &format!("{kind}.Left leg (1)")), 0);
            assert_eq!(
                34 - hero.sheet("hp").n(),
                leg["shock"].n() + leg["killing"].n()
            );
            assert_eq!(kept("shock"), leg["shock"]);
            assert_eq!(kept("killing"), leg["killing"]);
        }
    }
}

#[test]
fn a_parry_takes_dice_out_of_the_blow() {
    let hero = one_roll(json!([foe(
        json!({"hp": 6, "numbers": {"dice": 4, "deadly": 1}})
    )]));
    hero.strikes(
        &["Fight", "A blade or a bow (+1 harm)", "No"],
        &[4, 4, 4, 1, 2],
    );
    assert_eq!(hero.foe(), Some(2));
    for parry in [[8, 8, 1, 2], [7, 7, 1, 2], [9, 9, 9, 9]] {
        let _case = in_case(json!(parry));
        let left = hero.sheet("hp").n();
        // Only a set as high as the blow takes dice out of it.
        let sets = before("engines.ore.sets_from", json!([parry]));
        let known = sets.rows().iter().find(|set| set[1].n() >= 8);
        let known = known.map_or(0, |set| set[0].n());
        let how = json!({"count": known});
        let after = before_with("engines.ore.knock_die", json!([[[3, 8]], 8]), how);
        hero.ends(
            "foe-turn",
            &["Parry or dodge", "Parry"],
            &[&[8, 8, 8, 1], &parry[..]].concat(),
        );
        let harm = if after.truthy() { after[0][0].n() } else { 0 };
        assert_eq!(left - hero.sheet("hp").n(), harm);
        hero.end_turn();
    }
    hero.ends("foe-turn", &["Take it"], &[10, 10, 10, 10]);
    assert_eq!(hero.outcome(), "lost", "a head has four boxes");
}

const BOOKS: [&str; 3] = ["storyteller", "world-of-darkness", "vampire-masquerade"];

/// Ten-sided pools in three books. Ones cancel, wounds take dice, and only the
/// vampire has blood.
fn storyteller(game: &str, more: Value, foes: Value) -> Hero {
    let mut ada = json!({
        "hp": 7, "max_hp": 7, "willpower": 5, "max_willpower": 5, "humanity": 7,
        "virtues": {"Courage": 2},
        "attributes": {"Strength": 3, "Dexterity": 2, "Stamina": 2, "Wits": 2},
        "skills": {"Athletics": 1, "Brawl": 1, "Firearms": 3}
    });
    if game == "vampire-masquerade" {
        ada.update(json!({"blood": 9, "max_blood": 10, "disciplines": {"Fortitude": 1}}));
    }
    Hero::sit(game, merged(ada, more), json!([]), foes)
}

const TOLD_LEVELS: [&str; 5] = ["botch", "fail", "marginal", "complete", "exceptional"];

#[test]
fn every_storyteller_roll_ends_as_it_did_before() {
    let throws = [[1, 1, 5], [1, 6, 10], [2, 3, 5], [6, 7, 8], [1, 1, 10]];
    for game in BOOKS {
        let hero = storyteller(game, json!({"willpower": 0}), json!([]));
        for faces in throws {
            for (words, hard) in [("Standard (6)", 6), ("Difficult (8)", 8)] {
                let _case = in_case(json!([game, faces, hard]));
                let how = json!({"difficulty": hard});
                let was = before_with("engines.storyteller.roll", json!([faces]), how);
                let now = hero.ends("test", &["Dexterity", "Athletics", words], &faces);
                assert_eq!(now["success"], was["success"]);
                assert_eq!(TOLD_LEVELS[now["level"].n() as usize], was["level"]);
                assert_eq!(now["net"], was["total"]);
            }
        }
    }
}

#[test]
fn willpower_and_wounds_change_a_roll_as_before() {
    let cases: [(i64, &[i64]); 4] = [(0, &[1, 1, 5, 3]), (2, &[6, 6, 1]), (4, &[1, 7]), (6, &[])];
    for (marked, faces) in cases {
        let _case = in_case(json!({"marked": marked}));
        let hero = storyteller("storyteller", json!({"hp": 7 - marked}), json!([]));
        let less = before("engines.storyteller.health_penalty", json!([marked])).n();
        assert_eq!((4 + less).max(0), faces.len() as i64);
        let how = json!({"extra_successes": 1});
        let was = before_with("engines.storyteller.roll", json!([faces]), how);
        let now = hero.ends(
            "test",
            &["Strength", "Athletics", "Standard (6)", "Yes"],
            faces,
        );
        assert_eq!(TOLD_LEVELS[now["level"].n() as usize], was["level"]);
        assert_eq!(now["net"], was["total"]);
        assert_eq!(hero.sheet("willpower"), 4);
    }
    let hero = storyteller("storyteller", json!({}), json!([]));
    let was = before("engines.storyteller.initiative", json!([7, 2, 2]));
    assert_eq!(hero.ends("initiative", &[], &[7])["total"], was);
}

#[test]
fn a_storyteller_fight_is_soaked_and_dodged() {
    let thing = foe(json!({"hp": 9, "numbers": {"dice": 3, "soak": 1}}));
    let hero = storyteller(
        "vampire-masquerade",
        json!({"willpower": 0}),
        json!([thing]),
    );
    // Five dice hit twice; a pistol's four and one more do three; the hunter soaks one.
    hero.strikes(
        &[
            "From a distance: Dexterity and Firearms",
            "A pistol (4 dice)",
        ],
        &[6, 6, 2, 3, 4, 7, 7, 7, 2, 2, 9],
    );
    assert_eq!(hero.foe(), Some(7));
    hero.ends("foe-turn", &["Soak it: Stamina"], &[6, 7, 8, 6, 2, 3]);
    assert_eq!(
        hero.sheet("hp"),
        5,
        "three less the one that Stamina and Fortitude take"
    );
    hero.end_turn();
    hero.ends("foe-turn", &["Take it"], &[6, 2, 2]);
    assert_eq!(hero.sheet("hp"), 4, "the last soak is spent");
    hero.end_turn();
    hero.ends(
        "foe-turn",
        &["Dodge: Dexterity and Athletics"],
        &[6, 2, 2, 8, 9],
    );
    assert_eq!(hero.sheet("hp"), 4);
    hero.ends("mend", &[], &[]);
    assert_eq!(
        json!([hero.sheet("hp"), hero.sheet("blood")]),
        json!([5, 8])
    );
}

#[test]
fn blood_is_only_in_the_vampires_book() {
    for game in BOOKS {
        let _case = in_case(game);
        let hero = storyteller(game, json!({"hp": 5}), json!([]));
        let vampire = game == "vampire-masquerade";
        assert_eq!(hero.table.offers("ada").has("feed"), vampire);
        hero.ends("mend", &[], &[]);
        assert_eq!(hero.sheet("hp"), 6);
        if vampire {
            hero.ends("feed", &["7"], &[]);
            assert_eq!(hero.sheet("blood"), 10);
        }
    }
}
