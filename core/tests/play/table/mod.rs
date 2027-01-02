//! The table that these tests play at.
//!
//! A test saves a rulebook on its own shelf, seats a scene and presses the
//! buttons that a player would press. Nothing in here decides a rule.

mod desk;
mod folder;
mod random;
mod read;
mod refusal;
mod rules;
mod shelf;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

use serde::Serialize;
use serde_json::{json, Value};

pub use folder::Folder;
pub use random::Faces;
pub use read::*;
pub use refusal::{denied, refusal, refuse, Refusal};
pub use shelf::{cast, engine_folder, read_json, repository, shipped_book, Shelf};

/// After the dice that a test sets out, a table throws tens, held to the size of the die.
const AFTER: usize = 200;

/// Ask the rules something that needs no table. A "no" is a refusal.
pub fn call(name: &str, args: impl Serialize) -> Value {
    rules::call(name, &json!(args)).unwrap_or_else(|why| refuse(why, Value::Null))
}

/// Which dice a table throws.
#[derive(Clone, Debug)]
pub enum Dice {
    /// The dice that the table itself throws.
    Own,
    /// These faces in order, then tens.
    Faces(Vec<i64>),
    /// The faces that a seed gives. A book with dice of several sizes throws the table's own.
    Seed(u32),
}

impl<const N: usize> From<[i64; N]> for Dice {
    fn from(faces: [i64; N]) -> Dice {
        Dice::Faces(faces.to_vec())
    }
}

struct Held {
    desk: Option<desk::Desk>,
    opening: Value,
    /// Every request that may change the campaign, so that it can be played again.
    steps: Vec<Value>,
    seated: Vec<String>,
    commands: Vec<String>,
    count: usize,
    dice: Dice,
    thrown: Vec<Value>,
    /// What an action that waits for an answer has thrown so far.
    waiting: Vec<Value>,
    /// Whether a test sets the host's clock. Then who looks at the table, and when
    /// it closed, belong to what is played again.
    timed: bool,
}

/// One campaign of a saved book, played by its seats. A clone is the same table.
#[derive(Clone)]
pub struct Table {
    pub shelf: Shelf,
    pub scene: Value,
    pub key: String,
    pub seed: i64,
    pub file: PathBuf,
    book: Option<(PathBuf, String)>,
    held: Rc<RefCell<Held>>,
}

static OPENED: AtomicU32 = AtomicU32::new(0);

impl Table {
    fn new(shelf: &Shelf, scene: Value, key: &str, seed: i64, dice: Dice) -> Table {
        let name = format!("table-{}", OPENED.fetch_add(1, Ordering::Relaxed));
        let scenario = shelf.path().join("scenarios").join(format!("{name}.yaml"));
        std::fs::write(&scenario, scene.to_string()).expect("the scenario");
        let file = shelf.path().join(format!("{name}.sqlite"));
        let book = scene["ruleset"].as_str().map(|id| shelf.book_file(id));
        let book = book.and_then(|path| Some((path.clone(), std::fs::read_to_string(path).ok()?)));
        let table = Table {
            shelf: shelf.clone(),
            key: key.into(),
            seed,
            book,
            held: Rc::new(RefCell::new(Held {
                desk: None,
                opening: json!({"scenario": scenario, "campaign": key, "db": file, "seed": seed}),
                steps: vec![],
                seated: vec![],
                commands: vec![],
                count: 0,
                dice: Dice::Own,
                thrown: vec![],
                waiting: vec![],
                timed: false,
            })),
            scene,
            file,
        };
        table.reload();
        table.roll_with(dice);
        table
    }

    /// The file that describes what is played here.
    pub fn scenario(&self) -> String {
        text(&self.held.borrow().opening["scenario"])
    }

    /// Close the table and open it again from its file.
    pub fn reload(&self) {
        if self.held.borrow().timed {
            self.step(json!({"op": "reopen"}));
        } else {
            self.reopen();
        }
    }

    /// Set the host's clock, in milliseconds. It stands still until it is set again.
    pub fn clock(&self, now: i64) {
        self.held.borrow_mut().timed = true;
        self.step(json!({"op": "clock", "now": now}));
    }

