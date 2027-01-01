//! Two rulebooks that share one kind of roll, rebuilt from the steps any book can
//! use and played on the ratings their sheets hold.

use serde_json::{json, Value};

use crate::earlier_rules::*;
use crate::table::*;
use crate::written::*;

const LEVELS: [&str; 6] = ["fumble", "fail", "regular", "hard", "extreme", "critical"];
const NEITHER: &str = "Neither, or both";
const REGULAR: &str = "Regular: your rating or less";
const NEEDS: [(&str, &str); 3] = [
    ("regular", REGULAR),
    ("hard", "Hard: half your rating or less"),
    ("extreme", "Extreme: a fifth of your rating or less"),
];

fn edge(dice: i64) -> &'static str {
    match dice {
        0 => NEITHER,
        1 => "A bonus die: keep the lower tens",
        -2 => "Two penalty dice",
        other => panic!("no words for {other} dice"),
    }
}

fn old(name: &str, args: Value) -> Value {
    before(&format!("engines.brp.{name}"), args)
}

fn sit(game: &str, foes: Value, ada: Value) -> Hero {
    let usual = json!({
        "hp": 60, "max_hp": 60, "sanity": 50, "luck": 45, "magic_points": 3, "max_magic_points": 9,
        "build": 1,
        "skills": {
            "Dodge": 40, "Fighting (Axe)": 60, "First Aid": 30, "Stealth": 25,
            "Firearms (Handgun)": 45
        },
        "characteristics": {"INT": 70, "CON": 55}
    });
    let bo = json!({
        "id": "bo", "name": "Bo", "hp": 5, "max_hp": 9, "sanity": 40, "skills": {"Stealth": 50}
    });
    Hero::sit(game, merged(usual, ada), json!([bo]), foes)
}

fn usual() -> Hero {
    sit("coc7", json!([]), json!({}))
}

/// The two dice that show this number.
fn two(face: i64) -> [i64; 2] {
    [face / 10, face % 10].map(|digit| if digit == 0 { 10 } else { digit })
}

#[test]
fn every_percentile_roll_ends_as_it_did_before() {
    let hero = usual();
    let mut cases: Vec<(&str, i64, Vec<i64>, i64, i64)> = vec![];
    for face in [1, 5, 6, 12, 13, 25, 95, 96] {
        cases.push(("Stealth", 25, vec![face / 10], face % 10, 0));
    }
    let axe = [
        (vec![9], 6, 0),
        (vec![0], 0, 0),
        (vec![6], 0, 0),
        (vec![7, 1], 2, 1),
        (vec![1, 3, 5], 9, -2),
    ];
    for (tens, units, more) in axe {
        cases.push(("Fighting (Axe)", 60, tens, units, more));
    }
    for ((skill, rating, tens, units, more), (need, words)) in
        cases.into_iter().zip(NEEDS.into_iter().cycle())
    {
        let _case = in_case(json!([skill, tens, units, need]));
        let extra = json!({"bonus": more.max(0), "penalty": (-more).max(0)});
        let kept = before_with("engines.brp.choose_tens", json!([tens]), extra);
        let face = old("percentile", json!([kept, units]));
        let was = old("resolve", json!([face, rating, need]));
        let dice = [tens, vec![units]].concat();
        let dice: Vec<i64> = dice
            .iter()
            .map(|digit| if *digit == 0 { 10 } else { *digit })
            .collect();
        let mut answers = vec![skill, words, edge(more)];
        if was["level"] == "fail" {
            answers.push("Leave it there");
        }
        let now = hero.ends("skill", &answers, &dice);
        assert_eq!(now["success"], was["success"]);
        assert_eq!(LEVELS[now["level"].n() as usize], was["level"]);
    }
}

#[test]
fn a_failed_roll_can_be_pushed_once() {
    let hero = usual();
    let plain = ["Stealth", REGULAR, NEITHER];
    hero.ends("skill", &plain, &[5, 5]);
    let shown = hero.labels();
    assert!(shown.has("Push the roll"));
    hero.reload();
    assert_eq!(hero.labels(), shown);
    let panel = hero.table.panel("ada");
    let push = panel["actions"]
        .rows()
        .iter()
        .find(|row| row["label"] == "Push the roll");
    assert_eq!(
        hero.ends(push.expect("the push")["id"].s(), &[], &[1, 3])["success"],
        true
    );
    let pushed = ["Stealth", REGULAR, NEITHER, "Push the roll"];
    assert_eq!(hero.ends("skill", &pushed, &[5, 5, 5, 5])["level"], 1);
    let luck = hero.ends("test", &["Luck", REGULAR, NEITHER], &[5, 5]);
    assert_eq!(luck["level"], 1, "Luck is never pushed");
}

#[test]
fn an_opposed_roll_goes_to_the_better_level_then_rating_then_roll() {
    let hero = usual();
    let throws = [
        (55, 55),
        (20, 35),
        (35, 20),
        (41, 39),
        (39, 41),
        (90, 95),
        (5, 1),
    ];
    for (mine, theirs) in throws {
        let dice = [two(mine), two(theirs)].concat();
        for (rating, whom) in [
            (60, Some(("Skilled (60)", 60))),
            (60, Some(("Expert (80)", 80))),
            (25, None),
        ] {
            let _case = in_case(json!([mine, theirs, whom]));
            let (now, other) = match whom {
                Some((words, other)) => (
                    hero.ends("versus", &["Fighting (Axe)", words, NEITHER], &dice),
                    other,
                ),
                None => (
                    hero.ends_at("bo", "oppose", &["Stealth", NEITHER], &dice),
                    50,
                ),
            };
            let sides = json!([
                old("grade", json!([mine, rating])),
                rating,
                mine,
                old("grade", json!([theirs, other])),
                other,
                theirs
            ]);
            assert_eq!(now["success"], old("opposed", sides) == "a");
        }
    }
}

