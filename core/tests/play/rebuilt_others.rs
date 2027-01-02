//! Games with a shape of their own, rebuilt from the steps any book can use: ranks
//! without dice, symbols on a card, a bell, forged dice, and a scenario's own foes.

use serde_json::{json, Value};

use crate::earlier_rules::*;
use crate::table::*;
use crate::written::*;

/// Nobody rolls in Amber. The better rank wins unless the contest becomes another one.
fn amber(others: Value, foes: Value) -> Hero {
    let ranks = json!({"Psyche": 40, "Strength": -10, "Endurance": 0, "Warfare": 5});
    let ada = json!({"hp": 10, "max_hp": 10, "stuff": -3, "ranks": ranks});
    Hero::sit("amber", ada, others, foes)
}

#[test]
fn the_better_rank_wins_and_the_other_moves_the_ground() {
    let ranks = json!({"Psyche": 5, "Warfare": 5, "Strength": 20});
    let hero = amber(
        json!([{"id": "bo", "name": "Bo", "hp": 10, "ranks": ranks}]),
        json!([]),
    );
    let above = "Above Amber (10)";
    let contests: [(&[&str], bool, i64); 6] = [
        (&["Psyche", "Among the best (25)"], true, 2),
        (&["Endurance", "Of Amber"], true, 1),
        (&["Warfare", above, "Lose, and live with it"], false, 0),
        (
            &[
                "Warfare",
                above,
                "Make it about something else",
                "Psyche",
                "Of Amber",
            ],
            true,
            2,
        ),
        (
            &[
                "Warfare",
                above,
                "Get help, or cheat, if the table agrees that it works",
            ],
            true,
            2,
        ),
        (&["Warfare", above, "Leave before it is settled"], true, 3),
    ];
    for (answers, won, how) in contests {
        let _case = in_case(answers);
        let now = hero.ends("contest", answers, &[]);
        assert_eq!(list(now.pairs().values()), json!([won, how]));
    }
    for (rank, result) in [("Psyche", 2), ("Warfare", 1), ("Strength", 0)] {
        assert_eq!(hero.ends_at("bo", "versus", &[rank], &[])["result"], result);
    }
    assert_eq!(
        hero.ends("luck", &[], &[]),
        json!({"success": false, "lean": -1})
    );
}

#[test]
fn an_amber_fight_is_won_by_finding_the_weak_side() {
    let numbers = json!({"warfare": 30, "strength": 0, "psyche": 0});
    let hero = amber(
        json!([]),
        json!([foe(json!({"hp": 6, "numbers": numbers}))]),
    );
    hero.strikes(&["With a blade: Warfare"], &[]);
    assert_eq!(hero.foe(), Some(6));
    hero.ends("foe-turn", &["Take it"], &[]);
    assert_eq!(hero.sheet("hp"), 7, "25 better or more");
    hero.end_turn();
    hero.strikes(&["Mind to mind: Psyche"], &[]);
    assert_eq!(hero.foe(), Some(3));
    hero.ends(
        "foe-turn",
        &["Change the footing", "Meet their mind: Psyche"],
        &[],
    );
    assert_eq!(hero.sheet("hp"), 7);
    hero.end_turn();
    hero.strikes(&["Mind to mind: Psyche"], &[]);
    assert_eq!(hero.foe(), None);
    hero.ends("rest", &[], &[]);
    assert_eq!(hero.sheet("hp"), 10);
}

/// A card whose symbols are set against the mark's, a survey with three ends, and a
/// foe to strike.
fn lantern(foes: Value) -> Hero {
    Hero::sit("lantern-struggle", json!({}), json!([]), foes)
}

#[test]
fn the_card_settles_the_mark_and_is_spent() {
    let hero = lantern(json!([]));
    let was = before("lantern", json!(["interpret", "mark"]));
    let now = hero.ends("interpret", &[], &[]);
    let struggle = &was["struggle"];
    assert_eq!(now["success"], true);
    assert_eq!(
        now["margin"],
        struggle["strength"].n() - struggle["opposition"].n()
    );
    assert_eq!(was["outcome"]["id"], "win");
    assert_eq!(hero.outcome(), "won");
    assert_eq!(hero.held("effort"), was["balances"]["ada"]["effort"]);
    let hero = lantern(json!([]));
    let was = before("lantern", json!(["unravel", "mark"]));
    assert_eq!(hero.ends("unravel", &[], &[])["success"], false);
    assert_eq!(was["outcome"]["id"], "loss");
    assert_eq!(hero.track("alarm"), was["tracks"]["mark"]["alarm"]);
    hero.end_turn();
    hero.refused("interpret");
}

