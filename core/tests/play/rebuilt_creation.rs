//! Shipped games whose character creation is written in their own rulebook.
//!
//! Each rebuilt rulebook is read from its `creation` section alone. Its answers
//! are compared with those kept from the game's earlier rules, for the shipped
//! characters and for drafts with a mistake in each part.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

/// What the game's earlier rules and the new form agreed on, draft by draft: the
/// changes from the finished character, or the first thing that is wrong.
fn checked() -> Value {
    read_json(&engine_folder().join("tests/fixtures/creation_checked.json"))
}

fn plan(game: &str) -> Value {
    shipped_book(game)["creation"].clone()
}

/// The draft with one thing wrong or missing at a time.
fn mistakes(draft: &Value) -> Vec<Value> {
    const WRONG: &str = "Nobody wrote this";
    let mut found = vec![json!({})];
    for (key, value) in draft.pairs() {
        let with = |other: Value| {
            let mut draft = draft.clone();
            draft[key] = other;
            draft
        };
        if key != "id" {
            let mut without = draft.clone();
            without.drop_key(key);
            found.push(without);
        }
        match value {
            Value::String(_) => found.push(with(json!(WRONG))),
            Value::Array(rows) if !rows.is_empty() => {
                found.push(with(json!(rows[1..])));
                found.push(with(joined(value, [rows.last()])));
                found.push(with(joined(value, [WRONG])));
            }
            _ => {}
        }
    }
    found
}

/// The draft with every other answer to each choice, and each rating moved.
fn others(plan: &Value, draft: &Value) -> Vec<Value> {
    let mut found = vec![];
    let with = |key: &str, other: Value| {
        let mut draft = draft.clone();
        draft[key] = other;
        draft
    };
    for section in plan["sections"].rows() {
        for field in section["fields"].or(json!([])).rows() {
            for option in field["options"].or(json!([])).rows() {
                found.push(with(field["key"].s(), option["id"].clone()));
            }
        }
        if section["kind"] != "ratings" || !draft[text(&section["key"])].is_object() {
            continue;
        }
        let key = section["key"].s();
        for (name, rating) in draft[key].pairs() {
            for by in [-2, -1, 1, 2] {
                let mut held = draft[key].clone();
                held[name] = json!(rating.n() + by);
                found.push(with(key, held));
            }
        }
    }
    found
}

fn check(plan: &Value, draft: &Value) -> Value {
    call("creation", json!(["check", plan, draft]))
}

#[test]
fn every_rebuilt_book_has_nothing_to_repair() {
    let mut read = 0;
    for file in std::fs::read_dir(engine_folder().join("rulesets")).unwrap() {
        let file = file.unwrap().path();
        if file.extension().is_none_or(|kind| kind != "json") {
            continue;
        }
        let book = read_json(&file);
        if book.has("procedures") {
            let _case = in_case(json!(book["id"]));
            let faults = call("creation", json!(["faults", book["creation"]]));
            assert_eq!(faults, json!([]));
            read += 1;
        }
    }
    assert!(read > 20, "only {read} books were read");
}

#[test]
fn a_character_adds_up_as_it_did_before() {
    for (game, answers) in checked().pairs() {
        let plan = plan(game);
        let mut answers = answers.rows().iter();
        // Ash Ledger shipped no characters. Its form is the other written book's.
        let from = if game == "ash-ledger" {
            "lantern-struggle"
        } else {
            game
        };
        for row in cast(from).rows() {
            let whole = &row["draft"];
            let before = check(&plan, whole)["sheet"].clone();
            let mut drafts = vec![whole.clone()];
            drafts.extend(mistakes(whole));
            drafts.extend(others(&plan, whole));
            for draft in drafts {
                let _case = in_case(json!({"game": game, "draft": draft}));
                let new = check(&plan, &draft);
                let answer = answers.next().expect("an answer for each draft");
                assert_eq!(new["ok"], answer.is_object(), "{}", new["issues"]);
                if !answer.is_object() {
                    assert_eq!(new["issues"][0], *answer);
                    continue;
                }
                let mut known = merged(&before, answer);
                for gone in answer["-"].or(json!([])).rows() {
                    known.drop_key(gone.s());
                }
                known.drop_key("-");
                assert_eq!(new["sheet"], known);
                // A finished sheet is read again whenever the player comes back to it.
                assert_eq!(check(&plan, &new["sheet"]), new);
            }
        }
        assert_eq!(answers.count(), 0, "{game} has more answers than drafts");
    }
}

#[test]
fn a_saved_book_makes_characters_by_its_own_form() {
    let plan = plan("tiny");
    let book = json!({
        "id": "my-own-game", "name": "My own game", "family": "blank", "sheet": "written",
        "creation": plan, "characters": [cast("tiny")[0]["draft"]],
    });
    let shelf = Shelf::new();
    let saved = shelf.save(&book);
    assert_eq!(saved["creation"], plan);
    let form = call("creation", json!(["form", saved["creation"], {}]));
    assert_eq!(form["title"], plan["title"]);
    let unnamed = check(&saved["creation"], &json!({}));
    assert_eq!(unnamed["issues"][0], "Name your adventurer.");
    let finished = check(&saved["creation"], &saved["characters"][0]);
    assert_eq!(finished["sheet"]["max_hp"], 6);
    let mut broken = book.clone();
    broken["creation"]["sections"][0]["fields"][1]["type"] = json!("riddle");
    assert!(denied(|| shelf.save(&broken)).contains("sections.0.fields.1.type"));
    assert_eq!(shelf.book("my-own-game"), saved);
}
