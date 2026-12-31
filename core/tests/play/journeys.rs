//! Live play of blank books that author travel, growth, talk, world, kit, fights and cards.
//!
//! Each table is saved, pinned, played, refused, reloaded and replayed at the
//! Rust table. No book here is a catalogue book, and no
//! test reads a mechanic out of a name.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

pub fn journey_book(journeys: &Value, sections: Value) -> Value {
    merged(
        json!({
            "version": 1,
            "revision": "1",
            "resources": [
                {
                    "id": "coin",
                    "label": "Coin",
                    "min": 0,
                    "max": 20,
                    "initial": 3,
                    "owner": "personal"
                },
                {
                    "id": "grit",
                    "label": "Grit",
                    "min": 0,
                    "max": 10,
                    "initial": 6,
                    "owner": "personal"
                },
                {
                    "id": "store",
                    "label": "Store",
                    "min": 0,
                    "max": 20,
                    "initial": 5,
                    "owner": "shared"
                }
            ],
            "tracks": [{"id": "tide", "label": "Tide", "min": 0, "max": 6, "initial": 0}],
            "conditions": [{"id": "wet", "label": "Wet"}],
            "facts": [{"id": "gate-word", "label": "The word at the gate", "type": "fact"}],
            "procedures": [
                {
                    "id": "signal",
                    "label": "Signal",
                    "actor": "self",
                    "player_action": true,
                    "inputs": [],
                    "outputs": [],
                    "steps": [{"op": "adjust", "resource": "store", "amount": {"lit": 1}}]
                }
            ],
            "journeys": merged(json!({"version": 1}), journeys)
        }),
        &sections,
    )
}

pub fn world_row() -> Value {
    json!({
        "climates": {"storm": {"label": "Storm"}},
        "places": {
            "quay": {
                "name": "The quay",
                "connections": [
                    {
                        "to": "tower",
                        "label": "Climb the stair",
                        "cost": [{"resource": "coin", "amount": 2}],
                        "needs": [{"is": "fact", "fact": "gate-word"}]
                    }
                ]
            },
            "tower": {
                "name": "The tower",
                "climate": "storm",
                "enter": [{"do": "clock", "track": "tide", "by": 2}]
            }
        }
    })
}

fn travelling() -> Value {
    journey_book(
        &json!({
            "travel": {"start": "quay"},
            "climates": [
                {"id": "storm", "each_turn": [{"do": "change", "resource": "grit", "by": -1}]}
            ],
            "topics": [
                {
                    "id": "ask",
                    "label": "Ask",
                    "person": "keeper",
                    "limit": 1,
                    "gives": [{"do": "learn", "fact": "gate-word"}],
                    "says": "Ash."
                }
            ]
        }),
        json!({}),
    )
}

#[test]
fn talk_opens_a_way_and_the_place_is_kept() {
    let shelf = &Shelf::new();
    let table = at_quay(
        shelf,
        &publish(shelf, "book", &travelling(), json!({"world": world_row()})),
        json!({}),
        Dice::Own,
    );
    assert_eq!(
        table.offer("ada", "travel-quay-tower")["blocked"],
        "You have not learned enough yet"
    );
    table.refuses(|| table.play("ada", "travel-quay-tower", &[]));
    let said = table.play("ada", "talk-ask", &[]);
    assert_eq!(said["says"], json!(["Ash."]));
    assert_ne!(table.offer("bo", "travel-quay-tower")["blocked"], "");
    let moved = table.play_with(
        "ada",
        "travel-quay-tower",
        &[],
        json!({"command_id": "walk"}),
    );
    assert_eq!(moved["outcome"]["id"], "resolved");
    assert_eq!(
        json!([table.value("ada", "coin"), table.value("bo", "coin")]),
        json!([1, 3])
    );
    assert_eq!(table.track("ada", "tide"), 2);
    assert_eq!(table.panel("ada")["journey"]["place"]["id"], "tower");
    assert!(
        table.offer("ada", "talk-ask").is_null(),
        "nobody to ask here"
    );
    // A retried command is the same command.
    let before = table.campaign().clone();
    table.play_with(
        "ada",
        "travel-quay-tower",
        &[],
        json!({"command_id": "walk"}),
    );
    assert_eq!(table.campaign(), before);
    table.end_turn();
    assert_eq!(
        json!([table.value("ada", "grit"), table.value("bo", "grit")]),
        json!([5, 6])
    );
    let shown = table.panel("ada");
    table.replays();
    table.reload();
    assert_eq!(table.panel("ada"), shown);
    assert_eq!(
        shown["journey"]["climate"],
        json!({"id": "storm", "label": "Storm"})
    );
}

