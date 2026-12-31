//! What the retired Python rules answered, and a shipped game rebuilt from its data.
//!
//! `engine/tests/python_games/answers.json` holds each question that a test here
//! asks and the answer the Python rules gave to it on 30 December 2026, the last
//! day the repository held them. A question that was never asked of them has no
//! answer, so a new test writes down its own expected numbers.

use std::sync::OnceLock;

use serde::Serialize;
use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

/// The answer to a question by its name, such as `engines.tiny.test`.
pub fn before(name: &str, args: impl Serialize) -> Value {
    before_with(name, args, json!({}))
}

/// The same, with arguments that go by a name.
pub fn before_with(name: &str, args: impl Serialize, named: Value) -> Value {
    static ANSWERS: OnceLock<Value> = OnceLock::new();
    let answers =
        ANSWERS.get_or_init(|| read_json(&engine_folder().join("tests/python_games/answers.json")));
    let held = answers.at(&format!("{name} {}", spaced(&json!([args, named]))));
    held.get("said").unwrap_or_else(|| held.at("is")).clone()
}

/// JSON with sorted names and a space after each comma and colon.
fn spaced(value: &Value) -> String {
    match value {
        Value::Array(rows) => {
            let rows: Vec<String> = rows.iter().map(spaced).collect();
            format!("[{}]", rows.join(", "))
        }
        Value::Object(fields) => {
            let mut names: Vec<&String> = fields.keys().collect();
            names.sort();
            let fields = names
                .iter()
                .map(|name| format!("{}: {}", json!(name), spaced(&fields[*name])));
            format!("{{{}}}", fields.collect::<Vec<_>>().join(", "))
        }
        other => other.to_string(),
    }
}

/// Every way to take `count` of these, in order, where one may be taken twice.
pub fn handfuls(faces: &[i64], count: usize) -> Vec<Vec<i64>> {
    if count == 0 {
        return vec![vec![]];
    }
    let from = |at: usize| {
        let rest = handfuls(&faces[at..], count - 1).into_iter();
        rest.map(move |rest| [vec![faces[at]], rest].concat())
    };
    (0..faces.len()).flat_map(from).collect()
}

/// A shipped book's rules, saved, pinned and opened as a person's own book is.
pub fn rebuilt(shelf: &Shelf, game: &str, rules: &Value, foes: Value, scene: Value) -> Table {
    let name = publish(shelf, &format!("{game}-rebuilt"), rules, json!({}));
    let fights = match foes.truthy() {
        true => json!([{"id": "fight", "name": "A fight", "location": "quay", "enemies": foes}]),
        false => json!([]),
    };
    at_quay(
        shelf,
        &name,
        merged(json!({"encounters": fights}), scene),
        Dice::from([]),
    )
}

/// A foe's card, with these fields over the usual ones.
pub fn foe(card: Value) -> Value {
    merged(
        json!({"id": "thing", "name": "Thing", "hp": 2, "ac": 10, "damage": "1d6"}),
        card,
    )
}

/// One hero at the table, with the dice a test sets out.
pub struct Hero {
    pub table: Table,
}

impl Hero {
    /// Ada alone with this sheet.
    pub fn alone(game: &str, ada: Value) -> Hero {
        Hero::sit(game, ada, json!([]), json!([]))
    }

    pub fn sit(game: &str, ada: Value, others: Value, foes: Value) -> Hero {
        Hero::by_the_rules(game, &shipped_book(game)["procedures"], ada, others, foes)
    }

    /// The same, with the book's rules changed.
    pub fn by_the_rules(game: &str, rules: &Value, ada: Value, others: Value, foes: Value) -> Hero {
        let ada = merged(json!({"id": "ada", "name": "Ada"}), ada);
        let party = joined(json!([ada]), others);
        let table = rebuilt(&Shelf::new(), game, rules, foes, json!({"party": party}));
        for row in party.rows() {
            table.edit_sheet(row["id"].s(), row);
        }
        Hero { table }
    }

    /// What Ada's action comes to on these dice. Every one of them has to be thrown.
    pub fn ends(&self, action: &str, answers: &[&str], dice: &[i64]) -> Value {
        self.ends_as("ada", action, answers, dice, json!({}))
    }

    pub fn ends_at(&self, target: &str, action: &str, answers: &[&str], dice: &[i64]) -> Value {
        self.ends_as("ada", action, answers, dice, json!({"target": target}))
    }

    pub fn ends_as(
        &self,
        who: &str,
        action: &str,
        answers: &[&str],
        dice: &[i64],
        more: Value,
    ) -> Value {
        self.table.set_out(dice);
        let played = self.table.play_with(who, action, answers, more);
        assert_eq!(self.table.dice_left(), json!([]), "every die was asked for");
        played["outputs"].clone()
    }

    /// Ada's strike at the foe.
    pub fn strikes(&self, answers: &[&str], dice: &[i64]) -> Value {
        self.ends_at("thing", "attack-strike", answers, dice)
    }

    pub fn sheet(&self, name: &str) -> Value {
        self.sheet_of("ada", name)
    }

    pub fn sheet_of(&self, who: &str, name: &str) -> Value {
        self.table.sheet(who).at(name).clone()
    }

    /// The first foe's hit points, or nothing once it has fallen.
    pub fn foe(&self) -> Option<i64> {
        let panel = self.table.panel("ada");
        let first = panel["journey"]["foes"].as_array()?.first()?;
        first.off("down").then(|| first["health"]["current"].n())
    }

    pub fn track(&self, name: &str) -> i64 {
        self.table.track("ada", name).n()
    }

    pub fn held(&self, name: &str) -> i64 {
        self.table.value("ada", name).n()
    }

    /// How the game ended, or null.
    pub fn outcome(&self) -> Value {
        self.table.session()["ended"].clone()
    }

    /// The conditions that the table tells of.
    pub fn told(&self) -> Value {
        set(self.table.session()["conditions"]
            .rows()
            .iter()
            .map(|row| &row["id"]))
    }

    /// The labels of what Ada's screen offers.
    pub fn labels(&self) -> Value {
        list(
            self.table.panel("ada")["actions"]
                .rows()
                .iter()
                .map(|row| &row["label"]),
        )
    }

    /// Ada's action is refused and changes nothing. The reason.
    pub fn refused(&self, action: &str) -> String {
        self.table.refuses(|| self.table.play("ada", action, &[]))
    }

    pub fn end_turn(&self) {
        self.table.end_turn();
    }

    /// Open the table again from its file, with no dice set out.
    pub fn reload(&self) {
        self.table.reload();
        self.table.set_out([]);
    }
}
