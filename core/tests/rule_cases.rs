//! Saved tests of a book's rules, and what still needs one.
use enedi_core::rule_cases::{
    basis, cases, kept, report, run, run_all, with_cases, Case, Cover, Outcome, Status,
};
use enedi_core::rule_index::{impact, propose};
use serde_json::{json, Value};

/// A lock that is picked with a check, a door it opens, a purse, a hand of two
/// cards, and a rule that asks a question.
fn book() -> Value {
    json!({
        "mechanics": {
            "difficulty": 12,
            "motto": "Nobody reads this",
            "procedures": {
                "version": 1, "binding_version": 2, "revision": "one",
                "values": [{"id": "difficulty", "type": "number", "initial": 1}],
                "resources": [
                    {"id": "picks", "label": "Picks", "min": 0, "max": 9, "initial": 2, "owner": "personal"},
                    {"id": "skill", "label": "Skill", "min": 0, "max": 9, "initial": 1, "owner": "personal"},
                    {"id": "open", "label": "Doors open", "min": 0, "max": 3, "initial": 0, "owner": "shared"}
                ],
                "tracks": [{"id": "noise", "label": "Noise", "min": 0, "max": 4, "initial": 1, "owner": "shared"}],
                "procedures": [
                    {"id": "pick", "label": "Pick the lock", "actor": "self", "player_action": true,
                     "automation_level": "automated", "inputs": [],
                     "outputs": [{"name": "success", "type": "boolean"}],
                     "cost": [{"resource": "picks", "amount": 1}],
                     "steps": [
                        {"op": "call", "procedure": "test", "inputs": {}},
                        {"op": "branch", "when": {"ref": "success"},
                         "then": [{"op": "adjust", "resource": "open", "amount": {"lit": 1}}],
                         "else": [{"op": "advance", "track": "noise", "amount": {"lit": 1}}]}
                     ]},
                    {"id": "test", "label": "Test", "actor": "self", "player_action": false, "inputs": [],
                     "outputs": [{"name": "success", "type": "boolean"}],
                     "steps": [
                        {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum",
                         "modifiers": [{"label": "Skill", "value": {"ref": "resource.skill"}, "source": "skill"}],
                         "against": {"ref": "value.difficulty"}},
                        {"op": "set", "name": "success", "type": "boolean",
                         "value": {"calc": "gte", "of": [{"read": "die", "reading": "margin"}, {"lit": 0}]}}
                     ]},
                    {"id": "enter", "label": "Go through", "actor": "self", "player_action": true,
                     "automation_level": "automated", "inputs": [], "outputs": [],
                     "available": {"calc": "gte", "of": [{"ref": "resource.open"}, {"lit": 1}]},
                     "steps": [
                        {"op": "choice", "as": "pace", "type": "number", "prompt": "How?",
                         "options": [{"id": "slow", "label": "Slowly", "value": 0},
                                     {"id": "fast", "label": "Fast", "value": 2}]},
                        {"op": "choice", "as": "close", "type": "number", "prompt": "Shut it behind you?",
                         "options": [{"id": "yes", "label": "Yes", "value": 1},
                                     {"id": "no", "label": "No", "value": 0}]},
                        {"op": "advance", "track": "noise", "amount": {"ref": "pace"}},
                        {"op": "adjust", "resource": "open", "amount": {"calc": "mul", "of": [{"ref": "close"}, {"lit": -1}]}}
                     ]}
                ]
            }
        }
    })
}

fn case(body: Value) -> Case {
    let mut all = json!({
        "id": "one", "label": "One", "rule": "procedures.pick", "seed": "7",
        "people": [{"id": "ada", "name": "Ada", "kind": "pc"}, {"id": "bo", "name": "Bo", "kind": "pc"}],
    });
    for (key, value) in body.as_object().unwrap() {
        all[key] = value.clone();
    }
    serde_json::from_value(all).unwrap()
}

fn change<'a>(out: &'a Outcome, who: &str, what: &str) -> (&'a Value, &'a Value) {
    let row = out
        .changes
        .iter()
        .find(|row| row.who == who && row.what == what);
    let row = row.unwrap_or_else(|| panic!("{what}: {out:#?}"));
    (&row.before, &row.after)
}

