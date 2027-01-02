//! M20. What happened at the table itself: somebody measures it, others agree or
//! object, a judge settles it, and a permitted rule can correct it later.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, lit, published, ref_to, refused_publication, resource,
    Project,
};
use crate::table::*;

const THREE: [&str; 3] = ["ada", "bo", "cy"];

fn seated(book: &Value) -> Project {
    let seats = THREE.map(|seat| json!({"id": seat, "name": capital(seat), "hp": 10}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn observe(name: &str, more: Value) -> Value {
    merged(
        json!({"op": "observe", "as": name, "label": "The throw", "prompt": "How far did it go?",
            "type": "number", "unit": "cm", "range": {"from": lit(0), "to": lit(300)}}),
        more,
    )
}

fn far_enough(name: &str, least: i64) -> Value {
    calc("gte", json!([ref_to(name), lit(least)]), json!({}))
}

/// A throw that counts from a distance the author sets, and a rule to correct it.
fn throws(least: i64, more: Value) -> Value {
    let point = |amount: i64| json!([adjust("points", amount, json!({}))]);
    let fix = observe(
        "fixed",
        json!({"corrects": "throw", "reason": true, "agree": {"who": "others"}}),
    );
    book(
        "throws",
        json!([
            action(
                "throw",
                json!([
                    observe("throw", more),
                    branch(far_enough("throw", least), point(1), json!([])),
                ]),
                json!({})
            ),
            action(
                "correct",
                json!([
                    fix,
                    branch(far_enough("fixed.was", least), point(-1), json!([])),
                    branch(far_enough("fixed", least), point(1), json!([])),
                ]),
                json!({})
            ),
        ]),
        json!({"resources": [resource("points", 0, 99, "personal", json!({"other_write": true}))]}),
    )
}

/// Give a seat's only written answer.
fn say(table: &Project, seat: &str, words: &str) {
    let rows = table.view(seat)["actions"].clone();
    let row = rows.rows().iter().find(|row| row["write"].truthy());
    let id = row.unwrap_or_else(|| panic!("{seat} writes nothing: {rows}"))["id"].clone();
    table.play(id.s(), seat, json!({ "text": words }));
}

fn points(table: &Project, seat: &str) -> i64 {
    table.balance("points", seat).as_i64().unwrap()
}

fn heard(table: &Project) -> String {
    text(table.engine.ask("cy", "/api/state")["transcript"].clone())
}

fn rule(table: &Project, value: Value) {
    let press = json!({"op": "procedure_answer", "value": value});
    table.engine.post("gm", "/api/gm/act", press);
}

#[test]
fn a_disputed_measurement_waits_for_the_judge_and_then_counts() {
    for (least, wins) in [(100, 1), (130, 0)] {
        let judged = json!({"agree": {"who": "others"}, "judge": "gm"});
        let table = seated(&throws(least, judged));
        table.play("throw", "ada", json!({}));
        table.refuse("throw", "bo", json!({}));
        say(&table, "ada", "142");
        // The others are told who says what, and nothing is scored yet.
        let asks = table.view("bo")["waiting"].clone();
        assert!(text(&asks).contains("Ada says 142 cm."), "{asks}");
        table.answer("I agree", "bo");
        table.reload();
        table.answer("I do not agree", "cy");
        assert_eq!(points(&table, "ada"), 0);
        // Only the judge ends it, within what can be true.
        for seat in THREE {
            assert_eq!(table.answers(seat), json!({}), "{seat}");
        }
        denied(|| rule(&table, json!(301)));
        rule(&table, json!(120));
        assert_eq!(points(&table, "ada"), wins);
        let said = heard(&table);
        for line in [
            "The throw: 120 cm.",
            "Ada says 142 cm.",
            "Bo agrees.",
            "Cy objects.",
            "The GM settles it.",
        ] {
            assert!(said.contains(line), "{line} is not in {said}");
        }
        let kept = table.state()["observed"]["throw"]["ada"].clone();
        assert_eq!(kept["value"], 120, "{kept}");
        assert_eq!(
            (&kept["said"]["ada"], &kept["judge"]),
            (&json!(142), &json!("gm"))
        );
        table.proof();
    }
}

#[test]
fn a_correction_needs_the_others_and_its_results_follow() {
    let table = seated(&throws(100, json!({})));
    assert_eq!(
        table.blocked("correct", "ada"),
        "Nothing has been written down yet"
    );
    table.play("throw", "ada", json!({}));
    say(&table, "ada", "142");
    assert_eq!(points(&table, "ada"), 1);
    // Another player has no throw of their own to correct.
    assert_eq!(
        table.blocked("correct", "bo"),
        "Nothing has been written down yet"
    );
    let correct = |bo: &str| {
        table.play("correct", "ada", json!({}));
        say(&table, "ada", "42");
        say(&table, "ada", "I read the tape wrong");
        let asks = text(&table.view("bo")["waiting"]);
        assert!(asks.contains("I read the tape wrong"), "{asks}");
        table.reload();
        table.answer("I agree", "cy");
        table.answer(bo, "bo");
    };
    correct("I do not agree");
    assert_eq!(points(&table, "ada"), 1);
    assert!(heard(&table).contains("The throw stays at 142 cm."));
    correct("I agree");
    assert_eq!(points(&table, "ada"), 0);
    assert!(heard(&table).contains("The throw is corrected from 142 cm to 42 cm."));
    // What was written down first is still there, with its source.
    let kept = table.state()["observed"]["throw"]["ada"].clone();
    assert_eq!(kept["value"], 42, "{kept}");
    assert_eq!(kept["before"]["before"]["said"]["ada"], 142, "{kept}");
    table.proof();
}

#[test]
fn two_witnesses_who_differ_look_again() {
    let whole = json!({"type": "boolean", "label": "The tower", "prompt": "Does it still stand?",
        "by": {"who": "others"}});
    let mut look = observe("stands", whole);
    look.drop_key("range");
    look.drop_key("unit");
    let then = branch(
        ref_to("stands"),
        json!([adjust("points", 1, json!({}))]),
        json!([]),
    );
    let parts = json!({"resources": [resource("points", 0, 9, "personal", json!({}))]});
    let tower = book(
        "tower",
        json!([action("pull", json!([look, then]), json!({}))]),
        parts,
    );
    let table = seated(&tower);
    table.play("pull", "ada", json!({}));
    table.answer("Yes", "bo");
    // Nobody is told what the other witness says before both have spoken.
    assert!(!text(table.engine.ask("cy", "/api/state")).contains("Bo says"));
    table.answer("No", "cy");
    assert_eq!(points(&table, "ada"), 0);
    for seat in ["bo", "cy"] {
        table.answer("Yes", seat);
    }
    assert_eq!(points(&table, "ada"), 1);
    table.proof();
}

#[test]
fn a_judgement_that_nobody_can_settle_is_not_published() {
    let faults = |more: Value| text(refused_publication(&throws(100, more)));
    assert!(faults(json!({"judge": "gm"})).contains("nobody can object"));
    assert!(faults(json!({"range": null})).contains("lowest and the highest"));
    assert!(faults(json!({"corrects": "jump"})).contains("another step writes down"));
    assert!(faults(json!({"agree": {"who": "someone"}})).contains("which seats are asked"));
}

/// The throws book with a referee's rules: correct another player's throw, and take
/// back the last correction once the table or the GM says so.
fn refereed(back: Value, shown: Value) -> Value {
    let mut made = throws(100, shown);
    let point = |amount: i64| json!([adjust("points", amount, json!({"target": "other"}))]);
    let settle = |fix: Value, name: &str| {
        let was = format!("{name}.was");
        json!([
            fix,
            branch(far_enough(&was, 100), point(-1), json!([])),
            branch(far_enough(name, 100), point(1), json!([])),
        ])
    };
    let at = json!({"corrects": "throw", "whose": "target"});
    let rows = made["procedures"]["procedures"].as_array_mut().unwrap();
    rows.push(action(
        "overrule",
        settle(observe("ruled", at.clone()), "ruled"),
        json!({}),
    ));
    let undo = merged(
        merged(at, json!({"takes_back": true, "reason": true})),
        back,
    );
    rows.push(action(
        "undo",
        settle(observe("undone", undo), "undone"),
        json!({}),
    ));
    made
}

#[test]
fn a_ruling_is_taken_back_and_what_it_changed_follows() {
    let agreed = json!({"agree": {"who": "others"}});
    let table = seated(&refereed(agreed, json!({})));
    let at = json!({"target": "ada"});
    table.play("throw", "ada", json!({}));
    say(&table, "ada", "142");
    assert_eq!(points(&table, "ada"), 1);
    assert_eq!(
        table.blocked("undo", "bo"),
        "There is no correction to take back"
    );
    table.play("overrule", "bo", at.clone());
    say(&table, "bo", "42");
    assert_eq!(points(&table, "ada"), 0);
    let undo = |last: &str| {
        table.play("undo", "cy", at.clone());
        say(&table, "cy", "The tape had slipped");
        let asks = text(&table.view("bo")["waiting"]);
        assert!(
            asks.contains("It is 42 cm and would be 142 cm again."),
            "{asks}"
        );
        assert!(asks.contains("The tape had slipped"), "{asks}");
        table.reload();
        table.answer("I agree", "ada");
        table.answer(last, "bo");
    };
    undo("I do not agree");
    assert_eq!(points(&table, "ada"), 0);
    // A refused proposal changed nothing, so the same ruling can still go.
    undo("I agree");
    assert_eq!(points(&table, "ada"), 1);
    assert!(
        heard(&table).contains("The throw is 142 cm again. The correction to 42 cm is taken back.")
    );
    assert_eq!(
        table.blocked("undo", "cy"),
        "There is no correction to take back"
    );
    let log = text(&table.view("cy")["written_down"]);
    for line in [
        "142 cm again",
        "stays at 42 cm",
        "corrected from 142 cm to 42 cm",
        "Ada says 142 cm",
    ] {
        assert!(log.contains(line), "{line} is not in {log}");
    }
    table.proof();
}

#[test]
fn the_gm_can_settle_whether_a_ruling_goes() {
    let table = seated(&refereed(
        json!({"agree": {"who": "next"}, "judge": "gm"}),
        json!({}),
    ));
    let at = json!({"target": "ada"});
    table.play("throw", "ada", json!({}));
    say(&table, "ada", "42");
    table.play("overrule", "bo", at.clone());
    say(&table, "bo", "142");
    for (ruling, left) in [("I do not agree", 1), ("I agree", 0)] {
        table.play("undo", "bo", at.clone());
        say(&table, "bo", "I was wrong");
        table.answer("I do not agree", "cy");
        rule(&table, json!(ruling));
        assert_eq!(points(&table, "ada"), left, "{ruling}");
    }
    table.proof();
}

#[test]
fn a_result_for_those_who_were_asked_stays_with_them() {
    let private = json!({"shown": "asked", "agree": {"who": "next"}});
    let table = seated(&refereed(json!({}), private));
    table.play("throw", "ada", json!({}));
    say(&table, "ada", "142");
    let hidden = |when: &str| {
        let seen = text(table.engine.ask("cy", "/api/state"));
        assert!(!seen.contains("142"), "{when}: {seen}");
    };
    hidden("while it is settled");
    assert!(text(&table.view("bo")["waiting"]).contains("Ada says 142 cm."));
    table.answer("I agree", "bo");
    hidden("once it is settled");
    assert!(heard(&table).contains("The throw: settled. Only Ada, Bo can read it."));
    assert!(text(&table.view("ada")["written_down"]).contains("142 cm"));
    table.proof();
}
