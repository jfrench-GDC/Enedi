//! Gutterlight Duel, the shipped example of answers, dice thrown again, counted
//! actions, a spinner and offers that can be finished. It is played from its own file.

use serde_json::{json, Value};

use crate::projects::{published, Project};
use crate::table::*;

fn duel(seats: &[&str], dice: Dice) -> Project {
    let seats: Vec<Value> = (seats.iter())
        .map(|seat| json!({"id": seat, "name": capital(seat)}))
        .collect();
    // A designer starts from a copy, and the copy plays the same.
    let copy = json!({"id": "street-lights", "name": "Street lights"});
    let book = merged(shipped_book("gutterlight-duel"), copy);
    published(&book, dice, &json!(seats), &Value::Null)
}

/// Pick these dice to be thrown again, or none.
fn again(table: &Project, seat: &str, dice: &[i64]) {
    let view = table.view(seat);
    let rows = view["actions"].rows().iter();
    let row = rows.clone().find(|row| row["pick"].is_object());
    let picked: Vec<String> = dice.iter().map(|at| format!("hand-{at}")).collect();
    table.play(
        row.expect("a question about the dice")["id"].s(),
        seat,
        json!({ "picked": picked }),
    );
}

fn labels(table: &Project, seat: &str) -> Vec<String> {
    table.answers(seat).pairs().keys().cloned().collect()
}

fn holds(table: &Project, seat: &str) -> [Value; 2] {
    ["glow", "spark"].map(|id| table.balance(id, seat))
}

#[test]
fn a_flare_is_shaded_and_a_second_one_is_sent_back() {
    // Ada keeps the fours of her first throw, and throws three of them outright later.
    let dice = [4, 4, 1, 2, 6, 4, 3, 5, 5, 4, 4, 4, 1, 2];
    let table = duel(&["ada", "bo"], dice.into());
    table.play("throw", "ada", json!({"target": "bo"}));
    again(&table, "ada", &[3, 4, 5]);
    table.reload();
    again(&table, "ada", &[]);
    assert_eq!(labels(&table, "bo"), ["Draw the shade: stop 4", "Pass"]);
    table.answer("Draw the shade: stop 4", "bo");
    // Ada has one spark and snuffing takes two, so nobody asks her.
    assert!(labels(&table, "ada").is_empty());
    assert_eq!(holds(&table, "bo"), [19, 0].map(Value::from));
    // One throw a turn.
    assert!(table.blocked("throw", "ada").truthy());
    table.refuse("throw", "ada", json!({"target": "bo"}));
    table.play("end-turn", "ada", json!({}));
    // Bo reaches for sparks, and can then hold up the mirror.
    table.play("reach", "bo", json!({}));
    table.answer("Boldly", "bo");
    assert_eq!(table.balance("spark", "bo"), 3);
    table.play("end-turn", "bo", json!({}));
    table.play("throw", "ada", json!({"target": "bo"}));
    again(&table, "ada", &[]);
    again(&table, "ada", &[]);
    table.answer("Hold up a mirror: send it back", "bo");
    // The light comes for Ada now, so the shade is hers to draw.
    assert_eq!(labels(&table, "ada"), ["Draw the shade: stop 4", "Pass"]);
    table.answer("Pass", "ada");
    assert_eq!(holds(&table, "bo"), [19, 0].map(Value::from));
    assert!(table.balance("glow", "ada").as_i64() < Some(20));
    table.proof();
}

#[test]
fn what_is_done_is_counted_and_only_what_can_be_paid_is_offered() {
    // Ada reaches twice over two turns and turns the wheel on the coal.
    let table = duel(&["ada", "bo"], [5, 1].into());
    assert!(table.blocked("flourish", "ada").truthy());
    table.play("reach", "ada", json!({}));
    table.answer("Boldly", "ada");
    assert_eq!(holds(&table, "ada"), [20, 4].map(Value::from));
    table.play("wheel", "ada", json!({}));
    assert_eq!(holds(&table, "ada"), [20, 5].map(Value::from));
    assert!(table.blocked("wheel", "ada").truthy());
    assert!(table.blocked("mend", "ada").truthy(), "nothing to mend");
    assert!(table.blocked("flourish", "ada").truthy(), "only two things");
    table.proof();
}

/// A whole duel between two seats that always throw, until a light goes out.
#[test]
fn a_duel_is_played_until_a_light_goes_out() {
    let table = duel(&["ada", "bo"], Dice::Seed(3));
    let mut mended = false;
    for turn in 0..60 {
        let (seat, other) = if turn % 2 == 0 {
            ("ada", "bo")
        } else {
            ("bo", "ada")
        };
        let low = table.balance("glow", seat).as_i64() < Some(12);
        if low && !table.blocked("mend", seat).truthy() {
            let sparks = table.balance("spark", seat).as_i64().unwrap_or(0);
            table.play("mend", seat, json!({}));
            assert_eq!(labels(&table, seat).len() as i64, sparks.min(3));
            let patch = "A patch: 2 glow for 1 spark";
            table.answer(patch, seat);
            mended = true;
        }
        table.play("throw", seat, json!({ "target": other }));
        again(&table, seat, &[]);
        again(&table, seat, &[1, 2, 3, 4, 5]);
        while !labels(&table, other).is_empty() || !labels(&table, seat).is_empty() {
            let asked = if labels(&table, other).is_empty() {
                seat
            } else {
                other
            };
            table.answer("Pass", asked);
        }
        if [seat, other]
            .iter()
            .any(|who| table.balance("glow", who) == 0)
        {
            assert!(mended, "somebody mended a lantern on the way");
            assert!(table.blocked("throw", other).truthy(), "the duel is over");
            table.proof();
            return;
        }
        table.play("end-turn", seat, json!({}));
    }
    panic!("nobody won");
}
