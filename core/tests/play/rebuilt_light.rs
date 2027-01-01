//! TinyD6, Ember Lite, the index card game and the old-school game, rebuilt from
//! the steps any book can use, against what their earlier rules answered.

use serde_json::{json, Value};

use crate::earlier_rules::*;
use crate::table::*;
use crate::written::*;

fn at(game: &str, foes: Value, scene: Value) -> Table {
    rebuilt(
        &Shelf::new(),
        game,
        &shipped_book(game)["procedures"],
        foes,
        scene,
    )
}

fn first_foe(table: &Table) -> Value {
    table.panel("ada")["journey"]["foes"][0].clone()
}

fn health(table: &Table) -> i64 {
    first_foe(table)["health"]["current"].n()
}

fn hp(table: &Table) -> i64 {
    table.sheet("ada")["hp"].n()
}

const EVEN: &str = "Even: two dice";

#[test]
fn every_tiny_roll_ends_as_it_did_before() {
    let table = at("tiny", json!([]), json!({}));
    let odds = [
        (EVEN, 2),
        ("Advantage: three dice", 3),
        ("Disadvantage: one die", 1),
    ];
    for (label, count) in odds {
        for dice in handfuls(&[1, 3, 4, 5, 6], count) {
            for focused in [false, true] {
                let _case = in_case(json!([label, dice, focused]));
                if focused {
                    table.play("ada", "focus", &[]);
                }
                table.set_out(dice.clone());
                let result = table.play("ada", "test", &[label]);
                let old = before_with(
                    "engines.tiny.test",
                    json!([dice]),
                    json!({"focus": focused}),
                );
                assert_eq!(result["outputs"]["success"], old["success"]);
                assert_eq!(table.value("ada", "focus"), 0);
                if focused {
                    table.end_turn();
                }
            }
        }
    }
}

#[test]
fn a_tiny_fight_is_won_lost_refused_paused_and_reopened() {
    let table = at("tiny", json!([foe(json!({}))]), json!({}));
    let strike = |who: &str| table.play_at(who, "attack-strike", "thing", &[EVEN]);
    let held = |who: &str, name: &str| table.value(who, name).n();
    assert_eq!(health(&table), 2, "its hit points come from the scenario");
    table.set_out([5, 1]);
    strike("ada");
    assert_eq!((health(&table), held("ada", "actions")), (1, 1));
    table.set_out([4, 3]);
    strike("ada");
    assert_eq!((health(&table), held("ada", "actions")), (1, 0));
    let why = table.refuses(|| table.play_at("ada", "attack-strike", "thing", &[]));
    assert_eq!(why, "Insufficient Actions");
    assert_eq!(
        table.refuses(|| table.end_turn()),
        "A foe has not acted yet"
    );
    // A foe rolls too. Its miss harms nobody.
    table.set_out([2, 4]);
    table.play_with("bo", "foe-turn", &[], json!({"command_id": "miss"}));
    assert_eq!(held("bo", "hp"), 10);
    table.play_with("bo", "foe-turn", &[], json!({"command_id": "miss"}));
    table.end_turn();
    // Evading is a test against each hit, until the turn ends.
    table.play("ada", "evade", &[]);
    table.set_out([6, 1]);
    table.play("ada", "foe-turn", &[]);
    let shown = table.panel("ada");
    let answer = shown["actions"]
        .rows()
        .iter()
        .find(|row| row["label"] == "Try to evade");
    let answer = answer.expect("the question");
    table.reload();
    assert_eq!(table.panel("ada"), shown, "the open question is still open");
    table.set_out([3, 5]);
    table.play("ada", answer["id"].s(), &[]);
    assert_eq!(held("ada", "hp"), 10);
    table.end_turn();
    assert_eq!((held("ada", "evading"), held("ada", "actions")), (0, 2));
    // An unanswered hit takes one hit point from the sheet itself.
    table.set_out([5, 1]);
    table.play("ada", "foe-turn", &[]);
    assert_eq!(hp(&table), 9);
    table.set_out([6, 6]);
    strike("bo");
    assert!(first_foe(&table).on("down"));
}

