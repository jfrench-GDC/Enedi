//! M11 part B. Teams, secret roles, who plays which character, and who has left.

use serde_json::{json, Value};

use crate::program::{Desk, Table};
use crate::projects::{
    action, adjust, book, calc, lit, published, ref_to, refused_publication, resource, Project,
};
use crate::table::{by_id, capital, merged, Dice, Read as _, Shelf};

fn seat(does: &str, more: Value) -> Value {
    merged(json!({"op": "seat", "do": does}), more)
}

fn other() -> Value {
    json!({"target": "other"})
}

fn is(name: &str) -> Value {
    calc("gte", json!([ref_to(name), 1]), json!({}))
}

/// Two teams that each hold a pile of their own, and one traitor.
fn raid(words: [&str; 3]) -> Value {
    let [first, second, traitor] = words;
    let loot: Vec<String> = (0..12).map(|n| format!("loot-{n}")).collect();
    let cards: Vec<Value> = loot
        .iter()
        .map(|id| json!({"id": id, "label": id}))
        .collect();
    book(
        "raid",
        json!([
            action(
                "draw",
                json!([{"op": "draw", "from": "heap", "to": "stash", "count": 1}]),
                json!({})
            ),
            action(
                "betray",
                json!([adjust("score", 3, json!({}))]),
                json!({"available": is(&format!("seat.role.{traitor}"))})
            ),
            action(
                "cheer",
                json!([adjust("score", ref_to("aim.seat.mine"), json!({}))]),
                json!({})
            ),
            action("reveal", json!([seat("show", json!({}))]), json!({})),
            action("strike", json!([seat("out", other())]), json!({})),
            action("yield", json!([seat("out", json!({}))]), json!({})),
            action(
                "join",
                json!([seat("team", json!({"team": second}))]),
                json!({})
            ),
            action(
                "count",
                json!([
                    adjust("score", ref_to("seats.in"), json!({})),
                    adjust("score", ref_to(&format!("seats.team.{first}")), json!({}))
                ]),
                json!({})
            ),
        ]),
        json!({
            "resources": [resource("score", 0, 20, "personal", json!({}))],
            "presents": {"studio_piles": {"heap": "Heap", "stash": "Stash"}},
            "cards": cards,
            "zones": [
                {"id": "heap", "owner": "shared", "initial": loot, "visibility": "gm"},
                {"id": "stash", "owner": "team", "initial": [], "visibility": "owner"},
            ],
            "table": {
                "teams": [{"id": first, "label": capital(first)}, {"id": second, "label": capital(second)}],
                "team_by": "order",
                "roles": [{"id": traitor, "label": capital(traitor), "secret": true},
                    {"id": "loyal", "label": "Loyal", "secret": true}],
                "role_by": "random",
            },
            "turns": {"phases": [{"id": "act", "label": "Act", "who": "everyone"}]},
            "journeys": {"version": 1, "cards": {"deals": [{"from": "heap", "to": "stash", "count": 2}]}},
        }),
    )
}

const FOUR: [&str; 4] = ["ada", "bo", "cy", "di"];

fn four(book: &Value) -> Project {
    let party = FOUR.map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(3), &json!(party), &Value::Null)
}

fn told(table: &Project, seat: &str) -> Value {
    by_id(&table.view(seat)["table"], seat).clone()
}

fn stash(table: &Project, seat: &str) -> Value {
    by_id(&table.view(seat)["zones"], "stash").clone()
}

#[test]
fn a_team_shares_its_pile_and_learns_no_secret_role() {
    for words in [["wolves", "sheep", "spy"], ["north", "south", "mole"]] {
        let table = four(&raid(words));
        let traitor = capital(words[2]);
        assert_eq!(told(&table, "ada")["team"], capital(words[0]));
        assert_eq!(told(&table, "bo")["team"], capital(words[1]));
        // Each team was dealt two cards once, and not two for each of its players.
        for seat in FOUR {
            assert_eq!(stash(&table, seat)["count"], 2, "{seat}");
        }
        table.play("draw", "ada", json!({}));
        table.reload();
        assert_eq!(stash(&table, "cy")["count"], 3);
        assert_eq!(stash(&table, "cy")["cards"], stash(&table, "ada")["cards"]);
        assert_eq!(stash(&table, "bo")["count"], 2);
        let spy: Vec<&str> = (FOUR.into_iter())
            .filter(|seat| told(&table, seat)["role"] == traitor.as_str())
            .collect();
        assert_eq!(spy.len(), 1);
        let spy = spy[0];
        for seat in FOUR.into_iter().filter(|seat| *seat != spy) {
            let view = table.view(seat);
            assert!(!view["table"].to_string().contains(&traitor), "{seat}");
            assert_eq!(table.blocked("betray", seat), "Requirement not met");
            table.refuse("betray", seat, json!({}));
        }
        table.play("betray", spy, json!({}));
        assert_eq!(table.balance("score", spy), 3);
        table.play("reveal", spy, json!({}));
        for seat in FOUR {
            assert_eq!(
                by_id(&table.view(seat)["table"], spy)["role"],
                traitor.as_str()
            );
        }
    }
}

