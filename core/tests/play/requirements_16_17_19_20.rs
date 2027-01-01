//! One live test for each clause of requirements 16, 17, 19 and 20.
//!
//! Every table here is a blank book saved, pinned and played through the seated
//! command route with Python gameplay switched off. Each test plays the clause,
//! changes one authored value to see play follow it, and checks that what the
//! clause does not name stayed where it was.

use serde_json::{json, Value};

use crate::clauses;
use crate::clauses::change;
use crate::journeys::journey_book;
use crate::table::*;
use crate::written::*;

fn roll(against: i64, sides: i64, plus: &[&str]) -> Value {
    json!({"dice": {"count": 1, "sides": sides}, "against": against, "plus": json!(plus)})
}

fn sheet() -> Value {
    json!({
        "fields": [
            {"id": "nerve", "type": "number", "min": 0, "max": 6, "initial": 1},
            {"id": "reach", "type": "number", "min": 0, "max": 6, "initial": 0}
        ],
        "budget": 5,
        "loadout": 2
    })
}

fn sheeted(more: Value) -> Value {
    let resources = joined(
        &journey_book(&json!({}), json!({}))["resources"],
        list(["nerve", "reach"].into_iter().map(|name| {
            json!({
                "id": name,
                "label": title(name),
                "min": 0,
                "max": 6,
                "initial": 0,
                "owner": "personal",
                "sheet": {"field": name}
            })
        })),
    );
    let rewards = list(["nerve", "reach"].into_iter().map(|name| {
        json!({
            "id": name,
            "label": name,
            "check": roll(5, 6, &[name]),
            "success": [change("coin", 1, json!({}))]
        })
    }));
    let scene = json!({
        "party": [
            {"id": "ada", "name": "Ada", "hp": 10, "fields": {"nerve": 3, "reach": 0}},
            {"id": "bo", "name": "Bo", "hp": 10, "fields": {"nerve": 0, "reach": 3}}
        ]
    });
    merged(
        json!({
            "journeys": {"rewards": rewards},
            "resources": resources,
            "scene": scene,
            "profile": {"character": sheet()}
        }),
        &more,
    )
}

#[test]
fn requirement_16_custom_character_schemas() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        Value::Null,
        Dice::Faces(vec![2, 2]),
        sheeted(json!({})),
    );
    assert_eq!(
        json!([table.value("ada", "nerve"), table.value("bo", "nerve")]),
        json!([3, 0])
    );
    assert!(clauses::won(&table, "ada", "reward-nerve"));
    assert!(!(clauses::won(&table, "bo", "reward-nerve")));
    assert_eq!(
        json!([table.value("ada", "coin"), table.value("bo", "coin")]),
        json!([4, 3])
    );
    clauses::reloaded(&table);
}

#[test]
fn requirement_16_fields_and_attributes() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        Value::Null,
        Dice::Faces(vec![2, 2]),
        sheeted(json!({})),
    );
    assert!(
        clauses::won(&table, "bo", "reward-reach"),
        "each check reads its own field"
    );
    assert!(!(clauses::won(&table, "ada", "reward-reach")));
    let mut changed = sheeted(json!({"name": "stronger"}));
    changed["scene"]["party"][0]["fields"]["reach"] = json!(3);
    let other = clauses::table(shelf, Value::Null, Dice::Faces(vec![2, 1]), changed.clone());
    assert!(clauses::won(&other, "ada", "reward-reach"));
    assert!(!(clauses::won(&other, "bo", "reward-nerve")));
}

#[test]
fn requirement_16_tracks_and_face_grids() {
    let shelf = &Shelf::new();
    let book = |index: i64| {
        let notch = json!({
            "id": "notch",
            "label": "Notch the bone",
            "actor": "self",
            "player_action": true,
            "inputs": [],
            "outputs": [],
            "cost": [{"resource": "coin", "amount": 1}],
            "steps": [
                {
                    "op": "face",
                    "resource": "sun",
                    "die": "bone",
                    "index": index,
                    "attribute": "sun"
                }
            ]
        });
        json!({
            "procedures": [notch],
            "dice": [{"id": "bone", "cap": 1, "faces": [{}, {"sun": 1}, {}]}],
            "tracks": [
                {
                    "id": "tide",
                    "label": "Tide",
                    "min": 0,
                    "max": 6,
                    "initial": 0,
                    "owner": "shared"
                },
                {
                    "id": "wound",
                    "label": "Wound",
                    "min": 0,
                    "max": 3,
                    "initial": 0,
                    "owner": "personal"
                }
            ],
            "resources": joined(&journey_book(&json!({}), json!({}))["resources"], json!([
                {
                    "id": "sun",
                    "label": "Sun",
                    "min": 0,
                    "max": 9,
                    "initial": 1,
                    "owner": "personal"
                }
            ]))
        })
    };

    let hurt = json!({
        "rewards": [
            {
                "id": "bruise",
                "label": "Bruise",
                "gives": [{"do": "clock", "track": "wound", "by": 1}]
            }
        ]
    });
    let table = clauses::table(shelf, hurt.clone(), Dice::Own, book(0));
    table.play("ada", "notch", &[]);
    assert_eq!(
        json!([
            table.value("ada", "sun"),
            table.value("bo", "sun"),
            table.value("ada", "coin")
        ]),
        json!([2, 1, 2])
    );
    table.refuses(|| table.play("ada", "notch", &[]));
    table.play("bo", "reward-bruise", &[]);
    let marks = object(["ada", "bo"].into_iter().map(|actor| {
        (
            actor.to_string(),
            by_id(&table.panel(actor)["tracks"], "wound")["current"].clone(),
        )
    }));
    assert_eq!(
        json!([marks, table.track("ada", "tide")]),
        json!([{"ada": 0, "bo": 1}, 0])
    );
    clauses::reloaded(&table);
    let full = clauses::table(
        shelf,
        hurt.clone(),
        Dice::Own,
        merged(book(1), json!({"name": "full"})),
    );
    full.refuses(|| full.play("ada", "notch", &[]));
}

