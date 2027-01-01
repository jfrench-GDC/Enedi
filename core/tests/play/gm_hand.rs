//! What a GM changes by hand at a shipped game, over HTTP.

use std::cell::Cell;
use std::ops::Deref;

use serde_json::{json, Value};

use crate::program::{Desk, Place, Program, HOST};
use crate::rebuilt_live::held;
use crate::shipped_adventures::{adventure, Seat, GIFTED};
use crate::table::*;
use crate::written::in_case;

pub struct Gm {
    desk: Desk,
    told: Cell<usize>,
}

impl Deref for Gm {
    type Target = Desk;

    fn deref(&self) -> &Desk {
        &self.desk
    }
}

impl Gm {
    pub fn new(program: &Program) -> Gm {
        Gm {
            desk: program.desk(HOST),
            told: Cell::new(0),
        }
    }

    pub fn world(&self) -> Value {
        let (status, world) = self.get("/api/gm/world");
        assert_eq!(status, 200, "{world}");
        world
    }

    pub fn row(&self, kind: &str, id: &str) -> Value {
        by_id(&self.world()[kind], id).clone()
    }

    fn named(&self, kind: &str, name: &str) -> Value {
        let world = self.world();
        let row = world[kind].rows().iter().find(|row| row["name"] == name);
        row.unwrap_or_else(|| panic!("no {name} among the {kind}"))
            .clone()
    }

    /// Use one power. Returns why it was refused, or nothing.
    pub fn does(&self, op: &str, more: Value) -> String {
        self.told.set(self.told.get() + 1);
        let body = json!({"op": op, "command_id": format!("gm-{}", self.told.get())});
        let (status, state) = self.post("/api/gm/act", merged(body, more));
        match status {
            200 => String::new(),
            400 => text(&state["error"]),
            _ => panic!("{op}: {status} {state}"),
        }
    }
}

/// Ember Hollow with its GM and Vessa.
pub struct Ember {
    pub place: Place,
    pub program: Program,
    pub gm: Gm,
    pub vessa: Seat,
}

impl Ember {
    pub fn new() -> Ember {
        let place = adventure("ember_hollow", &[]);
        let program = place.open(&[]);
        let (gm, vessa) = (Gm::new(&program), Seat::new(&program, "pc"));
        Ember {
            place,
            program,
            gm,
            vessa,
        }
    }
}

fn ids(rows: &Value) -> Value {
    set(rows.rows().iter().map(|row| &row["id"]))
}

#[test]
fn the_desk_lists_everyone_with_the_books_own_numbers() {
    let Ember { gm, vessa, .. } = &Ember::new();
    let world = gm.world();
    assert_eq!(world["here"], "the-square");
    let party = &world["party"][0];
    let shown = json!([party["name"], party["hp"], party["max_hp"], party["alive"]]);
    assert_eq!(shown, json!(["Vessa", 12, 12, true]));
    assert_eq!(ids(&party["inventory"]), set(["ring", "hearth-charm"]));
    assert!(party["numbers"].has(json!({"id": "wis", "label": "Wisdom", "current": 3})));
    let ashward = gm.named("enemies", "Ashward");
    let shown = json!([ashward["hp"], ashward["location"], ashward["alive"]]);
    assert_eq!(shown, json!([10, "the-hollow", true]));
    assert!(by_id(&world["encounters"], "the-guardian")["enemies"].has(&ashward["id"]));
    assert!(by_id(&world["locations"], "the-hollow")["enemies"].has(&ashward["id"]));
    let bestiary = set(world["bestiary"].rows().iter().map(|row| &row["name"]));
    assert_eq!(bestiary, set(["Guard Halven", "Ashward"]));
    assert_eq!(by_id(&world["items"], "ring")["holder"], "pc");
    for private in ["enemies", "bestiary", "party", "encounters"] {
        let shown = vessa.state.get_or(private, Value::Null).to_string();
        assert!(!shown.contains("numbers"), "{private}");
    }
}

#[test]
fn a_character_is_hurt_and_healed_within_what_the_sheet_allows() {
    let Ember {
        gm,
        vessa,
        program: _program,
        ..
    } = &mut Ember::new();
    assert_eq!(gm.does("damage", json!({"target": "pc", "amount": 5})), "");
    assert_eq!(gm.row("party", "pc")["hp"], 7);
    assert_eq!(held(vessa.look())["hp"], 7);
    assert_eq!(gm.does("heal", json!({"target": "pc", "amount": 99})), "");
    assert_eq!(gm.row("party", "pc")["hp"], 12);
    assert!(gm
        .does("heal", json!({"target": "pc", "amount": 1}))
        .contains("already"));
    assert_eq!(
        gm.does(
            "number",
            json!({"target": "pc", "resource": "wis", "by": 1})
        ),
        ""
    );
    assert_eq!(held(vessa.look())["wis"], 4);
    let luck = json!({"target": "pc", "resource": "luck", "by": 1});
    assert_eq!(gm.does("number", luck), "They have no such number.");
    let below = gm.does("damage", json!({"target": "pc", "amount": -3}));
    assert!(below.contains("above nothing"));
    // The same command again is the same change, and a player has no such power.
    let again = json!({"op": "damage", "target": "pc", "amount": 2, "command_id": "once"});
    for _ in 0..2 {
        assert_eq!(gm.post("/api/gm/act", again.clone()).0, 200);
    }
    assert_eq!(gm.row("party", "pc")["hp"], 10);
    for path in ["/api/gm/act", "/api/act"] {
        let heal = json!({"op": "heal", "target": "pc", "amount": 1, "command_id": path});
        assert!([400, 403].contains(&vessa.desk.post(path, heal).0));
    }
    assert_eq!(gm.row("party", "pc")["hp"], 10);
}

