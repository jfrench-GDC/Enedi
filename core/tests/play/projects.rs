//! An original book, published and installed, then played by two seats.
//!
//! `proof` reopens the campaign from disk, repeats every accepted command, and
//! plays the log again. It is the reload, retry and replay half of each case.

use std::cell::RefCell;

use serde::Serialize;
use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

pub const SEATS: [&str; 2] = ["ada", "bo"];

/// A player action named by its id. `more` holds its cost, needs and target.
pub fn action(name: &str, steps: impl Serialize, mut more: Value) -> Value {
    let target = more.drop_key("target");
    let label = capital(&name.replace('-', " "));
    let mut row = construct(name, &label, json!(steps), more);
    row["player_action"] = json!(true);
    if target.truthy() {
        row["target"] = target;
    }
    row
}

pub fn lit(value: impl Serialize) -> Value {
    json!({"lit": value})
}

pub fn ref_to(name: &str) -> Value {
    json!({"ref": name})
}

/// What a roll came to: its sum, or another reading of it.
pub fn total(roll: &str, reading: &str) -> Value {
    json!({"read": roll, "reading": reading})
}

fn node(value: Value) -> Value {
    if value.is_object() {
        value
    } else {
        lit(value)
    }
}

pub fn calc(op: &str, of: Value, more: Value) -> Value {
    let of = list(of.rows().iter().map(|row| node(row.clone())));
    merged(json!({"calc": op, "of": of}), more)
}

pub fn adjust(resource: &str, amount: impl Serialize, more: Value) -> Value {
    let amount = node(json!(amount));
    merged(
        json!({"op": "adjust", "resource": resource, "amount": amount}),
        more,
    )
}

pub fn roll(name: &str, sides: i64, count: i64, more: Value) -> Value {
    let row = json!({"op": "roll", "as": name, "count": lit(count), "sides": sides});
    merged(row, more)
}

pub fn branch(when: impl Serialize, then: impl Serialize, otherwise: impl Serialize) -> Value {
    let otherwise = json!(otherwise);
    let mut row = json!({"op": "branch", "when": when, "then": then});
    if otherwise.truthy() {
        row["else"] = otherwise;
    }
    row
}

pub fn resource(name: &str, initial: i64, maximum: i64, owner: &str, mut more: Value) -> Value {
    let row = json!({
        "id": name, "label": capital(name), "min": more.drop_key("min").or(0), "max": maximum,
        "initial": initial, "owner": owner,
    });
    merged(row, more)
}

/// A whole book. `parts` holds what `document` takes, and a `profile` for the book itself.
pub fn book(name: &str, procedures: impl Serialize, mut parts: Value) -> Value {
    let profile = parts.drop_key("profile").or(json!({}));
    let book = json!({
        "id": name, "name": capital(name), "family": "blank",
        "procedures": document(json!(procedures), parts),
    });
    merged(book, profile)
}

/// One installed campaign. Commands are remembered so that `proof` can repeat them.
pub struct Project {
    pub engine: Table,
    sent: RefCell<Vec<(String, String, Value)>>,
}

/// Publish a book, install it, and open a two-seat table. `party` and `scene`
/// may be null. A seed is also the seed of the campaign.
pub fn published(book: &Value, dice: Dice, party: &Value, scene: &Value) -> Project {
    let shelf = Shelf::new();
    let saved = shelf.save(book);
    let compiled = compile_profile(&saved);
    assert!(compiled.on("ok"), "{}", compiled["diagnostics"]);
    let id = book["id"].s();
    let seats = SEATS.map(|seat| json!({"id": seat, "name": capital(seat), "hp": 10}));
    let place = json!({
        "id": format!("{id}-scene"), "title": "Table", "ruleset": id,
        "starting_location": "room", "locations": [{"id": "room", "name": "Room"}],
        "party": party.or(json!(seats)),
    });
    let place = merged(place, scene.or(json!({})));
    let seed = match dice {
        Dice::Seed(seed) => i64::from(seed),
        _ => 1,
    };
    Project {
        engine: shelf.table(&place, &format!("{id}-table"), seed, dice),
        sent: RefCell::default(),
    }
}

/// The reasons that a book cannot be published, or an empty list.
pub fn refused_publication(book: &Value) -> Value {
    let saved = std::cell::Cell::new(Value::Null);
    let save = || {
        saved.set(Shelf::new().save(book));
        refuse("", Value::Null)
    };
    let refusal: Refusal = refusal::<()>(save);
    let saved = saved.take();
    if saved.is_null() {
        let rows = refusal.said.or(json!([])).rows().to_vec();
        let mut why = list(rows.iter().map(|row| &row["message"]));
        why.push(refusal.why);
        return why;
    }
    let faults = compile_profile(&saved)["diagnostics"].clone();
    list(faults.rows().iter().map(|row| &row["message"]))
}