#[test]
fn a_case_decides_the_start_and_the_dice_and_shows_why_it_went_so() {
    let book = book();
    let before = book.clone();
    let out = run(
        &book,
        &case(json!({
            "start": [{"who": "ada", "is": "resource", "id": "skill", "value": 4}],
            "draws": [{"roll": "die", "faces": [8]}],
            "expect": {"success": true, "opens": ["enter"],
                "after": [{"who": "ada", "is": "resource", "id": "picks", "value": 1},
                          {"is": "resource", "id": "open", "value": 1},
                          {"is": "clock", "id": "noise", "value": 1}]}
        })),
    );
    assert_eq!(out.status, Status::Passed, "{out:#?}");
    assert_eq!(book, before);
    assert_eq!(out.checks.len(), 5);
    assert_eq!(out.before["ada"]["resource.skill"], 4);
    assert_eq!(out.before["bo"]["resource.skill"], 1);
    assert_eq!(
        change(&out, "ada", "resource.picks"),
        (&json!(2), &json!(1))
    );
    assert_eq!(change(&out, "", "resource.open"), (&json!(0), &json!(1)));

    // The door opened for both, and the result says what it waited for.
    let opened: Vec<(&str, &str)> = (out.opened.iter())
        .map(|row| (row.who.as_str(), row.action.as_str()))
        .collect();
    assert_eq!(opened, [("ada", "enter"), ("bo", "enter")]);
    assert_eq!(out.opened[0].because, ["resource.open"]);
    assert_eq!(out.opened[0].label, "Go through");

    // Each step says what it looked at.
    let roll = out.steps.iter().find(|step| step.op == "roll").unwrap();
    assert_eq!((roll.rule.as_str(), roll.who.as_str()), ("test", "ada"));
    assert_eq!(roll.faces, json!([8]));
    let read = |name: &str| {
        let row = roll.reads.iter().find(|row| row["name"] == name);
        row.unwrap()["value"].clone()
    };
    assert_eq!(read("value.difficulty"), 12);
    assert_eq!(read("resource.skill"), 4);
    let branch = out.steps.iter().find(|step| step.op == "branch").unwrap();
    assert_eq!(branch.met, Some(true));
    assert!(
        out.steps.iter().all(|step| !step.says.is_empty()),
        "{out:#?}"
    );
    let last = out.steps.last().unwrap();
    assert_eq!((last.op.as_str(), last.changes.len()), ("adjust", 1));
}

#[test]
fn the_same_case_fails_when_the_rule_moves_and_says_what_it_got() {
    let one = case(json!({
        "draws": [{"roll": "die", "faces": [11]}],
        "expect": {"success": true, "opens": ["enter"]}
    }));
    assert_eq!(run(&book(), &one).status, Status::Passed);
    let harder = propose(
        &book(),
        &json!({"set": "/mechanics/difficulty", "value": 13}),
    )
    .unwrap();
    let out = run(&harder, &one);
    assert_eq!(out.status, Status::Failed);
    assert_eq!(out.success, Some(false));
    assert!(out.checks.iter().all(|row| !row.ok));
    assert_eq!(change(&out, "", "clock.noise"), (&json!(1), &json!(2)));
}

#[test]
fn several_answers_are_given_in_turn() {
    let start = json!([{"is": "resource", "id": "open", "value": 1}]);
    let one = |answers: Value| {
        run(
            &book(),
            &case(
                json!({"rule": "procedures.enter", "start": start, "answers": answers,
                "expect": {"after": [{"is": "clock", "id": "noise", "value": 3}], "shuts": ["enter"]}}),
            ),
        )
    };
    let out = one(json!([{"option": "fast"}, {"who": "ada", "option": "yes"}]));
    assert_eq!(out.status, Status::Passed, "{out:#?}");
    // Every step is there, also those before the questions.
    let ops: Vec<&str> = out.steps.iter().map(|step| step.op.as_str()).collect();
    assert_eq!(ops, ["choice", "choice", "advance", "adjust"]);

    let out = one(json!([{"option": "fast"}]));
    assert_eq!(out.status, Status::Unfinished);
    assert!(out.steps.iter().all(|step| !step.op.is_empty()), "{out:#?}");
    let asking = out.asking.unwrap();
    assert_eq!(asking["prompt"], "Shut it behind you?");
    assert_eq!(asking["who"], json!(["ada"]));
    assert_eq!(asking["options"][0]["id"], "yes");

    for (answers, reason) in [
        (json!([{"option": "sideways"}]), "not one of the answers"),
        (json!([{"who": "bo", "option": "fast"}]), "for ada"),
    ] {
        let out = one(answers);
        assert_eq!(out.status, Status::Broken);
        assert!(out.reason.contains(reason), "{}", out.reason);
    }
    let out = one(json!([{"option": "fast"}, {"option": "yes"}, {"option": "yes"}]));
    assert_eq!(out.status, Status::Failed);
}