#[test]
fn a_foe_falls_by_the_books_rules_and_can_stand_again() {
    let Ember {
        gm,
        vessa,
        program: _program,
        ..
    } = &mut Ember::new();
    assert_eq!(gm.does("teleport", json!({"location": "the-bridge"})), "");
    let halven = text(&gm.named("enemies", "Guard Halven")["id"]);
    vessa.look();
    assert_eq!(vessa.targets("attack-strike")[0]["id"], halven);
    assert_eq!(
        gm.does("damage", json!({"target": halven, "amount": 14})),
        ""
    );
    assert_eq!(gm.row("enemies", &halven)["alive"], false);
    assert_eq!(gm.row("encounters", "bridge-guard")["state"], "defeated");
    vessa.look();
    let strike = vessa.offer("attack-strike");
    assert!(strike.is_null() || !strike.on("targets"));
    assert_eq!(gm.does("revive", json!({"target": halven})), "");
    let tokens = gm.world()["battles"]["the-bridge"]["tokens"].clone();
    assert!(maybe_by_id(&tokens, &halven).is_some());
    let back = gm.row("enemies", &halven);
    assert_eq!(json!([back["hp"], back["alive"]]), json!([14, true]));
    vessa.look();
    assert!(vessa.offer("attack-strike").on("targets"));
}

#[test]
fn foes_and_people_are_placed_moved_and_taken_out() {
    let Ember {
        gm,
        vessa,
        program: _program,
        ..
    } = &mut Ember::new();
    let ashward = text(&gm.named("enemies", "Ashward")["id"]);
    let two = json!({"copy": ashward, "count": 2, "location": "the-square"});
    assert_eq!(gm.does("spawn", two), "");
    let world = gm.world();
    let foes = world["enemies"].rows().iter();
    let new: Vec<&Value> = foes.filter(|foe| foe["location"] == "the-square").collect();
    let names = list(new.iter().map(|foe| &foe["name"]));
    assert_eq!(names, json!(["Ashward 2", "Ashward 3"]));
    vessa.look();
    assert_eq!(vessa.target_names("attack-strike"), names);
    let (one, other) = (new[0]["id"].s(), new[1]["id"].s());
    assert_eq!(gm.does("damage", json!({"target": one, "amount": 4})), "");
    // It keeps its wound when it is moved, and nobody else shares it.
    assert_eq!(
        gm.does("place", json!({"target": one, "location": "the-bridge"})),
        ""
    );
    assert_eq!(gm.row("enemies", one)["hp"], 6);
    assert_eq!(gm.row("enemies", other)["hp"], 10);
    assert_eq!(gm.row("enemies", one)["location"], "the-bridge");
    assert_eq!(gm.does("remove", json!({"target": other})), "");
    assert!(maybe_by_id(&gm.world()["enemies"], other).is_none());
    assert_eq!(
        gm.does(
            "place",
            json!({"target": "maren", "location": "the-square"})
        ),
        ""
    );
    assert_eq!(gm.row("npcs", "maren")["location"], "the-square");
    assert_eq!(gm.does("add_npc", json!({"name": "A pedlar"})), "");
    assert_eq!(gm.row("npcs", "a-pedlar")["location"], "the-square");
    assert_eq!(
        gm.does("start_fight", json!({"encounter": "the-guardian"})),
        ""
    );
    assert_eq!(gm.row("enemies", &ashward)["location"], "the-square");
    let nowhere = json!({"target": "maren", "location": "nowhere"});
    assert!(gm.does("place", nowhere).contains("no such place"));
    let alone = json!({"target": "pc", "location": "the-bridge"});
    assert!(gm.does("place", alone).contains("together"));
}

#[test]
fn things_change_hands_and_a_reload_keeps_it_all() {
    let Ember {
        place,
        program,
        gm,
        mut vessa,
    } = Ember::new();
    let charm = json!({"from": "pc", "item": "hearth-charm"});
    assert_eq!(gm.does("take_away", charm.clone()), "");
    assert_eq!(ids(&gm.row("party", "pc")["inventory"]), json!(["ring"]));
    vessa.look();
    assert!(vessa.offer("use-hearth-charm").is_null());
    assert!(gm.does("take_away", charm).contains("not carrying"));
    let give = json!({"to": "pc", "item": "hearth-charm"});
    assert_eq!(gm.does("give", give.clone()), "");
    assert!(gm.does("give", give).contains("already"));
    assert_eq!(gm.does("damage", json!({"target": "pc", "amount": 1})), "");
    drop(program);
    let program = place.open(&[]);
    gm.moved_to(&program.address);
    vessa.desk.moved_to(&program.address);
    let pc = gm.row("party", "pc");
    assert_eq!(pc["hp"], 11);
    assert_eq!(ids(&pc["inventory"]), set(["ring", "hearth-charm"]));
    vessa.look();
    assert!(!vessa.offer("use-hearth-charm").is_null());
}