#[test]
fn requirement_16_proficiencies() {
    let shelf = &Shelf::new();
    let resources = joined(
        &journey_book(&json!({}), json!({}))["resources"],
        json!([
            {
                "id": "knots",
                "label": "Knots",
                "min": 0,
                "max": 5,
                "initial": 0,
                "owner": "personal"
            },
            {
                "id": "maps",
                "label": "Maps",
                "min": 0,
                "max": 5,
                "initial": 0,
                "owner": "personal"
            }
        ]),
    );
    let table = clauses::table(
        shelf,
        json!({
            "rewards": [
                {
                    "id": "train",
                    "label": "Train",
                    "cost": [{"resource": "coin", "amount": 1}],
                    "gives": [change("knots", 2, json!({}))]
                },
                {
                    "id": "tie",
                    "label": "Tie",
                    "check": roll(5, 6, &["knots"]),
                    "success": [change("store", 1, json!({}))]
                },
                {
                    "id": "chart",
                    "label": "Chart",
                    "check": roll(5, 6, &["maps"]),
                    "success": [change("store", 1, json!({}))]
                }
            ]
        }),
        Dice::Faces(vec![3, 3, 3, 3]),
        json!({"resources": resources}),
    );
    assert!(!(clauses::won(&table, "ada", "reward-tie")));
    table.play("ada", "reward-train", &[]);
    assert!(clauses::won(&table, "ada", "reward-tie"));
    assert!(
        !(clauses::won(&table, "ada", "reward-chart")),
        "another skill is untouched"
    );
    assert!(
        !(clauses::won(&table, "bo", "reward-tie")),
        "another character did not train"
    );
}

#[test]
fn requirement_16_character_creation_budgets() {
    let shelf = &Shelf::new();
    let ada = |reach: i64| {
        json!({
            "name": "Ada",
            "traits": ["Steady"],
            "fields": {"nerve": 3, "reach": reach}
        })
    };

    let table = |name: &str, budget: i64| {
        let sheeted = sheeted(json!({}));
        publish(
            shelf,
            name,
            &journey_book(
                &sheeted["journeys"],
                json!({"resources": sheeted["resources"]}),
            ),
            json!({"character": merged(sheet(), json!({"budget": budget}))}),
        );
        at_quay(
            shelf,
            name,
            json!({
                "party": [
                    {"id": "ada", "name": "Ada", "hp": 10},
                    {"id": "bo", "name": "Bo", "hp": 10}
                ]
            }),
            Dice::Own,
        )
    };

    let choose = |engine: &Table, reach: i64| {
        engine.post(
            "ada",
            "/api/character/choose",
            json!({"mode": "build", "sheet": ada(reach)}),
        );
    };

    let field = table("field", 5);
    let checked = field.post("ada", "/api/character/check", json!({"sheet": ada(3)}));
    let over = &checked["character_choice"]["draft"]["result"];
    assert_eq!(
        json!([over["ok"], over["issues"]]),
        json!([false, ["Creation budget: 6 spent of 5."]])
    );
    assert_eq!(
        field.refuses(|| choose(&field, 3)),
        "Creation budget: 6 spent of 5."
    );
    choose(&field, 2);
    assert_eq!(
        json!([field.value("ada", "nerve"), field.value("bo", "nerve")]),
        json!([3, 0])
    );
    clauses::reloaded(&field);
    let looser = table("looser", 6);
    choose(&looser, 3);
    assert_eq!(looser.value("ada", "reach"), 3);
}

#[test]
fn requirement_16_progression_thresholds() {
    let shelf = &Shelf::new();
    let book = |at: i64| {
        json!({
            "rewards": [
                {
                    "id": "deed",
                    "label": "Do a deed",
                    "gives": [{"do": "clock", "track": "tide", "by": 1}]
                },
                {
                    "id": "level",
                    "label": "Level",
                    "limit": 1,
                    "needs": [{"is": "clock", "track": "tide", "at_least": at}],
                    "choose": [
                        {"id": "a", "label": "Body", "gives": [change("grit", 2, json!({}))]},
                        {"id": "b", "label": "Purse", "gives": [change("coin", 5, json!({}))]}
                    ]
                }
            ]
        })
    };
    let table = clauses::table(shelf, book(2), Dice::Own, json!({}));
    table.play("ada", "reward-deed", &[]);
    table.refuses(|| table.play("ada", "reward-level", &[]));
    table.play("ada", "reward-deed", &[]);
    table.play("ada", "reward-level", &["Body"]);
    assert_eq!(
        json!([table.value("ada", "grit"), table.value("ada", "coin")]),
        json!([8, 3])
    );
    assert!(
        table.offer("ada", "reward-level").is_null(),
        "a level is taken once"
    );
    table.replays();
    let sooner = clauses::table(shelf, book(1), Dice::Own, json!({"name": "sooner"}));
    sooner.play("ada", "reward-deed", &[]);
    sooner.play("ada", "reward-level", &["Purse"]);
    assert_eq!(
        json!([sooner.value("ada", "grit"), sooner.value("ada", "coin")]),
        json!([6, 8])
    );
}

#[test]
fn requirement_16_loadout_limitations() {
    let shelf = &Shelf::new();
    let book = |holds: i64| {
        json!({
            "slots": [{"id": "hands", "label": "Hands", "holds": holds}],
            "items": [
                {"id": "pike", "label": "Pike", "slot": "hands", "size": 2, "starts": [{}]},
                {"id": "lamp", "label": "Lamp", "slot": "hands", "starts": [{}]}
            ]
        })
    };
    let table = clauses::table(shelf, book(2), Dice::Own, json!({}));
    table.play("ada", "equip-pike", &[]);
    assert_eq!(table.offer("ada", "equip-lamp")["blocked"], "Hands is full");
    table.refuses(|| table.play("ada", "equip-lamp", &[]));
    table.play("bo", "equip-lamp", &[]);
    let roomier = clauses::table(shelf, book(3), Dice::Own, json!({"name": "roomier"}));
    roomier.play("ada", "equip-pike", &[]);
    roomier.play("ada", "equip-lamp", &[]);
    assert_eq!(
        clauses::carried(&roomier, "ada"),
        json!([["Pike", true], ["Lamp", true]])
    );
}