#[test]
fn a_rule_reads_the_teams_and_a_player_changes_sides() {
    let table = four(&raid(["wolves", "sheep", "spy"]));
    table.play("cheer", "ada", json!({"target": "cy"}));
    table.play("cheer", "ada", json!({"target": "bo"}));
    assert_eq!(table.balance("score", "ada"), 1);
    table.play("join", "cy", json!({}));
    assert_eq!(told(&table, "cy")["team"], "Sheep");
    assert_eq!(stash(&table, "cy")["cards"], stash(&table, "bo")["cards"]);
    table.play("count", "bo", json!({}));
    assert_eq!(table.balance("score", "bo"), 5);
}

#[test]
fn whoever_is_out_takes_no_turn_and_the_round_goes_on() {
    let table = four(&raid(["wolves", "sheep", "spy"]));
    table.play("strike", "ada", json!({"target": "bo"}));
    table.reload();
    assert_eq!(table.blocked("draw", "bo"), "You are out of the game");
    assert_eq!(
        table.refuse("draw", "bo", json!({})),
        "You are out of the game"
    );
    assert_eq!(
        table.refuse("end-turn", "bo", json!({})),
        "You are out of the game"
    );
    assert!(by_id(&table.view("ada")["table"], "bo")["out"] == true);
    for seat in ["ada", "cy", "di"] {
        table.play("end-turn", seat, json!({}));
    }
    assert_eq!(table.view("ada")["turn"]["round"], 2);
    table.play("count", "cy", json!({}));
    assert_eq!(table.balance("score", "cy"), 5);
    // Cy gives up, and the two who are left finish the round without them.
    table.play("yield", "cy", json!({}));
    assert_eq!(table.blocked("draw", "cy"), "You are out of the game");
    for seat in ["ada", "di"] {
        table.play("end-turn", seat, json!({}));
    }
    assert_eq!(table.view("ada")["turn"]["round"], 3);
}

#[test]
fn a_table_that_cannot_work_is_not_published() {
    for (part, value, why) in [
        ("teams", json!([]), "name the teams first"),
        ("role_by", json!("taste"), "choose one of the ways listed"),
        ("each", json!(20), "choose 1 to 8 characters for a player"),
    ] {
        let mut book = raid(["wolves", "sheep", "spy"]);
        book["procedures"]["table"][part] = value;
        let said = refused_publication(&book).to_string();
        assert!(said.contains(why), "{part}: {said}");
    }
    let mut book = raid(["wolves", "sheep", "spy"]);
    let odd = action(
        "odd",
        json!([seat("role", json!({"role": "king"}))]),
        json!({}),
    );
    book["procedures"]["procedures"]
        .as_array_mut()
        .unwrap()
        .push(odd);
    let said = refused_publication(&book).to_string();
    assert!(said.contains("choose a role this game has"), "{said}");
}

/// Three characters, where one can be handed to another player.
fn seance(more: Value) -> Table {
    let mark = json!([{"op": "set", "name": "note", "type": "boolean", "value": lit(true)}]);
    let book = book(
        "seance",
        json!([
            action("possess", json!([seat("take", json!({}))]), json!({})),
            action("let-go", json!([seat("return", json!({}))]), json!({})),
            action("mark", mark, json!({})),
            action(
                "ask",
                json!([{"op": "choice", "as": "sign", "prompt": "Do you hear it?", "type": "boolean",
                "ask": {"who": "previous"}, "options": [{"id": "yes", "label": "Yes", "value": lit(true)}]}]),
                json!({})
            ),
        ]),
        more,
    );
    let saved = Shelf::new().save(&book);
    let table = Table::on_a_shelf("room.json", &[]);
    let party =
        ["alpha", "beta", "gamma"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 2}));
    let scene = json!({"id": "room", "title": "A seance", "ruleset": "seance",
        "starting_location": "room", "locations": [{"id": "room", "name": "Room"}], "party": party});
    let rules = table.shelf().join("rulesets/seance.json");
    std::fs::write(rules, saved.to_string()).expect("the book");
    std::fs::write(&table.scenario, scene.to_string()).expect("the scenario");
    table.started()
}