#[test]
fn a_fallen_tiny_hero_holds_on_with_one_die() {
    let party = json!([{"id": "ada", "name": "Ada", "hp": 1}, {"id": "bo", "name": "Bo", "hp": 5}]);
    let table = at("tiny", json!([foe(json!({}))]), json!({"party": party}));
    let hold_on = |face: i64| {
        table.set_out([face]);
        table.play("ada", "hold-on", &[]);
        table.value("ada", "hp").n()
    };
    table.refuses(|| table.play("ada", "hold-on", &[]));
    table.set_out([5, 5]);
    table.play("ada", "foe-turn", &[]);
    assert_eq!(table.value("ada", "hp"), 0);
    table.refuses(|| table.play_at("ada", "attack-strike", "thing", &[]));
    assert_eq!(hold_on(4), 0);
    assert_eq!(hold_on(5), 1);
}

/// Each blow lands, misses, doubles and is answered as `attack_hits` says.
#[test]
fn every_ember_lite_roll_ends_as_it_did_before() {
    let party = json!([{
        "id": "ada", "name": "Ada", "hp": 900, "ac": 12, "to_hit": 2, "damage": "1d6+1",
        "abilities": {"WIS": 3}
    }]);
    let thing = foe(json!({"hp": 900, "ac": 13, "to_hit": 4, "damage": "1d8"}));
    let table = at("ember-lite", json!([thing]), json!({"party": party}));
    table.edit_sheet("ada", json!({"abilities": {"WIS": 3}}));
    let hits = |natural: i64, bonus: i64, armour: i64| {
        before("engine.attack_hits", json!([natural, bonus, armour])) == true
    };
    for natural in 1..=20 {
        for back in [1, 7, 8, 20] {
            let _case = in_case(json!({"natural": natural, "back": back}));
            let lands = hits(natural, 2, 13);
            let held = (health(&table), hp(&table));
            let mut dice = vec![natural];
            dice.extend(lands.then_some(4));
            dice.extend([back, 3]);
            table.set_out(dice);
            let result = table.play_at("ada", "attack-strike", "thing", &[]);
            assert_eq!(result["outputs"]["success"], lands);
            let twice = |face: i64| if face == 20 { 2 } else { 1 };
            assert_eq!(
                held.0 - health(&table),
                if lands { 5 * twice(natural) } else { 0 }
            );
            let answered = lands && hits(back, 4, 12);
            assert_eq!(
                held.1 - hp(&table),
                if answered { 3 * twice(back) } else { 0 }
            );
        }
        table.set_out([natural]);
        let tested = table.play("ada", "test", &["Wisdom"]);
        let old = before("rules.resolve_check", json!([natural, 3, 15]));
        assert_eq!(tested["outputs"]["success"], old["success"]);
    }
}

/// One number for the whole room, and effort that wears a heart down.
#[test]
fn every_index_card_roll_ends_as_it_did_before() {
    let party = json!([{
        "id": "ada", "name": "Ada", "hp": 900, "ac": 12, "stats": {"DEX": 3},
        "effort_bonus": {"Guns": 1, "Ultimate": 2}
    }]);
    let thing = foe(json!({"hp": 900, "ac": 14, "to_hit": 2, "damage": "1d4+1"}));
    let table = at("icrpg", json!([thing]), json!({"party": party}));
    let old = |natural: i64, bonus: i64, room: i64, how: Value| {
        before_with("engines.icrpg.attempt", json!([natural, bonus, room]), how)
    };
    let odds = [
        ("As hard as the room", json!({})),
        ("Easy: 3 less to reach", json!({"easy": true})),
        ("Hard: 3 more to reach", json!({"hard": true})),
    ];
    for natural in 1..=20 {
        let _case = in_case(json!({"natural": natural}));
        for (label, how) in &odds {
            let _case = in_case(label);
            table.set_out([natural]);
            let outputs = table.play("ada", "attempt", &["Dexterity", label])["outputs"].clone();
            let was = old(natural, 3, 12, how.clone());
            let was = json!({"success": was["success"], "ultimate": was["detail"]["ultimate"]});
            assert_eq!(outputs, was);
        }
        let was = old(natural, 3, 14, json!({}));
        let more = json!({"ultimate": was["detail"]["ultimate"], "ultimate_die": 7 + 2});
        let effort = before_with("engines.icrpg.effort", json!([5, 1]), more)["total"].n();
        let held = health(&table);
        table.set_out([natural, 5, 7]);
        table.play_at(
            "ada",
            "attack-strike",
            "thing",
            &["Dexterity", "A gun (d8)"],
        );
        assert_eq!(
            held - health(&table),
            if was.on("success") { effort } else { 0 }
        );
        let why = table.refuses(|| table.play_at("ada", "attack-strike", "thing", &[]));
        assert_eq!(why, "Insufficient Attacks left this turn");
        let held = hp(&table);
        table.set_out([natural, 3]);
        table.play("ada", "foe-turn", &[]);
        let hurt = old(natural, 2, 12, json!({})).on("success");
        assert_eq!(held - hp(&table), if hurt { 4 } else { 0 });
        table.end_turn();
    }
}