#[test]
fn conditions_are_the_books_own() {
    let place = adventure("the_haunting", &[]);
    let program = place.open(&[]);
    let gm = Gm::new(&program);
    let label = gm.world()["conditions"][0]["label"].clone();
    assert_eq!(
        gm.does("condition", json!({"target": "pc", "add": label})),
        ""
    );
    assert_eq!(gm.row("party", "pc")["conditions"], json!([label]));
    assert_eq!(
        gm.does("condition", json!({"target": "pc", "remove": label})),
        ""
    );
    assert_eq!(gm.row("party", "pc")["conditions"], json!([]));
    let unknown = gm.does("condition", json!({"target": "pc", "add": "on a boat"}));
    assert!(unknown.contains(label.s()), "{unknown}");
}

#[test]
fn nobody_talks_or_studies_with_a_foe_on_them() {
    let place = adventure("nightmare_dicebound", &GIFTED);
    let program = place.open(&[]);
    let (gm, mut me) = (Gm::new(&program), Seat::new(&program, "pc"));
    let shut = "Not while a foe is on you";
    let blocked = |me: &Seat, action: &str| text(&me.offer(action)["blocked"]);
    let quiet = [
        "talk-question-the-skiffman",
        "talk-ask-for-the-knife",
        "talk-send-him-away",
        "do-read-the-wax",
    ];
    assert_eq!(me.does("round", &[]), "");
    assert_eq!(quiet.map(|action| blocked(&me, action)), [""; 4]);
    assert_eq!(
        gm.does("start_fight", json!({"encounter": "red-procession"})),
        ""
    );
    me.look();
    assert_eq!(quiet.map(|action| blocked(&me, action)), [shut; 4]);
    assert!(me.press("talk-send-him-away").contains(shut));
    assert!(
        !me.offer("talk-send-him-away").is_null(),
        "he is still here"
    );
    me.fight("attack-fist-brawn");
    assert_eq!(
        [quiet[2], quiet[3]].map(|action| blocked(&me, action)),
        [""; 2]
    );
    assert_eq!(me.does("talk-send-him-away", &[]), "");
    assert!(me.offer("talk-send-him-away").is_null());
}

#[test]
fn clocks_and_climates_are_the_books_own() {
    let place = adventure("nightmare_dicebound", &[]);
    let program = place.open(&[]);
    let gm = Gm::new(&program);
    let world = gm.world();
    let clock = &world["clocks"][0];
    let now = || gm.row("clocks", clock["id"].s())["current"].n();
    let named = json!({"owner": clock["owner"], "clock": clock["id"]});
    assert_eq!(gm.does("clock", merged(&named, json!({"amount": 1}))), "");
    assert_eq!(now(), clock["current"].n() + 1);
    assert_eq!(gm.does("clock_reset", named), "");
    assert_eq!(now(), clock["current"].n());
    let other = world["climates"]
        .rows()
        .iter()
        .find(|row| row["id"] != "lit")
        .expect("a climate");
    let change = json!({"location": "the-dock", "environment": other["id"]});
    assert_eq!(gm.does("environment", change), "");
    assert_eq!(gm.row("locations", "the-dock")["environment"], other["id"]);
    let soup = json!({"location": "the-dock", "environment": "soup"});
    assert!(gm.does("environment", soup).contains("no such climate"));
}

#[test]
fn every_adventure_gives_the_gm_its_party_and_foes() {
    for name in [
        "the_haunting",
        "vampire_smoke",
        "lattice_handshake",
        "army-of-the-damned",
        "signal_accord",
        "year_zero_smoke",
    ] {
        let _case = in_case(name);
        let place = adventure(name, &[]);
        let program = place.open(&[]);
        let gm = Gm::new(&program);
        let world = gm.world();
        assert!(world.on("party"));
        for person in world["party"].rows() {
            assert!(person.on("numbers"), "{person}");
        }
        for foe in world["enemies"].rows() {
            assert!(foe["hp"].n() > 0 && foe.on("alive"), "{foe}");
        }
        for kind in ["party", "enemies"] {
            let Some(who) = world[kind].rows().first() else {
                continue;
            };
            if who["hp"].truthy() {
                let hurt = json!({"target": who["id"], "amount": 1});
                assert_eq!(gm.does("damage", hurt), "", "{who}");
                assert_eq!(gm.row(kind, who["id"].s())["hp"], who["hp"].n() - 1);
            }
        }
    }
}