#[test]
fn a_refusal_can_be_what_the_case_expects_and_changes_nothing() {
    let broke = json!([{"who": "ada", "is": "resource", "id": "picks", "value": 0}]);
    let out = run(
        &book(),
        &case(json!({"start": broke, "expect": {"refused": ""}})),
    );
    assert_eq!(out.status, Status::Passed, "{out:#?}");
    assert!(!out.reason.is_empty());
    assert_eq!(out.before, out.after);
    assert!(out.changes.is_empty() && out.steps.is_empty());
    // Without that expectation a refusal is a failure.
    let out = run(&book(), &case(json!({"start": broke})));
    assert_eq!(out.status, Status::Failed);
    let out = run(&book(), &case(json!({"expect": {"refused": "picks"}})));
    assert_eq!(out.status, Status::Failed);
}

/// A rule that stops itself after an answer is a result, with its cost given back.
#[test]
fn a_rule_that_cancels_after_an_answer_is_not_a_broken_case() {
    let mut book = book();
    book["mechanics"]["procedures"]["journeys"] =
        json!({"version": 1, "items": [{"id": "pan", "label": "Pan"}]});
    book["kit"] = json!({"items": {"pan": {"id": "pan", "name": "Pan"}}});
    book["mechanics"]["procedures"]["procedures"][0]["steps"] = json!([
        {"op": "choice", "as": "sure", "type": "number", "prompt": "Sure?",
         "options": [{"id": "no", "label": "No", "value": 0}]},
        {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
        {"op": "journey", "do": "say", "text": "Never mind."},
        {"op": "cancel", "refund": ["cost"], "stop": true}
    ]);
    let one = |expect: Value| {
        let body = json!({"answers": [{"option": "no"}], "draws": [{"faces": [5]}],
            "expect": expect});
        run(&book, &case(body))
    };
    let out = one(json!({"refused": "cancelled",
        "after": [{"who": "ada", "is": "resource", "id": "picks", "value": 2}]}));
    assert_eq!(out.status, Status::Passed, "{out:#?}");
    assert_eq!(out.steps.last().unwrap().op, "cancel");
    assert_eq!(
        (&out.rolls, &out.says[..]),
        (&vec![json!([5])], &["Never mind.".to_string()][..])
    );
    assert!(out.changes.is_empty(), "{out:#?}");
    assert_eq!(one(json!({"success": true})).status, Status::Failed);
}

#[test]
fn a_case_that_cannot_be_set_up_says_why() {
    for (body, reason) in [
        (json!({"rule": "procedures.gone"}), "not in this book"),
        (json!({"actor": "cy"}), "not at this table"),
        (
            json!({"start": [{"is": "resource", "id": "gold", "value": 1}]}),
            "not in this book",
        ),
        (
            json!({"start": [{"is": "weather", "id": "rain"}]}),
            "cannot start",
        ),
        (json!({"action": "enter"}), "does not offer"),
    ] {
        let out = run(&book(), &case(body));
        assert_eq!(out.status, Status::Broken, "{reason}");
        assert!(out.reason.contains(reason), "{}", out.reason);
    }
    // A face the die does not have stops the rule.
    let out = run(
        &book(),
        &case(json!({"draws": [{"roll": "die", "faces": [21]}]})),
    );
    assert_eq!(out.status, Status::Failed);
    assert!(out.reason.contains("1 to 20"), "{}", out.reason);
    // Dice for a roll that never comes are told, so a typing slip is seen.
    let out = run(
        &book(),
        &case(json!({"draws": [{"roll": "dye", "faces": [2]}]})),
    );
    assert!(out
        .checks
        .iter()
        .any(|row| row.what == "unused dice" && !row.ok));
}

#[test]
fn a_rule_that_only_others_run_can_be_tested_alone() {
    let out = run(
        &book(),
        &case(
            json!({"rule": "procedures.test", "draws": [{"faces": [20]}],
            "expect": {"success": true}}),
        ),
    );
    assert_eq!(out.status, Status::Passed, "{out:#?}");
    assert!(out.changes.is_empty());
}

/// A kitchen: a pan that allows an attack on a guest who answers back, a
/// hand of cards, a state, and a vote between two seats.
fn kitchen() -> Value {
    json!({
        "mechanics": {"heat": 9, "procedures": {
            "version": 1, "binding_version": 2, "revision": "k",
            "values": [{"id": "heat", "type": "number", "initial": 9}],
            "resources": [{"id": "calm", "label": "Calm", "min": 0, "max": 9, "initial": 6, "owner": "personal"}],
            "tracks": [], "conditions": [{"id": "soaked", "label": "Soaked"}], "facts": [{"id": "recipe"}],
            "zones": [{"id": "deck", "visibility": "hidden", "initial": ["salt", "pepper", "thyme"]},
                      {"id": "hand", "owner": "personal", "visibility": "owner", "initial": []}],
            "cards": [{"id": "salt", "label": "Salt"}, {"id": "pepper", "label": "Pepper"}, {"id": "thyme", "label": "Thyme"}],
            "procedures": [
                {"id": "flip", "label": "Flip", "actor": "self", "player_action": false, "inputs": [],
                 "outputs": [{"name": "success", "type": "boolean"}],
                 "steps": [
                    {"op": "roll", "as": "wrist", "count": {"lit": 2}, "sides": 6, "mode": "sum",
                     "modifiers": [], "against": {"ref": "value.heat"}},
                    {"op": "set", "name": "success", "type": "boolean",
                     "value": {"calc": "gte", "of": [{"read": "wrist", "reading": "margin"}, {"lit": 0}]}}]},
                {"id": "vote", "label": "Vote", "actor": "self", "player_action": true,
                 "automation_level": "automated", "inputs": [], "outputs": [],
                 "available": {"fact": "recipe"},
                 "steps": [
                    {"op": "choice", "as": "dish", "type": "boolean", "prompt": "Soup?", "participants": ["cook", "waiter"],
                     "options": [{"id": "yes", "label": "Yes", "value": true}, {"id": "no", "label": "No", "value": false}]},
                    {"op": "draw", "from": "deck", "to": "hand", "count": {"lit": 1}}]}
            ],
            "journeys": {"version": 1,
                "items": [{"id": "pan", "label": "Pan"}],
                "fight": {
                    "attacks": [{"id": "clang", "label": "Clang", "weapon": "pan", "check": {"uses": "flip"},
                        "harm": {"resource": "calm", "amount": 4},
                        "success": [{"do": "status", "status": "soaked"}]}],
                    "foes": [{"id": "critic", "label": "Critic", "health": "calm", "starts": {"calm": 3}}],
                    "defeat": {"resource": "calm"}}}
        }},
        "kit": {"items": {"pan": {"id": "pan", "name": "Pan"}}}
    })
}

fn diner(body: Value) -> Case {
    let mut all = json!({"id": "k", "rule": "journeys.attacks.clang",
        "people": [{"id": "cook", "name": "Cook", "kind": "pc"}, {"id": "waiter", "name": "Waiter", "kind": "pc"},
                   {"id": "guest", "name": "Guest", "kind": "enemy", "template": "critic"}]});
    for (key, value) in body.as_object().unwrap() {
        all[key] = value.clone();
    }
    serde_json::from_value(all).unwrap()
}

#[test]
fn an_attack_needs_its_item_and_lands_on_the_target() {
    let armed = json!([{"who": "cook", "is": "item", "id": "pan", "value": "worn"}]);
    let hit = diner(
        json!({"target": "guest", "start": armed, "draws": [{"roll": "wrist", "faces": [4, 5]}],
        "expect": {"success": true, "after": [{"who": "guest", "is": "resource", "id": "calm", "value": 0},
            {"who": "cook", "is": "item", "id": "pan", "value": 1},
            {"who": "cook", "is": "condition", "id": "soaked"}]}}),
    );
    let out = run(&kitchen(), &hit);
    assert_eq!(out.status, Status::Passed, "{out:#?}");
    assert_eq!(out.before["guest"]["resource.calm"], 3);
    assert_eq!(out.before["waiter"]["resource.calm"], 6);

    // With nobody named, the whole table is asked.
    let anyone = |after: Value| {
        let case = Case {
            expect: serde_json::from_value(json!({"after": after})).unwrap(),
            ..hit.clone()
        };
        run(&kitchen(), &case).status
    };
    let there =
        json!([{"is": "item", "id": "pan", "value": 1}, {"is": "condition", "id": "soaked"}]);
    assert_eq!(anyone(there), Status::Passed);
    for gone in ["item", "condition"] {
        let id = if gone == "item" { "pan" } else { "soaked" };
        let none = json!([{"is": gone, "id": id, "value": false}]);
        assert_eq!(anyone(none), Status::Failed, "{gone}");
    }

    // A number this table does not have is a slip, and no match for an empty value.
    assert_eq!(
        anyone(json!([{"is": "resource", "id": "clam"}])),
        Status::Failed
    );

    // Nobody here holds the pan.
    let bare = diner(json!({"target": "guest", "expect": {"refused": ""}}));
    assert_eq!(run(&kitchen(), &bare).status, Status::Passed);

    // The check's difficulty reaches the attack's result through two rules.
    let cooler = propose(&kitchen(), &json!({"set": "/mechanics/heat", "value": 10})).unwrap();
    assert_ne!(basis(&kitchen(), &hit), basis(&cooler, &hit));
    assert_eq!(run(&cooler, &hit).status, Status::Failed);
}

#[test]
fn two_seats_answer_and_a_pile_is_set() {
    let start = json!([{"is": "fact", "id": "recipe"},
        {"is": "pile", "id": "hand", "who": "cook", "value": ["pepper"]},
        {"is": "pile", "id": "deck", "value": ["thyme", "salt"]}]);
    let one = diner(json!({"rule": "procedures.vote", "start": start,
        "answers": [{"who": "waiter", "option": "no"}, {"who": "cook", "option": "yes"}],
        "expect": {"after": [{"is": "pile", "id": "hand", "who": "cook", "value": ["pepper", "thyme"]},
            {"is": "pile", "id": "deck", "value": ["salt"]}]}}));
    let out = run(&kitchen(), &one);
    assert_eq!(out.status, Status::Passed, "{out:#?}");

    let half = Case {
        answers: one.answers[..1].to_vec(),
        ..one.clone()
    };
    let asking = run(&kitchen(), &half).asking.unwrap();
    assert_eq!(asking["who"], json!(["cook"]));

    // A character who does not know the recipe cannot call the vote.
    let unknown = Case {
        start: one.start[1..].to_vec(),
        ..one
    };
    assert_eq!(run(&kitchen(), &unknown).status, Status::Failed);
}

/// The lock book with a round of two phases, and a rule that asks other seats.
fn rounds() -> Value {
    let mut book = book();
    let play = &mut book["mechanics"]["procedures"];
    play["turns"] = json!({"phases": [
        {"id": "plan", "label": "Plan", "who": "each", "actions": ["deal"]},
        {"id": "act", "label": "Act", "who": "each", "until": "passed",
         "order": {"by": {"ref": "resource.skill"}}}
    ]});
    play["resources"][0]["other_write"] = json!(true);
    let offer = |ask: Value| {
        json!({"op": "choice", "as": "deal", "type": "text", "prompt": "Deal?", "ask": ask,
            "options": [{"id": "yes", "label": "Yes", "value": "yes"},
                        {"id": "no", "label": "No", "value": "no"}]})
    };
    let gave = json!({"asked": "deal", "gave": "yes"});
    let row = |id: &str, steps: Value| {
        json!({"id": id, "label": id, "actor": "self", "player_action": true, "inputs": [],
            "automation_level": "automated", "outputs": [], "steps": steps})
    };
    let rows = play["procedures"].as_array_mut().unwrap();
    rows.push(row(
        "deal",
        json!([offer(json!({"who": "next"})),
            {"op": "adjust", "resource": "picks", "amount": {"lit": 1}, "target": gave}]),
    ));
    rows.push(row(
        "poll",
        json!([offer(json!({"who": "others"})),
            {"op": "adjust", "resource": "open", "amount": gave},
            {"op": "turn", "do": "end_phase"}]),
    ));
    book
}

#[test]
fn a_question_goes_to_the_seats_a_rule_chose() {
    let one = case(
        json!({"rule": "procedures.deal", "answers": [{"option": "yes"}],
        "expect": {"after": [{"who": "bo", "is": "resource", "id": "picks", "value": 3},
                             {"who": "ada", "is": "resource", "id": "picks", "value": 2}]}}),
    );
    let out = run(&rounds(), &one);
    assert_eq!(out.status, Status::Passed, "{out:#?}");

    let mut asking = one.clone();
    asking.answers.clear();
    let out = run(&rounds(), &asking);
    assert_eq!(out.status, Status::Unfinished);
    assert_eq!(out.asking.unwrap()["who"], json!(["bo"]));

    // The one who asks cannot answer for the other.
    let mut own = one;
    own.answers[0].who = "ada".into();
    let out = run(&rounds(), &own);
    assert_eq!(out.status, Status::Broken);
    assert!(out.reason.contains("bo"), "{}", out.reason);

    // A list of seats that is one long is still a list.
    let poll = case(
        json!({"rule": "procedures.poll", "answers": [{"option": "yes"}],
        "start": [{"is": "phase", "id": "act", "who": "ada"}],
        "expect": {"after": [{"is": "resource", "id": "open", "value": 1}]}}),
    );
    let out = run(&rounds(), &poll);
    assert_eq!(out.status, Status::Passed, "{out:#?}");
}

#[test]
fn a_case_starts_in_a_phase_and_sees_whose_turn_comes() {
    // It is nobody else's turn, and only some actions fit the phase.
    for (who, rule, words) in [
        ("bo", "procedures.deal", "Ada's turn"),
        ("ada", "procedures.pick", "Not in the Plan phase"),
    ] {
        let one = case(json!({"actor": who, "rule": rule, "expect": {"refused": words}}));
        let out = run(&rounds(), &one);
        assert_eq!(out.status, Status::Passed, "{out:#?}");
    }
    // The last seat of a phase ends its turn, and the next phase opens its actions.
    let over = case(json!({"rule": "", "action": "end-turn", "actor": "bo",
        "start": [{"who": "bo", "is": "resource", "id": "skill", "value": 5},
                  {"is": "phase", "id": "plan", "who": "bo", "value": 3}],
        "expect": {"opens": ["pick"],
            "after": [{"is": "phase", "id": "act"}, {"is": "phase", "id": "plan", "value": false},
                      {"is": "round", "value": 3}, {"who": "bo", "is": "turn"},
                      {"who": "ada", "is": "turn", "value": false}]}}));
    let out = run(&rounds(), &over);
    assert_eq!(out.status, Status::Passed, "{out:#?}");
    let pick = out.opened.iter().find(|row| row.action == "pick").unwrap();
    assert_eq!(pick.because, ["phase.act"]);

    // Passing is an action of its own, and only where the phase has it.
    let pass = |phase: &str| {
        case(json!({"rule": "", "action": "pass-turn",
            "start": [{"is": "phase", "id": phase, "who": "ada"}]}))
    };
    assert_eq!(run(&rounds(), &pass("act")).status, Status::Ran);
    assert_eq!(run(&rounds(), &pass("plan")).status, Status::Failed);

    let gone = case(json!({"start": [{"is": "phase", "id": "sleep"}]}));
    assert_eq!(run(&rounds(), &gone).status, Status::Broken);

    // Moving a rule out of its phase makes an older result out of date.
    let deal = case(json!({"rule": "procedures.deal"}));
    let at = "/mechanics/procedures/turns/phases/0/actions/0";
    let moved = propose(&rounds(), &json!({"set": at, "value": "pick"})).unwrap();
    assert_ne!(basis(&rounds(), &deal), basis(&moved, &deal));
}

#[test]
fn the_same_seed_gives_the_same_result() {
    let one = case(json!({}));
    assert_eq!(run(&book(), &one), run(&book(), &one));
    assert_eq!(run(&book(), &one).status, Status::Ran);
}

#[test]
fn the_report_names_untested_rules_failures_old_results_and_unread_fields() {
    let passing = case(json!({"draws": [{"faces": [20]}], "expect": {"success": true}}));
    let failing = Case {
        id: "two".into(),
        expect: serde_json::from_value(json!({"success": false})).unwrap(),
        ..passing.clone()
    };
    let fresh = with_cases(&book(), &[passing.clone(), failing.clone()]);
    let told = report(&fresh).unwrap();
    assert_eq!((told.failed.len(), told.older.len()), (0, 2));
    assert!(told.older.iter().all(|row| row.status.is_none()));

    // Run them and keep the results with the book, through a save.
    let all: Vec<Case> = (cases(&fresh).unwrap().iter())
        .zip(run_all(&fresh).unwrap())
        .map(|(case, out)| kept(case, &out))
        .collect();
    let saved: Value = serde_json::from_str(&with_cases(&book(), &all).to_string()).unwrap();
    assert_eq!(cases(&saved).unwrap(), all);
    let told = report(&saved).unwrap();
    assert!(told.older.is_empty());
    assert_eq!(told.failed.len(), 1);
    assert_eq!(told.failed[0].case, "two");
    assert_eq!(told.failed[0].path, "/cases/1");
    let cover = |key: &str| told.rules.iter().find(|row| row.key == key).unwrap();
    assert_eq!(cover("procedures.pick").cover, Cover::Tested);
    assert_eq!(cover("procedures.pick").cases, ["one", "two"]);
    assert_eq!(cover("procedures.test").cover, Cover::Through);
    assert_eq!(cover("procedures.enter").cover, Cover::Untested);
    let unread: Vec<&str> = told.unread.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(unread, ["rules.motto", "tracks.noise"]);

    // A number that the rule uses, two rules away, makes the results old.
    let harder = propose(
        &saved,
        &json!({"set": "/mechanics/difficulty", "value": 13}),
    )
    .unwrap();
    assert_eq!(report(&harder).unwrap().older.len(), 2);
    // A name or an unrelated rule does not.
    for (pointer, value) in [
        ("/mechanics/motto", json!("Other words")),
        ("/mechanics/procedures/procedures/0/label", json!("Open it")),
        ("/cases/0/label", json!("A better name")),
    ] {
        let other = propose(&saved, &json!({"set": pointer, "value": value})).unwrap();
        assert!(report(&other).unwrap().older.is_empty(), "{pointer}");
    }
    assert_ne!(basis(&saved, &all[0]), basis(&harder, &all[0]));

    // An edit lists the cases to run again, and a removal the cases it breaks.
    let reached = impact(&saved, &harder).reaches;
    assert!(reached.iter().any(|row| row.key == "cases.one"));
    let without = propose(&saved, &json!({"remove": "procedures.pick"})).unwrap();
    let broken = impact(&saved, &without).breaks;
    assert!(
        broken.iter().any(|row| row.path == "/cases/0/rule"),
        "{broken:#?}"
    );
    assert_eq!(report(&without).unwrap().failed.len(), 2);
}

fn shipped() -> Vec<(String, Value)> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../engine/rulesets");
    let mut out = Vec::new();
    for file in std::fs::read_dir(folder).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|kind| kind == "json") {
            let text = std::fs::read_to_string(&path).unwrap();
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            out.push((name, serde_json::from_str(&text).unwrap()));
        }
    }
    out.sort_by(|one, two| one.0.cmp(&two.0));
    out
}