#[test]
fn requirement_16_injuries_and_permanent_losses() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        json!({
            "statuses": [{"id": "wet", "bonuses": [{"by": -1}]}],
            "tokens": [{"id": "scar", "label": "Scar", "bonuses": [{"by": -2}]}],
            "rewards": [
                {
                    "id": "fall",
                    "label": "Fall",
                    "limit": 1,
                    "gives": [
                        {"do": "token", "token": "scar", "by": 1},
                        {"do": "status", "status": "wet", "turns": 1}
                    ]
                },
                {
                    "id": "try",
                    "label": "Try",
                    "check": roll(4, 6, &[]),
                    "success": [change("store", 1, json!({}))]
                }
            ]
        }),
        Dice::Faces(vec![6, 6, 5, 5]),
        json!({}),
    );
    table.play("ada", "reward-fall", &[]);
    assert!(
        !(clauses::won(&table, "ada", "reward-try")),
        "both weigh on the first try"
    );
    table.end_turn();
    assert_eq!(
        table.panel("ada")["journey"].get_or("statuses", json!([])),
        json!([])
    );
    assert!(
        clauses::won(&table, "ada", "reward-try"),
        "the injury has passed"
    );
    assert!(
        !(clauses::won(&table, "ada", "reward-try")),
        "the scar has not"
    );
    assert!(clauses::won(&table, "bo", "reward-try"));
    table.reload();
    assert_eq!(
        list(
            table.panel("ada")["journey"]["tokens"]
                .rows()
                .iter()
                .map(|row| &row["label"])
        ),
        json!(["Scar"])
    );
}

#[test]
fn requirement_16_reversible_conditions_and_cures() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        json!({
            "statuses": [{"id": "wet", "each_turn": [change("grit", -1, json!({}))]}],
            "rewards": [
                {"id": "wade", "label": "Wade", "gives": [{"do": "status", "status": "wet"}]},
                {
                    "id": "dry",
                    "label": "Dry off",
                    "needs": [{"is": "status", "status": "wet"}],
                    "gives": [{"do": "status", "status": "wet", "remove": true}]
                }
            ]
        }),
        Dice::Own,
        json!({}),
    );
    table.refuses(|| table.play("ada", "reward-dry", &[]));
    table.play("ada", "reward-wade", &[]);
    table.play("bo", "reward-wade", &[]);
    table.end_turn();
    table.play("ada", "reward-dry", &[]);
    table.end_turn();
    assert_eq!(
        json!([table.value("ada", "grit"), table.value("bo", "grit")]),
        json!([5, 4])
    );
    table.replays();
    clauses::reloaded(&table);
}

#[test]
fn requirement_16_character_validation() {
    let shelf = &Shelf::new();
    let good = json!({
        "id": "ready",
        "name": "Ada",
        "traits": ["Steady"],
        "fields": {"nerve": 2}
    });

    let table = |name: &str, change: Value| {
        publish(
            shelf,
            name,
            &journey_book(&json!({"rewards": []}), json!({})),
            json!({"character": sheet(), "characters": [merged(&good, &change)]}),
        );
        at_quay(shelf, name, json!({}), Dice::Own)
    };

    for (at, (change, message)) in [
        (
            json!({"fields": {"nerve": 9}}),
            "nerve must be 0–6 at creation",
        ),
        (json!({"traits": []}), "traits"),
        (json!({"gear": ["a", "b", "c"]}), "gear"),
    ]
    .into_iter()
    .enumerate()
    {
        {
            let _case = in_case(json!({"change": change}));
            let wrong = table(&format!("wrong-{at}"), change.clone());
            let before = wrong.sheet("ada");
            for asked in [
                json!({"mode": "premade", "id": "ready"}),
                json!({"mode": "build", "sheet": merged(&good, &change)}),
            ] {
                let caught = denied(|| wrong.post("ada", "/api/character/choose", &asked));
                assert!(caught.to_lowercase().contains(message));
            }
            assert_eq!(wrong.sheet("ada"), before);
        }
    }
    let right = table("right", json!({}));
    right.post(
        "ada",
        "/api/character/choose",
        json!({"mode": "premade", "id": "ready"}),
    );
    assert_eq!(right.sheet("ada")["fields"]["nerve"], 2);
}

fn kit(lamp: Value) -> Value {
    json!({
        "slots": [{"id": "hands", "label": "Hands", "holds": 1, "swaps": true}],
        "items": [
            merged(json!({
                "id": "lamp",
                "label": "Lamp",
                "slot": "hands",
                "starts": [{}]
            }), &lamp),
            {"id": "hood", "label": "Hood", "slot": "hands", "starts": [{}]}
        ]
    })
}

#[test]
fn requirement_17_object_templates() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        kit(json!({})),
        Dice::Own,
        json!({"kit": {"items": {"lamp": {"name": "Storm lamp"}}}}),
    );
    assert_eq!(
        clauses::carried(&table, "ada"),
        json!([["Storm lamp", false], ["Hood", false]])
    );
    assert_eq!(
        clauses::carried(&table, "bo"),
        clauses::carried(&table, "ada")
    );
    let renamed = clauses::table(
        shelf,
        kit(json!({})),
        Dice::Own,
        json!({"kit": {"items": {"lamp": {"name": "Bell"}}}, "name": "renamed"}),
    );
    renamed.play("ada", "equip-lamp", &[]);
    assert_eq!(
        clauses::carried(&renamed, "ada"),
        json!([["Bell", true], ["Hood", false]])
    );
}

#[test]
fn requirement_17_independent_object_instances() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        kit(json!({"starts": [{"count": 2}]})),
        Dice::Own,
        json!({}),
    );
    table.play("ada", "equip-lamp", &[]);
    assert_eq!(
        json!(clauses::carried(&table, "ada").rows()[..2]),
        json!([["Lamp", true], ["Lamp", false]])
    );
    assert_eq!(
        json!(clauses::carried(&table, "bo").rows()[..2]),
        json!([["Lamp", false], ["Lamp", false]])
    );
    clauses::reloaded(&table);
}

#[test]
fn requirement_17_equipment_and_inventory() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        merged(
            kit(json!({"starts": [{"who": "ada", "worn": true}]})),
            json!({
                "rewards": [
                    {
                        "id": "buy",
                        "label": "Buy a lamp",
                        "cost": [{"resource": "coin", "amount": 2}],
                        "gives": [{"do": "gain", "item": "lamp"}]
                    }
                ]
            }),
        ),
        Dice::Own,
        json!({}),
    );
    assert_eq!(
        clauses::carried(&table, "ada"),
        json!([["Lamp", true], ["Hood", false]])
    );
    assert_eq!(clauses::carried(&table, "bo"), json!([["Hood", false]]));
    table.play("bo", "reward-buy", &[]);
    assert_eq!(
        clauses::carried(&table, "bo"),
        json!([["Hood", false], ["Lamp", false]])
    );
    table.refuses(|| table.play("bo", "reward-buy", &[]));
}