#[test]
fn a_horror_costs_sanity_and_can_break_a_mind() {
    let hero = usual();
    let corpse = "A walking corpse (1 or 1D6)";
    let horrors: [(&[i64], &str, i64); 4] = [
        (&[3, 5], corpse, 1),
        (&[6, 5, 4], corpse, 4),
        (&[6, 5, 6, 9, 9], corpse, 6),
        (&[10, 10, 3, 3], "A thing from outside (1 or 1D8)", 8),
    ];
    let mut day = 0;
    for (dice, answer, loss) in horrors {
        let _case = in_case(json!([answer, dice]));
        let now = hero.ends("horror", &[answer], dice);
        day += loss;
        assert_eq!(hero.sheet("sanity"), 50 - day);
        assert_eq!(
            now,
            json!({
                "success": dice[0] == 3,
                "loss": loss,
                "shaken": old("temporary_insanity", json!([loss])),
                "broken": old("indefinite_insanity", json!([day, 50 - day]))
            })
        );
    }
    assert_eq!(
        hero.told(),
        set(["temporary-insanity", "indefinite-insanity"])
    );
    hero.ends("rest", &[], &[]);
    assert_eq!(hero.told(), set(["indefinite-insanity"]));
    assert_eq!(hero.held("lost-today"), 0);
    assert_eq!(hero.sheet("magic_points"), 9);
}

#[test]
fn a_skill_that_went_well_can_grow() {
    let hero = usual();
    let why = denied(|| hero.table.play("ada", "learn", &[]));
    assert!(why.contains("You have nothing to choose here"), "{why}");
    for (roll, gain) in [(24, 7), (25, 7), (26, 7)] {
        let _case = in_case(roll);
        hero.ends("skill", &["Stealth", REGULAR, NEITHER], &[2, 1]);
        let grows = old("skill_tick_check", json!([roll, 25]));
        let dice = if grows == true {
            vec![roll, gain]
        } else {
            vec![roll]
        };
        assert_eq!(hero.ends("learn", &["Stealth"], &dice)["success"], grows);
    }
    let gained = old("skill_tick_gain", json!([7])).n();
    assert_eq!(hero.sheet("skills")["Stealth"], 25 + gained);
}

#[test]
fn a_blow_is_dodged_answered_or_does_its_harm() {
    exchange("coc7");
}

#[test]
fn a_blow_goes_the_same_way_in_the_other_book() {
    exchange("brp");
}

fn exchange(game: &str) {
    let blade = "A sword or an axe (1D8)";
    let thing = foe(json!({
        "hp": 60, "numbers": {"fighting": 50, "dodge": 20}, "damage": "1d6"
    }));
    let hero = sit(game, json!([thing]), json!({}));
    let foe = || hero.foe().expect("a foe");
    let strike = |dice: &[i64]| {
        let was = foe();
        hero.strikes(&["Fighting (Axe)", blade, NEITHER], dice);
        was - foe()
    };
    let struck = |dice: &[i64], answers: &[&str]| {
        let was = (hero.sheet("hp").n(), foe());
        hero.ends("foe-turn", answers, dice);
        hero.end_turn();
        (was.0 - hero.sheet("hp").n(), was.1 - foe())
    };
    assert_eq!(strike(&[5, 5, 9, 5, 5, 3]), 8, "1D8 and 1D4 for Build 1");
    assert_eq!(struck(&[4, 5, 4], &["Take it"]), (4, 0));
    assert_eq!(strike(&[5, 5, 1, 10]), 0, "a better roll dodges it");
    assert_eq!(struck(&[8, 5], &[]), (0, 0), "a miss asks for no defence");
    assert_eq!(
        strike(&[1, 2, 9, 5]),
        12,
        "an extreme success does the most it can"
    );
    assert_eq!(struck(&[4, 5, 1, 5], &["Dodge"]), (0, 0));
    assert_eq!(strike(&[8, 5]), 0);
    assert_eq!(struck(&[1, 10, 6], &["Take it"]), (6, 0), "so does a foe's");
    let back = ["Fight back", "Fighting (Axe)", blade];
    assert_eq!(strike(&[5, 5, 9, 5, 5, 3]), 8);
    assert_eq!(struck(&[4, 5, 2, 9, 5, 3], &back), (0, 8));
    assert_eq!(strike(&[5, 5, 9, 5, 5, 3]), 8);
    assert_eq!(struck(&[4, 5, 7, 5, 2], &back), (2, 0));
}

#[test]
fn the_fallen_hold_on_and_are_tended() {
    let fallen = || sit("coc7", json!([]), json!({"hp": 0, "max_hp": 9}));
    let hero = fallen();
    assert_eq!(hero.ends("hold-on", &[], &[5, 5])["success"], true);
    hero.ends("come-round", &[], &[]);
    assert_eq!(hero.ends("tend", &[], &[2, 9])["success"], true);
    assert_eq!(hero.sheet("hp"), 2);
    hero.refused("tend");
    hero.ends_at("bo", "first-aid", &[], &[2, 9]);
    assert_eq!(hero.sheet_of("bo", "hp"), 6);
    let hero = fallen();
    assert_eq!(hero.ends("hold-on", &[], &[5, 6])["success"], false);
    for action in ["hold-on", "come-round", "skill"] {
        let _case = in_case(action);
        hero.refused(action);
    }
}