#[test]
fn every_survey_ends_as_it_did_before() {
    for face in 1..=6 {
        let _case = in_case(face);
        let hero = lantern(json!([]));
        let was = before("lantern", json!(["survey", "ada", face]))["tracks"]["ada"].clone();
        hero.ends("survey", &[], &[face]);
        assert_eq!(hero.track("alarm"), was["alarm"]);
        assert_eq!(hero.held("resolve"), was["resolve"]);
    }
}

#[test]
fn a_full_alarm_loses() {
    let hero = lantern(json!([]));
    hero.ends("survey", &[], &[1]);
    assert_eq!(hero.track("alarm"), 2);
    assert!(hero.outcome().is_null());
    hero.end_turn();
    hero.ends("survey", &[], &[1]);
    assert_eq!(hero.track("alarm"), 4);
    assert_eq!(hero.outcome(), "lost");
}

#[test]
fn a_strike_costs_effort_and_refreshing_brings_it_back() {
    let hero = lantern(json!([foe(json!({}))]));
    for (face, guard) in [(9, 5), (10, 3)] {
        hero.strikes(&[], &[face]);
        assert_eq!(hero.foe(), Some(guard));
        hero.ends("foe-turn", &[], &[face]);
        assert_eq!(hero.held("guard"), guard);
        hero.end_turn();
    }
    let table = &hero.table;
    let why = table.refuses(|| table.play_at("ada", "attack-strike", "thing", &[]));
    assert_eq!(why, "Insufficient Effort");
    hero.ends("refresh", &[], &[]);
    assert_eq!(hero.held("effort"), 3);
}

#[test]
fn the_bell_sounds_at_fifteen() {
    let hero = Hero::alone("ash-ledger", json!({}));
    for face in 1..=20 {
        assert_eq!(
            hero.ends("check-1", &[], &[face])["success"],
            face >= 15,
            "{face}"
        );
    }
}

/// Forged dice rolled for a pool, points spent for good, and a price for every wound.
fn forged_dice() -> Value {
    json!([
        {"id": "iron", "faces": [{"Brawn": 1}, {"Brawn": 1}, {"Finesse": 1}, {}]},
        {"id": "glass", "faces": [{"Finesse": 1}, {"Vision": 1}, {}, {}]},
        {"id": "bone", "faces": [{"Vision": 1}, {"Insight": 1}, {}, {}]},
        {"id": "ash", "faces": [{"Insight": 1}, {"Brawn": 1}, {}, {}]}
    ])
}

fn proficiency() -> Value {
    json!({"Brawn": 3, "Finesse": 2, "Vision": 2, "Insight": 2})
}

fn dicebound(foes: Value) -> Hero {
    let ada = json!({
        "hp": 12, "sanity": 13, "dice": forged_dice(), "proficiency": proficiency()
    });
    Hero::sit("dicebound", ada, json!([]), foes)
}

fn pool(hero: &Hero) -> [i64; 4] {
    ["brawn", "finesse", "vision", "insight"].map(|name| hero.held(name))
}

fn next_round(hero: &Hero, dice: &[i64], answers: &[&str]) {
    hero.end_turn();
    hero.ends("round", answers, dice);
}

#[test]
fn the_round_counts_the_faces_of_your_own_dice() {
    let hero = dicebound(json!([]));
    let rounds = [
        ([1, 1, 1, 1], [1, 1, 1, 1]),
        ([3, 2, 2, 2], [1, 1, 1, 1]),
        ([4, 4, 4, 4], [0, 0, 0, 0]),
        ([1, 2, 1, 2], [2, 0, 2, 0]),
    ];
    for (faces, held) in rounds {
        let _case = in_case(faces);
        next_round(&hero, &faces, &[]);
        assert_eq!(pool(&hero), held);
    }
    hero.refused("round");
}