#[test]
fn requirement_17_equip_stow_and_swap() {
    let shelf = &Shelf::new();
    let table = clauses::table(shelf, kit(json!({})), Dice::Own, json!({}));
    table.refuses(|| table.play("ada", "stow-lamp", &[]));
    table.play("ada", "equip-lamp", &[]);
    table.play("ada", "equip-hood", &[]);
    assert_eq!(
        clauses::carried(&table, "ada"),
        json!([["Lamp", false], ["Hood", true]]),
        "the hood took its place"
    );
    table.play("ada", "stow-hood", &[]);
    assert_eq!(
        clauses::carried(&table, "ada"),
        json!([["Lamp", false], ["Hood", false]])
    );
    table.replays();
    clauses::reloaded(&table);
}

#[test]
fn requirement_17_granted_actions() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        kit(json!({"grants": ["signal"]})),
        Dice::Own,
        json!({}),
    );
    assert!(table.offer("ada", "signal").is_null());
    table.refuses(|| table.play("ada", "signal", &[]));
    table.play("ada", "equip-lamp", &[]);
    assert!(table.offer("bo", "signal").is_null());
    table.play("ada", "signal", &[]);
    assert_eq!(
        json!([table.value("ada", "store"), table.value("ada", "coin")]),
        json!([6, 3])
    );
}

#[test]
fn requirement_17_passive_and_active_abilities() {
    let shelf = &Shelf::new();
    let mut journeys = kit(json!({
        "bonuses": [{"by": 2}],
        "used": {"label": "Shine", "gives": [change("store", 1, json!({}))]}
    }));
    journeys["rewards"] = json!([
        {
            "id": "look",
            "label": "Look",
            "check": roll(5, 6, &[]),
            "success": [change("coin", 1, json!({}))]
        }
    ]);
    let table = clauses::table(
        shelf,
        journeys.clone(),
        Dice::Faces(vec![3, 3, 3]),
        json!({}),
    );
    assert!(!(clauses::won(&table, "ada", "reward-look")));
    table.play("ada", "equip-lamp", &[]);
    assert!(
        clauses::won(&table, "ada", "reward-look"),
        "worn, it helps without being used"
    );
    assert!(!(clauses::won(&table, "bo", "reward-look")));
    table.play("ada", "use-lamp", &[]);
    assert_eq!(table.value("ada", "store"), 6);
}

#[test]
fn requirement_17_costs_targeting_and_timing() {
    let shelf = &Shelf::new();
    let mut journeys = kit(json!({
        "used": {
            "label": "Warm someone",
            "cost": [{"resource": "coin", "amount": 2}],
            "needs": [{"is": "clock", "track": "tide", "at_least": 1}],
            "gives": [change("grit", 2, json!({"who": "target"}))]
        }
    }));
    journeys["beats"] =
        json!([{"id": "tick", "turns": 1, "gives": [{"do": "clock", "track": "tide", "by": 1}]}]);
    let table = clauses::table(shelf, journeys.clone(), Dice::Own, json!({}));
    table.play("ada", "equip-lamp", &[]);
    table.refuses(|| table.play_at("ada", "use-lamp", "bo", &[]));
    table.end_turn();
    table.refuses(|| table.play_at("ada", "use-lamp", "nobody", &[]));
    table.play_at("ada", "use-lamp", "bo", &[]);
    assert_eq!(
        json!([
            table.value("bo", "grit"),
            table.value("ada", "grit"),
            table.value("ada", "coin")
        ]),
        json!([8, 6, 1])
    );
    table.refuses(|| table.play_at("ada", "use-lamp", "bo", &[]));
}

#[test]
fn requirement_17_tags_and_conditional_interactions() {
    let shelf = &Shelf::new();
    let book = |tag: &str| {
        let mut made = kit(json!({"tags": [tag]}));
        made["rewards"] = json!([
            {
                "id": "signal",
                "label": "Signal ship",
                "gives": [change("store", 1, json!({}))],
                "needs": [{"is": "tag", "tag": "Bright", "worn": true}]
            }
        ]);
        made["items"][1]["tags"] = json!(["Bright"]);
        made.clone()
    };
    let table = clauses::table(shelf, book("Bright"), Dice::Own, json!({}));
    assert_eq!(
        table.refuses(|| table.play("ada", "reward-signal", &[])),
        "Equip something Bright first"
    );
    for item in ["lamp", "hood"] {
        table.play("ada", &format!("equip-{item}"), &[]);
        table.play("ada", "reward-signal", &[]);
    }
    assert_eq!(
        table.value("ada", "store"),
        7,
        "the word is asked for, not the item"
    );
    let dull = clauses::table(shelf, book("Heavy"), Dice::Own, json!({"name": "dull"}));
    dull.play("ada", "equip-lamp", &[]);
    dull.refuses(|| dull.play("ada", "reward-signal", &[]));
}

#[test]
fn requirement_17_ability_removal_and_revocation() {
    let shelf = &Shelf::new();
    let mut journeys = kit(json!({"grants": ["signal"]}));
    journeys["rewards"] = json!([
        {"id": "learn", "label": "Learn", "gives": [{"do": "grant", "ability": "signal"}]},
        {
            "id": "forget",
            "label": "Forget",
            "gives": [{"do": "grant", "ability": "signal", "remove": true}]
        },
        {"id": "drop", "label": "Drop", "gives": [{"do": "lose", "item": "lamp"}]}
    ]);
    let table = clauses::table(shelf, journeys.clone(), Dice::Own, json!({}));
    table.play("ada", "equip-lamp", &[]);
    table.play("ada", "reward-learn", &[]);
    table.play("ada", "reward-forget", &[]);
    assert!(
        !table.offer("ada", "signal").is_null(),
        "the lamp still grants it"
    );
    table.play("ada", "reward-drop", &[]);
    assert!(table.offer("ada", "signal").is_null());
    table.refuses(|| table.play("ada", "signal", &[]));
    table.play("bo", "reward-learn", &[]);
    assert!(!table.offer("bo", "signal").is_null());
    table.replays();
}