fn act(desk: &Desk, action: &str, command: &str, more: Value) -> (u16, Value) {
    let body = json!({"type": "play", "procedure": action, "command_id": command});
    desk.post("/api/act", merged(body, more))
}

fn claim(desk: &Desk, seat: &str) -> (u16, Value) {
    desk.post("/api/seats/claim", json!({"seat": seat}))
}

#[test]
fn a_character_in_another_hand_refuses_its_own_player() {
    let mut table = seance(json!({"table": {"stand_in": "anyone"}}));
    let (first, second) = (table.seat("alpha"), table.seat("beta"));
    assert_eq!(
        claim(&first, "beta").0,
        400,
        "beta has a player at the table"
    );
    let (status, said) = act(&first, "possess", "c1", json!({"target": "beta"}));
    assert_eq!(status, 200, "{said}");
    let (status, said) = act(&second, "mark", "c2", json!({}));
    assert!(
        status >= 400 && said["error"].s().contains("Alpha's player plays Beta now"),
        "{said}"
    );
    // The first player turns to Beta and back, and keeps their own character.
    let (status, said) = claim(&first, "beta");
    assert_eq!((status, said["seat"].s()), (200, "beta"), "{said}");
    table.stop();
    table.start();
    first.moved_to(table.address());
    second.moved_to(table.address());
    assert_eq!(first.state()["seat"], "beta");
    assert_eq!(act(&first, "mark", "c3", json!({})).0, 200);
    assert_eq!(act(&first, "let-go", "c4", json!({})).0, 200);
    assert_eq!(first.state()["seat"], "alpha");
    let (status, _) = act(&first, "mark", "c5", json!({"actor": "beta"}));
    assert!(status >= 400, "the character went back");
    assert_eq!(act(&second, "mark", "c6", json!({})).0, 200);
    // Nobody sits at Gamma, and this game lets anyone stand in, so a question
    // put to Gamma does not stop the table.
    assert_eq!(act(&first, "ask", "q1", json!({})).0, 200);
    assert!(act(&second, "mark", "q2", json!({})).0 >= 400);
    assert_eq!(claim(&second, "gamma").0, 200);
    // One player at a time: nobody else plays Gamma until the second turns back.
    assert!(claim(&first, "gamma").0 >= 400);
    assert_eq!(first.state()["seat"], "alpha");
    let answer = json!({"type": "answer", "command_id": "q3", "choice": {"option": "yes"}});
    let (status, said) = second.post("/api/act", answer);
    assert_eq!(status, 200, "{said}");
    assert_eq!(claim(&second, "beta").1["seat"], "beta");
    assert_eq!(claim(&first, "gamma").0, 200);
    assert_eq!(act(&first, "mark", "c7", json!({})).0, 200);
}

/// One player with two characters. What tires one of them leaves the other its move.
#[test]
fn each_character_of_one_player_has_a_move_of_its_own() {
    let mut table = seance(json!({
        "table": {"each": 2},
        "turns": {"phases": [{"id": "act", "label": "Act", "who": "everyone"}],
            "kinds": [{"id": "move", "label": "move", "limit": 1, "actions": ["mark"]}]},
    }));
    let (first, second) = (table.seat("alpha"), table.seat("gamma"));
    assert_eq!(act(&first, "mark", "m1", json!({})).0, 200);
    let (status, said) = act(&first, "mark", "m2", json!({}));
    assert!(status >= 400, "{said}");
    let (status, said) = claim(&first, "beta");
    assert_eq!((status, said["seat"].s()), (200, "beta"), "{said}");
    table.stop();
    table.start();
    first.moved_to(table.address());
    second.moved_to(table.address());
    assert_eq!(act(&first, "mark", "m3", json!({})).0, 200);
    assert!(act(&first, "mark", "m4", json!({})).0 >= 400);
    assert!(
        claim(&second, "beta").0 >= 400,
        "that one is the first player's"
    );
    assert_eq!(act(&second, "mark", "m5", json!({})).0, 200);
}
