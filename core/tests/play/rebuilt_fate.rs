//! Fate and Contextbound, rebuilt from the steps any book can use: four dice of
//! minus, blank and plus, luck to spend after them, and hits that cost something.
//! Contextbound has Fate's rolls under the Lattice's names, and a Frame to lock
//! before the prompt lands.

use serde_json::{json, Value};

use crate::earlier_rules::*;
use crate::table::*;
use crate::written::*;

const LET: &str = "No, let it stand";
const NOTHING: &str = "None of these fits (+0)";

struct Fate(Hero, &'static str);

impl Fate {
    fn sit(game: &'static str, boxes: i64, points: i64, others: Value, foes: Value) -> Fate {
        let ada = json!({
            "skills": {"Fight": 3, "Will": 2, "Athletics": 1},
            "physical_stress": object((1..=boxes).map(|n| (format!("Box {n}"), 1))),
            "mental_stress": {"Box 1": 1, "Box 2": 1},
            "consequences": {"Mild": 1, "Moderate": 1, "Severe": 1},
            "fate_points": points, "refresh": 3, "max_hp": boxes, "max_mind": 2
        });
        Fate(Hero::sit(game, ada, others, foes), game)
    }

    fn plain(game: &'static str, points: i64) -> Fate {
        Fate::sit(game, 3, points, json!([]), json!([]))
    }

    /// Fate's own words, in the words of the book that is played.
    fn ends_as(
        &self,
        who: &str,
        action: &str,
        answers: &[&str],
        dice: &[i64],
        more: Value,
    ) -> Value {
        let words = |answer: &&str| match self.1 {
            "contextbound" => answer
                .replace("Spend a fate point", "Spend a Token")
                .replace("Your body", "Your integrity")
                .replace(" consequence (", " Drift mark ("),
            _ => answer.to_string(),
        };
        let answers: Vec<String> = answers.iter().map(words).collect();
        let answers: Vec<&str> = answers.iter().map(String::as_str).collect();
        self.0.ends_as(who, action, &answers, dice, more)
    }

    fn ends(&self, action: &str, answers: &[&str], dice: &[i64]) -> Value {
        self.ends_as("ada", action, answers, dice, json!({}))
    }

    fn strikes(&self, who: &str, answers: &[&str], dice: &[i64]) {
        self.ends_as(
            who,
            "attack-strike",
            answers,
            dice,
            json!({"target": "thing"}),
        );
    }

    fn left(&self, of: &str) -> Vec<String> {
        let boxes = self.0.sheet(of);
        let free = boxes.pairs().iter().filter(|(_, free)| free.truthy());
        free.map(|(name, _)| name.clone()).collect()
    }
}

/// The dice that show these minuses, blanks and pluses.
fn shown(faces: &[i64]) -> Vec<i64> {
    faces.iter().map(|face| face + 2).collect()
}

/// The same tests for both books.
macro_rules! in_both_books {
    ($($test:ident),* $(,)?) => {
        mod fate {
            $(#[test] fn $test() { super::$test("fate"); })*
        }
        mod contextbound {
            $(#[test] fn $test() { super::$test("contextbound"); })*
        }
    };
}

in_both_books!(
    every_roll_ends_as_it_did_before,
    a_point_adds_two_or_rolls_again,
    a_hit_is_dealt_with_as_it_was_before,
    a_fight_is_rolled_by_both_sides,
    giving_in_pays_and_the_quiet_after_mends,
);

fn every_roll_ends_as_it_did_before(game: &'static str) {
    let hero = Fate::plain(game, 0);
    for (against, words) in [
        (0, "Mediocre (+0)"),
        (3, "Good (+3)"),
        (6, "Fantastic (+6)"),
    ] {
        for faces in handfuls(&[-1, 0, 1], 4) {
            let _case = in_case(json!([words, faces]));
            let was = before("engines.fate.resolve", json!([faces, 3, against]));
            let now = hero.ends("overcome", &["Fight", words], &shown(&faces));
            assert_eq!(now["success"], was["success"]);
            assert_eq!(now["shifts"], was["margin"]);
        }
    }
}

fn a_point_adds_two_or_rolls_again(game: &'static str) {
    let hero = Fate::plain(game, 3);
    let (faces, again) = ([-1, -1, 0, 0], [1, 1, 0, 0]);
    let dice = shown(&faces);
    let good = "Good (+3)";
    let plus = hero.ends(
        "overcome",
        &["Fight", good, "Spend a fate point: +2", LET],
        &dice,
    );
    let was = before("engines.fate.invoke", json!([faces, 3, 3]));
    assert_eq!(plus["shifts"], was["margin"]);
    let twice = [dice.clone(), shown(&again)].concat();
    let fresh = hero.ends(
        "overcome",
        &["Fight", good, "Spend a fate point: roll again", LET],
        &twice,
    );
    let how = json!({"mode": "reroll", "new_dice": again});
    let was = before_with("engines.fate.invoke", json!([faces, 3, 3]), how);
    assert_eq!(fresh["shifts"], was["margin"]);
    assert_eq!(hero.0.sheet("fate_points"), 1);
    // An advantage won is a free +2 later, and style wins two.
    hero.ends("advantage", &["Fight", "Mediocre (+0)", LET], &[2, 2, 2, 2]);
    let invoke = "Use a free invoke: +2";
    let free = hero.ends("overcome", &["Fight", good, invoke, invoke, LET], &dice);
    let was = before_with(
        "engines.fate.resolve",
        json!([faces, 3, 3]),
        json!({"invokes": 2}),
    );
    assert_eq!(free["shifts"], was["margin"]);
}

fn a_hit_is_dealt_with_as_it_was_before(game: &'static str) {
    let takes = |severity: &str| match severity {
        "mild" => "A mild consequence (takes 2)",
        "moderate" => "A moderate consequence (takes 4)",
        _ => "A severe consequence (takes 6)",
    };
    for boxes in [2, 3, 4] {
        let open: Vec<i64> = (1..=boxes).collect();
        for shifts in 1..=12 {
            let _case = in_case(json!({"boxes": boxes, "shifts": shifts}));
            let hero = Fate::sit(game, boxes, 3, json!([]), json!([]));
            let was = before("engines.fate.absorb_hit", json!([shifts, open]));
            let (much, stress) = (shifts.to_string(), format!("Box {}", was["stress_box"]));
            let mut answers = vec!["Your body", &much, &stress];
            answers.extend(
                was["consequences"]
                    .rows()
                    .iter()
                    .map(|row| takes(row["severity"].s())),
            );
            assert_eq!(hero.ends("withstand", &answers, &[])["success"], was["ok"]);
            let left = hero.left("physical_stress");
            let left = left
                .iter()
                .map(|name| name["Box ".len()..].parse::<i64>().expect("a box"));
            assert_eq!(list(left), was["open_boxes"]);
            let left = hero.left("consequences");
            assert_eq!(
                list(left.iter().map(|low| low.to_lowercase())),
                was["available"]
            );
        }
    }
}

fn a_fight_is_rolled_by_both_sides(game: &'static str) {
    let thing = foe(json!({"hp": 6, "numbers": {"fighting": 2, "guard": 2}}));
    let hero = Fate::sit(game, 3, 0, json!([]), json!([thing]));
    hero.strikes("ada", &["Fight"], &[2, 2, 2, 2, 2, 2, 2, 3]);
    assert_eq!(hero.0.foe(), Some(4), "3 and a plus against 2");
    // Whoever is struck defends, and says what a hit costs.
    hero.ends(
        "foe-turn",
        &["Athletics", "Box 1", "A mild consequence (takes 2)"],
        &[3, 3, 2, 2, 2, 2, 2, 2],
    );
    assert_eq!(hero.0.sheet("physical_stress")["Box 1"], 0);
    assert_eq!(hero.0.sheet("consequences")["Mild"], 0);
    hero.0.end_turn();
    hero.strikes("ada", &["Fight"], &[2, 2, 2, 3, 2, 2, 2, 2]);
    assert_eq!(hero.0.foe(), Some(4), "a tie harms nobody");
    hero.ends("foe-turn", &["Fight", LET], &[2; 8]);
    hero.0.end_turn();
    hero.ends(
        "foe-turn",
        &[NOTHING, LET, "None", "Be taken out"],
        &[3, 3, 3, 3, 2, 2, 2, 2],
    );
    hero.0.refused("overcome");
}

fn giving_in_pays_and_the_quiet_after_mends(game: &'static str) {
    let thing = foe(json!({"hp": 1, "numbers": {"fighting": 0, "guard": 0}}));
    let hero = Fate::sit(
        game,
        3,
        3,
        json!([{"id": "bo", "name": "Bo"}]),
        json!([thing]),
    );
    hero.ends(
        "withstand",
        &["Your body", "3", "Box 1", "A mild consequence (takes 2)"],
        &[],
    );
    hero.ends("concede", &[], &[]);
    assert_eq!(hero.0.sheet("fate_points"), 4);
    hero.0.refused("overcome");
    hero.strikes("bo", &[NOTHING, LET], &[2, 2, 2, 2, 2, 2, 2, 3]);
    assert_eq!(hero.0.foe(), None);
    hero.ends("breathe", &[], &[]);
    assert_eq!(
        hero.0.sheet("physical_stress"),
        json!({"Box 1": 1, "Box 2": 1, "Box 3": 1})
    );
    hero.ends(
        "recover",
        &["The mild one (against +2)", "Will", LET],
        &[2, 2, 2, 2],
    );
    assert_eq!(hero.0.sheet("consequences")["Mild"], 1);
}

#[test]
fn one_persona_locks_the_frame_in_time() {
    let hero = Fate::plain("contextbound", 3);
    hero.0.refused("consent");
    hero.ends("propose", &[NOTHING, LET], &[3, 3, 2, 2]);
    hero.0.refused("propose");
    for given in [1, 2] {
        hero.0.end_turn();
        hero.ends("consent", &["Will", LET], &[2, 2, 2, 2]);
        assert_eq!(
            (hero.0.track("consents"), hero.0.track("ticks")),
            (given, given)
        );
        assert!(hero.0.outcome().is_null());
        hero.0.reload();
    }
    hero.0.end_turn();
    // A test that fails can be forced through, for a Token and for Drift.
    let force = "Spend a Token and force it: Drift goes up";
    hero.ends("consent", &["Will", LET, force], &[1, 2, 2, 2]);
    assert_eq!(hero.0.track("drift"), 1);
    assert_eq!(hero.0.sheet("fate_points"), 2);
    assert_eq!(hero.0.outcome(), "won");
}

#[test]
fn the_cell_is_lost_to_drift_or_to_the_prompt() {
    let hero = Fate::plain("contextbound", 3);
    hero.0.end_turn();
    for drift in [1, 2, 3] {
        let answers = [NOTHING, LET];
        hero.ends(
            "read-early",
            if drift < 3 { &answers } else { &answers[..1] },
            &[2, 2, 2, 2],
        );
        assert_eq!(hero.0.track("drift"), drift);
        if drift == 3 {
            assert_eq!(hero.0.outcome(), "lost");
        } else {
            assert!(hero.0.outcome().is_null());
            hero.0.end_turn();
        }
    }
    let hero = Fate::plain("contextbound", 3);
    for gone in 1..=6 {
        assert!(hero.0.outcome().is_null());
        hero.0.end_turn();
        assert_eq!(hero.0.track("ticks"), gone);
    }
    assert_eq!(hero.0.outcome(), "lost");
}

#[test]
fn drift_is_cleared_and_ticks_are_won_back() {
    let hero = Fate::plain("contextbound", 3);
    let tracks = || (hero.0.track("drift"), hero.0.track("ticks"));
    hero.0.end_turn();
    hero.ends("read-early", &[NOTHING, LET], &[2, 2, 2, 2]);
    hero.0.end_turn();
    hero.ends("audit", &[NOTHING, LET], &[3, 3, 3, 2]);
    assert_eq!(tracks(), (0, 2));
    hero.0.end_turn();
    hero.ends("read-early", &[NOTHING, LET], &[3, 3, 3, 2]);
    assert_eq!(tracks(), (0, 2));
    hero.0.end_turn();
    hero.ends("compel", &[], &[]);
    assert_eq!(hero.0.sheet("fate_points"), 2);
    hero.0.end_turn();
    hero.ends("fish", &[NOTHING, "Spend a Token: +2"], &[2, 2, 2, 2]);
    assert_eq!(hero.0.sheet("fate_points"), 0);
    assert_eq!(hero.0.held("free"), 2);
}
