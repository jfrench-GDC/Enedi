//! Requirement 50. CP-01 to CP-09 on installed projects.
//!
//! Three original books (a dice game, a deck game and a joint crossing), every
//! shipped rulebook with a difficulty to choose, and the shipped Dicebound dock.

use serde_json::{json, Value};

use crate::projects::published;
use crate::projects::refused_publication;
use crate::projects::Project;
use crate::regression_books::parts_row as parts;
use crate::regression_books::project;
use crate::regression_books::scene;
use crate::regression_books::SECRET;
use crate::shipped_matrix::{first, played, PLAYED};
use crate::table::*;
use crate::written::*;

/// Each original book, once for every authored choice.
fn cases(choices: &Value) -> Value {
    let choices = choices.or(json!([{}]));
    let mut cases = json!([]);
    for (name, words) in parts().pairs() {
        for choice in choices.rows() {
            cases.push(json!([name, words, choice]));
        }
    }
    cases
}

fn laid_out(name: &str, choice: &Value, seed: Dice) -> Project {
    published(
        &project(name, choice.clone()),
        seed.clone(),
        &Value::Null,
        &scene(),
    )
}

#[test]
fn requirement_50_cp01_difficulty_changes_outcome_reward_and_next_action() {
    // One seed and one line of play. Only the authored difficulty differs.
    for row in cases(&json!([{"difficulty": 2}, {"difficulty": 5}])).rows() {
        let (name, n, choice) = (row[0].s(), &row[1], &row[2]);
        {
            let _case = in_case(json!({"book": name, "choice": choice}));
            {
                let table = laid_out(name, choice, Dice::Faces(vec![4]));
                if name == "almanac" {
                    table.play("draw-card", "ada", json!({}));
                    assert_eq!(table.zone("hand", "ada"), json!(["comet"]));
                }
                table.play(n["work"].s(), "ada", json!({}));
                if name == "causeway" {
                    table.play(n["work"].s(), "bo", json!({}));
                }
                let won = choice["difficulty"] == 2;
                let seat = if name == "causeway" { "bo" } else { "ada" };
                assert_eq!(table.balance(n["reward"].s(), seat), i64::from(won));
                assert_eq!(table.offers(seat).has(&n["onward"]), won);
                if won {
                    table.play(n["onward"].s(), seat, json!({}));
                    assert_eq!(table.balance(n["charted"].s(), seat), 1);
                } else {
                    table.refuse(n["onward"].s(), seat, json!({}));
                }
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_50_cp02_an_edited_face_changes_proficiency_and_spending() {
    for row in cases(&Value::Null).rows() {
        let (name, n, choice) = (row[0].s(), &row[1], &row[2]);
        {
            let _case = in_case(json!({"book": name, "choice": choice}));
            {
                let table = laid_out(name, choice, Dice::Seed(1));
                table.play(n["gather"].s(), "ada", json!({}));
                assert!(!table.offers("ada").has(&n["spend"]));
                table.play(n["train"].s(), "ada", json!({}));
                assert_eq!(
                    json!([
                        table.balance(n["skill"].s(), "ada"),
                        table.balance(n["skill"].s(), "bo")
                    ]),
                    json!([2, 0])
                );
                table.play(n["gather"].s(), "ada", json!({}));
                assert!(table.offers("ada").has(&n["spend"]));
                table.play(n["spend"].s(), "ada", json!({"target": "bo"}));
                assert!(!table.offers("ada").has(&n["spend"]));
                // The other seat's dice keep their blank faces.
                table.play(n["gather"].s(), "bo", json!({}));
                assert!(!table.offers("bo").has(&n["spend"]));
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_50_cp03_reaction_allowance_changes_the_responses() {
    for row in cases(&json!([{"allowance": 0}, {"allowance": 1}, {"allowance": 2}])).rows() {
        let (name, n, choice) = (row[0].s(), &row[1], &row[2]);
        {
            let _case = in_case(json!({"book": name, "choice": choice}));
            {
                let table = laid_out(name, choice, Dice::Seed(1));
                let mut left = choice["allowance"].clone();
                for _ in 0..3 {
                    table.play(n["press"].s(), "ada", json!({}));
                    assert_eq!(
                        set(keys(&table.answers("ada")).rows()),
                        if left.truthy() {
                            set(["Respond", "Pass"])
                        } else {
                            set(["Pass"])
                        }
                    );
                    table.reload();
                    table.answer(if left.truthy() { "Respond" } else { "Pass" }, "ada");
                    left = json!(0.max(left.n() - 1));
                }
                assert_eq!(
                    table.balance(n["harm"].s(), "ada"),
                    2 * (3 - choice["allowance"].n())
                );
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_50_cp04_equipment_changes_the_place_and_the_other_seat() {
    for row in cases(&Value::Null).rows() {
        let (name, n, choice) = (row[0].s(), &row[1], &row[2]);
        {
            let _case = in_case(json!({"book": name, "choice": choice}));
            {
                let table = laid_out(name, choice, Dice::Faces(vec![5]));
                for seat in ["ada", "bo"] {
                    assert!(!table.offers(seat).has(&n["watch"]));
                }
                table.play(n["place"].s(), "ada", json!({}));
                assert_eq!(
                    json!([
                        table.zone(n["bag"].s(), "ada"),
                        table.zone(n["stand"].s(), "ada")
                    ]),
                    json!([[], [n["tool"]]])
                );
                assert!(table.offers("bo").has(&n["watch"]));
                table.play(n["watch"].s(), "bo", json!({}));
                assert_eq!(
                    json!([
                        table.balance(n["seen"].s(), "bo"),
                        table.balance(n["seen"].s(), "ada")
                    ]),
                    json!([1, 0])
                );
                // The tool is no longer in the bag, so it cannot be set out twice.
                table.refuse(n["place"].s(), "ada", json!({}));
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_50_cp05_action_timing_moves_clocks_and_events() {
    for row in cases(&json!([{"duration": 1}, {"duration": 2}])).rows() {
        let (name, n, choice) = (row[0].s(), &row[1], &row[2]);
        {
            let _case = in_case(json!({"book": name, "choice": choice}));
            {
                let table = laid_out(name, choice, Dice::Seed(1));
                for count in [1, 2] {
                    table.play(n["wait"].s(), "ada", json!({}));
                    let due = (choice["duration"].n() * count) >= 2;
                    assert_eq!(
                        table.state()["fired"].or(json!([])),
                        if due { json!([n["bell"]]) } else { json!([]) }
                    );
                    assert_eq!(table.offers("bo").has(&n["after"]), due);
                }
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_50_cp06_injury_and_cure_change_the_bound_check() {
    for row in cases(&Value::Null).rows() {
        let (name, n, choice) = (row[0].s(), &row[1], &row[2]);
        {
            let _case = in_case(json!({"book": name, "choice": choice}));
            {
                let table = laid_out(name, choice, Dice::Faces(vec![4, 4, 4]));
                table.play(n["place"].s(), "ada", json!({}));
                table.play(n["hurt"].s(), "ada", json!({}));
                table.play(n["watch"].s(), "ada", json!({}));
                assert_eq!(table.balance(n["seen"].s(), "ada"), 0);
                table.play(n["watch"].s(), "bo", json!({}));
                assert_eq!(table.balance(n["seen"].s(), "bo"), 1);
                table.play(n["cure"].s(), "ada", json!({}));
                table.play(n["watch"].s(), "ada", json!({}));
                assert_eq!(
                    json!([table.balance(n["seen"].s(), "ada"), table.rolls()]),
                    json!([1, [4, 4, 4]])
                );
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_50_cp07_a_grant_reaches_only_authorised_places() {
    for row in cases(&Value::Null).rows() {
        let (name, n, choice) = (row[0].s(), &row[1], &row[2]);
        {
            let _case = in_case(json!({"book": name, "choice": choice}));
            {
                let table = laid_out(name, choice, Dice::Seed(1));
                table.refuse(n["use"].s(), "ada", json!({}));
                table.play(n["learn"].s(), "ada", json!({}));
                table.reload();
                let fact = by_id(&table.engine.campaign()["facts"], SECRET).clone();
                assert_eq!(fact["known_by"], json!(["ada"]));
                for (seat, knows) in [("ada", true), ("bo", false)] {
                    assert_eq!(
                        text(table.engine.journal(seat)).contains("second arch"),
                        knows
                    );
                    assert_eq!(table.offers(seat).has(&n["use"]), knows);
                    assert_eq!(table.balance(n["clue"].s(), seat), i64::from(knows));
                }
                table.play(n["use"].s(), "ada", json!({}));
                table.refuse(n["use"].s(), "bo", json!({}));
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_50_cp08_one_procedure_serves_tools_symbols_and_a_crew() {
    for row in cases(&json!([{"helper_gain": 1}, {"helper_gain": 2}])).rows() {
        let (name, n, choice) = (row[0].s(), &row[1], &row[2]);
        {
            let _case = in_case(json!({"book": name, "choice": choice}));
            {
                let table = laid_out(name, choice, Dice::Faces(vec![1, 2]));
                let gain = choice["helper_gain"].n();
                table.play(n["place"].s(), "ada", json!({}));
                table.play(n["by_tool"].s(), "ada", json!({}));
                assert_eq!(table.balance(n["stock"].s(), "ada"), gain);
                table.play(n["by_symbol"].s(), "ada", json!({}));
                assert_eq!(table.balance(n["stock"].s(), "ada"), 2 * gain);
                table.play(n["by_symbol"].s(), "ada", json!({}));
                assert_eq!(table.balance(n["stock"].s(), "ada"), 2 * gain);
                table.play(n["by_crew"].s(), "ada", json!({}));
                table.play(n["by_crew"].s(), "bo", json!({}));
                assert_eq!(
                    json!([
                        table.balance(n["stock"].s(), "ada"),
                        table.balance(n["stock"].s(), "bo")
                    ]),
                    json!([2 * gain, gain])
                );
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_50_cp09_broken_dependencies_never_reach_a_table() {
    for (name, n) in parts().pairs().iter() {
        for (drop, missing) in [
            (json!({"without_action": n["helper"]}), n["helper"].clone()),
            (json!({"without_balance": n["guard"]}), n["guard"].clone()),
            (json!({"without_balance": n["skill"]}), n["skill"].clone()),
        ] {
            {
                let _case = in_case(json!({"book": name, "missing": missing}));
                let found = refused_publication(&project(name, drop.clone()));
                let named = json!([
                    format!("missing reference {}", text(&missing)),
                    "the cost names a resource that does not exist"
                ]);
                assert!(found.rows().iter().any(|row| named.has(row)), "{}", found);
            }
        }
        // A fact no scene holds has no consumer, so the action is withheld and spends nothing.
        {
            let _case = in_case(json!({"book": name, "missing": "fact"}));
            {
                let table = published(
                    &project(name, json!({})),
                    Dice::Seed(1),
                    &Value::Null,
                    &Value::Null,
                );
                assert!(!table.offers("ada").has(&n["learn"]));
                table.refuse(n["learn"].s(), "ada", json!({}));
                assert_eq!(table.balance(n["clue"].s(), "ada"), 0);
            }
        }
    }
}

const LADDER: &str = "How hard is it?";
const RATING: [&str; 2] = [
    "Regular: your rating or less",
    "Extreme: a fifth of your rating or less",
];
const STORY: [&str; 2] = ["Easy (3)", "Nearly impossible (10)"];
const FUDGE: [&str; 2] = ["Mediocre (+0)", "Superb (+5)"];
const TARGET: [&str; 2] = ["Easy (10)", "Hard (20)"];

/// An easy and a hard answer to the question of how hard a try is, in each book.
const SHIPPED: [(&str, [&str; 2]); 22] = [
    ("amber", ["Human", "The best there is (100)"]),
    ("brp", RATING),
    ("coc7", RATING),
    ("contextbound", FUDGE),
    ("d20", ["Easy (5)", "Heroic (30)"]),
    ("dicebound", ["Simple (8)", "Desperate (17)"]),
    ("fate", FUDGE),
    ("fifth", ["Easy (10)", "Very hard (25)"]),
    ("fitd", ["Great effect", "Limited effect"]),
    ("fourth", ["Easy (8)", "Very hard (25)"]),
    ("gumshoe", ["Trivial (2)", "Hard (6)"]),
    ("gurps", ["Easy (+4)", "Very hard (−6)"]),
    ("icrpg", ["Easy: 3 less to reach", "Hard: 3 more to reach"]),
    ("ore", ["Any set", "At least 9"]),
    ("osr", ["2 in 6", "1 in 6"]),
    ("quorum", TARGET),
    ("relay-compact", TARGET),
    ("storyteller", STORY),
    ("tiny", ["Advantage: three dice", "Disadvantage: one die"]),
    ("vampire-masquerade", STORY),
    ("world-of-darkness", STORY),
    (
        "year-zero",
        [
            "Everything is on your side (+2 dice)",
            "Very hard (−2 dice)",
        ],
    ),
];
/// Two try against the rulebook's own number, and the others spend cards or points,
/// or only move, instead.
const NO_CHOICE: [&str; 6] = [
    "ember-lite",
    "ash-ledger",
    "fogbound",
    "lantern-struggle",
    "gutterlight-duel",
    "saltglass-parlour",
];

/// The questions, where a book does not ask how hard it is.
fn question(game: &str) -> &'static str {
    match game {
        "amber" => "How good are they at it?",
        "fitd" => "How much can this do?",
        "ore" => "How high must the set be?",
        "osr" => "How likely?",
        "tiny" => "How do the odds stand?",
        "year-zero" => "Does anything help or get in the way?",
        _ => LADDER,
    }
}

/// The book's own try, with this answer and the first button for every other
/// question. Nothing when these dice pay for no try.
fn attempt(shelf: &Shelf, game: &str, seed: i64, answer: &str) -> Option<Value> {
    let sheet = &cast(game)[0]["draft"];
    let scene = json!({
        "id": "hall", "title": "Hall", "ruleset": game, "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [merged(sheet, json!({"id": "ada", "name": "Ada"}))]
    });
    let table = shelf.table(scene, "hall-table", seed, Dice::Own);
    let mut told = Value::Null;
    for action in first(game).iter().copied().chain([played(game)]) {
        if table.blocked("ada", action) {
            return None;
        }
        told = table.play("ada", action, &[]);
        let mut asked = false;
        while table.pending().truthy() {
            let panel = table.panel("ada");
            let mut open = panel["actions"]
                .rows()
                .iter()
                .filter(|row| row["id"].s().starts_with("answer-"));
            let named = open.clone().find(|row| row["label"] == answer);
            asked |= named.is_some();
            let pick = named.or_else(|| open.next()).expect("something to answer");
            told = table.play("ada", pick["id"].s(), &[]);
        }
        assert!(
            asked || action != played(game),
            "{game} never offered {answer}"
        );
    }
    Some(told["outputs"].clone())
}

/// The same dice succeed, or do more, when the try is easy.
#[test]
fn requirement_50_cp01_every_shipped_ruleset_has_a_harder_try() {
    let named = SHIPPED.iter().map(|row| row.0).chain(NO_CHOICE);
    assert_eq!(set(named), set(PLAYED.iter().map(|row| row.0)));
    let shelf = Shelf::new();
    for (game, [easy, hard]) in SHIPPED {
        let _case = in_case(game);
        shelf.stock(game);
        let asks = shipped_book(game)
            .to_string()
            .contains(&json!(question(game)).to_string());
        assert!(asks, "the book asks {}", question(game));
        let tells = |seed: i64| {
            let one = attempt(&shelf, game, seed, easy)?;
            let other = attempt(&shelf, game, seed, hard);
            let harder = game == "fitd" || other.as_ref().is_some_and(|told| told.off("success"));
            (one.on("success") && harder).then_some((one, other))
        };
        let found = (1..40).find_map(tells);
        let (one, other) = found.expect("no dice tell the easy try from the hard one");
        assert_ne!(Some(one), other);
    }
}

/// The dock at a table where every press is followed by a restart.
struct Dock(Table);

impl Dock {
    fn new(scene: impl FnOnce(&mut Value), book: impl FnOnce(&mut Value)) -> Dock {
        let scenarios = engine_folder().join("scenarios");
        let text = std::fs::read_to_string(scenarios.join("nightmare_dicebound.yaml"));
        let mut doc: Value = serde_yaml::from_str(&text.expect("the dock")).expect("a scenario");
        let second = merged(&doc["party"][0], json!({"id": "bo", "name": "Bo"}));
        doc["party"].push(second);
        scene(&mut doc);
        let mut rules = shipped_book("dicebound");
        book(&mut rules);
        let shelf = Shelf::new();
        shelf.save(rules);
        let journal = doc["journal_file"].s();
        std::fs::copy(
            scenarios.join(journal),
            shelf.path().join("scenarios").join(journal),
        )
        .expect("the journal");
        Dock(shelf.table(doc, "dock-table", 7, Dice::from([])))
    }

    fn shipped() -> Dock {
        Dock::new(|_| (), |_| ())
    }

    /// One press on known dice, then the table is opened again from its file.
    fn play(&self, who: &str, action: &str, answers: &[&str], dice: &[i64]) -> Value {
        self.0.set_out(dice);
        let told = self.0.play(who, action, answers);
        assert_eq!(self.0.dice_left(), json!([]), "every die was asked for");
        self.0.reload();
        told
    }

    fn round(&self, dice: &[i64]) {
        self.0.play("pc", "end-turn", &[]);
        self.play("pc", "round", &[], dice);
    }

    fn held(&self, who: &str, name: &str) -> i64 {
        self.0.value(who, name).n()
    }

    /// Whether the seat may press this now.
    fn open(&self, who: &str, action: &str) -> bool {
        let row = self.0.offer(who, action);
        !row.is_null() && row.off("blocked")
    }

    /// What Charles may do about an enemy's blow that would land. He takes it.
    fn blow(&self, wound: i64) -> Value {
        self.0.set_out([19, wound]);
        self.0.play("pc", "foe-turn", &[]);
        let panel = self.0.panel("pc");
        let open: Vec<&Value> = panel["actions"]
            .rows()
            .iter()
            .filter(|row| row.off("blocked"))
            .collect();
        if let Some(take) = open.iter().find(|row| row["label"] == "Take it") {
            self.0.play("pc", take["id"].s(), &[]);
        }
        list(open.iter().map(|row| &row["label"]))
    }

    fn refuses(&self, who: &str, action: &str) {
        self.0.refuses(|| self.0.play(who, action, &[]));
    }

    fn reads_the_wax(&self, who: &str, face: i64) -> Value {
        self.play(who, WAX, &["No more"], &[face])["outputs"]["success"].clone()
    }
}

const WAX: &str = "do-read-the-wax";
const DODGE: &str = "Dodge, with Finesse";
const BLOCK: &str = "Block, with Brawn";

fn change_row(book: &mut Value, part: &str, name: &str, values: Value) {
    by_id_mut(&mut book["procedures"][part], name).update(values);
}

/// Red Townsmen are on the dock from the first round, and take some killing.
fn meet(scene: &mut Value, number: usize) {
    let fight = by_id_mut(&mut scene["encounters"], "red-procession");
    fight["location"] = json!("the-dock");
    let first = fight["enemies"][0].clone();
    let townsman = |at| merged(&first, json!({"id": format!("townsman-{at}"), "hp": 40}));
    fight["enemies"] = list((0..number).map(townsman));
}

fn beat_turns(scene: &mut Value, beat: &str, turns: i64) {
    by_id_mut(&mut scene["play"]["beats"], beat)["turns"] = json!(turns);
}

#[test]
fn requirement_50_cp01_dock_difficulty_changes_the_look_and_the_next_one() {
    for (target, seen) in [
        ("Simple (8)", true),
        ("Fair (11)", true),
        ("Hard (14)", false),
    ] {
        let _case = in_case(target);
        let harder = |scene: &mut Value| {
            let wax = by_id_mut(&mut scene["play"]["doings"], "read-the-wax");
            wax["check"]["settled"]["target"] = json!(target);
        };
        let dock = Dock::new(harder, |_| ());
        dock.play("pc", "round", &[], &[1, 2, 1, 1]);
        let sanity = dock.held("pc", "sanity");
        assert_eq!(dock.reads_the_wax("pc", 9), seen);
        assert_eq!(
            dock.held("pc", "sanity") - sanity,
            if seen { 1 } else { -1 }
        );
        dock.0.replays();
        // A round after a fright throws one die more, for what the fright does.
        let fright: &[i64] = if seen { &[] } else { &[16] };
        dock.round(&[fright, &[1, 2, 1, 1]].concat());
        assert_eq!(dock.open("pc", WAX), !seen, "a mark is read once");
    }
}

#[test]
fn requirement_50_cp02_dock_an_edited_face_changes_proficiency_and_spending() {
    for edited in [true, false] {
        let _case = in_case(json!({"edited": edited}));
        let dock = Dock::new(
            |_| (),
            |book| change_row(book, "resources", "face_points", json!({"initial": 1})),
        );
        let before = dock.held("pc", "vision-faces");
        if edited {
            dock.play("pc", "improve", &["Vision", "Iron, face 4: blank"], &[]);
        }
        assert_eq!(dock.held("pc", "vision-faces") - before, i64::from(edited));
        dock.play("pc", "round", &[], &[4, 4, 4, 4]);
        assert_eq!(dock.held("pc", "vision"), i64::from(edited));
        if edited {
            dock.reads_the_wax("pc", 20);
        } else {
            dock.refuses("pc", WAX);
        }
        assert_eq!(dock.held("bo", "vision-faces"), before);
    }
}

#[test]
fn requirement_50_cp03_dock_reaction_allowance_changes_the_responses() {
    for allowance in [1, 2] {
        let _case = in_case(json!({"allowance": allowance}));
        let allowed = json!({"initial": allowance, "max": allowance});
        let dock = Dock::new(
            |scene| meet(scene, 2),
            |book| change_row(book, "resources", "reactions", allowed),
        );
        // Two of Finesse pay for two dodges. There are two enemies to dodge.
        dock.play("pc", "round", &[], &[3, 1, 1, 1]);
        dock.play("pc", "foe-turn", &[DODGE], &[19, 20]);
        assert_eq!(dock.held("pc", "finesse"), 1);
        assert_eq!(dock.blow(1).has(DODGE), allowance == 2);
    }
}

#[test]
fn requirement_50_cp04_dock_a_lantern_in_hand_holds_back_the_fog() {
    for lit in [true, false] {
        let _case = in_case(json!({"lit": lit}));
        let fog = |scene: &mut Value| {
            scene["party"][0]["inventory"].push("lantern");
            beat_turns(scene, "red-fog", 1);
        };
        let dock = Dock::new(fog, |_| ());
        if lit {
            dock.play("pc", "equip-lantern", &[], &[]);
        }
        dock.round(&[1, 2, 1, 1]);
        assert_eq!(dock.0.panel("pc")["journey"]["climate"]["label"], "Red fog");
        assert_eq!(dock.reads_the_wax("pc", 9), lit);
    }
}

#[test]
fn requirement_50_cp05_dock_rounds_move_the_captain_and_a_delay_holds_him() {
    for turns in [2, 5] {
        let _case = in_case(json!({"turns": turns}));
        let dock = Dock::new(|scene| beat_turns(scene, "cast-off", turns), |_| ());
        for done in 1..4 {
            dock.0.play("pc", "end-turn", &[]);
            dock.0.reload();
            assert_eq!(dock.open("pc", "talk-send-him-away"), done < turns);
        }
    }
}

#[test]
fn requirement_50_cp06_dock_an_injury_stops_a_hand_and_a_cure_returns_it() {
    let dock = Dock::new(|scene| meet(scene, 1), |_| ());
    dock.play("pc", "round", &[], &[1, 1, 1, 1]);
    assert!(dock.blow(4).has(BLOCK));
    // The wound costs an arm, and one arm is too few to block with.
    dock.round(&[1, 1, 2, 1, 1]);
    assert_eq!(dock.held("pc", "hands"), 1);
    assert!(!dock.blow(4).has(BLOCK));
    dock.play("pc", "set-arm", &[], &[]);
    assert_eq!(dock.held("pc", "hands"), 2);
    dock.round(&[16, 1, 2, 1, 1]);
    assert!(dock.blow(4).has(BLOCK));
}

#[test]
fn requirement_50_cp07_dock_what_one_seat_reads_reaches_only_that_seat() {
    let dock = Dock::shipped();
    dock.play("pc", "round", &[], &[1, 2, 1, 1]);
    dock.reads_the_wax("pc", 20);
    let campaign = dock.0.campaign();
    assert_eq!(
        by_id(&campaign["facts"], "sigil-true")["known_by"],
        json!(["pc"])
    );
    dock.play("bo", "round", &[], &[1, 2, 1, 1]);
    let why = dock.0.offer("pc", WAX)["blocked"].clone();
    assert!(why.has("already know"), "{why}");
    assert!(dock.open("bo", WAX));
    assert_ne!(dock.0.journal("pc"), dock.0.journal("bo"));
}

#[test]
fn requirement_50_cp08_dock_one_attempt_serves_tools_symbols_and_both_seats() {
    let crate_ = "do-open-the-crate";
    let dock = Dock::new(|scene| scene["party"][0]["inventory"].push("knife"), |_| ());
    for seat in ["pc", "bo"] {
        dock.play(seat, "round", &[], &[3, 2, 1, 1]);
    }
    // The knife opens the crate and a trained eye reads the wax, by the one procedure.
    dock.play("pc", crate_, &["No more"], &[20]);
    dock.reads_the_wax("pc", 20);
    assert_eq!(
        (dock.held("pc", "finesse"), dock.held("pc", "vision")),
        (0, 0)
    );
    let panel = dock.0.panel("pc");
    let mut items = panel["journey"]["items"].rows().iter();
    assert!(items.any(|row| row["item"] == "crowbar"));
    dock.refuses("bo", crate_);
    dock.reads_the_wax("bo", 20);
    assert_eq!(
        (dock.held("bo", "finesse"), dock.held("bo", "vision")),
        (1, 0)
    );
}

#[test]
fn requirement_50_cp09_dock_a_book_without_its_procedure_is_never_published() {
    for (part, gone) in [("procedures", "fist-brawn"), ("resources", "brawn")] {
        let _case = in_case(gone);
        let drop = |book: &mut Value| {
            book["procedures"][part]
                .rows_mut()
                .retain(|row| row["id"] != gone);
        };
        let refused = refusal(|| Dock::new(|_| (), drop));
        assert!(refused.said.truthy(), "{}", refused.why);
    }
}
