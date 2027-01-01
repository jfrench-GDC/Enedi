//! An older built-in game plays on the table host and goes on after a restart.

use serde_json::{json, Value};

use crate::older::older_games;
use crate::program::{Desk, Program, GUEST, HOST};
use crate::table::*;

/// The host on one save, asked as the GM or as the player in the seat.
struct Dock {
    folder: Folder,
    program: Option<Program>,
    gm: Desk,
    player: Desk,
}

impl Dock {
    fn new() -> Dock {
        let (gm, player) = (Desk::new("", HOST), Desk::new("", GUEST));
        let mut dock = Dock {
            folder: Folder::new(),
            program: None,
            gm,
            player,
        };
        dock.start();
        dock
    }

    fn start(&mut self) {
        self.program = None;
        let games = older_games();
        let scenario = games.join("scenarios/nightmare_dicebound.yaml");
        let settings = [
            ("DM_CONTENT", games.to_str().expect("a path")),
            ("ENEDI_CATALOG_SEED", "23"),
        ];
        let save = self.folder.path().join("table.sqlite");
        let program = Program::start(&save, &scenario, &[], &settings);
        for desk in [&self.gm, &self.player] {
            desk.moved_to(&program.address);
            desk.post("/api/seats/claim", json!({"seat": "pc"}));
        }
        self.program = Some(program);
    }

    /// The GM's desk does this, and it is allowed.
    fn does(&self, path: &str, body: Value) -> Value {
        let (status, state) = self.gm.post(path, body);
        assert_eq!(status, 200, "{path}: {state}");
        state
    }

    /// The same, with Continue pressed for each roll that the command stops on.
    fn rolls(&self, path: &str, body: Value) -> Value {
        let mut state = self.does(path, body);
        while state.get_or("roll_continue", Value::Null).truthy() {
            state = self.does("/api/act", json!({"type": "continue_roll"}));
        }
        state
    }

    /// Charles as he is written, with the lantern from the dock in his hand.
    fn with_the_lantern() -> Dock {
        let dock = Dock::new();
        dock.does(
            "/api/character",
            json!({"skip": true, "hp": 15, "sanity": 10}),
        );
        let glanced = dock.does("/api/glance", json!({}));
        assert!(maybe_by_id(&glanced["ground"], "lantern").is_some());
        assert!(carries(
            &dock.does("/api/take", json!({"item": "lantern"})),
            "lantern"
        ));
        dock
    }
}

fn carries(state: &Value, item: &str) -> bool {
    let holds = |part: &str| {
        let rows = state["pc"].get_or(part, json!([])).or(json!([]));
        rows.rows()
            .iter()
            .any(|row| *row == item || row["id"] == item)
    };
    holds("hands") || holds("inventory")
}

fn townsman(state: &Value) -> Option<Value> {
    let foes = state.get_or("enemies", json!([])).or(json!([]));
    foes.rows()
        .iter()
        .find(|row| row["name"] == "Red Townsman")
        .cloned()
}

fn health(foe: &Value) -> i64 {
    let health = foe.get("hp").or(foe.get("hit_points"));
    health.unwrap_or_else(|| panic!("no health in {foe}")).n()
}

#[test]
fn a_built_in_game_glance_take_and_a_refused_strike_leave_the_save() {
    let dock = Dock::with_the_lantern();
    let strike = json!({"target": "nobody", "attribute": "Brawn"});
    assert_eq!(dock.gm.post("/api/strike", strike).0, 400);
    assert!(carries(&dock.gm.state(), "lantern"));
}

#[test]
fn a_built_in_game_gm_act_keeps_a_secret_across_restart() {
    let secret = "the tide covers a locked chest";
    let mut dock = Dock::new();
    let note = json!({"op": "add_fact", "text": secret, "secret": true, "reveal": false});
    dock.does("/api/gm/act", note.clone());
    let kept = |dock: &Dock| {
        let (status, world) = dock.gm.get("/api/gm/world");
        assert_eq!(status, 200, "{world}");
        assert!(
            world["facts"]
                .rows()
                .iter()
                .any(|row| row["text"] == secret),
            "{world}"
        );
        assert!(!dock.player.state().to_string().contains(secret));
    };
    kept(&dock);
    assert_eq!(dock.player.post("/api/gm/act", note).0, 403);
    dock.start();
    kept(&dock);
}

#[test]
fn a_built_in_game_strikes_a_real_foe_and_keeps_it_across_restart() {
    let mut dock = Dock::with_the_lantern();
    let foe = (0..8).find_map(|_| townsman(&dock.rolls("/api/round", json!({}))));
    let foe = foe.expect("a Red Townsman within eight rounds");
    dock.rolls(
        "/api/strike",
        json!({"target": foe["id"], "attribute": "Brawn"}),
    );
    let wounded = townsman(&dock.gm.state()).expect("the foe is still there");
    assert!(
        health(&wounded) < health(&foe),
        "a strike must wound: {foe}, then {wounded}"
    );

    dock.start();
    let state = dock.gm.state();
    assert!(carries(&state, "lantern"));
    let kept = townsman(&state).expect("the foe is still there");
    assert_eq!(health(&kept), health(&wounded));
}