/// The cases that a shipped game carries hold.
#[test]
fn the_cases_that_ship_with_a_game_pass() {
    let mut games = 0;
    for (game, book) in shipped() {
        let all = run_all(&book).unwrap();
        games += usize::from(!all.is_empty());
        for out in all {
            assert_eq!(out.status, Status::Passed, "{game} {out:#?}");
        }
    }
    assert!(games > 0);
}

/// The report and the cases work on real books: each rule that can be pressed
/// either runs, waits for an answer, or says why it cannot start.
#[test]
fn every_rule_of_a_shipped_game_can_have_a_case() {
    let mut ended = 0;
    for (game, book) in shipped() {
        let told = report(&book).unwrap();
        for rule in &told.rules {
            let inputs: serde_json::Map<String, Value> =
                (book.pointer(&rule.path).unwrap()["inputs"].as_array())
                    .into_iter()
                    .flatten()
                    .filter(|input| input["source"].is_null())
                    .map(|input| {
                        let value = if input["type"] == "boolean" {
                            json!(false)
                        } else {
                            json!(1)
                        };
                        (input["name"].as_str().unwrap().to_string(), value)
                    })
                    .collect();
            let out = run(&book, &case(json!({"rule": rule.key, "inputs": inputs})));
            match out.status {
                Status::Broken => panic!("{game} {}: {}", rule.key, out.reason),
                Status::Ran => ended += 1,
                _ => assert!(
                    out.asking.is_some() || !out.reason.is_empty(),
                    "{game} {out:#?}"
                ),
            }
        }
    }
    assert!(ended > 40, "{ended}");
}