#[test]
fn every_dicebound_check_ends_as_it_did_before() {
    let hero = dicebound(json!([]));
    for natural in [4, 5, 7, 8, 16, 20] {
        for (words, dc) in [("Fair (11)", 11), ("Simple (8)", 8)] {
            for (extra, more) in [(0, "No more"), (1, "1 more")] {
                let _case = in_case(json!([natural, dc, extra]));
                next_round(&hero, &[1, 1, 1, 2], &[]);
                let how = json!({
                    "base": dc, "proficiency": 3, "excess": extra, "partial": 3, "natural": natural
                });
                let was = before_with("gate", json!([]), how)["outcome"].clone();
                let now = hero.ends("attempt", &["Brawn", more, words], &[natural]);
                assert_eq!(now["success"], was == "success" || was == "crit", "{was}");
                assert_eq!(now["partial"], was == "partial", "{was}");
                assert_eq!(hero.held("brawn"), 1 - extra);
            }
        }
    }
}

const DODGE: &str = "Dodge, with Finesse";

#[test]
fn a_fist_and_the_blow_that_answers() {
    let hero = dicebound(json!([foe(json!({"hp": 1, "ac": 8, "to_hit": 2}))]));
    let table = &hero.table;
    let fist = |face: i64| hero.ends_at("thing", "attack-fist-brawn", &[], &[face]);
    let why = table.refuses(|| table.play_at("ada", "attack-fist-brawn", "thing", &[]));
    assert_eq!(why, "Insufficient Brawn to spend");
    hero.ends("round", &[], &[1, 1, 1, 2]);
    fist(7);
    assert_eq!(hero.foe(), Some(1));
    // Dodging a 13 takes a 13, and Armour 12 would not have turned it.
    hero.ends("foe-turn", &[DODGE], &[11, 20, 4]);
    assert_eq!(hero.sheet("hp"), 8);
    assert_eq!(hero.held("finesse"), 0);
    next_round(&hero, &[16, 1, 1, 1, 2], &[]);
    hero.ends("foe-turn", &[DODGE], &[9, 9]);
    assert_eq!(
        hero.sheet("hp"),
        8,
        "an 11 is matched, and Armour 12 turns it"
    );
    assert_eq!(hero.held("finesse"), 0);
    next_round(&hero, &[1, 1, 1, 2], &[]);
    fist(8);
    assert_eq!(hero.foe(), None);
    assert_eq!(hero.held("face_points"), 1);
}

#[test]
fn a_face_point_writes_a_blank_face_for_good() {
    let hero = dicebound(json!([foe(json!({"hp": 1, "ac": 8}))]));
    hero.ends("round", &[], &[1, 1, 1, 2]);
    hero.ends_at("thing", "attack-fist-brawn", &[], &[20]);
    hero.ends("improve", &["Vision", "Iron, face 4: blank"], &[]);
    hero.reload();
    assert_eq!(hero.sheet("dice")[0]["faces"][3], json!({"Vision": 1}));
    assert_eq!(hero.sheet("proficiency")["Vision"], 3);
    next_round(&hero, &[4, 4, 4, 4], &[]);
    assert_eq!(pool(&hero), [0, 0, 1, 0]);
    assert_eq!(hero.refused("improve"), "Insufficient Face points");
}

#[test]
fn a_wound_may_crack_a_face_and_it_can_be_mended() {
    let hero = dicebound(json!([foe(json!({"hp": 9, "ac": 30}))]));
    hero.ends("round", &[], &[4, 4, 4, 4]);
    hero.ends("foe-turn", &[], &[15, 2]);
    next_round(&hero, &[9, 1, 2, 3, 2], &["Brawn", "Iron, face 1: Brawn"]);
    assert_eq!(pool(&hero), [1, 0, 1, 0]);
    assert_eq!(hero.sheet("proficiency")["Brawn"], 2);
    assert_eq!(hero.sheet("dice")[0]["faces"][0], json!({}));
    assert_eq!(hero.refused("mend-body"), "Insufficient Brawn to spend");
    hero.ends("foe-turn", &[], &[2]);
    next_round(&hero, &[2, 1, 1, 2], &[]);
    hero.ends("mend-body", &["Brawn", "Iron, face 1: blank"], &[]);
    assert_eq!(hero.sheet("dice"), forged_dice());
    assert_eq!(hero.sheet("proficiency"), proficiency());
}

#[test]
fn lost_sanity_shakes_you_and_the_last_of_it_ends_you() {
    let hero = dicebound(json!([]));
    hero.ends("round", &[], &[4, 4, 4, 4]);
    hero.table.edit_sheet("ada", json!({"sanity": 11}));
    next_round(&hero, &[13, 1, 1, 1, 1], &[]);
    assert_eq!(hero.held("shakes"), 1);
    let now = hero.ends("attempt", &["Insight", "No more", "Fair (11)"], &[9]);
    assert_eq!(now["total"], 10);
    hero.ends("steady", &["Vision"], &[]);
    assert_eq!(hero.held("shakes"), 0);
    hero.table.edit_sheet("ada", json!({"sanity": 0}));
    hero.end_turn();
    hero.refused("attempt");
    hero.ends("round", &[], &[]);
    assert_eq!(hero.outcome(), "lost");
}

