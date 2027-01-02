//! Short ways to write a rulebook in a test, and to ask what it comes to.

use enedi_core::library::sha256_hex;
use serde::Serialize;
use serde_json::{json, Value};

use crate::table::*;

/// A rulebook from `books/`, with its named amounts set as this test needs them.
///
/// Such a file holds the book, what each amount is when a test does not say, and
/// `{"$": "name"}` wherever that amount is used.
pub fn book(name: &str, amounts: Value) -> Value {
    fn fill(node: &Value, amounts: &Value) -> Value {
        match node {
            Value::Object(fields) => match fields.get("$") {
                Some(name) => amounts.at(name.s()).clone(),
                None => {
                    let filled = fields.iter();
                    object(filled.map(|(key, value)| (key.clone(), fill(value, amounts))))
                }
            },
            Value::Array(rows) => list(rows.iter().map(|row| fill(row, amounts))),
            other => other.clone(),
        }
    }
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/play/books");
    let file = file.join(format!("{name}.json"));
    let text = std::fs::read_to_string(&file).unwrap_or_else(|err| panic!("{file:?}: {err}"));
    let held: Value = serde_json::from_str(&text).expect("a rulebook in JSON");
    let known = held["defaults"].or(json!({}));
    for amount in amounts.pairs().keys() {
        assert!(known.has(amount), "{name} has no amount called {amount}");
    }
    fill(&held["book"], &merged(known, amounts))
}

/// One procedure. `more` holds its inputs, outputs, cost and the like.
pub fn construct(id: &str, label: &str, steps: Value, more: Value) -> Value {
    let mut procedure = json!({
        "id": id, "label": label, "actor": more.get_or("actor", "self"), "steps": steps,
        "inputs": more.get_or("inputs", json!([])), "outputs": more.get_or("outputs", json!([])),
    });
    for (key, value) in more.pairs() {
        match key.as_str() {
            "actor" | "inputs" | "outputs" => {}
            "cost" | "available" | "reads" if !value.truthy() => {}
            "cost" | "available" | "reads" | "whole" => procedure[key] = value.clone(),
            other => panic!("a procedure has no {other}"),
        }
    }
    procedure
}

/// A whole book of procedures. `parts` holds its resources, tracks and the like.
pub fn document(procedures: Value, parts: Value) -> Value {
    let revision = parts.get_or("revision", "1");
    let mut document = json!({"version": 1, "revision": revision, "procedures": procedures});
    for (part, value) in parts.pairs() {
        if part != "revision" && !value.is_null() {
            document[part] = value.clone();
        }
    }
    document
}

/// What is wrong with a document, or an empty list.
pub fn diagnose(document: &Value) -> Value {
    call("diagnose", json!([document]))
}

/// What keeps a book from being saved.
pub fn publication_errors(document: &Value) -> Value {
    joined(diagnose(document), call("unplayable", json!([document])))
}

/// Whether a rulebook can be played, and the rules that a table would pin.
pub fn compile_profile(book: &Value) -> Value {
    let faults = publication_errors(&book["procedures"]);
    let mut document = Value::Null;
    if !faults.truthy() {
        document = call("lower", json!([book["procedures"]]));
    }
    json!({"ok": !faults.truthy(), "diagnostics": faults, "plan": {"document": document}})
}

/// One rule by itself, with no table. `more` may hold a seed, the faces to throw,
/// the answers to give, who acts and who listens.
pub fn run(document: &Value, procedure: &str, inputs: Value, more: Value) -> Value {
    let session = json!({
        "document": document,
        "seed_state": {"state": more.get_or("seed", 1)},
        "force": more["force"].or(json!({})),
        "queue": more["choices"].or(json!([])),
    });
    let actor = more.get_or("actor", "table");
    let listeners = more["listeners"].or(json!([]));
    call("run", json!([session, procedure, inputs, actor, listeners]))
}

/// What a session holds for one owner: a seat, "shared" or "track".
pub fn kept_by<'a>(result: &'a Value, owner: &str, name: &str) -> &'a Value {
    result["values"].at(&cell(owner, name))
}

/// One rulebook's state with no table, played a procedure at a time.
pub struct Runner {
    pub session: Value,
    listeners: Value,
}

impl Runner {
    /// `more` may hold a seed, the faces to throw and who listens.
    pub fn new(document: &Value, more: Value) -> Runner {
        let session = json!({
            "document": document,
            "seed_state": {"state": more.get_or("seed", 1)},
            "force": more["force"].or(json!({})),
        });
        let listeners = more["listeners"].or(json!([]));
        Runner { session, listeners }
    }

    pub fn start(&mut self, procedure: &str, inputs: Value, actor: &str) -> Value {
        let asked = json!([self.session, procedure, inputs, actor, self.listeners]);
        let result = call("run", asked);
        self.session = result["session"].clone();
        result
    }

    pub fn held(&self, owner: &str, name: &str) -> &Value {
        kept_by(&self.session, owner, name)
    }

    pub fn hold(&mut self, owner: &str, name: &str, value: Value) {
        self.session["values"][cell(owner, name)] = value;
    }
}

/// The dice, pools and blows that a seat holds between two actions. A seat that
/// has not acted yet holds what the rulebook gives it.
pub fn holding(table: &Table, part: &str, actor: &str) -> Value {
    let held = table.session()[part][actor].clone();
    if !held.is_null() {
        return held;
    }
    let document = table.document();
    match part {
        "pool" => document["pools"].or(&document["pool"]).or(Value::Null),
        "blows" => {
            let blows = document["blows"].or(json!([]));
            let dealt = blows.rows().iter().map(|row| {
                let value = |key: &str| row[key].or(0);
                let hits = value("face").n() + value("to_hit").n();
                let blow = json!({
                    "face": value("face"), "ac": value("ac"), "to_hit": value("to_hit"),
                    "defence": value("defence"),
                    "would_hit": hits >= value("ac").n() + value("defence").n(),
                });
                (text(&row["id"]), blow)
            });
            object(dealt).or(Value::Null)
        }
        _ => document[part].or(Value::Null),
    }
}

