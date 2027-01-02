//! M19. What scores, when the game is over, and who won, all written by an author.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, published, ref_to, refused_publication, resource, Project,
};
use crate::table::*;

fn three_seats(book: &Value) -> Project {
    let seats = ["ada", "bo", "cy"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn need(name: &str, is: &str, than: i64) -> Value {
    json!({"count": ref_to(name), "is": is, "than": than})
}

/// Players bring in grain and tools. Three carts of grain set off the last round.
fn harvest() -> Value {
    let gain = |name: &str| json!([adjust(name, 1, json!({}))]);
    book(
        "harvest",
        json!([
            action("reap", gain("grain"), json!({})),
            action("forge", gain("tools"), json!({})),
            action("scheme", gain("plot"), json!({})),
        ]),
        json!({
            "resources": [
                resource("grain", 0, 9, "personal", json!({})),
                resource("tools", 0, 9, "personal", json!({})),
                resource("plot", 0, 9, "personal", json!({"visibility": "gm"})),
            ],
            "turns": {"phases": [{"id": "day", "label": "Day", "who": "each"}]},
            "scoring": {
                "lines": [
                    {"id": "carts", "label": "Grain", "count": ref_to("resource.grain"), "worth": 2},
                    {"id": "smith", "label": "Most tools", "count": ref_to("resource.tools"),
                        "most": [3, 1], "needs": [need("resource.tools", "at_least", 1)]},
                ],
                "ties": [{"label": "tools", "count": ref_to("resource.tools")}],
                "endings": [{"id": "full", "label": "The barn is full", "last": "round",
                    "needs": [need("resource.grain", "at_least", 3)]}],
            },
        }),
    )
}

fn turn(table: &Project, seat: &str, name: &str) {
    table.play(name, seat, json!({}));
    table.play("end-turn", seat, json!({}));
}

fn says(table: &Project) -> String {
    let says = table.view("ada")["score"]["says"].clone();
    says.as_str().unwrap_or("").to_string()
}

fn total(table: &Project, reader: &str, seat: &str) -> Value {
    by_id(&table.view(reader)["score"]["rows"], seat)["total"].clone()
}

fn status(table: &Project) -> String {
    table.engine.campaign()["status"].s().to_string()
}

#[test]
fn a_tied_round_is_played_out_and_the_tie_is_broken_as_written() {
    let table = three_seats(&harvest());
    for (ada, bo, cy) in [("reap", "reap", "forge"), ("reap", "reap", "forge")] {
        turn(&table, "ada", ada);
        turn(&table, "bo", bo);
        turn(&table, "cy", cy);
    }
    assert_eq!(total(&table, "bo", "ada"), 4);
    assert_eq!(total(&table, "ada", "cy"), 3, "nobody else has a tool");
    assert_eq!(says(&table), "");

    // Ada fills the barn first, and the others still finish the round.
    turn(&table, "ada", "reap");
    assert_eq!(
        says(&table),
        "The barn is full. The game ends with this round."
    );
    table.reload();
    turn(&table, "bo", "reap");
    assert_eq!(status(&table), "active");
    turn(&table, "cy", "forge");
    // Ada and Bo have 6 each, and no tools between them.
    assert_eq!(status(&table), "ended");
    assert_eq!(
        says(&table),
        "The barn is full. Ada and Bo share the win with 6."
    );
    table.refuse("reap", "ada", json!({}));
    table.refuse("end-turn", "ada", json!({}));
    table.proof();
}

#[test]
fn a_tie_goes_by_the_next_rule_or_to_nobody() {
    let mut authored = harvest();
    // Nothing is paid for tools here, so they only part players who are level.
    authored["procedures"]["scoring"]["lines"]
        .as_array_mut()
        .unwrap()
        .pop();
    let play = |authored: &Value, smith: &str| {
        let table = three_seats(authored);
        for round in 0..3 {
            for seat in ["ada", "bo"] {
                if round == 0 && seat == smith {
                    table.play("forge", seat, json!({}));
                }
                turn(&table, seat, "reap");
            }
            table.play("end-turn", "cy", json!({}));
        }
        table.proof();
        says(&table)
    };
    let won = "The barn is full. Bo wins with 6, level on points and ahead on tools.";
    assert_eq!(play(&authored, "bo"), won);
    authored["procedures"]["scoring"]["ties"][0]["low"] = json!(true);
    let won = "The barn is full. Ada wins with 6, level on points and ahead on tools.";
    assert_eq!(play(&authored, "bo"), won);
    authored["procedures"]["scoring"]["level"] = json!("nobody");
    let level = "The barn is full. Nobody wins. The best scores are level at 6.";
    assert_eq!(play(&authored, ""), level);
}

#[test]
fn one_action_meets_a_win_and_a_loss_and_the_list_decides() {
    let endings = json!([
        {"id": "crown", "label": "The crown is taken", "gives": "those",
            "needs": [need("resource.grain", "at_least", 1)]},
        {"id": "curse", "label": "The curse falls", "gives": "others",
            "needs": [need("resource.grain", "at_least", 1),
                need("resource.plot", "at_least", 1)]},
    ]);
    let play = |endings: Value| {
        let mut authored = harvest();
        authored["procedures"]["scoring"]["endings"] = endings;
        let table = three_seats(&authored);
        table.play("scheme", "ada", json!({}));
        table.play("reap", "ada", json!({}));
        assert_eq!(status(&table), "ended");
        table.proof();
        says(&table)
    };
    assert_eq!(play(endings.clone()), "The crown is taken. Ada wins.");
    let turned = json!([endings[1], endings[0]]);
    assert_eq!(play(turned), "The curse falls. Bo and Cy win.");
}

/// Two goals that overlap, one that comes out at the end, and one that never does.
fn goals(grouped: bool) -> Value {
    let mut authored = harvest();
    let goal = |id: &str, than: i64, worth: i64| {
        let mut row = json!({"id": id, "label": format!("{} carts", capital(id)), "worth": worth,
            "needs": [need("resource.grain", "at_least", than)]});
        if grouped {
            row["group"] = json!("Carts");
        }
        row
    };
    authored["procedures"]["scoring"] = json!({
        "lines": [goal("one", 1, 2), goal("two", 2, 5),
            {"id": "pact", "label": "The pact", "count": ref_to("resource.tools"), "shown": "end"},
            {"id": "plot", "label": "The plot", "count": ref_to("resource.plot"), "worth": 10,
                "shown": "secret"}],
        "endings": [{"id": "late", "label": "Night falls", "round": 2}],
    });
    authored
}

#[test]
fn goals_add_up_or_only_the_best_one_counts() {
    for (grouped, sum) in [(false, 7), (true, 5)] {
        let table = three_seats(&goals(grouped));
        table.play("reap", "ada", json!({}));
        table.play("reap", "ada", json!({}));
        assert_eq!(total(&table, "bo", "ada"), sum);
        table.proof();
    }
}

#[test]
fn a_hidden_line_comes_out_at_the_end_and_a_secret_one_keeps_its_name() {
    let table = three_seats(&goals(false));
    table.play("forge", "ada", json!({}));
    table.play("scheme", "ada", json!({}));
    assert_eq!(total(&table, "ada", "ada"), 11);
    assert_eq!(total(&table, "bo", "ada"), 0);
    let open = table.view("bo").to_string();
    assert!(!open.contains("The plot\",\"points\":10"), "{open}");
    let sent = table.engine.ask("bo", "/api/state").to_string();
    assert!(
        sent.contains("\"score\"") && !sent.contains("scorebook"),
        "{sent}"
    );
    for seat in ["ada", "bo", "cy", "ada", "bo", "cy"] {
        table.play("end-turn", seat, json!({}));
    }
    assert_eq!(says(&table), "Night falls. Ada wins with 11.");
    let parts = |reader: &str| {
        let rows = table.view(reader)["score"]["rows"].clone();
        let parts = by_id(&rows, "ada")["parts"].clone();
        let parts = parts.rows().iter().filter(|part| part["points"] != 0);
        list(parts.map(|part| json!([part["label"], part["points"]])))
    };
    assert_eq!(
        parts("bo"),
        json!([["The pact", 1], ["Difference made by secrets", 10]])
    );
    assert_eq!(parts("ada"), json!([["The pact", 1], ["The plot", 10]]));
    table.proof();
}

#[test]
fn everyone_else_has_one_more_turn() {
    let mut authored = harvest();
    authored["procedures"]["scoring"]["endings"][0]["last"] = json!("turn");
    authored["procedures"]["scoring"]["endings"][0]["needs"][0]["than"] = json!(1);
    let table = three_seats(&authored);
    table.play("end-turn", "ada", json!({}));
    table.play("reap", "bo", json!({}));
    assert_eq!(
        says(&table),
        "The barn is full. One last turn for Ada and Cy."
    );
    table.play("end-turn", "bo", json!({}));
    table.reload();
    table.play("end-turn", "cy", json!({}));
    assert_eq!(says(&table), "The barn is full. One last turn for Ada.");
    assert_eq!(status(&table), "active");
    turn(&table, "ada", "forge");
    assert_eq!(says(&table), "The barn is full. Ada wins with 3.");
    table.proof();
}

#[test]
fn a_table_that_works_together_wins_or_loses_as_one() {
    let authored = book(
        "dam",
        json!([
            action("dig", json!([adjust("earth", 1, json!({}))]), json!({})),
            action("rain", json!([adjust("water", 1, json!({}))]), json!({})),
            action(
                "leave",
                json!([{"op": "end", "outcome": "lost"}]),
                json!({})
            ),
        ]),
        json!({
            "resources": [resource("earth", 0, 5, "shared", json!({})),
                resource("water", 0, 5, "shared", json!({}))],
            "scoring": {"endings": [
                {"id": "flood", "label": "The dam breaks", "gives": "lost",
                    "needs": [need("resource.water", "at_least", 2)]},
                {"id": "built", "label": "The dam holds", "gives": "won", "last": "again",
                    "needs": [need("resource.earth", "at_least", 1)]}]},
        }),
    );
    let table = three_seats(&authored);
    table.play("dig", "cy", json!({}));
    assert_eq!(
        says(&table),
        "The dam holds. The game ends after the next round."
    );
    table.play("end-turn", "ada", json!({}));
    table.play("end-turn", "ada", json!({}));
    assert_eq!(says(&table), "The dam holds. The game is won.");
    assert_eq!(status(&table), "won");
    table.proof();

    // A flood in the last round still counts.
    let table = three_seats(&authored);
    table.play("dig", "cy", json!({}));
    table.play("rain", "ada", json!({}));
    table.play("rain", "bo", json!({}));
    assert_eq!(status(&table), "lost");
    table.proof();

    // So does a rule that ends the game itself.
    let table = three_seats(&authored);
    table.play("leave", "bo", json!({}));
    assert_eq!(says(&table), "The game is lost.");
    table.proof();
}

#[test]
fn scoring_that_cannot_be_played_is_not_published() {
    let said = |change: &dyn Fn(&mut Value)| {
        let mut broken = harvest();
        change(&mut broken["procedures"]);
        text(refused_publication(&broken))
    };
    let gone = said(&|doc| doc["scoring"]["lines"][0]["count"]["ref"] = json!("resource.gold"));
    assert!(gone.contains("missing reference resource.gold"), "{gone}");
    let seen = said(&|doc| doc["scoring"]["lines"][0]["count"]["ref"] = json!("resource.plot"));
    assert!(seen.contains("players cannot see this number"), "{seen}");
    let never = said(&|doc| {
        doc["scoring"]["endings"][0]["needs"] = json!([]);
    });
    assert!(never.contains("say when the game ends"), "{never}");
    let turns = said(&|doc| {
        doc["scoring"]["endings"][0]["last"] = json!("turn");
        doc.drop_key("turns");
    });
    assert!(
        turns.contains("add a phase on the Turns page first"),
        "{turns}"
    );
}

#[test]
fn a_turn_that_ends_with_its_action_counts_towards_the_last_round() {
    let mut authored = harvest();
    for row in authored["procedures"]["procedures"]
        .as_array_mut()
        .expect("actions")
    {
        let steps = row["steps"].as_array_mut().expect("steps");
        steps.push(json!({"op": "turn", "do": "done"}));
    }
    let table = three_seats(&authored);
    for _ in 0..2 {
        for seat in ["ada", "bo", "cy"] {
            table.play("reap", seat, json!({}));
        }
    }
    table.play("reap", "ada", json!({}));
    assert_eq!(
        says(&table),
        "The barn is full. The game ends with this round."
    );
    table.play("forge", "bo", json!({}));
    assert_eq!(status(&table), "active");
    table.play("forge", "cy", json!({}));
    assert_eq!(status(&table), "ended");
    table.refuse("reap", "ada", json!({}));
    table.proof();
}