#[test]
fn an_open_table_keeps_the_book_it_was_opened_with() {
    let shelf = &Shelf::new();
    let name = publish(shelf, "book", &travelling(), json!({"world": world_row()}));
    let table = at_quay(shelf, &name, json!({}), Dice::Own);
    let mut changed = world_row();
    changed["places"]["quay"]["connections"][0]["cost"][0]["amount"] = json!(1);
    publish(shelf, &name, &travelling(), json!({"world": changed}));
    table.reload();
    table.play("ada", "talk-ask", &[]);
    table.play("ada", "travel-quay-tower", &[]);
    assert_eq!(table.value("ada", "coin"), 1);
    let fresh = at_quay(shelf, &name, json!({}), Dice::Own);
    fresh.play("ada", "talk-ask", &[]);
    fresh.play("ada", "travel-quay-tower", &[]);
    assert_eq!(fresh.value("ada", "coin"), 2);
}

#[test]
fn growth_is_chosen_claimed_and_saved() {
    let shelf = &Shelf::new();
    let table = at_quay(
        shelf,
        &publish(
            shelf,
            "book",
            &journey_book(
                &json!({
                    "rewards": [
                        {
                            "id": "second",
                            "label": "Second circle",
                            "limit": 1,
                            "needs": [{"is": "clock", "track": "tide", "at_least": 1}],
                            "gives": [{"do": "grant", "ability": "signal"}],
                            "choose": [
                                {
                                    "id": "a",
                                    "label": "Body",
                                    "gives": [{"do": "change", "resource": "grit", "by": 2}]
                                },
                                {
                                    "id": "b",
                                    "label": "Purse",
                                    "gives": [{"do": "change", "resource": "coin", "by": 4}]
                                }
                            ]
                        }
                    ],
                    "beats": [
                        {
                            "id": "tick",
                            "turns": 1,
                            "gives": [{"do": "clock", "track": "tide", "by": 1}]
                        }
                    ]
                }),
                json!({}),
            ),
            json!({}),
        ),
        json!({}),
        Dice::Own,
    );
    assert!(table.offer("ada", "signal").is_null());
    table.refuses(|| table.play("ada", "signal", &[]));
    table.refuses(|| table.play("ada", "reward-second", &[]));
    table.end_turn();
    table.play("ada", "reward-second", &["Purse"]);
    assert_eq!(
        json!([table.value("ada", "coin"), table.value("ada", "grit")]),
        json!([7, 6])
    );
    table.reload();
    assert!(table.offer("ada", "reward-second").is_null());
    assert!(!table.offer("bo", "reward-second").is_null());
    table.play("ada", "signal", &[]);
    assert_eq!(table.value("bo", "store"), 6);
}