/// A one-room game of a rulebook that holds only `document`, already open.
pub fn one_room(document: &Value, name: &str, party: Value, dice: Dice) -> Table {
    let shelf = Shelf::new();
    shelf.save(json!({"id": name, "name": name, "family": "blank", "procedures": document}));
    let scene = json!({
        "id": "room", "title": "Room", "ruleset": name, "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party.or(json!([{"id": "pc", "name": "Charles", "hp": 10}])),
    });
    shelf.table(&scene, &format!("camp-{name}"), 7, dice)
}

/// Press an action that is written as a whole request.
pub fn press(table: &Table, request: &Value) -> Value {
    let mut more = request.clone();
    let kind = more.drop_key("type");
    assert_eq!(kind, "kernel_action");
    let (actor, action) = (more.drop_key("actor"), more.drop_key("action"));
    table.act(actor.s(), action.s(), more)
}

pub fn as_faces(rows: &Value) -> Vec<i64> {
    rows.rows().iter().map(Value::n).collect()
}

pub fn sorted(rows: &Value) -> Value {
    let mut rows = rows.rows().to_vec();
    rows.sort_by(|a, b| match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        _ => text(a).cmp(&text(b)),
    });
    Value::Array(rows)
}

/// Whether a text has a part that fits the pattern.
pub fn matches(pattern: &str, text: &str) -> bool {
    regex::Regex::new(pattern)
        .expect("a pattern")
        .is_match(text)
}

/// Says which case of a loop failed.
pub struct Case(Value);

pub fn in_case(names: impl Serialize) -> Case {
    Case(json!(names))
}

impl Drop for Case {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("in the case {}", self.0);
        }
    }
}

/// The number that a sealed pile reads as: the start of a hash over what its cards say.
pub fn digest_of(document: &Value, cards: &Value) -> i64 {
    let rows = cards.rows().iter().map(|name| {
        let card = by_id(&document["cards"], name.s());
        json!({
            "cites": card["cites"].or(json!([])),
            "gap": card["gap"].truthy(),
            "id": name,
            "text": card.get_or("text", "").s().trim(),
        })
    });
    let said = sha256_hex(list(rows).to_string().as_bytes());
    i64::from_str_radix(&said[..12], 16).expect("a hash")
}

/// The scene that most original books are played in: a quay, a tower, two seats
/// and someone to talk to. `scene` lays its own parts over these.
pub fn at_quay(shelf: &Shelf, ruleset: &str, scene: Value, dice: Dice) -> Table {
    at_quay_seeded(shelf, ruleset, scene, dice, 7)
}

pub fn at_quay_seeded(shelf: &Shelf, ruleset: &str, scene: Value, dice: Dice, seed: i64) -> Table {
    let id = format!("{ruleset}-scene");
    let usual = json!({
        "id": id, "title": "Table", "ruleset": ruleset, "starting_location": "quay",
        "locations": [{"id": "quay", "name": "The quay", "exits": ["tower"]},
                      {"id": "tower", "name": "The tower", "exits": ["quay"]}],
        "party": [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}],
        "npcs": [{"id": "keeper", "name": "Someone", "location": "quay"}],
        "facts": [{"id": "gate-word", "text": "The word is ash."}],
    });
    let scene = merged(usual, scene.or(json!({})));
    let key = format!("{}-table", scene["id"].s());
    shelf.table(&scene, &key, seed, dice)
}

/// Save a book as Studio does and give its name back. Saving what was kept once
/// more changes nothing.
pub fn publish(shelf: &Shelf, name: &str, document: &Value, parts: Value) -> String {
    let book = json!({
        "id": name, "name": name, "family": "blank", "sheet": "written", "procedures": document,
        "world": {}, "kit": {},
    });
    let saved = shelf.save(merged(book, parts));
    let again = shelf.save(&saved);
    assert_eq!(again["procedures"], saved["procedures"]);
    name.into()
}

/// The book that a test of Studio wrote by clicks alone, on this test's shelf.
/// Studio names the file it wrote in `ENEDI_STUDIO_BOOK`.
pub fn sent_book(shelf: &Shelf, campaign: &str) -> Value {
    let file = std::env::var_os("ENEDI_STUDIO_BOOK");
    let file = file.unwrap_or_else(|| panic!("Studio sends the {campaign} book"));
    shelf.save(read_json(std::path::Path::new(&file)))
}

/// What two sets both hold.
pub fn common(one: &Value, other: &Value) -> Value {
    set(one.rows().iter().filter(|row| other.has(row)))
}

/// A list laid end to end so many times.
pub fn repeated(rows: &Value, times: usize) -> Value {
    list((0..times).flat_map(|_| rows.rows()))
}

/// The places in a book that keep it from being saved.
pub fn faulty_paths(shelf: &Shelf, document: &Value) -> Value {
    let save = || {
        publish(shelf, "book", document, json!({}));
        refuse("", json!([]))
    };
    let said = refusal::<()>(save).said;
    list(said.rows().iter().map(|row| &row["path"]))
}

/// What a seat reads when its dice cannot pay for a reaction.
pub fn unaffordable_pool(attribute: &str, need: i64, have: i64) -> String {
    let short = need - have;
    format!(
        "Your dice this round don't cover the {attribute} x{short} that needs. \
         Roll the next round to try again."
    )
}
