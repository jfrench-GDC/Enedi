//! Ember Hollow rebuilt as data, on the real table program.

use serde_json::{json, Value};

use crate::program::{Desk, Place, Program, GUEST};
use crate::rebuilt_live::held;
use crate::table::*;

fn adventure() -> String {
    std::fs::read_to_string(engine_folder().join("scenarios/ember_hollow.yaml"))
        .expect("the scenario")
}

/// The scenario with a text changed. The text has to be there.
pub fn with(scenario: &str, from: &str, to: &str) -> String {
    assert!(scenario.contains(from), "the scenario has no {from:?}");
    scenario.replace(from, to)
}

/// One character, played by pressing what the desk offers.
pub struct Player {
    pub desk: Desk,
    pub state: Value,
    seat: String,
    count: usize,
}

impl Player {
    pub fn new(program: &Program, seat: &str) -> Player {
        let desk = program.desk(GUEST);
        desk.post("/api/seats/claim", json!({"seat": seat}));
        let state = desk
            .post("/api/character/choose", json!({"mode": "written"}))
            .1;
        Player {
            desk,
            state,
            seat: seat.into(),
            count: 0,
        }
    }

    /// Send a request. A refusal comes back in the words the player reads.
    pub fn send(&mut self, body: Value) -> String {
        self.count += 1;
        let command = format!("{}-{}", self.seat, self.count);
        let (status, reply) = self
            .desk
            .post("/api/act", merged(body, json!({"command_id": command})));
        if status != 200 {
            return text(&reply["error"]);
        }
        self.state = reply;
        String::new()
    }

    pub fn press(&mut self, action: &str) -> String {
        self.send(json!({"type": "kernel_action", "action": action}))
    }

    pub fn press_at(&mut self, action: &str, target: &str) -> String {
        self.send(json!({"type": "kernel_action", "action": action, "target": target}))
    }

    pub fn go(&mut self, place: &str) -> String {
        self.send(json!({"type": "move", "location": place}))
    }

    pub fn look(&mut self) -> &Value {
        self.state = self.desk.get("/api/state").1;
        &self.state
    }

    pub fn offer(&self, action: &str) -> Value {
        maybe_by_id(&self.state["authored"]["actions"], action)
            .cloned()
            .unwrap_or_default()
    }

    /// How far each aim of the adventure is.
    pub fn aims(&self) -> Value {
        let rows = self.state["objectives"].rows().iter();
        object(rows.map(|row| (text(&row["name"]), row["status"].clone())))
    }

    pub fn carried(&self) -> Value {
        let journey = &self.state["authored"]["journey"];
        list(
            journey
                .get_or("items", json!([]))
                .rows()
                .iter()
                .map(|row| &row["item"]),
        )
    }
}

#[test]
fn the_cold_ends_without_a_fight() {
    let place = Place::new("ember-lite", &adventure());
    let program = place.open(&[]);
    let mut vessa = Player::new(&program, "pc");
    assert_eq!(vessa.state["pc"]["name"], "Vessa");
    let numbers = held(&vessa.state);
    assert_eq!(
        [&numbers["wis"], &numbers["to-hit"], &numbers["hp"]],
        [3, 2, 12]
    );
    assert!(vessa.offer("talk-ask-for-a-stone").on("blocked"));
    assert_eq!(vessa.press("talk-ask-maren"), "");
    assert_ne!(vessa.press("talk-ask-maren"), "", "she says it once");
    assert_eq!(vessa.go("the-cottage"), "");
    assert_eq!(vessa.press("talk-ask-wren"), "");
    assert_eq!(vessa.aims()["Learn why the fires died"], "complete");
    assert_eq!(vessa.go("the-square"), "");
    assert_eq!(vessa.press("talk-ask-for-a-stone"), "");
    assert!(vessa.carried().has("warm-stone"));
    assert_eq!(vessa.go("the-bridge"), "");
    assert_eq!(vessa.go("the-hollow"), "Halven bars the way across.");
    assert!(
        vessa.offer("use-warm-stone").on("blocked"),
        "it is for the Hollow"
    );
    assert!(vessa.offer("attack-strike").on("targets"));
    assert_eq!(vessa.press("talk-offer-the-ring"), "");
    assert!(!vessa.carried().has("ring"));
    assert!(maybe_by_id(&vessa.state["pc"]["inventory"], "ring").is_none());
    assert!(
        vessa.offer("attack-strike").on("blocked"),
        "he has stood down"
    );
    assert_eq!(vessa.aims()["Reach the Hollow"], "complete");

    // The table closes at the bridge. The way is still open when it opens again.
    drop(program);
    let program = place.open(&[]);
    vessa.desk.moved_to(&program.address);
    assert_eq!(vessa.go("the-hollow"), "");
    assert_eq!(vessa.press("use-warm-stone"), "");
    let aims = vessa.aims();
    assert!(
        aims.truthy() && aims.pairs().values().all(|status| status == "complete"),
        "{aims}"
    );
    assert_eq!(vessa.state["status"], "won");
    assert_eq!(vessa.press("test"), "This game is over.");
}

#[test]
fn the_hearth_charm_heals_once() {
    let hurt = with(
        &adventure(),
        "    hp: 12\n    max_hp",
        "    hp: 4\n    max_hp",
    );
    let place = Place::new("ember-lite", &hurt);
    let program = place.open(&[]);
    let mut vessa = Player::new(&program, "pc");
    assert_eq!(vessa.press("use-hearth-charm"), "");
    assert_eq!(held(&vessa.state)["hp"], 7);
    assert!(!vessa.carried().has("hearth-charm"));
    assert_ne!(vessa.press("use-hearth-charm"), "");
}

fn fight(vessa: &mut Player, foe: &str) {
    for _ in 0..60 {
        if !vessa.press_at("attack-strike", foe).is_empty() {
            return;
        }
    }
}

#[test]
fn a_fight_opens_the_bridge_and_ends_the_cold() {
    let sharp = with(
        &adventure(),
        "to_hit: 2\n    damage: 1d6+2",
        "to_hit: 9\n    damage: 1d6+9",
    );
    let place = Place::new("ember-lite", &with(&sharp, "hp: 12", "hp: 200"));
    let program = place.open(&[]);
    let mut vessa = Player::new(&program, "pc");
    vessa.go("the-bridge");
    fight(&mut vessa, "enemy-Guard Halven");
    assert_eq!(vessa.aims()["Reach the Hollow"], "complete");
    assert_eq!(vessa.go("the-hollow"), "");
    fight(&mut vessa, "enemy-Ashward");
    assert_eq!(vessa.state["status"], "won");
    assert_eq!(vessa.aims()["End the cold"], "complete");
}

#[test]
fn the_game_is_lost_when_nobody_is_left_standing() {
    let blunt = with(
        &adventure(),
        "to_hit: 2\n    damage: 1d6+2",
        "to_hit: 9\n    damage: 1",
    );
    let frail = with(
        &with(&blunt, "hp: 12", "hp: 2"),
        "to_hit: 1\n",
        "to_hit: 30\n",
    );
    let place = Place::new("ember-lite", &frail);
    let program = place.open(&[]);
    let mut vessa = Player::new(&program, "pc");
    vessa.go("the-bridge");
    fight(&mut vessa, "enemy-Guard Halven");
    assert_eq!(held(&vessa.state)["hp"], 0);
    assert_eq!(vessa.state["status"], "lost");
}