fn fighting() -> Value {
    let kit = json!({
        "items": {"hook": {"name": "Boat hook"}},
        "enemies": {"eel": {"name": "Harbour eel"}}
    });
    let document = journey_book(
        &json!({
            "slots": [{"id": "hands", "label": "Hands", "holds": 1}],
            "items": [{"id": "hook", "slot": "hands", "starts": [{"who": "ada"}]}],
            "fight": {
                "attacks": [
                    {
                        "id": "gaff",
                        "label": "Gaff",
                        "weapon": "hook",
                        "check": {"dice": {"count": 1, "sides": 6}, "against": 3},
                        "harm": {
                            "resource": "grit",
                            "amount": 1,
                            "dice": {"count": 1, "sides": 4}
                        }
                    }
                ],
                "defences": [
                    {
                        "id": "duck",
                        "label": "Duck",
                        "avoids": true,
                        "cost": [{"resource": "coin", "amount": 1}]
                    }
                ],
                "foes": [
                    {
                        "id": "eel",
                        "health": "grit",
                        "starts": {"grit": 5},
                        "moves": [
                            {
                                "id": "lash",
                                "label": "Lash",
                                "copies": 1,
                                "harm": {"resource": "grit", "amount": 2}
                            }
                        ]
                    }
                ]
            }
        }),
        json!({}),
    );
    let scene = json!({
        "encounters": [
            {
                "id": "ambush",
                "name": "Ambush",
                "location": "quay",
                "enemies": [{"id": "beast", "name": "Thing", "template_id": "eel", "hp": 5}]
            }
        ]
    });
    json!([document, kit, scene])
}

#[test]
fn kit_and_a_fight_survive_a_pause_and_a_reload() {
    let shelf = &Shelf::new();
    let found = fighting();
    let table = at_quay(
        shelf,
        &publish(shelf, "book", &found[0], json!({"kit": found[1]})),
        found[2].clone(),
        Dice::Faces(vec![4, 3]),
    );
    assert_eq!(
        table.panel("ada")["journey"]["items"][0]["label"],
        "Boat hook"
    );
    assert!(
        table.offer("ada", "attack-gaff").is_null(),
        "it is packed away"
    );
    table.play("ada", "equip-hook", &[]);
    table.play_at("ada", "attack-gaff", "beast", &[]);
    assert_eq!(
        table.panel("ada")["journey"]["foes"][0]["health"]["current"],
        1
    );
    assert_eq!(
        table.refuses(|| table.end_turn()),
        "A foe has not acted yet"
    );
    table.play("bo", "foe-turn", &[]);
    let shown = table.panel("bo");
    table.reload();
    assert_eq!(table.panel("bo"), shown, "the open defence is still open");
    table.refuses(|| table.play("ada", "stow-hook", &[]));
    let duck = shown["actions"]
        .rows()
        .iter()
        .find(|row| row["label"].s().starts_with("Duck"))
        .unwrap()
        .clone();
    table.play("bo", duck["id"].s(), &[]);
    assert_eq!(
        json!([table.value("bo", "grit"), table.value("bo", "coin")]),
        json!([6, 2])
    );
    table.end_turn();
    table.play("ada", "foe-turn", &["Take it"]);
    assert_eq!(table.value("ada", "grit"), 4);
}

#[test]
fn a_fight_with_the_campaign_dice_replays() {
    let shelf = &Shelf::new();
    let found = fighting();
    let table = at_quay(
        shelf,
        &publish(shelf, "book", &found[0], json!({"kit": found[1]})),
        found[2].clone(),
        Dice::Own,
    );
    table.play("ada", "equip-hook", &[]);
    for _ in 0..4 {
        if table.panel("ada")["journey"]["foes"]
            .or(json!([]))
            .rows()
            .iter()
            .all(|foe| foe.on("down"))
        {
            break;
        }
        table.play_at("ada", "attack-gaff", "beast", &[]);
        for actor in ["ada", "bo"] {
            if table.offer(actor, "foe-turn").truthy() {
                table.play(actor, "foe-turn", &["Take it"]);
            }
        }
        table.end_turn();
        table.reload();
    }
    table.replays();
}