/// Any book can let one foe entry stand for the enemies a scenario brings.
#[test]
fn an_enemy_fights_with_the_numbers_on_its_own_card() {
    let number = |name: &str, more: Value| {
        let usual = json!({
            "id": name, "label": title(name), "min": 0, "max": 99, "initial": 0, "owner": "personal"
        });
        merged(usual, more)
    };
    let linked = |entry: &str| json!({"sheet": {"entry": entry}, "read": "linked"});
    let blow = json!({"resource": "vigour", "amount": 0, "own": true});
    let die = json!({"count": 1, "sides": 20});
    let bite = json!({"dice": die, "plus": ["aim"], "against": 1, "opposed": "guard"});
    let rules = json!({
        "version": 1, "revision": "1", "binding_version": 2, "procedures": [],
        "resources": [
            number("vigour", linked("hp")), number("guard", linked("ac")), number("aim", json!({}))
        ],
        "journeys": {"version": 1, "fight": {
            "attacks": [{
                "id": "hit", "label": "Hit", "harm": blow,
                "check": {"dice": die, "against": 0, "opposed": "guard"}
            }],
            "foes": [
                {
                    "id": "any", "label": "Any", "others": true, "health": "vigour",
                    "starts": {"vigour": 1}, "reads": {"vigour": "hp", "guard": "ac", "aim": "to_hit"},
                    "moves": [{"id": "bite", "label": "Bites", "harm": blow, "check": bite}]
                },
                {"id": "rat", "label": "Rat", "health": "vigour", "starts": {"vigour": 2}}
            ]
        }}
    });
    let foes = json!([
        foe(
            json!({"id": "wolf", "name": "Wolf", "hp": 9, "ac": 14, "to_hit": 3, "damage": "1d8+2"})
        ),
        foe(json!({"id": "mouse", "name": "Mouse", "template_id": "rat", "hp": 9}))
    ]);
    let party = json!([{"id": "ada", "name": "Ada", "hp": 20, "ac": 12, "damage": "2d4+1"}]);
    let table = rebuilt(
        &Shelf::new(),
        "cards",
        &rules,
        foes,
        json!({"party": party}),
    );
    let health = |id: &str| {
        let panel = table.panel("ada");
        by_id(&panel["journey"]["foes"], id)["health"]["current"].n()
    };
    assert_eq!(health("wolf"), 9);
    assert_eq!(health("mouse"), 2, "a foe's own entry comes first");
    let hit = |dice: &[i64]| {
        table.set_out(dice);
        table.play_at("ada", "attack-hit", "wolf", &[]);
    };
    hit(&[13]);
    assert_eq!(health("wolf"), 9, "13 misses 14");
    hit(&[14, 2, 3]);
    assert_eq!(health("wolf"), 3, "2d4+1 from the attacker");
    let answered = |dice: &[i64]| {
        table.set_out(dice);
        table.play("ada", "foe-turn", &[]);
        table.sheet("ada")["hp"].n()
    };
    assert_eq!(answered(&[9]), 20, "9 and 3 miss 13");
    table.end_turn();
    assert_eq!(answered(&[10, 5]), 13, "1d8+2 from the wolf");
}

/// Everyone has their move in any order, and the turn is over once all have.
#[test]
fn a_new_turn_waits_for_everyone_in_the_struggle() {
    let bo = json!([{"id": "bo", "name": "Bo"}]);
    let hero = Hero::sit("lantern-struggle", json!({}), bo, json!([]));
    let says = || hero.table.panel("bo")["turn"]["says"].s().to_string();
    hero.ends_as("bo", "refresh", &[], &[], json!({}));
    hero.table.play("bo", "end-turn", &[]);
    assert!(says().contains("Ada to finish"), "{}", says());
    hero.table.refuses(|| hero.table.play("bo", "refresh", &[]));
    hero.reload();
    hero.ends("refresh", &[], &[]);
    hero.end_turn();
    assert!(says().contains("Round 2"), "{}", says());
    // Everyone has a move again.
    hero.ends_as("bo", "refresh", &[], &[], json!({}));
}
