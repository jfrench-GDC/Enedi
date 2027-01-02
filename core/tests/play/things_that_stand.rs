//! M20. Something real on somebody's table: it is set up, put aside with a note of
//! how it stands, and what needs it waits until people say that it stands again.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, published, ref_to, refused_publication, resource, Project,
};
use crate::table::*;

fn thing(does: &str, more: Value) -> Value {
    merged(
        json!({"op": "physical", "do": does, "thing": "tower"}),
        more,
    )
}

fn towers(holds: bool) -> Value {
    let others = json!({"who": "others"});
    let point = json!([adjust("points", 1, json!({}))]);
    let mut made = book(
        "towers",
        json!([
            action(
                "build",
                json!([
                    thing("set_up", json!({"as": "up", "agree": others})),
                    branch(ref_to("up"), point.clone(), json!([]))
                ]),
                json!({})
            ),
            action(
                "pull",
                json!([
                    thing("need", json!({})),
                    {"op": "observe", "as": "fell", "label": "The tower", "type": "boolean",
                     "prompt": "Did it fall?"},
                    branch(ref_to("fell"), json!([thing("fall", json!({}))]), point.clone()),
                ]),
                json!({})
            ),
            action(
                "pause",
                json!([thing("stop", json!({"agree": others}))]),
                json!({})
            ),
            action(
                "return",
                json!([thing("resume", json!({"by": {"who": "others"}}))]),
                json!({})
            ),
            action("sing", point, json!({})),
        ]),
        json!({"resources": [resource("points", 0, 99, "personal", json!({}))]}),
    );
    made["procedures"]["props"] = json!([{"id": "tower", "label": "The tower",
        "needs": ["54 wooden blocks", "a flat table"], "holds": holds}]);
    made
}

fn seated(book: &Value) -> Project {
    let seats = ["ada", "bo"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 10}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn points(table: &Project, seat: &str) -> i64 {
    table.balance("points", seat).as_i64().unwrap()
}

fn say(table: &Project, seat: &str, words: &str) {
    let rows = table.view(seat)["actions"].clone();
    let row = rows.rows().iter().find(|row| row["write"].truthy());
    let id = row.unwrap_or_else(|| panic!("{seat} writes nothing: {rows}"))["id"].clone();
    table.play(id.s(), seat, json!({ "text": words }));
}

fn build(table: &Project, bo: &str) {
    table.play("build", "ada", json!({}));
    let asks = text(&table.view("ada")["waiting"]);
    assert!(asks.contains("54 wooden blocks, a flat table"), "{asks}");
    table.answer("Yes", "ada");
    table.answer(bo, "bo");
}

fn stands(table: &Project) -> String {
    text(&table.view("bo")["things"])
}

#[test]
fn a_tower_is_put_aside_and_play_waits_until_it_stands_again() {
    let table = seated(&towers(true));
    assert_eq!(
        table.blocked("pull", "ada"),
        "The tower has to be set up first"
    );
    // Before there is a tower nothing else waits for it.
    table.play("sing", "ada", json!({}));
    build(&table, "I do not agree");
    assert_eq!(points(&table, "ada"), 1);
    table.refuse("pull", "ada", json!({}));
    build(&table, "I agree");
    assert_eq!(points(&table, "ada"), 2);
    table.play("pull", "ada", json!({}));
    table.answer("No", "ada");
    assert_eq!(points(&table, "ada"), 3);
    // They stop. The note has to satisfy both of them.
    table.play("pause", "ada", json!({}));
    say(&table, "ada", "High");
    table.reload();
    table.answer("I do not agree", "bo");
    say(&table, "ada", "Twelve rows, the top one has one block");
    table.answer("I agree", "bo");
    table.reload();
    for act in ["pull", "sing", "pause"] {
        let why = table.blocked(act, "bo");
        assert!(text(&why).contains("put aside"), "{act}: {why}");
        table.refuse(act, "bo", json!({}));
    }
    assert!(stands(&table).contains("Twelve rows"), "{}", stands(&table));
    // It cannot be restored, so the session stays held until it is built again.
    table.play("return", "ada", json!({}));
    let asks = text(&table.view("bo")["waiting"]);
    assert!(asks.contains("Twelve rows"), "{asks}");
    table.answer("No", "bo");
    table.reload();
    assert_eq!(
        table.blocked("sing", "bo"),
        "The tower has to be built again first"
    );
    table.refuse("return", "ada", json!({}));
    build(&table, "I agree");
    table.play("sing", "bo", json!({}));
    assert_eq!(points(&table, "bo"), 1);
    table.proof();
}

#[test]
fn a_tower_that_falls_stops_only_what_needs_it() {
    let table = seated(&towers(false));
    build(&table, "I agree");
    table.play("pull", "bo", json!({}));
    table.answer("Yes", "bo");
    assert!(stands(&table).contains("has to be built again"));
    table.refuse("pull", "ada", json!({}));
    table.play("sing", "bo", json!({}));
    // It falls once more while they build it.
    table.play("build", "ada", json!({}));
    table.answer("No", "ada");
    table.refuse("pull", "ada", json!({}));
    build(&table, "I agree");
    table.play("pause", "bo", json!({}));
    say(&table, "bo", "As new");
    table.answer("I agree", "ada");
    table.play("return", "bo", json!({}));
    table.answer("Yes", "ada");
    table.play("pull", "bo", json!({}));
    table.answer("No", "bo");
    table.proof();
}

#[test]
fn a_thing_that_nobody_can_set_up_is_not_published() {
    let mut book = towers(true);
    let rows = book["procedures"]["procedures"].as_array_mut().unwrap();
    rows.remove(0);
    assert!(text(refused_publication(&book)).contains("no action sets this up"));
    let mut book = towers(true);
    book["procedures"]["procedures"][2]["steps"][0]["by"] = json!({"who": "gm"});
    assert!(text(refused_publication(&book)).contains("a player describes it"));
}