fn carded() -> Value {
    journey_book(
        &json!({
            "cards": {
                "shuffled": ["deck"],
                "deals": [
                    {"from": "deck", "to": "hand", "count": 2},
                    {"from": "supply", "to": "row", "count": 1}
                ],
                "face_down": ["deck", "supply"],
                "markets": [
                    {
                        "id": "stall",
                        "label": "Buy",
                        "from": "row",
                        "to": "spent",
                        "pays": "coin",
                        "prices": {"wave": 2},
                        "refill": "supply"
                    }
                ],
                "commits": [
                    {
                        "id": "face",
                        "label": "Face them",
                        "from": "hand",
                        "to": "spent",
                        "icon": "sun",
                        "most": 1,
                        "opposes": "hand",
                        "success": [{"do": "change", "resource": "store", "by": 1}]
                    }
                ]
            }
        }),
        json!({
            "presents": {"studio_piles": {"hand": "Hand", "row": "The stalls"}},
            "cards": [
                {"id": "spark", "label": "Spark", "icons": {"sun": 2}},
                {"id": "wave", "label": "Wave", "icons": {}},
                {"id": "secret", "label": "Unspoken", "icons": {"sun": 1}}
            ],
            "zones": [
                {
                    "id": "deck",
                    "owner": "personal",
                    "visibility": "owner",
                    "initial": ["spark", "spark"],
                    "starts": {"bo": ["secret"]}
                },
                {
                    "id": "hand",
                    "owner": "personal",
                    "visibility": "owner",
                    "initial": [],
                    "opposed_icons": ["sun"]
                },
                {"id": "spent", "owner": "personal", "visibility": "public", "initial": []},
                {"id": "row", "initial": []},
                {"id": "supply", "initial": ["wave", "wave"]}
            ]
        }),
    )
}

#[test]
fn two_seats_play_cards_and_neither_sees_the_other_hand() {
    let shelf = &Shelf::new();
    let table = at_quay(
        shelf,
        &publish(shelf, "book", &carded(), json!({})),
        json!({}),
        Dice::Own,
    );
    assert!(table.panel("bo").to_string().contains("Unspoken"));
    for _ in 0..2 {
        assert!(!table.panel("ada").to_string().contains("Unspoken"));
        assert!(!table.panel("ada").to_string().contains("secret"));
        table.reload();
    }
    assert_eq!(
        list(
            table.panel("ada")["zones"]
                .rows()
                .iter()
                .filter(|row| ["hand", "row"].contains(&row["id"].s()))
                .map(|row| &row["label"])
        ),
        json!(["Hand", "The stalls"])
    );
    // Trying the book out opens on the hand the live seat holds.
    let people = list(
        [
            ("ada", "Ada", "pc"),
            ("bo", "Bo", "pc"),
            ("keeper", "Someone", "npc"),
        ]
        .into_iter()
        .map(|(key, name, kind)| {
            json!({
                "id": key,
                "name": name,
                "kind": kind,
                "location": "quay"
            })
        }),
    );
    let tried = call(
        "try",
        json!([table.campaign()["document"], {"people": people, "seed": "7"}]),
    );
    for actor in ["ada", "bo"] {
        for key in ["zones", "actions", "resources", "tracks", "journey"] {
            assert_eq!(tried[actor][key], table.panel(actor)[key], "{}", key);
        }
    }
    table.play("ada", "buy-stall", &["Wave for 2 Coin"]);
    assert_eq!(table.value("ada", "coin"), 1);
    let out = table.play_with(
        "ada",
        "commit-face",
        &["Spark, 2 sun"],
        json!({"target": "bo", "command_id": "commit"}),
    );
    assert_eq!(out["outcome"]["id"], "success");
    assert_eq!(table.value("bo", "store"), 6);
    assert!(!out.to_string().contains("secret"));
    let again = table.play_with(
        "ada",
        "commit-face",
        &[],
        json!({"target": "bo", "command_id": "commit"}),
    );
    assert!(!again.to_string().contains("secret"));
    assert_eq!(table.value("bo", "store"), 6);
    table.replays();
}

#[test]
fn a_broken_journey_names_its_control() {
    let shelf = &Shelf::new();
    let mut document = travelling();
    document["journeys"]["topics"][0]["gives"][0]["fact"] = json!("gone");
    let caught = refusal(|| publish(shelf, "book", &document, json!({"world": world_row()})));
    let found = &caught.said[0];
    assert!(
        found["path"].s().starts_with("journeys.topics.0"),
        "{}",
        found
    );
    assert!(found.on("repair"));
}