#[test]
fn requirement_17_versioned_ability_definitions() {
    let shelf = &Shelf::new();
    let mut used = json!({"label": "Shine", "gives": [change("store", 1, json!({}))]});
    let table = clauses::table(shelf, kit(json!({"used": used})), Dice::Own, json!({}));
    used["gives"][0]["by"] = json!(3);
    publish(
        shelf,
        "book",
        &journey_book(&kit(json!({"used": used})), json!({})),
        json!({}),
    );
    table.reload();
    table.play("ada", "equip-lamp", &[]);
    table.play("ada", "use-lamp", &[]);
    assert_eq!(
        table.value("ada", "store"),
        6,
        "an open table keeps its version"
    );
    let fresh = at_quay(shelf, "book", json!({}), Dice::Own);
    fresh.play("ada", "equip-lamp", &[]);
    fresh.play("ada", "use-lamp", &[]);
    assert_eq!(fresh.value("ada", "store"), 8);
}

fn cards_row() -> Value {
    json!([
        {"id": "spark", "label": "Spark", "icons": {"sun": 2}},
        {"id": "wave", "label": "Wave", "icons": {}},
        {"id": "secret", "label": "Unspoken", "icons": {"sun": 1}}
    ])
}

fn deck(zones: &Value, cards: Value) -> Value {
    let piles = merged(
        json!({
            "deck": {
                "owner": "personal",
                "visibility": "owner",
                "initial": [],
                "starts": {
                    "ada": joined(json!(vec!["spark"; 3]), json!(["wave"])),
                    "bo": vec!["secret"; 4]
                }
            },
            "hand": {
                "owner": "personal",
                "visibility": "owner",
                "initial": [],
                "opposed_icons": ["sun"]
            },
            "spent": {"owner": "personal", "visibility": "public", "initial": []},
            "row": {"initial": ["wave"]},
            "supply": {"initial": ["wave", "wave"]}
        }),
        zones.or(json!({})),
    );
    json!({
        "journeys": {
            "cards": merged(json!({
                "deals": [{"from": "deck", "to": "hand", "count": 2}],
                "face_down": ["deck", "supply"],
                "draws": [
                    {"id": "one", "label": "Draw", "from": "deck", "to": "hand", "count": 1}
                ],
                "commits": [
                    {
                        "id": "drop",
                        "label": "Discard",
                        "from": "hand",
                        "to": "spent",
                        "icon": "sun",
                        "most": 1,
                        "against": 0
                    }
                ]
            }), &cards)
        },
        "cards": cards_row(),
        "zones": list(piles.pairs().iter().map(|(key, row)| merged(json!({"id": key}), row)))
    })
}

fn pile(table: &Table, actor: &str, name: &str) -> Value {
    by_id(&table.panel(actor)["zones"], name).clone()
}

fn held(table: &Table, actor: &str, name: &str) -> Value {
    list(
        pile(table, actor, name)["cards"]
            .or(json!([]))
            .rows()
            .iter()
            .map(|card| &card["label"]),
    )
}

#[test]
fn requirement_19_deck_construction() {
    let shelf = &Shelf::new();
    let table = clauses::table(shelf, Value::Null, Dice::Own, deck(&Value::Null, json!({})));
    assert_eq!(
        json!([held(&table, "ada", "hand"), held(&table, "bo", "hand")]),
        json!([["Spark", "Spark"], ["Unspoken", "Unspoken"]])
    );
    assert_eq!(pile(&table, "ada", "deck")["count"], 2);
    let mut built = deck(&Value::Null, json!({}));
    built["zones"][0]["starts"]["ada"] = json!(["wave", "spark"]);
    let other = clauses::table(
        shelf,
        Value::Null,
        Dice::Own,
        merged(&built, json!({"name": "other"})),
    );
    assert_eq!(held(&other, "ada", "hand"), json!(["Wave", "Spark"]));
    assert_eq!(held(&other, "bo", "hand"), json!(["Unspoken", "Unspoken"]));
}

#[test]
fn requirement_19_hands_and_private_information() {
    let shelf = &Shelf::new();
    let table = clauses::table(shelf, Value::Null, Dice::Own, deck(&Value::Null, json!({})));
    for _ in 0..2 {
        assert_eq!(held(&table, "bo", "hand"), json!(vec!["Unspoken"; 2]));
        let shown = table.panel("ada").to_string();
        assert!(!shown.contains("Unspoken"));
        assert!(!shown.contains("secret"));
        table.reload();
    }
    let told = table.play_with("bo", "draw-one", &[], json!({"command_id": "same"}));
    let again = table.play_with("bo", "draw-one", &[], json!({"command_id": "same"}));
    assert_eq!(pile(&table, "bo", "hand")["count"], 3);
    for result in [told.clone(), again.clone()] {
        assert!(!result["public"]
            .or(json!({}))
            .to_string()
            .contains("secret"));
    }
    assert!(!table.panel("ada").to_string().contains("secret"));
}

#[test]
fn requirement_19_draw_and_discard() {
    let shelf = &Shelf::new();
    let table = clauses::table(shelf, Value::Null, Dice::Own, deck(&Value::Null, json!({})));
    table.play("ada", "draw-one", &[]);
    assert_eq!(
        json!([
            pile(&table, "ada", "hand")["count"],
            pile(&table, "ada", "deck")["count"]
        ]),
        json!([3, 1])
    );
    table.play("ada", "commit-drop", &["Spark, 2 sun"]);
    assert_eq!(
        json!([held(&table, "ada", "hand"), held(&table, "ada", "spent")]),
        json!([["Spark", "Spark"], ["Spark"]])
    );
    assert_eq!(pile(&table, "bo", "hand")["count"], 2);
    table.play("ada", "draw-one", &[]);
    assert_eq!(
        table.refuses(|| table.play("ada", "draw-one", &[])),
        "Deck is empty"
    );
    table.replays();
}

#[test]
fn requirement_19_shuffle_and_reshuffle() {
    let shelf = &Shelf::new();
    let many = json!({
        "zones": {
            "deck": {
                "owner": "personal",
                "visibility": "owner",
                "initial": repeated(&json!(["spark", "wave", "secret"]), 4)
            }
        }
    });
    let mut hands = json!([]);
    for seed in [7, 7, 8, 9, 10] {
        let table = clauses::table(
            shelf,
            Value::Null,
            Dice::Own,
            merged(
                deck(
                    &many["zones"],
                    json!({
                        "shuffled": ["deck"],
                        "deals": [{"from": "deck", "to": "hand", "count": 6}]
                    }),
                ),
                json!({"seed": seed}),
            ),
        );
        hands.push(held(&table, "ada", "hand"));
    }
    assert_eq!(hands[0], hands[1], "one seed deals one table");
    assert!((set(hands.rows().iter().cloned()).len() as i64) > 1);
    let table = clauses::table(
        shelf,
        Value::Null,
        Dice::Own,
        merged(
            deck(&Value::Null, json!({"reshuffle": {"deck": "spent"}})),
            json!({"name": "again"}),
        ),
    );
    table.play("ada", "commit-drop", &["Spark, 2 sun"]);
    for _ in 0..3 {
        table.play("ada", "draw-one", &[]);
    }
    assert_eq!(
        json!([
            pile(&table, "ada", "spent")["count"],
            pile(&table, "ada", "hand")["count"]
        ]),
        json!([0, 4])
    );
    table.replays();
}