    fn reopen(&self) {
        let mut held = self.held.borrow_mut();
        let before = held.desk.take();
        let opened = desk::open(&held.opening, before);
        held.desk = Some(opened.unwrap_or_else(|why| refuse(why, Value::Null)));
    }

    /// The table after a restart.
    pub fn reopened(&self) -> Table {
        self.reload();
        self.clone()
    }

    /// The table after a restart, with other dice.
    pub fn reopened_with(&self, dice: Dice) -> Table {
        self.reload();
        self.roll_with(dice);
        self.clone()
    }

    /// The table after a restart, with the dice of the last `roll_with` laid out anew.
    pub fn reopened_with_same_dice(&self) -> Table {
        self.reload();
        let dice = self.held.borrow().dice.clone();
        self.lay_out(&dice);
        self.clone()
    }

    fn send(&self, step: &Value) -> Value {
        if step["op"] == "reopen" {
            self.reopen();
            return Value::Null;
        }
        let mut held = self.held.borrow_mut();
        let desk = held.desk.as_mut().expect("an open table");
        let said = match step["op"].s() {
            "ask" => desk.ask(step),
            "keep" => desk.keep(&step["campaign"]),
            "dice" => {
                desk.host.set_out_dice(&step["faces"]);
                Ok(Value::Null)
            }
            "clock" => {
                desk.now = step["now"].as_i64();
                desk.host.set_clock(desk.now);
                Ok(Value::Null)
            }
            other => panic!("no step named {other}"),
        };
        drop(held);
        said.unwrap_or_else(|why| refuse(why, Value::Null))
    }

    fn step(&self, step: Value) -> Value {
        self.held.borrow_mut().steps.push(step.clone());
        self.send(&step)
    }

    /// Leave out the steps of a command that never happened, for `replay`.
    pub fn forget_command(&self, command: &str) {
        let mut held = self.held.borrow_mut();
        held.steps
            .retain(|step| step["body"]["command_id"] != command);
    }

    // --- what the table holds

    /// The campaign as the rules hold it.
    pub fn campaign(&self) -> Value {
        let held = self.held.borrow();
        held.desk.as_ref().expect("an open table").campaign()
    }

    /// Lay out the campaign by hand, as a test's starting point.
    pub fn edit(&self, change: impl FnOnce(&mut Value)) {
        let mut campaign = self.campaign();
        change(&mut campaign);
        self.step(json!({"op": "keep", "campaign": campaign}));
    }

    /// The campaign without what only a test, or the log of refused commands, put there.
    pub fn game(&self) -> Value {
        let mut campaign = self.campaign();
        if campaign["session"].is_object() {
            campaign["session"].drop_key("force");
            campaign["session"].drop_key("command_log");
        }
        if campaign.get("session").is_some_and(|held| !held.truthy()) {
            campaign.drop_key("session");
        }
        campaign
    }

    pub fn session(&self) -> Value {
        self.campaign()["session"].or(json!({}))
    }

    /// The answer that the table waits for, with the session it waits in, or null.
    pub fn pending(&self) -> Value {
        let session = self.session();
        match session["pause"].truthy() {
            true => merged(json!({"session": session}), &session["pause"]),
            false => Value::Null,
        }
    }

    /// What the session holds for one owner: a seat, "shared" or "track".
    pub fn held(&self, owner: &str, name: &str) -> Value {
        let session = self.session();
        session["values"].at(&cell(owner, name)).clone()
    }

    /// The rules that this campaign plays by.
    pub fn document(&self) -> Value {
        self.campaign()["document"].clone()
    }

    fn people(&self) -> Vec<Value> {
        cast_of(&mut self.campaign()["scenario"])
            .map(|row| row.clone())
            .collect()
    }

    /// The card of one person at the table.
    pub fn sheet(&self, id: &str) -> Value {
        let found = self.people().into_iter().find(|row| row["id"] == id);
        found.unwrap_or_else(|| panic!("nobody is called {id}"))
    }

    /// Write fields on someone's card.
    pub fn edit_sheet(&self, id: &str, fields: impl Serialize) {
        self.edit_card(id, |card| card.update(fields));
    }