/// A deck, a hand and a discard for each character.
fn piles(opening: Value) -> Value {
    json!({
        "cards": list(["one", "two", "three", "gift"].into_iter().map(|one| json!({
            "id": one,
            "label": title(one),
            "icons": {}
        }))),
        "zones": [
            {
                "id": "deck",
                "owner": "personal",
                "visibility": "owner",
                "initial": ["one", "two", "three"]
            },
            merged(json!({
                "id": "hand",
                "owner": "personal",
                "visibility": "owner",
                "initial": []
            }), &opening),
            {"id": "spent", "owner": "personal", "visibility": "public", "initial": []}
        ]
    })
}

// An effect reaches the character it names, and a turn can always end.

fn held(table: &Table, actor: &str) -> Value {
    by_id(&table.panel(actor)["zones"], "hand")["count"].clone()
}

#[test]
fn nobody_waits_on_a_foe_that_only_the_dead_face() {
    let shelf = &Shelf::new();
    let found = fighting();
    let mut document = found[0].clone();
    document["resources"].push(json!({
        "id": "health",
        "label": "Health",
        "min": 0,
        "max": 20,
        "initial": 0,
        "owner": "personal",
        "sheet": {"entry": "hp"},
        "read": "linked"
    }));
    document["journeys"]["travel"] = json!({"start": "quay"});
    let world = json!({
        "places": {
            "quay": {"name": "The quay", "connections": ["tower"]},
            "tower": {"name": "The tower"}
        }
    });
    let table = at_quay(
        shelf,
        &publish(
            shelf,
            "book",
            &document,
            json!({"kit": found[1], "world": world}),
        ),
        found[2].clone(),
        Dice::Own,
    );
    table.play("bo", "travel-quay-tower", &[]);
    assert_eq!(
        table.refuses(|| table.play("bo", "end-turn", &[])),
        "A foe has not acted yet"
    );
    table.edit_sheet("ada", json!({"hp": 0}));
    assert_eq!(table.offer("bo", "end-turn")["blocked"], "");
    table.play("bo", "end-turn", &[]);
}

#[test]
fn a_card_that_draws_on_arrival_draws_for_whoever_receives_it() {
    let shelf = &Shelf::new();
    let document = journey_book(
        &json!({
            "cards": {
                "passes": [
                    {"id": "hand-over", "label": "Hand over", "from": "hand", "to": "hand"}
                ],
                "triggers": [
                    {
                        "id": "welcome",
                        "card": "gift",
                        "enters": "hand",
                        "gives": [{"do": "draw", "from": "deck", "to": "hand", "count": 1}]
                    }
                ]
            }
        }),
        piles(json!({"starts": {"ada": ["gift"]}})),
    );
    let table = at_quay(
        shelf,
        &publish(shelf, "book", &document, json!({})),
        json!({}),
        Dice::Own,
    );
    table.play_at("ada", "pass-hand-over", "bo", &["Gift"]);
    assert_eq!(
        json!([held(&table, "ada"), held(&table, "bo")]),
        json!([0, 2])
    );
    table.replays();
}

#[test]
fn a_personal_clock_draws_for_its_own_character() {
    let shelf = &Shelf::new();
    let mut document = journey_book(
        &json!({
            "cards": {},
            "beats": [
                {
                    "id": "dawn",
                    "turns": 1,
                    "gives": [{"do": "clock", "track": "hunger", "by": 1}]
                }
            ],
            "alarms": [
                {
                    "id": "fed",
                    "track": "hunger",
                    "at": 1,
                    "gives": [{"do": "draw", "from": "deck", "to": "hand", "count": 1}]
                }
            ]
        }),
        piles(json!({})),
    );
    document["tracks"].push(json!({
        "id": "hunger",
        "label": "Hunger",
        "min": 0,
        "max": 4,
        "initial": 0,
        "owner": "personal"
    }));
    let table = at_quay(
        shelf,
        &publish(shelf, "book", &document, json!({})),
        json!({}),
        Dice::Own,
    );
    table.end_turn();
    assert_eq!(
        json!([held(&table, "ada"), held(&table, "bo")]),
        json!([1, 1])
    );
    assert!(
        !(list(
            keys(&table.session()["zones"])
                .rows()
                .iter()
                .filter(|key| key.s().starts_with("table/"))
        )
        .truthy())
    );
    table.replays();
}