#[test]
fn requirement_19_markets_and_purchasing() {
    let shelf = &Shelf::new();
    let stall = |price: i64| {
        json!({
            "markets": [
                {
                    "id": "stall",
                    "label": "Buy",
                    "from": "row",
                    "to": "spent",
                    "pays": "coin",
                    "prices": {"wave": price},
                    "refill": "supply"
                }
            ]
        })
    };
    let table = clauses::table(shelf, Value::Null, Dice::Own, deck(&Value::Null, stall(2)));
    table.play("ada", "buy-stall", &["Wave for 2 Coin"]);
    assert_eq!(
        json!([table.value("ada", "coin"), table.value("bo", "coin")]),
        json!([1, 3])
    );
    assert_eq!(
        json!([held(&table, "ada", "spent"), held(&table, "ada", "row")]),
        json!([["Wave"], ["Wave"]])
    );
    assert_eq!(pile(&table, "ada", "supply")["count"], 1);
    table.refuses(|| table.play("ada", "buy-stall", &[]));
    let cheap = clauses::table(
        shelf,
        Value::Null,
        Dice::Own,
        merged(deck(&Value::Null, stall(1)), json!({"name": "cheap"})),
    );
    cheap.play("ada", "buy-stall", &["Wave for 1 Coin"]);
    assert_eq!(cheap.value("ada", "coin"), 2);
}

#[test]
fn requirement_19_zone_capacity() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        Value::Null,
        Dice::Own,
        deck(&Value::Null, json!({"capacity": {"hand": 3}})),
    );
    table.play("ada", "draw-one", &[]);
    assert_eq!(table.offer("ada", "draw-one")["blocked"], "Hand is full");
    table.refuses(|| table.play("ada", "draw-one", &[]));
    assert_eq!(
        table.offer("bo", "draw-one")["blocked"],
        "",
        "each hand is counted alone"
    );
    let wider = clauses::table(
        shelf,
        Value::Null,
        Dice::Own,
        merged(
            deck(&Value::Null, json!({"capacity": {"hand": 4}})),
            json!({"name": "wider"}),
        ),
    );
    wider.play("ada", "draw-one", &[]);
    wider.play("ada", "draw-one", &[]);
    assert_eq!(pile(&wider, "ada", "hand")["count"], 4);
}

#[test]
fn requirement_19_transfers_and_ownership() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        Value::Null,
        Dice::Own,
        deck(
            &Value::Null,
            json!({"passes": [{"id": "slip", "label": "Slip", "from": "hand", "to": "hand"}]}),
        ),
    );
    table.refuses(|| table.play_at("ada", "pass-slip", "ada", &[]));
    table.play_at("ada", "pass-slip", "bo", &["Spark"]);
    assert_eq!(
        json!([held(&table, "ada", "hand"), held(&table, "bo", "hand")]),
        json!([["Spark"], ["Unspoken", "Unspoken", "Spark"]])
    );
    assert!(!table.panel("ada").to_string().contains("Unspoken"));
    table.replays();
    clauses::reloaded(&table);
}

#[test]
fn requirement_19_reveal_and_conceal() {
    let shelf = &Shelf::new();
    let table = clauses::table(shelf, Value::Null, Dice::Own, deck(&Value::Null, json!({})));
    assert!(
        !pile(&table, "bo", "deck").has("cards"),
        "face down to its own owner"
    );
    table.play("bo", "commit-drop", &["Unspoken, 1 sun"]);
    let shown = list(table.panel("ada")["zones"].rows().iter()).to_string();
    assert!(
        !shown.contains("Unspoken"),
        "a pile of bo's is bo's to show"
    );
    assert_eq!(held(&table, "bo", "spent"), json!(["Unspoken"]));
    let mut opened = deck(
        &Value::Null,
        json!({
            "draws": [
                {"id": "turn", "label": "Turn over", "from": "supply", "to": "row", "count": 1}
            ]
        }),
    );
    opened["zones"][4]["initial"] = json!(["secret", "wave"]);
    let other = clauses::table(
        shelf,
        Value::Null,
        Dice::Own,
        merged(&opened, json!({"name": "opened"})),
    );
    assert!(!other.panel("ada").to_string().contains("Unspoken"));
    other.play("bo", "draw-turn", &[]);
    assert!(
        held(&other, "ada", "row").has("Unspoken"),
        "turned over for everyone"
    );
}

#[test]
fn requirement_19_token_placement_and_movement() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        json!({
            "tokens": [
                {
                    "id": "burn",
                    "label": "Burn",
                    "fades": 1,
                    "each_turn": [change("grit", -1, json!({}))]
                }
            ],
            "rewards": [
                {
                    "id": "light",
                    "label": "Light",
                    "gives": [{"do": "token", "token": "burn", "by": 2}]
                }
            ],
            "slots": [{"id": "hands", "label": "Hands"}],
            "items": [
                {
                    "id": "tongs",
                    "label": "Tongs",
                    "slot": "hands",
                    "starts": [{"worn": true}],
                    "used": {
                        "label": "Move an ember",
                        "needs": [{"is": "token", "token": "burn", "at_least": 1}],
                        "gives": [
                            {"do": "token", "token": "burn", "by": -1},
                            {"do": "token", "token": "burn", "by": 1, "who": "target"}
                        ]
                    }
                }
            ]
        }),
        Dice::Own,
        json!({}),
    );

    let burning = |actor: &str| {
        list(
            table.panel(actor)["journey"]
                .get_or("tokens", json!([]))
                .rows()
                .iter()
                .map(|row| &row["count"]),
        )
    };
    table.refuses(|| table.play_at("ada", "use-tongs", "bo", &[]));
    table.play("ada", "reward-light", &[]);
    assert_eq!(json!([burning("ada"), burning("bo")]), json!([[2], []]));
    table.play_at("ada", "use-tongs", "bo", &[]);
    assert_eq!(json!([burning("ada"), burning("bo")]), json!([[1], [1]]));
    table.end_turn();
    assert_eq!(json!([burning("ada"), burning("bo")]), json!([[], []]));
    assert_eq!(
        json!([table.value("ada", "grit"), table.value("bo", "grit")]),
        json!([5, 5])
    );
    table.replays();
}