    /// Change someone's card by hand.
    pub fn edit_card(&self, id: &str, change: impl FnOnce(&mut Value)) {
        self.edit(|campaign| {
            let mut cast = cast_of(&mut campaign["scenario"]);
            let card = cast.find(|row| row["id"] == id);
            change(card.expect("somebody by that name"));
        });
    }

    // --- dice

    /// Throw these from now on, and count what is thrown from here.
    pub fn roll_with(&self, dice: impl Into<Dice>) {
        let dice = dice.into();
        {
            let mut held = self.held.borrow_mut();
            held.thrown.clear();
            held.waiting.clear();
            held.dice = dice.clone();
        }
        self.lay_out(&dice);
    }

    fn lay_out(&self, dice: &Dice) {
        let faces = match dice {
            Dice::Own => None,
            Dice::Faces(faces) => Some(faces.clone()),
            Dice::Seed(seed) => one_size(&self.document()).map(|sides| {
                let mut drawn = Faces::from_seed(*seed);
                (0..400).map(|_| drawn.throw(sides)).collect()
            }),
        };
        if let Some(faces) = faces {
            self.set_out(faces);
        }
    }

    /// Lay out the next dice without starting the count again.
    pub fn set_out(&self, faces: impl Into<Vec<i64>>) {
        let mut faces: Vec<i64> = faces.into();
        faces.extend([10; AFTER]);
        self.step(json!({"op": "dice", "faces": faces}));
    }

    /// The dice that a test set out and nobody has thrown yet.
    pub fn dice_left(&self) -> Value {
        let forced = self.session()["force"]["*"].or(json!([]));
        list(&forced.rows()[..forced.len().saturating_sub(AFTER)])
    }

    /// Every throw since the dice were chosen, as its faces.
    pub fn throws(&self) -> Value {
        list(&self.held.borrow().thrown)
    }

    /// Every face thrown since the dice were chosen.
    pub fn thrown(&self) -> Value {
        let throws = self.throws();
        list(throws.rows().iter().flat_map(|faces| faces.rows()))
    }

    /// The faces of each roll that the last action threw.
    pub fn tape(&self) -> Value {
        let tape = self.session()["tape"].or(json!([]));
        list(tape.rows().iter().map(|row| &row["faces"]))
    }

    fn note_dice(&self, session: &Value) {
        let tape = session["tape"].or(json!([])).rows().to_vec();
        let mut held = self.held.borrow_mut();
        let told = if tape.starts_with(&held.waiting) {
            held.waiting.len()
        } else {
            0
        };
        let new = tape[told..].iter().map(|row| row["faces"].clone());
        let new: Vec<Value> = new
            .filter(|faces| faces.is_array() && faces.truthy())
            .collect();
        held.thrown.extend(new);
        held.waiting = if session["pause"].truthy() {
            tape
        } else {
            vec![]
        };
    }

    // --- what a seat sees and does

    /// A request from one seat's browser, or from the GM's. The whole reply.
    pub fn reply(&self, who: &str, path: &str, body: Option<Value>) -> Value {
        let sits = who == "gm" || self.held.borrow().seated.iter().any(|seat| seat == who);
        if !sits {
            self.held.borrow_mut().seated.push(who.into());
            self.step(
                json!({"op": "ask", "who": who, "path": "/api/seats/claim", "body": {"seat": who}}),
            );
        }
        let step = json!({"op": "ask", "who": who, "path": path, "body": body});
        if body.is_none() && !self.held.borrow().timed {
            self.send(&step)
        } else {
            self.step(step)
        }
    }

    fn accepted(reply: Value) -> Value {
        if reply["status"] != 200 {
            let why = match &reply["body"]["error"] {
                Value::String(why) => why.clone(),
                _ => reply["body"].to_string(),
            };
            refuse(why, reply);
        }
        reply["body"].clone()
    }

    /// Read a page of one seat's browser, or of the GM's.
    pub fn ask(&self, who: &str, path: &str) -> Value {
        Table::accepted(self.reply(who, path, None))
    }

    /// Send something from one seat's browser, or from the GM's.
    pub fn post(&self, who: &str, path: &str, body: impl Serialize) -> Value {
        Table::accepted(self.reply(who, path, Some(json!(body))))
    }