/// A yard of three places in a row, with a gate before the last.
fn yard() -> Value {
    json!({"mechanics": {"procedures": {
        "version": 1, "binding_version": 2, "revision": "one", "values": [],
        "resources": [{"id": "score", "label": "Score", "min": 0, "max": 9, "initial": 0, "owner": "personal"}],
        "boards": [{"id": "yard", "name": "The yard",
            "layouts": [{"id": "way", "shape": {"kind": "points"}, "spots": [
                {"id": "1"}, {"id": "2"}, {"id": "3"}]}],
            "links": [{"id": "path", "from": "way/1", "to": "way/2"},
                      {"id": "gate", "from": "way/2", "to": "way/3", "open": false}],
            "pieces": [{"id": "pawn", "name": "Pawn", "each": 2, "start": ["way/1"],
                "blocks": "nothing"}]}],
        "procedures": [{"id": "walk", "label": "Walk", "actor": "self", "player_action": true,
            "automation_level": "automated", "inputs": [], "outputs": [],
            "steps": [{"op": "board", "do": "move", "board": "yard", "piece": "pawn", "as": "went",
                "spaces": {"lit": 1}}]}]
    }}})
}

#[test]
fn a_case_sets_a_board_up_and_says_where_the_pieces_end() {
    let walk = |gate: &str, more: Value| {
        let mut body = json!({"rule": "procedures.walk", "action": "walk",
            "start": [{"who": "ada", "is": "piece", "id": "yard.pawn", "value": "way/2"},
                      {"is": "crossing", "id": "yard.gate", "value": gate}]});
        for (key, value) in more.as_object().unwrap() {
            body[key] = value.clone();
        }
        run(&yard(), &case(body))
    };
    let expect = json!({"after": [
        {"who": "ada", "is": "piece", "id": "yard.pawn", "value": ["way/3"]},
        {"who": "bo", "is": "piece", "id": "yard.pawn", "value": ["way/1", "way/1"]},
        {"is": "crossing", "id": "yard.gate", "value": "open"}]});
    let out = walk(
        "open",
        json!({"answers": [{"option": "way/3"}], "expect": expect}),
    );
    assert_eq!(out.status, Status::Passed, "{out:#?}");
    assert_eq!(
        change(&out, "ada", "piece.yard.pawn"),
        (&json!(["way/2"]), &json!(["way/3"]))
    );
    // With the gate shut that place is not an answer.
    let shut = walk("close", json!({"answers": [{"option": "way/3"}]}));
    assert_eq!(shut.status, Status::Broken, "{shut:#?}");

    for (start, says) in [
        (
            json!({"is": "piece", "id": "moor.pawn", "value": []}),
            "a board",
        ),
        (
            json!({"is": "piece", "id": "yard.king", "value": []}),
            "king",
        ),
        (
            json!({"is": "piece", "id": "yard.pawn", "value": ["way/9"]}),
            "way/9",
        ),
        (
            json!({"is": "piece", "id": "yard.pawn", "value": ["way/1", "way/1", "way/1"]}),
            "only 2",
        ),
        (
            json!({"is": "crossing", "id": "yard.moat", "value": "open"}),
            "moat",
        ),
    ] {
        let mut start = start;
        start["who"] = json!("ada");
        let out = run(
            &yard(),
            &case(json!({"rule": "procedures.walk", "start": [start]})),
        );
        assert_eq!(out.status, Status::Broken, "{out:#?}");
        assert!(out.reason.contains(says), "{says}: {}", out.reason);
    }
}

