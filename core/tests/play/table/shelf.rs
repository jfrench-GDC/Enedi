//! The rulebooks and saves of one test.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde::Serialize;
use serde_json::{json, Value};

use super::{call, merged, refuse, Dice, Folder, Read, Table};

pub fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The folder of the shipped rulebooks and scenes.
pub fn engine_folder() -> PathBuf {
    repository().join("engine")
}

/// A rulebook that ships with the app.
pub fn shipped_book(id: &str) -> Value {
    read_json(&engine_folder().join("rulesets").join(format!("{id}.json")))
}

pub fn read_json(file: &Path) -> Value {
    let text = std::fs::read_to_string(file).unwrap_or_else(|err| panic!("{file:?}: {err}"));
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("{file:?}: {err}"))
}

/// The ready-made characters that Studio offers for a shipped game.
pub fn cast(game: &str) -> Value {
    let rules = read_json(&repository().join("studio/catalog/starting_rules.json"));
    rules["shipped"][game].or(json!([]))
}

/// A shelf of rulebooks with a place for the tables that play them.
#[derive(Clone)]
pub struct Shelf(Rc<Folder>);

impl Shelf {
    pub fn new() -> Shelf {
        let shelf = Shelf(Rc::new(Folder::new()));
        for part in ["rulesets", "scenarios"] {
            std::fs::create_dir(shelf.path().join(part)).expect("a new shelf");
        }
        shelf
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }

    pub fn book_file(&self, id: &str) -> PathBuf {
        self.path().join("rulesets").join(format!("{id}.json"))
    }

    /// Save a rulebook as Studio does, with the World and Kit pages its journeys
    /// read, and give it back as it was saved. A book with faults is refused.
    pub fn save(&self, book: impl Serialize) -> Value {
        let given = json!(book);
        let mut book = merged(json!({"name": given["id"]}), given);
        for aside in ["procedures_intent", "revision"] {
            book.drop_key(aside);
        }
        let mut faults = json!([]);
        if book["procedures"].is_object() {
            if !book["procedures"]["journeys"].is_null() {
                let page = |name: &str| book.get_or(name, json!({})).or(json!({}));
                let args = json!([book["procedures"], page("world"), page("kit")]);
                book["procedures"] = call("gather", args);
            }
            faults = call("problems", json!([book["procedures"]]))
                .or(call("diagnose", json!([book["procedures"]])));
        }
        if book["creation"]["sections"].is_array() && book["creation"].on("sections") {
            for row in call("creation", json!(["faults", book["creation"]])).rows() {
                let said = format!("{}: {}", row["path"].s(), row["message"].s());
                faults.push(merged(row, json!({"message": said})));
            }
        }
        if faults.truthy() {
            refuse(faults[0]["message"].s(), faults.clone());
        }
        let file = self.book_file(book["id"].s());
        let mut body = json!({"id": book["id"], "text": book.to_string()});
        if let Ok(held) = std::fs::read_to_string(&file) {
            body["revision"] = call("revision", json!([held]));
        }
        let folder = file.parent().expect("the shelf");
        call("save_rules", json!([folder, body]));
        self.book(book["id"].s())
    }

    /// Put a shipped rulebook on this shelf, as it is in the repository.
    pub fn stock(&self, id: &str) {
        let shipped = engine_folder().join("rulesets").join(format!("{id}.json"));
        std::fs::copy(shipped, self.book_file(id)).expect("a shipped rulebook");
    }

    pub fn book(&self, id: &str) -> Value {
        read_json(&self.book_file(id))
    }

    /// Seat a scene as the campaign `name`.
    pub fn table(&self, scene: impl Serialize, name: &str, seed: i64, dice: Dice) -> Table {
        Table::new(self, json!(scene), name, seed, dice)
    }
}