    pub fn panel(&self, actor: &str) -> Value {
        self.ask(actor, "/api/state")["authored"].clone()
    }

    pub fn journal(&self, actor: &str) -> Value {
        self.ask(actor, "/api/state")["journal"].clone()
    }

    /// Whether one seat has learned a fact, as its own screen lists it.
    pub fn knows(&self, actor: &str, fact: &str) -> bool {
        let state = self.ask(actor, "/api/state");
        maybe_by_id(&state["facts"], fact).is_some()
    }

    /// One action as the seat's screen shows it, or null.
    pub fn offer(&self, actor: &str, action: &str) -> Value {
        let panel = self.panel(actor);
        maybe_by_id(&panel["actions"], action)
            .cloned()
            .unwrap_or_default()
    }

    /// Why each action is held back, or an empty text.
    pub fn offers(&self, actor: &str) -> Value {
        let panel = self.panel(actor);
        let rows = panel["actions"].rows().iter();
        object(rows.map(|row| (text(&row["id"]), row["blocked"].clone())))
    }

    /// Whether an action that the seat's screen shows is held back.
    pub fn blocked(&self, actor: &str, action: &str) -> bool {
        by_id(&self.panel(actor)["actions"], action).on("blocked")
    }

    /// What a seat has of a resource, as its screen shows it.
    pub fn value(&self, actor: &str, resource: &str) -> Value {
        by_id(&self.panel(actor)["resources"], resource)["current"].clone()
    }

    pub fn track(&self, actor: &str, track: &str) -> Value {
        by_id(&self.panel(actor)["tracks"], track)["current"].clone()
    }

    /// Press one action as a seat. `more` holds a target, a command id and the like.
    pub fn act(&self, actor: &str, action: &str, more: impl Serialize) -> Value {
        let mut body = json!({"type": "kernel_action", "action": action});
        body.update(more);
        let command = body["command_id"].as_str().unwrap_or("").to_string();
        self.post(actor, "/api/act", body);
        let again = !command.is_empty() && self.held.borrow().commands.contains(&command);
        let session = self.session();
        if !again {
            self.note_dice(&session);
            self.held.borrow_mut().commands.push(command);
        }
        let mut told = told(&session, action);
        if again {
            told["duplicate"] = json!(true);
        }
        told
    }

    /// Press an action, then answer each question it asks by the label on the button.
    pub fn play(&self, actor: &str, action: &str, answers: &[&str]) -> Value {
        self.play_with(actor, action, answers, json!({}))
    }

    /// The same, at a target.
    pub fn play_at(&self, actor: &str, action: &str, target: &str, answers: &[&str]) -> Value {
        self.play_with(actor, action, answers, json!({"target": target}))
    }

    fn next_command(&self) -> String {
        let mut held = self.held.borrow_mut();
        held.count += 1;
        format!("c{}", held.count)
    }

    /// The same, with a target or a command id of the test's own.
    pub fn play_with(&self, actor: &str, action: &str, answers: &[&str], more: Value) -> Value {
        let spec = merged(json!({"command_id": self.next_command()}), more);
        let mut result = self.act(actor, action, spec);
        for answer in answers {
            let panel = self.panel(actor);
            let mut offered = panel["actions"].rows().iter();
            let row = offered.find(|row| row["label"] == *answer || row["write"].truthy());
            let row = row.unwrap_or_else(|| {
                let labels = list(panel["actions"].rows().iter().map(|row| &row["label"]));
                panic!("{answer} is not among {labels}")
            });
            let mut spec = json!({"command_id": self.next_command()});
            if row["write"].truthy() {
                spec["text"] = json!(answer);
            }
            result = self.act(actor, row["id"].s(), spec);
        }
        result
    }

    pub fn end_turn(&self) -> Value {
        self.play("ada", "end-turn", &[])
    }

    /// Do something that has to be refused and has to leave the game as it was.
    pub fn refuses<T>(&self, act: impl FnOnce() -> T) -> String {
        let before = self.game();
        let why = denied(act);
        assert_eq!(self.game(), before, "a refusal changed the game: {why}");
        why
    }