#[test]
fn a_foe_shows_its_health_only_when_the_author_made_it_public() {
    let shelf = &Shelf::new();
    for (visibility, shown) in [("public", true), ("owner", false), ("gm", false)] {
        {
            let _case = in_case(json!({"visibility": visibility}));
            let found = fighting();
            let mut document = found[0].clone();
            document["resources"].push(json!({
                "id": "vigor",
                "label": "Vigor",
                "min": 0,
                "max": 50,
                "initial": 9,
                "owner": "personal",
                "visibility": visibility
            }));
            document["journeys"]["fight"]["foes"][0]
                .update(json!({"health": "vigor", "starts": {"vigor": 37}}));
            document["journeys"]["fight"]["attacks"][0]["harm"]["resource"] = json!("vigor");
            let table = at_quay(
                shelf,
                &publish(shelf, visibility, &document, json!({"kit": found[1]})),
                found[2].clone(),
                Dice::Own,
            );
            for actor in ["ada", "bo"] {
                let panel = table.panel(actor);
                let foe = &panel["journey"]["foes"][0];
                assert_eq!(json!([foe["name"], foe["down"]]), json!(["Thing", false]));
                assert_eq!(foe.has("health"), shown);
                assert_eq!(panel.to_string().contains("37"), shown);
            }
        }
    }
}

#[test]
fn an_opposed_topic_is_rolled_against_the_person_asked() {
    let shelf = &Shelf::new();
    let document = journey_book(
        &json!({
            "topics": [
                {
                    "id": "press",
                    "label": "Press",
                    "person": "keeper",
                    "boost": {"resource": "coin", "max": 1},
                    "check": {"dice": {"count": 1, "sides": 6}, "against": -2, "opposed": "grit"},
                    "success": [{"do": "change", "resource": "store", "by": 1}]
                },
                {
                    "id": "tire",
                    "label": "Tire",
                    "person": "keeper",
                    "gives": [{"do": "change", "resource": "grit", "by": -2, "who": "target"}]
                }
            ]
        }),
        json!({}),
    );
    let table = at_quay(
        shelf,
        &publish(shelf, "book", &document, json!({})),
        json!({}),
        Dice::Faces(vec![3, 3]),
    );
    let offer = table.offer("ada", "talk-press");
    assert_eq!(
        json!([offer["target"], offer["targets"], offer["blocked"]]),
        json!(["self", [], ""])
    );
    assert_eq!(
        table.refuses(|| table.play_at("ada", "talk-press", "bo", &[])),
        "This action targets yourself"
    );
    // The keeper starts at 6, so 4 is needed until the keeper tires.
    assert!(table.play("ada", "talk-press", &["Spend nothing"])["outputs"].off("success"));
    table.play("ada", "talk-tire", &[]);
    assert!(table.play("ada", "talk-press", &["Spend nothing"])["outputs"].on("success"));
    assert_eq!(
        json!([table.value("ada", "grit"), table.value("bo", "grit")]),
        json!([6, 6])
    );
}

