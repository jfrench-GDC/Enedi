//! M11 part A. Authored rounds and phases, with whose turn it is kept by the rules.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, lit, published, ref_to, refused_publication, resource, Project,
};
use crate::table::*;

fn three_seats(book: &Value) -> Project {
    let seats = ["ada", "bo", "cy"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

/// Each player trades in turn, then all of them rest at once.
fn market() -> Value {
    let yes_or_no = json!([{"id": "yes", "label": "Yes", "value": true},
        {"id": "no", "label": "No", "value": false}]);
    let sell = json!([
        json!({"op": "choice", "as": "deal", "prompt": "Will you buy?", "type": "boolean",
            "ask": {"who": "target"}, "options": yes_or_no}),
        branch(
            ref_to("deal"),
            json!([
                adjust("coin", 1, json!({})),
                adjust(
                    "coin",
                    -1,
                    json!({"target": {"asked": "deal", "gave": "yes"}})
                )
            ]),
            json!([])
        ),
    ]);
    let mark = json!([json!({"op": "condition", "id": "tired", "duration": {"rounds": 1}})]);
    book(
        "market",
        json!([
            action("sell", sell, json!({})),
            action("nap", mark, json!({}))
        ]),
        json!({
            "resources": [resource("coin", 3, 9, "personal", json!({"other_write": true}))],
            "conditions": [{"id": "tired", "label": "Tired"}],
            "turns": {"phases": [
                {"id": "trade", "label": "Trade", "who": "each", "actions": ["sell"]},
                {"id": "rest", "label": "Rest", "who": "everyone", "actions": ["nap"]},
            ]},
        }),
    )
}

fn acting(table: &Project) -> Vec<String> {
    let shown = table.view("ada")["turn"]["acting"].clone();
    let rows = shown.as_array().cloned().unwrap_or_default();
    rows.iter().map(|row| row["name"].s().to_string()).collect()
}

#[test]
fn three_seats_take_turns_and_only_the_asked_one_answers() {
    let table = three_seats(&market());
    assert_eq!(acting(&table), ["Ada"]);
    assert_eq!(table.blocked("sell", "bo"), "It is Ada's turn");
    assert_eq!(table.blocked("end-turn", "bo"), "It is Ada's turn");
    assert_eq!(table.blocked("nap", "ada"), "Not in the Trade phase");
    table.refuse("end-turn", "bo", json!({}));
    table.refuse("sell", "bo", json!({"target": "cy"}));
    table.refuse("nap", "ada", json!({}));

    table.play("sell", "ada", json!({"target": "cy"}));
    table.reload();
    table.refuse("end-turn", "ada", json!({}));
    let answers = table.answers("cy");
    assert_eq!(table.answers("bo"), json!({}));
    table.refuse(answers["Yes"].s(), "bo", json!({}));
    table.answer("Yes", "cy");
    assert_eq!(table.balance("coin", "ada"), 4);
    assert_eq!(table.balance("coin", "cy"), 2);

    // Answering on somebody else's turn does not pass the turn.
    assert_eq!(acting(&table), ["Ada"]);
    table.play("end-turn", "ada", json!({}));
    table.reload();
    assert_eq!(acting(&table), ["Bo"]);
    table.refuse("end-turn", "ada", json!({}));
    table.play("sell", "bo", json!({"target": "ada"}));
    table.answer("No", "ada");
    table.play("end-turn", "bo", json!({}));
    table.play("end-turn", "cy", json!({}));
    table.proof();
}

#[test]
fn everyone_acts_in_a_shared_phase_and_a_round_ends_once() {
    let table = three_seats(&market());
    for seat in ["ada", "bo", "cy"] {
        table.play("end-turn", seat, json!({}));
    }
    assert_eq!(acting(&table), ["Ada", "Bo", "Cy"]);
    let says = table.view("ada")["turn"]["says"].clone();
    assert_eq!(says, "Round 1 · Rest · Ada, Bo, Cy to finish");
    table.play("nap", "cy", json!({}));
    table.play("end-turn", "cy", json!({}));
    assert_eq!(
        table.blocked("nap", "cy"),
        "Waiting for the other players to finish"
    );
    table.refuse("end-turn", "cy", json!({}));
    table.reload();
    table.play("end-turn", "ada", json!({}));
    let tired = |table: &Project| table.state()["conditions"].as_array().map_or(0, Vec::len);
    assert_eq!(tired(&table), 1, "the round is not over yet");
    table.play("end-turn", "bo", json!({}));
    assert_eq!(tired(&table), 0, "a round has passed");
    assert_eq!(table.view("bo")["turn"]["round"], 2);
    assert_eq!(acting(&table), ["Ada"]);
    table.proof();
}

#[test]
fn a_game_with_other_words_plays_by_its_own_order() {
    let authored = book(
        "choir",
        json!([action(
            "sing",
            json!([json!({"op": "advance", "track": "volume", "amount": 1})]),
            json!({})
        )]),
        json!({"tracks": [{"id": "volume", "label": "Volume", "min": 0, "max": 9, "initial": 0}],
            "turns": {"phases": [{"id": "verse", "who": "each"}]}}),
    );
    let table = three_seats(&authored);
    for seat in ["ada", "bo", "cy", "ada"] {
        table.play("sing", seat, json!({}));
        table.play("end-turn", seat, json!({}));
    }
    assert_eq!(acting(&table), ["Bo"]);
    assert_eq!(table.view("bo")["turn"]["phase"], "verse");
    table.proof();
}

#[test]
fn a_book_without_turns_still_ends_one_turn_for_the_table() {
    let mut plain = market();
    let removed = plain["procedures"]
        .as_object_mut()
        .map(|doc| doc.remove("turns"));
    assert!(removed.flatten().is_some());
    let table = three_seats(&plain);
    assert!(table.view("ada")["turn"].is_null());
    table.play("end-turn", "cy", json!({}));
    table.play("nap", "bo", json!({}));
    table.play("end-turn", "ada", json!({}));
    table.proof();
}

#[test]
fn a_round_that_cannot_be_played_is_not_published() {
    let mut broken = market();
    broken["procedures"]["turns"]["phases"][0]["actions"] = json!(["fly"]);
    let said = text(refused_publication(&broken));
    assert!(said.contains("choose an action players can take"), "{said}");
}

#[test]
fn the_fastest_acts_first_and_a_phase_runs_until_all_have_passed() {
    let speeds = json!([
        json!({"op": "roll", "as": "speed", "sides": 20, "count": lit(1), "mode": "sum"}),
        json!({"op": "adjust", "resource": "speed", "set": {"read": "speed", "reading": "sum"}}),
    ]);
    let shout = json!([adjust("noise", 1, json!({}))]);
    let authored = book(
        "race",
        json!([
            action("dash", speeds, json!({})),
            action("shout", shout, json!({}))
        ]),
        json!({
            "resources": [resource("speed", 0, 20, "personal", json!({})),
                resource("noise", 0, 9, "personal", json!({}))],
            "turns": {"phases": [
                {"id": "start", "label": "Start", "who": "everyone", "actions": ["dash"]},
                {"id": "lap", "label": "Lap", "who": "each", "actions": ["shout"],
                    "order": {"by": {"ref": "resource.speed"}}, "until": "passed"},
            ]},
        }),
    );
    let table = three_seats(&authored);
    for seat in ["ada", "bo", "cy"] {
        table.play("dash", seat, json!({}));
        table.play("end-turn", seat, json!({}));
    }
    let speed = |seat: &&str| table.balance("speed", seat).as_i64().unwrap();
    let mut order = ["ada", "bo", "cy"];
    order.sort_by_key(|seat| -speed(seat));
    assert_eq!(acting(&table), [capital(order[0])]);
    table.reload();
    table.refuse("pass-turn", order[1], json!({}));
    table.play("shout", order[0], json!({}));
    table.play("end-turn", order[0], json!({}));
    table.play("pass-turn", order[1], json!({}));
    table.play("end-turn", order[2], json!({}));
    assert_eq!(acting(&table), [capital(order[0])], "round again");
    table.play("pass-turn", order[0], json!({}));
    table.reload();
    assert_eq!(table.blocked("shout", order[1]), "You have passed");
    table.play("pass-turn", order[2], json!({}));
    assert_eq!(table.view("ada")["turn"]["round"], 2);
    assert_eq!(table.view("ada")["turn"]["phase"], "Start");
    table.proof();
}

/// Each action here moves somebody's turn, in a game about nothing else.
fn parlour() -> Value {
    let turn = |does: &str, more: Value| {
        let mut step = json!({"op": "turn", "do": does});
        for (key, value) in more.as_object().into_iter().flatten() {
            step[key] = value.clone();
        }
        json!([step])
    };
    let yes = json!([{"id": "yes", "label": "Yes", "value": true},
        {"id": "no", "label": "No", "value": false}]);
    let sit = json!([
        {"op": "choice", "as": "out", "prompt": "Sit out?", "type": "boolean",
            "ask": {"who": "others"}, "options": yes},
        {"op": "turn", "do": "skip", "target": {"asked": "out", "gave": "yes"}},
    ]);
    book(
        "parlour",
        json!([
            action("encore", turn("again", json!({})), json!({})),
            action("hush", turn("skip", json!({"target": "other"})), json!({})),
            action("curtain", turn("end_phase", json!({})), json!({})),
            action("lights", turn("end_round", json!({})), json!({})),
            action("offer", sit, json!({})),
            action(
                "nap",
                json!([{"op": "condition", "id": "tired", "duration": {"rounds": 1}}]),
                json!({})
            ),
        ]),
        json!({
            "conditions": [{"id": "tired", "label": "Tired"}],
            "turns": {"phases": [
                {"id": "act", "label": "Act", "who": "each"},
                {"id": "supper", "label": "Supper", "who": "everyone"},
            ]},
        }),
    )
}

#[test]
fn a_rule_gives_a_turn_takes_one_away_and_ends_a_phase_or_a_round() {
    let table = three_seats(&parlour());
    let says = |table: &Project| table.view("ada")["turn"]["says"].s().to_string();

    // Ada goes again, and Bo misses the turn that would have come next.
    table.play("encore", "ada", json!({}));
    table.play("hush", "ada", json!({"target": "bo"}));
    table.refuse("hush", "bo", json!({"target": "cy"}));
    table.play("end-turn", "ada", json!({}));
    table.reload();
    assert_eq!(acting(&table), ["Ada"]);
    table.play("end-turn", "ada", json!({}));
    assert_eq!(acting(&table), ["Cy"]);

    // A phase ends with the turn it was ended in, and so does a round.
    table.play("end-turn", "cy", json!({}));
    assert_eq!(acting(&table), ["Ada", "Bo", "Cy"]);
    table.play("curtain", "bo", json!({}));
    table.reload();
    table.play("end-turn", "bo", json!({}));
    assert_eq!(says(&table), "Round 2 · Act · Ada's turn");
    table.play("lights", "ada", json!({}));
    table.play("end-turn", "ada", json!({}));
    assert_eq!(says(&table), "Round 3 · Act · Ada's turn");

    // Whoever agrees sits out, and the one who does not plays on.
    table.play("offer", "ada", json!({}));
    table.answer("Yes", "bo");
    table.answer("No", "cy");
    table.play("end-turn", "ada", json!({}));
    assert_eq!(acting(&table), ["Cy"]);
    table.proof();
}

#[test]
fn a_turn_step_needs_turns_to_change() {
    let mut broken = parlour();
    broken["procedures"]
        .as_object_mut()
        .unwrap()
        .remove("turns");
    let said = text(refused_publication(&broken));
    assert!(
        said.contains("add a phase on the Setup and turns page first"),
        "{said}"
    );
    let mut broken = parlour();
    broken["procedures"]["procedures"][0]["steps"][0]["do"] = json!("dance");
    let said = text(refused_publication(&broken));
    assert!(said.contains("choose what happens to the turn"), "{said}");
}

/// One main action a turn that has to be taken, a small one, and a loud one a round.
fn duel() -> Value {
    let mark = |id: &str| json!([{"op": "condition", "id": id, "duration": {"rounds": 1}}]);
    let yes_or_no = json!([{"id": "yes", "label": "Yes", "value": true},
        {"id": "no", "label": "No", "value": false}]);
    let sure = json!([
        {"op": "choice", "as": "sure", "prompt": "Sure?", "type": "boolean",
            "options": yes_or_no},
        branch(
            ref_to("sure"),
            mark("tired"),
            json!([{"op": "cancel", "refund": ["cost"], "stop": true}])
        ),
    ]);
    let rally = json!([{"op": "turn", "do": "more", "kind": "main"}]);
    let mut made = book(
        "duel",
        json!([
            action("lunge", sure, json!({})),
            action("taunt", mark("tired"), json!({})),
            action("roar", mark("tired"), json!({})),
            action("rally", rally, json!({})),
        ]),
        json!({
            "conditions": [{"id": "tired", "label": "Tired"}],
            "turns": {
                "phases": [{"id": "fight", "label": "Fight", "who": "each"},
                    {"id": "rest", "label": "Rest", "who": "each", "actions": ["taunt"]}],
                "kinds": [
                    {"id": "main", "label": "Main", "actions": ["lunge"], "limit": 1, "must": true},
                    {"id": "small", "label": "Small", "actions": ["taunt"], "limit": 2},
                    {"id": "loud", "label": "Loud", "actions": ["roar"], "limit": 1, "per": "round"},
                ],
            },
        }),
    );
    made["name"] = json!("Duel");
    made
}

#[test]
fn each_kind_of_action_runs_out_and_a_must_is_not_paid_by_another() {
    let table = three_seats(&duel());
    assert_eq!(table.blocked("end-turn", "ada"), "Take a Main first");
    table.play("taunt", "ada", json!({}));
    table.refuse("end-turn", "ada", json!({}));

    // Calling the action off gives it back, and a restart does not.
    table.play("lunge", "ada", json!({}));
    table.reload();
    table.answer("No", "ada");
    assert_eq!(table.blocked("end-turn", "ada"), "Take a Main first");
    table.play("lunge", "ada", json!({}));
    table.answer("Yes", "ada");
    table.reload();
    assert_eq!(table.blocked("lunge", "ada"), "No Main left this turn");
    table.refuse("lunge", "ada", json!({}));

    // A rule gives one more, and what is free stays free.
    table.play("rally", "ada", json!({}));
    table.play("lunge", "ada", json!({}));
    table.answer("Yes", "ada");
    table.refuse("lunge", "ada", json!({}));
    table.play("roar", "ada", json!({}));
    table.play("end-turn", "ada", json!({}));
    for seat in ["bo", "cy"] {
        table.play("lunge", seat, json!({}));
        table.answer("Yes", seat);
        table.play("end-turn", seat, json!({}));
    }

    // In a phase without it the must is not asked for. The loud one waits for
    // the next round, and the small one for no more than the next turn.
    assert_eq!(table.blocked("taunt", "ada"), "");
    for seat in ["ada", "bo", "cy"] {
        table.play("end-turn", seat, json!({}));
    }
    assert_eq!(table.blocked("roar", "ada"), "");
    table.proof();
}

/// Everyone plans at once, and only what somebody planned is then played.
fn expedition() -> Value {
    let coin = |by: i64| adjust("coin", by, json!({}));
    let plan = |phase: &str| json!([{"op": "turn", "do": "choose_phase", "phase": phase}]);
    let dig = json!([
        coin(1),
        branch(ref_to("turn.chose"), json!([coin(2)]), json!([])),
    ]);
    book(
        "expedition",
        json!([
            action("plan-dig", plan("dig"), json!({})),
            action("plan-trade", plan("trade"), json!({})),
            action("dig", dig, json!({})),
            action("trade", json!([coin(-1)]), json!({})),
            action("rest", json!([coin(1)]), json!({})),
        ]),
        json!({
            "resources": [resource("coin", 0, 30, "personal", json!({}))],
            "turns": {
                "phases": [
                    {"id": "plan", "label": "Plan", "who": "everyone",
                        "actions": ["plan-dig", "plan-trade"]},
                    {"id": "dig", "label": "Dig", "who": "everyone", "when": "chosen",
                        "actions": ["dig"]},
                    {"id": "trade", "label": "Trade", "who": "each", "when": "chosen",
                        "order": "choosers", "until": "passed",
                        "actions": ["trade"], "after_pass": ["rest"]},
                ],
                "kinds": [
                    {"id": "plan", "label": "plan", "limit": 1, "per": "round", "must": true,
                        "actions": ["plan-dig", "plan-trade"]},
                    {"id": "dig", "label": "dig", "limit": 1, "per": "phase", "actions": ["dig"]},
                    {"id": "rest", "label": "rest", "limit": 1, "per": "phase",
                        "actions": ["rest"]},
                ],
            },
        }),
    )
}

#[test]
fn a_phase_two_players_chose_is_played_once_and_rewards_both() {
    let table = three_seats(&expedition());
    let says = |table: &Project| table.view("ada")["turn"]["says"].s().to_string();
    let coins = |table: &Project| {
        ["ada", "bo", "cy"].map(|seat| table.balance("coin", seat).as_i64().unwrap())
    };
    assert_eq!(table.blocked("end-turn", "ada"), "Take a plan first");
    table.play("plan-dig", "ada", json!({}));
    table.play("plan-dig", "cy", json!({}));
    table.refuse("plan-trade", "ada", json!({}));
    table.play("plan-trade", "bo", json!({}));
    for seat in ["ada", "bo"] {
        table.play("end-turn", seat, json!({}));
    }
    table.reload();
    table.play("end-turn", "cy", json!({}));

    // The dig happens once, and whoever chose it gets more out of it.
    assert!(says(&table).contains("Dig") && says(&table).contains("chosen by Ada, Cy"));
    for seat in ["ada", "bo", "cy"] {
        table.play("dig", seat, json!({}));
        table.refuse("dig", seat, json!({}));
        table.play("end-turn", seat, json!({}));
    }
    assert_eq!(coins(&table), [3, 1, 3]);

    // Bo chose the trade and begins it. After a pass only the rest is left.
    assert_eq!(acting(&table), ["Bo"]);
    table.play("pass-turn", "bo", json!({}));
    assert_eq!(table.blocked("trade", "bo"), "You have passed");
    table.reload();
    table.play("rest", "bo", json!({}));
    table.refuse("rest", "bo", json!({}));
    assert_eq!(table.blocked("rest", "ada"), "Not in the Trade phase");
    table.play("trade", "ada", json!({}));
    table.play("pass-turn", "ada", json!({}));
    table.play("pass-turn", "cy", json!({}));
    assert_eq!(coins(&table), [2, 2, 3]);

    // A new round begins with nothing chosen, and what nobody plans is left out.
    assert!(says(&table).contains("Round 2 · Plan"), "{}", says(&table));
    for seat in ["ada", "bo", "cy"] {
        table.play("plan-trade", seat, json!({}));
        table.play("end-turn", seat, json!({}));
    }
    assert!(
        says(&table).contains("Trade · Ada's turn"),
        "{}",
        says(&table)
    );
}

#[test]
fn a_phase_nobody_can_choose_is_not_published() {
    let mut book = expedition();
    book["procedures"]["procedures"][0]["steps"][0]["phase"] = json!("trade");
    let why = text(refused_publication(&book));
    assert!(why.contains("no action chooses this phase yet"), "{why}");
}

/// One card each, and whoever plays the highest goes first in the next trick.
#[test]
fn the_winner_of_a_trick_goes_first_and_a_rule_ends_the_hand() {
    let turn = |does: &str| json!({"op": "turn", "do": does});
    let coin = |by: i64| adjust("coin", by, json!({}));
    let tricks = book(
        "tricks",
        json!([
            action("play-low", json!([coin(1), turn("done")]), json!({})),
            action(
                "toss",
                json!([
                    {"op": "roll", "as": "side", "sides": 2, "count": lit(1), "mode": "sum"},
                    {"op": "adjust", "resource": "coin", "set": {"read": "side", "reading": "sum"}},
                    turn("done")
                ]),
                json!({})
            ),
            action("play-high", json!([turn("first"), turn("done")]), json!({})),
            action("close", json!([turn("end_phase"), turn("done")]), json!({})),
            action(
                "nap",
                json!([{"op": "condition", "id": "tired", "duration": {"rounds": 1}}]),
                json!({})
            ),
        ]),
        json!({
            "resources": [resource("coin", 0, 9, "personal", json!({}))],
            "conditions": [{"id": "tired", "label": "Tired"}],
            "turns": {"phases": [{"id": "hand", "label": "Hand", "who": "each", "until": "ended"}]},
        }),
    );
    let table = three_seats(&tricks);
    table.play("play-low", "ada", json!({}));
    table.refuse("play-low", "ada", json!({}));
    table.play("play-high", "bo", json!({}));
    table.reload();
    table.play("play-low", "cy", json!({}));
    assert_eq!(acting(&table), ["Bo"], "the winner leads");
    table.play("toss", "bo", json!({}));
    assert_eq!(acting(&table), ["Cy"], "a roll ends the turn as well");

    // Ending the phase ends the round, and what lasts for rounds counts down.
    table.play("nap", "cy", json!({}));
    assert!(text(table.state()).contains("tired"));
    table.play("close", "cy", json!({}));
    let says = table.view("ada")["turn"]["says"].s().to_string();
    assert!(
        says.contains("Round 2") && says.contains("Bo's turn"),
        "{says}"
    );
    assert_eq!(table.state()["conditions"], json!([]), "{}", table.state());

    let mut open = tricks.clone();
    open["procedures"]["procedures"][3]["steps"] = json!([turn("done")]);
    let why = text(refused_publication(&open));
    assert!(why.contains("this phase never ends"), "{why}");
}

/// What players settle as a game begins: the cards they keep.
fn voyage() -> Value {
    let cards: Vec<String> = (0..12).map(|n| format!("find-{n}")).collect();
    let rows: Vec<Value> = cards
        .iter()
        .map(|id| json!({"id": id, "label": id}))
        .collect();
    let keep = json!([
        {"op": "choice", "as": "again", "prompt": "Take one more card?", "type": "boolean", "options": [
            {"id": "yes", "label": "Yes", "value": true}, {"id": "no", "label": "No", "value": false}]},
        branch(
            ref_to("again"),
            json!([{"op": "draw", "from": "deck", "to": "hand", "count": 1}]),
            json!([])
        ),
    ]);
    let season = calc_gte("resource.season", 2);
    book(
        "voyage",
        json!([
            action("keep", keep, json!({})),
            action(
                "sail-on",
                json!([
                    adjust("season", 1, json!({})),
                    {"op": "adjust", "resource": "crew", "set": lit(3)}
                ]),
                json!({})
            ),
            action("work", json!([adjust("crew", -1, json!({}))]), json!({})),
            action(
                "harvest",
                json!([adjust("crew", 1, json!({}))]),
                json!({"available": season})
            ),
            action(
                "trade",
                json!([
                    {"op": "choice", "as": "joins", "prompt": "Trade as well?", "type": "boolean",
                        "ask": {"who": "others"}, "options": [
                        {"id": "yes", "label": "Yes", "value": true}, {"id": "no", "label": "No", "value": false}]},
                    adjust("crew", 1, json!({"target": {"asked": "joins", "gave": "yes"}})),
                ]),
                json!({})
            ),
        ]),
        json!({
            "resources": [
                resource("season", 1, 4, "personal", json!({})),
                resource("crew", 3, 9, "personal", json!({"other_write": true})),
            ],
            "presents": {"studio_piles": {"deck": "Deck", "hand": "Hand"}},
            "cards": rows,
            "zones": [
                {"id": "deck", "owner": "shared", "initial": cards, "visibility": "gm"},
                {"id": "hand", "owner": "personal", "initial": [], "visibility": "owner"},
            ],
            "turns": {
                "phases": [
                    {"id": "begin", "label": "Begin", "who": "each", "when": "first", "actions": ["keep"]},
                    {"id": "sail", "label": "Sail", "who": "each", "until": "passed",
                        "actions": ["sail-on", "work", "harvest", "trade"]},
                ],
                "kinds": [{"id": "keep", "label": "starting hand", "limit": 1, "must": true, "actions": ["keep"]}],
            },
            "journeys": {"version": 1, "cards": {"shuffled": ["deck"], "deals": [
                {"from": "deck", "to": "hand", "count": 2}]}},
        }),
    )
}

fn calc_gte(name: &str, than: i64) -> Value {
    json!({"calc": "gte", "of": [{"ref": name}, {"lit": than}]})
}

#[test]
fn what_players_settle_first_survives_a_restart_and_is_asked_once() {
    let table = three_seats(&voyage());
    let held = |seat: &str| {
        by_id(&table.view(seat)["zones"], "hand")["count"]
            .as_i64()
            .unwrap()
    };
    let says = || table.view("ada")["turn"]["says"].s().to_string();
    table.refuse("work", "ada", json!({}));
    table.play("keep", "ada", json!({}));
    // The table stops while the question is open. Nobody is dealt a second hand.
    table.reload();
    assert_eq!(["ada", "bo", "cy"].map(held), [2, 2, 2]);
    table.answer("Yes", "ada");
    table.reload();
    assert_eq!(["ada", "bo", "cy"].map(held), [3, 2, 2]);
    table.refuse("keep", "ada", json!({}));
    table.play("end-turn", "ada", json!({}));
    assert_eq!(
        table.blocked("end-turn", "bo"),
        "Take a starting hand first"
    );
    for seat in ["bo", "cy"] {
        table.play("keep", seat, json!({}));
        table.answer("No", seat);
        table.play("end-turn", seat, json!({}));
    }
    assert!(says().contains("Round 1 · Sail"), "{}", says());
    for seat in ["ada", "bo", "cy"] {
        table.play("pass-turn", seat, json!({}));
    }
    assert!(says().contains("Round 2 · Sail"), "{}", says());
    table.refuse("keep", "ada", json!({}));
    table.proof();

    for (at, when, why) in [
        (1, "first", "comes before the others"),
        (1, "chosen", "always played"),
        (0, "chosen", "always played"),
        (0, "later", "choose when"),
    ] {
        let mut odd = voyage();
        odd["procedures"]["turns"]["phases"][at]["when"] = json!(when);
        let said = text(refused_publication(&odd));
        assert!(said.contains(why), "{at} {when}: {said}");
    }
}

/// Each player has a season of their own, and a pass does not end what others ask.
#[test]
fn one_player_moves_on_while_another_is_still_in_the_last_season() {
    let mut book = voyage();
    book["procedures"]["turns"]["phases"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    book["procedures"]["turns"]
        .as_object_mut()
        .unwrap()
        .remove("kinds");
    let table = three_seats(&book);
    let crew = || ["ada", "bo", "cy"].map(|seat| table.balance("crew", seat).as_i64().unwrap());
    for seat in ["ada", "bo", "cy"] {
        table.play("work", seat, json!({}));
        table.play("end-turn", seat, json!({}));
    }
    // Only the one who moves on gets the crew back, and what comes with the season.
    table.play("sail-on", "ada", json!({}));
    assert_eq!(crew(), [3, 2, 2]);
    table.play("harvest", "ada", json!({}));
    table.play("end-turn", "ada", json!({}));
    table.reload();
    table.refuse("harvest", "bo", json!({}));
    table.play("pass-turn", "bo", json!({}));
    // Bo has passed, and can still join in when Cy trades.
    table.play("trade", "cy", json!({}));
    table.reload();
    table.refuse("work", "bo", json!({}));
    table.answer("Yes", "bo");
    table.answer("No", "ada");
    assert_eq!(crew(), [4, 3, 2]);
    assert_eq!(acting(&table), ["Cy"], "the turn is still Cy's");
}

/// A bid goes the other way round until the rest pass one after another.
#[test]
fn a_bid_after_a_pass_starts_the_count_again() {
    let authored = book(
        "auction",
        json!([action(
            "bid",
            json!([{"op": "advance", "track": "price", "amount": 1}]),
            json!({})
        )]),
        json!({"tracks": [{"id": "price", "label": "Price", "min": 0, "max": 9, "initial": 0}],
            "turns": {"phases": [{"id": "bid", "label": "Bid", "who": "each", "order": "reverse",
                "until": "in_a_row"}]}}),
    );
    let table = three_seats(&authored);
    let round = || table.view("ada")["turn"]["round"].as_i64().unwrap();
    assert_eq!(acting(&table), ["Cy"], "the last seat begins");
    table.play("bid", "cy", json!({}));
    table.play("end-turn", "cy", json!({}));
    table.play("pass-turn", "bo", json!({}));
    table.play("pass-turn", "ada", json!({}));
    table.reload();
    // Two passes are not three, and a bid now takes them back.
    assert_eq!(round(), 1);
    table.play("bid", "cy", json!({}));
    table.play("end-turn", "cy", json!({}));
    table.play("pass-turn", "bo", json!({}));
    table.play("pass-turn", "ada", json!({}));
    assert_eq!(round(), 1);
    table.play("pass-turn", "cy", json!({}));
    assert_eq!(round(), 2);
    table.proof();
}