#[test]
fn requirement_19_card_triggered_procedures() {
    let shelf = &Shelf::new();
    let book = |card: &str| {
        deck(
            &Value::Null,
            json!({
                "triggers": [
                    {
                        "id": "splash",
                        "card": card,
                        "enters": "spent",
                        "gives": [change("store", 2, json!({}))]
                    }
                ]
            }),
        )
    };
    let table = clauses::table(shelf, Value::Null, Dice::Own, book("spark"));
    table.play("bo", "commit-drop", &["Unspoken, 1 sun"]);
    assert_eq!(
        table.value("ada", "store"),
        5,
        "another card does not set it off"
    );
    table.play("ada", "commit-drop", &["Spark, 2 sun"]);
    assert_eq!(table.value("ada", "store"), 7);
    let any_card = clauses::table(
        shelf,
        Value::Null,
        Dice::Own,
        merged(book(""), json!({"name": "any"})),
    );
    any_card.play("bo", "commit-drop", &["Unspoken, 1 sun"]);
    assert_eq!(any_card.value("ada", "store"), 7);
}

fn tick() -> Value {
    json!({"id": "tick", "turns": 1, "gives": [{"do": "clock", "track": "tide", "by": 1}]})
}

fn table_row() -> Value {
    json!({
        "id": "finds",
        "label": "Finds",
        "dice": {"count": 1, "sides": 4},
        "rows": [
            {"from": 1, "to": 3, "label": "Coins", "gives": [change("coin", 2, json!({}))]},
            {
                "from": 4,
                "to": 4,
                "label": "The word",
                "gives": [{"do": "learn", "fact": "gate-word"}]
            }
        ]
    })
}

fn forage() -> Value {
    json!({"id": "forage", "label": "Forage", "gives": [{"do": "table", "table": "finds"}]})
}

fn world(way: Value) -> Value {
    json!({
        "climates": {"storm": {"label": "Storm"}, "dry": {"label": "Dry"}},
        "places": {
            "quay": {
                "name": "The quay",
                "climate": "dry",
                "connections": [merged(json!({"to": "tower"}), &way)]
            },
            "tower": {"name": "The tower", "climate": "storm"},
            "cellar": {"name": "The cellar"}
        }
    })
}

fn travel(way: &Value, journeys: Value) -> Value {
    json!({
        "journeys": merged(json!({"travel": {"start": "quay"}}), &journeys),
        "world": world(way.or(json!({})))
    })
}

#[test]
fn requirement_20_places_and_connections() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        Value::Null,
        Dice::Own,
        travel(&Value::Null, json!({})),
    );
    table.play("ada", "travel-quay-tower", &[]);
    assert_eq!(
        json!([
            table.panel("ada")["journey"]["place"]["name"],
            table.panel("bo")["journey"]["place"]["name"]
        ]),
        json!(["The tower", "The quay"])
    );
    for nowhere in ["travel-quay-cellar", "travel-quay-tower"] {
        table.refuses(|| table.play("ada", nowhere, &[]));
    }
    table.play("ada", "travel-tower-quay", &[]);
    let one_way = clauses::table(
        shelf,
        Value::Null,
        Dice::Own,
        merged(
            travel(&json!({"directed": true}), json!({})),
            json!({"name": "one-way"}),
        ),
    );
    one_way.play("ada", "travel-quay-tower", &[]);
    assert!(one_way.offer("ada", "travel-tower-quay").is_null());
    table.replays();
    clauses::reloaded(&table);
}

#[test]
fn requirement_20_travel_requirements() {
    let shelf = &Shelf::new();
    let way = json!({
        "cost": [{"resource": "coin", "amount": 2}],
        "needs": [{"is": "clock", "track": "tide", "at_least": 1}]
    });
    let table = clauses::table(
        shelf,
        Value::Null,
        Dice::Own,
        travel(&way, json!({"beats": [tick()]})),
    );
    table.refuses(|| table.play("ada", "travel-quay-tower", &[]));
    table.end_turn();
    table.play("ada", "travel-quay-tower", &[]);
    assert_eq!(
        json!([table.value("ada", "coin"), table.value("bo", "coin")]),
        json!([1, 3])
    );
    table.refuses(|| table.play("ada", "travel-tower-quay", &[]));
}

#[test]
fn requirement_20_environmental_modifiers() {
    let shelf = &Shelf::new();
    let listen = json!({
        "id": "listen",
        "label": "Listen",
        "check": roll(5, 6, &[]),
        "success": [change("coin", 1, json!({}))]
    });
    let gale = json!({"id": "storm", "bonuses": [{"to": "reward-listen", "by": -2}]});
    let look = json!({
        "id": "look",
        "label": "Look",
        "check": roll(5, 6, &[]),
        "success": [change("coin", 1, json!({}))]
    });
    let table = clauses::table(
        shelf,
        Value::Null,
        Dice::Faces(vec![5, 5, 5, 5]),
        travel(
            &Value::Null,
            json!({"climates": [gale], "rewards": [listen, look]}),
        ),
    );
    assert!(clauses::won(&table, "ada", "reward-listen"));
    table.play("ada", "travel-quay-tower", &[]);
    assert!(!(clauses::won(&table, "ada", "reward-listen")));
    assert!(
        clauses::won(&table, "ada", "reward-look"),
        "the gale drowns only listening"
    );
    assert!(
        clauses::won(&table, "bo", "reward-listen"),
        "bo is still on the quay"
    );
}

#[test]
fn requirement_20_climate_and_weather() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        Value::Null,
        Dice::Own,
        travel(
            &Value::Null,
            json!({
                "climates": [{"id": "storm", "each_turn": [change("grit", -1, json!({}))]}],
                "rewards": [
                    {
                        "id": "call",
                        "label": "Call the storm",
                        "gives": [{"do": "climate", "climate": "storm"}]
                    }
                ]
            }),
        ),
    );
    table.end_turn();
    assert_eq!(table.value("ada", "grit"), 6);
    table.play("ada", "reward-call", &[]);
    assert_eq!(table.panel("bo")["journey"]["climate"]["label"], "Storm");
    table.end_turn();
    assert_eq!(
        json!([
            table.value("ada", "grit"),
            table.value("bo", "grit"),
            table.value("ada", "coin")
        ]),
        json!([5, 5, 3])
    );
    clauses::reloaded(&table);
}