#[test]
fn a_refund_returns_the_cost_and_not_the_points_spent_on_the_roll() {
    let shelf = &Shelf::new();
    let document = journey_book(
        &json!({
            "rewards": [
                {
                    "id": "pray",
                    "label": "Pray",
                    "boost": {"resource": "grit", "max": 3},
                    "check": {"dice": {"count": 1, "sides": 6}, "against": 30},
                    "cost": [{"resource": "grit", "amount": 1, "refund": true}],
                    "success": [{"do": "change", "resource": "coin", "by": 1}]
                }
            ]
        }),
        json!({}),
    );
    let table = at_quay(
        shelf,
        &publish(shelf, "book", &document, json!({})),
        json!({}),
        Dice::Faces(vec![1, 1]),
    );
    table.play("ada", "reward-pray", &["Spend nothing"]);
    assert_eq!(table.value("ada", "grit"), 6);
    table.play("ada", "reward-pray", &["Spend 2"]);
    assert_eq!(table.value("ada", "grit"), 4);
}

#[test]
fn clocks_that_fill_each_other_forever_are_refused_before_play() {
    let shelf = &Shelf::new();
    let clocks = |alarms: &Value, owner: &str| {
        let mut document = journey_book(
            &json!({
                "alarms": list(alarms.rows().iter().enumerate().map(|(index, row)| json!({
                    "id": format!("a{index}"),
                    "track": row[0],
                    "at": row[1],
                    "resets": true,
                    "gives": [{"do": "clock", "track": row[2], "by": row[3]}]
                })))
            }),
            json!({}),
        );
        document["tracks"].push(json!({
            "id": "moon",
            "label": "Moon",
            "min": 0,
            "max": 6,
            "initial": 0,
            "owner": owner
        }));
        document.clone()
    };

    assert_eq!(
        faulty_paths(shelf, &clocks(&json!([["tide", 1, "tide", 1]]), "shared")),
        json!(["journeys.alarms.0"])
    );
    assert_eq!(
        faulty_paths(
            shelf,
            &clocks(
                &json!([["tide", 2, "moon", 3], ["moon", 3, "tide", 2]]),
                "shared"
            )
        ),
        json!(["journeys.alarms.0"])
    );
    // Two characters filling the table's clock together also never stop.
    assert_eq!(
        faulty_paths(
            shelf,
            &clocks(
                &json!([["tide", 2, "moon", 1], ["moon", 1, "tide", 1]]),
                "personal"
            )
        ),
        json!(["journeys.alarms.0"])
    );
    // A clock that starts partly full again is ordinary.
    assert_eq!(
        faulty_paths(shelf, &clocks(&json!([["tide", 3, "tide", 1]]), "shared")),
        json!([])
    );
    assert_eq!(
        faulty_paths(
            shelf,
            &clocks(
                &json!([["tide", 2, "moon", 1], ["moon", 3, "tide", 1]]),
                "shared"
            )
        ),
        json!([])
    );
}

#[test]
fn a_deck_may_be_drawn_to_its_end_but_not_round_and_round() {
    let shelf = &Shelf::new();
    let arrivals = |gives: &Value, cards: Value| {
        journey_book(
            &json!({
                "cards": merged(json!({
                    "triggers": [
                        {
                            "id": "more",
                            "enters": "hand",
                            "gives": list(gives.rows().iter().map(|row| json!({
                                "do": "draw",
                                "from": row[0],
                                "to": row[1],
                                "count": 1
                            })))
                        }
                    ],
                    "draws": [{"id": "dig", "label": "Dig", "from": "deck", "to": "hand"}]
                }), &cards)
            }),
            piles(json!({})),
        )
    };

    let looping = arrivals(
        &json!([["deck", "hand"], ["hand", "spent"]]),
        json!({"reshuffle": {"deck": "spent"}}),
    );
    assert_eq!(
        faulty_paths(shelf, &looping),
        json!(["journeys.cards.triggers.0"])
    );
    let mut document = arrivals(&json!([["deck", "hand"]]), json!({}));
    document["zones"][0]["initial"] = json!(vec!["one"; 60]);
    let table = at_quay(
        shelf,
        &publish(shelf, "book", &document, json!({})),
        json!({}),
        Dice::Own,
    );
    table.play("ada", "draw-dig", &[]);
    assert_eq!(held(&table, "ada"), 60);
}