#[test]
fn a_case_locks_in_sealed_answers_and_acts_on_them_in_order() {
    let mut book = book();
    let rows = book.pointer_mut("/mechanics/procedures/procedures");
    rows.and_then(Value::as_array_mut).unwrap().push(json!({
        "id": "bids", "label": "Bids", "actor": "self", "player_action": true, "inputs": [],
        "automation_level": "automated", "outputs": [], "steps": [
            {"op": "choice", "as": "bid", "type": "number", "prompt": "Bid", "ask": {"who": "everyone"},
             "sealed": {"change": true, "amount": {"from": {"lit": 0}, "to": {"lit": 5}}}},
            {"op": "each_answer", "asked": "bid", "as": "best", "order": "answer", "steps": [
                {"op": "branch", "when": {"calc": "eq", "of": [{"ref": "best.place"}, {"lit": 1}]},
                 "then": [{"op": "adjust", "resource": "picks", "amount": {"ref": "best"}}], "else": []}]}
        ]}));
    let bids = json!({"rule": "procedures.bids", "answers": [
        {"who": "bo", "value": 1}, {"who": "bo", "value": 4}, {"who": "bo", "option": "lock"},
        {"who": "ada", "value": 3}, {"who": "ada", "option": "lock"}]});
    let out = run(&book, &case(bids));
    assert_eq!(out.changes.len(), 1, "{out:#?}");
    assert_eq!(change(&out, "bo", "resource.picks"), (&json!(2), &json!(6)));
}