/// THAC0 against falling armour class, saves, odds in six and percentages.
#[test]
fn every_old_school_roll_ends_as_it_did_before() {
    let party = json!([
        {
            "id": "ada", "name": "Ada", "hp": 900, "ac": 4, "to_hit": 2, "damage": "1d6+1", "thac0": 19,
            "stats": {"Wands": 13}, "thief_skills": {"Climb Sheer Surfaces": 87, "Open Locks": 15}
        },
        {"id": "bo", "name": "Bo", "hp": 5}
    ]);
    let thing = foe(json!({"hp": 900, "ac": 7, "to_hit": 1, "damage": "1d8"}));
    let table = at("osr", json!([thing]), json!({"party": party}));
    let old =
        |name: &str, args: Value| before(&format!("engines.osr.{name}"), args)["success"].clone();
    let ends = |was: Value, action: &str, answers: &[&str], dice: &[i64]| {
        let _case = in_case(json!([action, answers, dice]));
        table.set_out(dice);
        assert_eq!(
            table.play("ada", action, answers)["outputs"]["success"],
            was
        );
    };
    for natural in 1..=20 {
        let _case = in_case(json!({"natural": natural}));
        ends(
            old("save", json!([natural, 13])),
            "save",
            &["Wands"],
            &[natural],
        );
        let held = (health(&table), hp(&table));
        table.set_out([natural, 4]);
        table.play_at("ada", "attack-strike", "thing", &[]);
        let lands = old("attack", json!([natural, 2, 19 - 7])) == true;
        assert_eq!(held.0 - health(&table), if lands { 5 } else { 0 });
        table.set_out([natural, 3]);
        table.play("ada", "foe-turn", &[]);
        let lands = old("attack", json!([natural, 1, 19 - 4])) == true;
        assert_eq!(held.1 - hp(&table), if lands { 3 } else { 0 });
        table.end_turn();
    }
    for face in 1..=6 {
        ends(old("chance", json!([face])), "chance", &["1 in 6"], &[face]);
        ends(
            old("chance", json!([face, 2])),
            "chance",
            &["2 in 6"],
            &[face],
        );
        for other in 1..=6 {
            ends(
                old("reaction", json!([face + other])),
                "reaction",
                &[],
                &[face, other],
            );
        }
    }
    for face in [1, 14, 15, 16, 87, 88, 100] {
        ends(
            old("thief", json!([face, 15])),
            "thief",
            &["Open Locks"],
            &[face],
        );
    }
    table.refuses(|| table.play("bo", "thief", &[]));
}

#[test]
fn light_rest_and_wandering_monsters_follow_the_turns() {
    let table = at("osr", json!([]), json!({}));
    let held = |name: &str| table.value("ada", name).n();
    for turn in 1..=6 {
        let due = before("engines.osr.wandering_due", json!([turn])) == true;
        let face = due.then_some(if turn == 4 { 1 } else { 2 });
        table.set_out(face.into_iter().collect::<Vec<i64>>());
        assert_eq!(
            table.play("ada", "explore", &[])["outputs"]["appeared"],
            turn == 4
        );
        assert_eq!(
            held("light"),
            before("engines.osr.torch_clock", json!([turn]))["total"]
        );
    }
    table.refuses(|| table.play("ada", "explore", &[]));
    assert!(before("engines.osr.exploration_turn", json!([6]))["detail"].on("rest_due"));
    table.play("ada", "rest", &[]);
    table.refuses(|| table.play("ada", "explore", &[]));
    table.play("ada", "torch", &[]);
    assert_eq!(
        (held("light"), held("torches"), held("unrested")),
        (6, 5, 0)
    );
}
