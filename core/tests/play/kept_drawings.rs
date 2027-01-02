//! M20. A drawing that the table keeps: several players add to it, one points at a
//! mark and the rules go on from that, and nothing anybody drew is lost.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, published, ref_to, refused_publication, resource, Project,
};
use crate::table::*;

const THREE: [&str; 3] = ["ada", "bo", "cy"];

fn sketch(does: &str, more: Value) -> Value {
    merged(json!({"op": "sketch", "do": does, "canvas": "map"}), more)
}

fn maps() -> Value {
    let score = |amount: Value| adjust("points", amount, json!({}));
    let mut made = book(
        "maps",
        json!([
            action(
                "chart",
                json!([
                    sketch("draw", json!({"most": 2, "as": "drawn"})),
                    score(ref_to("drawn"))
                ]),
                json!({})
            ),
            action(
                "survey",
                json!([sketch("draw", json!({"by": {"who": "everyone"}}))]),
                json!({})
            ),
            action(
                "note",
                json!([sketch("draw", json!({"layer": "notes"}))]),
                json!({})
            ),
            action(
                "remember",
                json!([
                    sketch("choose", json!({"layer": "notes", "as": "kept"})),
                    score(json!(1))
                ]),
                json!({})
            ),
            action(
                "erase",
                json!([sketch("remove", json!({"whose": "others"}))]),
                json!({})
            ),
            action("redraw", json!([sketch("restore", json!({}))]), json!({})),
            action(
                "travel",
                json!([
                    sketch("choose", json!({"as": "goal"})),
                    score(ref_to("goal.across")),
                    branch(
                        calc("eq", json!([ref_to("goal"), {"lit": "ford"}]), json!({})),
                        json!([score(json!(100))]),
                        json!([])
                    ),
                ]),
                json!({})
            ),
            action(
                "tally",
                json!([sketch("count", json!({"as": "all"})), score(ref_to("all"))]),
                json!({})
            ),
        ]),
        json!({"resources": [resource("points", 0, 999, "personal", json!({}))]}),
    );
    made["procedures"]["canvases"] = json!([{"id": "map", "label": "The map", "width": 100,
        "height": 80, "layers": [{"id": "notes", "label": "Own notes", "seen": "own"}]}]);
    made
}