#[test]
fn a_case_has_the_gm_settle_what_the_table_disputes() {
    let mut book = book();
    let rows = book.pointer_mut("/mechanics/procedures/procedures");
    rows.and_then(Value::as_array_mut).unwrap().push(json!({
        "id": "pull", "label": "Pull", "actor": "self", "player_action": true, "inputs": [],
        "automation_level": "automated", "outputs": [], "steps": [
            {"op": "observe", "as": "stands", "type": "boolean", "prompt": "Does it stand?",
             "agree": {"who": "others"}, "judge": "gm"},
            {"op": "branch", "when": {"ref": "stands"},
             "then": [{"op": "adjust", "resource": "picks", "amount": {"lit": 1}}], "else": []}]}));
    for (ruling, gains) in [("Yes", 1), ("No", 0)] {
        let ruled = json!({"rule": "procedures.pull", "answers": [
            {"who": "ada", "option": "yes"}, {"who": "bo", "option": "object"},
            {"option": ruling}]});
        let out = run(&book, &case(ruled));
        assert_eq!((out.reason.as_str(), &out.asking), ("", &None), "{out:#?}");
        assert_eq!(out.changes.len(), gains, "{ruling}: {out:#?}");
    }
}

#[test]
fn a_case_lets_the_time_of_a_question_run_out() {
    let mut book = book();
    let rows = book.pointer_mut("/mechanics/procedures/procedures");
    rows.and_then(Value::as_array_mut).unwrap().push(json!({
        "id": "fuse", "label": "Fuse", "actor": "self", "player_action": true, "inputs": [],
        "automation_level": "automated", "outputs": [], "steps": [
            {"op": "choice", "as": "wire", "type": "text", "prompt": "Which wire?",
             "options": [{"id": "red", "label": "Red"}, {"id": "none", "label": "None"}],
             "time": {"limit": {"lit": 20}, "out": "none"}},
            {"op": "branch", "when": {"ref": "wire.late"},
             "then": [{"op": "adjust", "resource": "picks", "amount": {"ref": "wire.seconds"}}],
             "else": []}]}));
    let late = json!({"rule": "procedures.fuse", "answers": [{"option": "time-up"}]});
    let out = run(&book, &case(late));
    assert_eq!(out.changes.len(), 1, "{out:#?}");
    let quick = json!({"rule": "procedures.fuse", "answers": [{"option": "red"}]});
    let out = run(&book, &case(quick));
    assert!(out.changes.is_empty() && out.reason.is_empty(), "{out:#?}");
}