    // --- playing it again

    /// The campaign that the same requests make at a fresh table.
    pub fn replay(&self) -> Value {
        if let Some((path, text)) = &self.book {
            // A later table of the test may have changed the book on the shelf.
            std::fs::write(path, text).expect("the book");
        }
        let again = Table::new(
            &self.shelf,
            self.scene.clone(),
            &self.key,
            self.seed,
            Dice::Own,
        );
        let steps = self.held.borrow().steps.clone();
        for step in steps {
            again.step(step);
        }
        again.campaign()
    }

    /// The same requests at a fresh table make the same campaign.
    pub fn replays(&self) {
        assert_eq!(
            self.replay(),
            self.campaign(),
            "played again, it ended differently"
        );
    }
}

fn cast_of(scenario: &mut Value) -> impl Iterator<Item = &mut Value> {
    let mut cast: Vec<&mut Value> = vec![];
    for (part, rows) in scenario.as_object_mut().into_iter().flatten() {
        let Some(rows) = rows.as_array_mut() else {
            continue;
        };
        match part.as_str() {
            "party" | "npcs" => cast.extend(rows),
            "encounters" => cast.extend(
                rows.iter_mut()
                    .filter_map(|fight| fight.get_mut("enemies")?.as_array_mut())
                    .flatten(),
            ),
            _ => {}
        }
    }
    cast.into_iter()
}

/// The size of the dice in a book that has only one.
fn one_size(document: &Value) -> Option<u32> {
    fn look(node: &Value, sizes: &mut Vec<u32>) {
        let own = match node["op"].as_str() {
            Some("roll") => node["sides"].as_u64(),
            Some("strike") => node.get("sides").map_or(Some(20), Value::as_u64),
            _ => None,
        };
        sizes.extend(own.map(|sides| sides as u32));
        match node {
            Value::Array(rows) => rows.iter().for_each(|row| look(row, sizes)),
            Value::Object(rows) => rows.values().for_each(|row| look(row, sizes)),
            _ => {}
        }
    }
    let mut sizes = vec![];
    look(document, &mut sizes);
    sizes.sort();
    sizes.dedup();
    match sizes[..] {
        [sides] => Some(sides),
        _ => None,
    }
}

/// What the last press came to.
fn told(session: &Value, action: &str) -> Value {
    let outputs = match session["projection"]
        .as_array()
        .and_then(|rows| rows.last())
    {
        Some(last) if !session["pause"].truthy() => last["outputs"].or(json!({})),
        _ => json!({}),
    };
    let won = outputs["success"].as_bool();
    let ended = match won {
        _ if session["pause"].truthy() => "waiting",
        _ if action == "end-turn" => "turn",
        None => "resolved",
        Some(true) => "success",
        Some(false) => "failure",
    };
    let tape = session["tape"].or(json!([]));
    let tape = tape.rows().iter().filter(|row| row["faces"].truthy());
    let tape: Vec<&Value> = tape.collect();
    let mut thrown = tape.iter().flat_map(|row| {
        let first = tape[0]["name"].as_str().unwrap_or("");
        let name = row["name"].as_str().unwrap_or("");
        let mine = name == first || name.strip_suffix(".explode") == Some(first);
        row["faces"].rows().iter().filter(move |_| mine)
    });
    let sum = thrown.try_fold(0, |sum, face| Some(sum + face.as_i64()?));
    let mut told = json!({"outcome": {"id": ended}, "outputs": outputs, "hit": won});
    told["roll"] = if tape.is_empty() {
        Value::Null
    } else {
        json!(sum)
    };
    if let Some(margin) = told["outputs"].get("margin").cloned() {
        told["margin"] = margin;
    }
    let events = session["events"].or(json!([]));
    let says = events.rows().iter().filter(|row| row["id"] == "say");
    let says = list(says.map(|row| &row["payload"]["text"]));
    if says.truthy() && ended != "waiting" {
        told["says"] = says;
    }
    told
}

/// How a session writes down whose value it holds.
pub fn cell(owner: &str, name: &str) -> String {
    format!("[\"{owner}\", \"{name}\"]")
}