impl Project {
    pub fn view(&self, seat: &str) -> Value {
        self.engine.panel(seat)
    }

    fn open(&self, seat: &str) -> Vec<Value> {
        let actions = self.view(seat)["actions"].clone();
        let open = actions.rows().iter().filter(|row| row.off("blocked"));
        open.cloned().collect()
    }

    /// The actions a seat may take, besides ending the turn.
    pub fn offers(&self, seat: &str) -> Value {
        let open = self.open(seat);
        set(open
            .iter()
            .map(|row| &row["id"])
            .filter(|id| **id != "end-turn"))
    }

    pub fn blocked(&self, name: &str, seat: &str) -> Value {
        by_id(&self.view(seat)["actions"], name)["blocked"].clone()
    }

    pub fn balance(&self, name: &str, seat: &str) -> Value {
        self.engine.value(seat, name)
    }

    pub fn zone(&self, name: &str, seat: &str) -> Value {
        let zones = self.state()["zones"].or(json!({}));
        let own = zones.get(format!("{seat}/{name}"));
        own.or(zones.get(name)).cloned().unwrap_or(json!([]))
    }

    pub fn state(&self) -> Value {
        self.engine.session()
    }

    /// Every face drawn so far, in order.
    pub fn rolls(&self) -> Value {
        self.engine.thrown()
    }

    /// Every throw at this table, across reloads.
    pub fn drawn(&self) -> Value {
        self.engine.throws()
    }

    fn played(&self) -> Value {
        let mut state = self.state();
        for aside in ["command_log", "force", "seed_state"] {
            state.drop_key(aside);
        }
        state
    }

    pub fn play(&self, name: &str, seat: &str, more: Value) -> Value {
        let command = format!("c{}-{name}", self.sent.borrow().len());
        let spec = merged(json!({"command_id": command}), more);
        let result = self.engine.act(seat, name, &spec);
        self.sent
            .borrow_mut()
            .push((seat.into(), name.into(), spec));
        result
    }

    /// Send an accepted command once more.
    pub fn repeat(&self, at: usize) -> Value {
        let (seat, name, spec) = &self.sent.borrow()[at];
        self.engine.act(seat, name, spec)
    }

    /// The answers that a seat is offered for the open decision, by label.
    pub fn answers(&self, seat: &str) -> Value {
        let waits = self.state()["pause"].truthy();
        let open = self.open(seat);
        let open = open.iter().filter(|_| waits);
        object(open.map(|row| (text(&row["label"]), &row["id"])))
    }

    pub fn answer(&self, label: &str, seat: &str) -> Value {
        let answers = self.answers(seat);
        self.play(answers.at(label).s(), seat, json!({}))
    }

    /// Answer a question that takes several things at once.
    pub fn pick(&self, things: &[&str], seat: &str) -> Value {
        let view = self.view(seat);
        let mut open = view["actions"].rows().iter();
        let ask = open.find(|row| row["pick"].is_object());
        let ask = ask.expect("a question about several things")["id"].clone();
        let picked = list(things.iter().map(|id| json!({ "id": id })));
        self.play(ask.s(), seat, json!({ "picked": picked }))
    }

    /// A refusal draws nothing and changes nothing. Gives the reason back.
    pub fn refuse(&self, name: &str, seat: &str, more: Value) -> String {
        let (saved, rolls) = (self.played(), self.drawn().len());
        let command = format!("no{}-{name}", self.sent.borrow().len());
        let spec = merged(json!({"command_id": command}), more);
        let why = denied(|| self.engine.act(seat, name, spec));
        assert_eq!(self.played(), saved, "a refusal changed the table");
        assert_eq!(self.drawn().len(), rolls, "a refusal drew a die");
        why
    }

    pub fn reload(&self) {
        self.engine.reload();
    }

    fn seats(&self) -> Vec<&str> {
        let party = &self.engine.scene["party"];
        let sits = |seat: &&str| maybe_by_id(party, seat).is_some();
        SEATS.into_iter().filter(sits).collect()
    }

    /// Reopen, repeat every command, and play it all again. Nothing may move.
    pub fn proof(&self) {
        let views = || list(self.seats().iter().map(|seat| self.view(seat)));
        let before = views();
        let (played, drawn) = (self.played(), self.drawn().len());
        self.reload();
        assert_eq!(views(), before, "a reload changed a view");
        for at in 0..self.sent.borrow().len() {
            let again = self.repeat(at);
            assert_eq!(again["duplicate"], true, "{again}");
        }
        assert_eq!(
            self.played(),
            played,
            "a repeated command changed the table"
        );
        assert_eq!(self.drawn().len(), drawn, "a repeated command drew a die");
        self.engine.replays();
    }
}