#[test]
fn requirement_20_conditions_and_durations() {
    let shelf = &Shelf::new();
    let book = |turns: i64| {
        json!({
            "statuses": [{"id": "wet", "each_turn": [change("grit", -1, json!({}))]}],
            "rewards": [
                {
                    "id": "wade",
                    "label": "Wade",
                    "gives": [{"do": "status", "status": "wet", "turns": turns}]
                }
            ]
        })
    };
    for (turns, grit) in [(2, 4), (3, 3)] {
        let table = clauses::table(
            shelf,
            book(turns),
            Dice::Own,
            json!({"name": format!("wet-{turns}")}),
        );
        table.play("ada", "reward-wade", &[]);
        for _ in 0..4 {
            table.end_turn();
            table.reload();
        }
        assert_eq!(
            json!([table.value("ada", "grit"), table.value("bo", "grit")]),
            json!([grit, 6])
        );
    }
}

#[test]
fn requirement_20_clocks_and_thresholds() {
    let shelf = &Shelf::new();
    let book = |at: i64, resets: bool| {
        json!({
            "beats": [tick()],
            "alarms": [
                {
                    "id": "flood",
                    "track": "tide",
                    "at": at,
                    "resets": resets,
                    "says": "Water.",
                    "gives": [change("store", -2, json!({}))]
                }
            ]
        })
    };
    let table = clauses::table(shelf, book(2, true), Dice::Own, json!({}));
    table.end_turn();
    assert_eq!(table.value("ada", "store"), 5);
    let rang = table.end_turn();
    assert_eq!(
        json!([table.value("ada", "store"), table.track("ada", "tide")]),
        json!([3, 0])
    );
    assert!(rang.to_string().contains("Water."));
    table.end_turn();
    table.end_turn();
    assert_eq!(table.value("ada", "store"), 1, "it fills again");
    let once = clauses::table(shelf, book(1, false), Dice::Own, json!({"name": "once"}));
    for _ in 0..3 {
        once.end_turn();
    }
    assert_eq!(
        json!([once.value("ada", "store"), once.track("ada", "tide")]),
        json!([3, 3]),
        "it rings once"
    );
    table.replays();
}

#[test]
fn requirement_20_preparatory_and_counted_actions() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        json!({
            "tokens": [{"id": "aim", "label": "Aim"}],
            "rewards": [
                {
                    "id": "steady",
                    "label": "Steady",
                    "gives": [{"do": "token", "token": "aim", "by": 1}]
                },
                {
                    "id": "loose",
                    "label": "Loose",
                    "limit": 1,
                    "needs": [{"is": "token", "token": "aim", "at_least": 2}],
                    "gives": [
                        {"do": "token", "token": "aim", "by": -2},
                        change("store", 3, json!({}))
                    ]
                }
            ]
        }),
        Dice::Own,
        json!({}),
    );
    table.play("ada", "reward-steady", &[]);
    table.refuses(|| table.play("ada", "reward-loose", &[]));
    table.play("ada", "reward-steady", &[]);
    table.reload();
    table.play("ada", "reward-loose", &[]);
    assert_eq!(
        json!([
            table.value("ada", "store"),
            table.panel("ada")["journey"].get_or("tokens", json!([]))
        ]),
        json!([8, []])
    );
    assert!(table.offer("ada", "reward-loose").is_null(), "counted once");
}

#[test]
fn requirement_20_scheduled_events() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        json!({
            "beats": [
                {
                    "id": "boat",
                    "label": "Boat",
                    "turns": 2,
                    "gives": [change("store", 1, json!({}))]
                },
                {
                    "id": "bell",
                    "label": "Bell",
                    "turns": 3,
                    "once": true,
                    "gives": [change("coin", 2, json!({"who": "party"}))]
                }
            ]
        }),
        Dice::Own,
        json!({}),
    );
    let mut seen = json!([]);
    for _ in 0..6 {
        table.end_turn();
        table.reload();
        seen.push(json!([
            table.value("ada", "store"),
            table.value("bo", "coin")
        ]));
    }
    assert_eq!(
        seen,
        json!([[5, 3], [6, 3], [6, 5], [7, 5], [7, 5], [8, 5]])
    );
    table.replays();
}

#[test]
fn requirement_20_random_tables() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        json!({"tables": [table_row()], "rewards": [forage()]}),
        Dice::Faces(vec![3, 1]),
        json!({}),
    );
    table.play("ada", "reward-forage", &[]);
    table.play("bo", "reward-forage", &[]);
    assert_eq!(
        json!([table.value("ada", "coin"), table.value("bo", "coin")]),
        json!([5, 5])
    );
    let mut gap = table_row();
    gap["rows"][0]["to"] = json!(2);
    denied(|| {
        publish(
            shelf,
            "gap",
            &journey_book(&json!({"tables": [gap], "rewards": [forage()]}), json!({})),
            json!({}),
        )
    });
    let seeded = clauses::table(
        shelf,
        json!({"tables": [table_row()], "rewards": [forage()]}),
        Dice::Own,
        json!({"name": "seeded"}),
    );
    for _ in 0..4 {
        seeded.play("ada", "reward-forage", &[]);
    }
    seeded.replays();
}

#[test]
fn requirement_20_table_result_consumers() {
    let shelf = &Shelf::new();
    let way = json!({"needs": [{"is": "fact", "fact": "gate-word"}]});
    let table = clauses::table(
        shelf,
        Value::Null,
        Dice::Faces(vec![1, 4]),
        travel(
            &way,
            json!({"tables": [table_row()], "rewards": [forage()]}),
        ),
    );
    table.play("ada", "reward-forage", &[]);
    table.refuses(|| table.play("ada", "travel-quay-tower", &[]));
    table.play("ada", "reward-forage", &[]);
    table.play("ada", "travel-quay-tower", &[]);
    assert_eq!(
        json!([
            table.value("ada", "coin"),
            table.panel("ada")["journey"]["place"]["name"]
        ]),
        json!([5, "The tower"])
    );
    table.refuses(|| table.play("bo", "travel-quay-tower", &[]));
}