fn seated(book: &Value) -> Project {
    let seats = THREE.map(|seat| json!({"id": seat, "name": capital(seat), "hp": 10}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn mark(x: i64, says: &str) -> Value {
    json!({"points": [[x, 0], [x, 80]], "says": says})
}

fn open(table: &Project, seat: &str) -> String {
    let rows = table.view(seat)["actions"].clone();
    let row = rows.rows().iter().find(|row| row["sketch"].is_object());
    row.unwrap_or_else(|| panic!("{seat} has nothing to draw: {rows}"))["id"]
        .s()
        .to_string()
}

fn draw(table: &Project, seat: &str, marks: Value) {
    table.play(
        &open(table, seat),
        seat,
        json!({"picked": {"marks": marks}}),
    );
}

/// What this seat reads on the map.
fn read(table: &Project, seat: &str) -> Vec<String> {
    let marks = table.view(seat)["drawings"][0]["marks"].clone();
    let marks = marks.as_array().cloned().unwrap_or_default();
    (marks.iter())
        .map(|mark| format!("{} {}", mark["who"].s(), mark["says"].s()))
        .collect()
}

fn choose(table: &Project, seat: &str, what: &str) {
    let rows = table.view(seat)["actions"].clone();
    let row = rows
        .rows()
        .iter()
        .find(|row| row["label"].s().starts_with(what));
    let row = row.unwrap_or_else(|| panic!("no {what} in {rows}"));
    table.play(row["id"].s(), seat, json!({}));
}

fn points(table: &Project, seat: &str) -> i64 {
    table.balance("points", seat).as_i64().unwrap()
}

#[test]
fn a_map_grows_over_several_turns_and_a_mark_leads_the_next_rule() {
    let table = seated(&maps());
    assert_eq!(table.blocked("travel", "ada"), "There is no mark to choose");
    table.play("chart", "ada", json!({}));
    table.reload();
    // What does not fit on the map changes nothing, and the question stays.
    let id = open(&table, "ada");
    for wrong in [json!([]), json!([mark(101, "sea")]), json!([mark(1, "")])] {
        table.refuse(&id, "ada", json!({"picked": {"marks": wrong}}));
    }
    table.refuse(&id, "bo", json!({"picked": {"marks": [mark(5, "sea")]}}));
    draw(&table, "ada", json!([mark(10, "river"), mark(40, "ford")]));
    assert_eq!(points(&table, "ada"), 2);
    table.play("chart", "bo", json!({}));
    draw(&table, "bo", json!([mark(70, "wall")]));
    table.reload();
    for seat in THREE {
        assert_eq!(read(&table, seat), ["Ada river", "Ada ford", "Bo wall"]);
    }
    table.play("travel", "cy", json!({}));
    choose(&table, "cy", "ford");
    assert_eq!(points(&table, "cy"), 140);
    // Bo takes away what is not Bo's, and it can come back as it was.
    table.play("erase", "bo", json!({}));
    let rows = text(&table.view("bo")["actions"]);
    assert!(!rows.contains("wall ("), "{rows}");
    choose(&table, "bo", "river");
    assert_eq!(read(&table, "ada"), ["Ada ford", "Bo wall"]);
    table.play("redraw", "cy", json!({}));
    choose(&table, "cy", "river");
    assert_eq!(read(&table, "ada"), ["Ada river", "Ada ford", "Bo wall"]);
    table.play("tally", "bo", json!({}));
    assert_eq!(points(&table, "bo"), 1 + 3);
    table.proof();
}

#[test]
fn everybody_draws_at_once_and_no_work_is_lost() {
    let table = seated(&maps());
    table.play("survey", "ada", json!({}));
    draw(&table, "cy", json!([mark(3, "cave")]));
    draw(&table, "ada", json!([mark(1, "river")]));
    // Until the last one is done nobody sees what the others draw.
    let seen = text(table.engine.ask("bo", "/api/state"));
    assert!(!seen.contains("cave") && !seen.contains("river"), "{seen}");
    table.reload();
    draw(&table, "bo", json!([mark(2, "wall")]));
    assert_eq!(read(&table, "bo"), ["Ada river", "Bo wall", "Cy cave"]);
    table.proof();
}

#[test]
fn a_layer_of_ones_own_stays_there() {
    let table = seated(&maps());
    table.play("note", "ada", json!({}));
    draw(&table, "ada", json!([mark(7, "buried gold")]));
    assert_eq!(read(&table, "ada"), ["Ada buried gold"]);
    table.play("remember", "ada", json!({}));
    for when in ["while ada points at it", "afterwards"] {
        for seat in ["bo", "cy"] {
            let seen = text(table.engine.ask(seat, "/api/state"));
            assert!(!seen.contains("gold"), "{seat} {when}: {seen}");
        }
        if when != "afterwards" {
            choose(&table, "ada", "buried gold");
        }
    }
    assert_eq!(points(&table, "ada"), 1);
    assert_eq!(
        table.blocked("remember", "bo"),
        "There is no mark to choose"
    );
    // The GM has to be able to run the table.
    assert!(text(table.engine.ask("gm", "/api/state")).contains("buried gold"));
    table.proof();
}

#[test]
fn a_drawing_that_cannot_be_used_is_not_published() {
    let faults = |change: &dyn Fn(&mut Value)| {
        let mut book = maps();
        change(&mut book["procedures"]);
        text(refused_publication(&book))
    };
    let step = "/procedures/0/steps/0";
    let set = |key: &'static str, value: Value| {
        move |rules: &mut Value| rules.pointer_mut(step).unwrap()[key] = value.clone()
    };
    assert!(faults(&set("canvas", json!("wall"))).contains("choose a drawing of this book"));
    assert!(faults(&set("layer", json!("sky"))).contains("choose a layer of this drawing"));
    assert!(faults(&set("most", json!(99))).contains("from 1 to 12 marks"));
    let small = |rules: &mut Value| rules["canvases"][0]["width"] = json!(3);
    assert!(faults(&small).contains("from 20 to 2000"));
}
