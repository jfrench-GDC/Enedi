//! P1A-12. Each remaining executable collection has to change a later play.
//!
//! The inventory in test_executable_fields.py still covers difficulty, an item
//! cost, a condition, a reaction allowance, a card effect, visibility, a clock
//! threshold, and a shared engine value. This file covers every rules collection
//! the editable schema marks executable. A refused action leaves the opening
//! state in place.

use serde_json::{json, Value};

use crate::table::*;

/// Rules collections the published authoring schema marks executable.
fn executable_fields() -> Value {
    let document = call("authoring_schema", json!([]));
    let rules = &document["$defs"]["Rules"]["properties"];
    list(
        rules
            .pairs()
            .iter()
            .filter(|(_, prop)| prop["x-enedi-role"] == "executable")
            .map(|(name, _)| name),
    )
}

fn blank() -> Value {
    json!({
        "format": "authoring_v2",
        "presentation": {
            "title": "Fields",
            "labels": {},
            "advice": ["Leave this."],
            "panels": []
        },
        "rules": {
            "owners": [
                {"id": "ada", "scope": "character"},
                {"id": "bo", "scope": "character"},
                {"id": "port", "scope": "location"},
                {"id": "lamp", "scope": "object"},
                {"id": "table", "scope": "global"}
            ],
            "fields": [
                {"id": "might", "owner": "ada", "initial": {"number": 2}},
                {"id": "other", "owner": "ada", "initial": {"number": 1}}
            ],
            "facts": [],
            "tracks": [{"id": "harm", "owner": "ada", "min": 0, "max": 6, "initial": 0}],
            "resources": [
                {"id": "oil", "owner": "ada", "min": 0, "max": 9, "initial": 2},
                {"id": "spare", "owner": "bo", "min": 0, "max": 9, "initial": 0}
            ],
            "dice": [
                {
                    "id": "coin",
                    "owner": "ada",
                    "faces": [
                        {"value": {"number": 2}, "weight": 1},
                        {"value": {"number": 4}, "weight": 1}
                    ]
                }
            ],
            "zones": [{"id": "hand", "owner": "ada", "visibility": "owner", "capacity": 2}],
            "cards": [],
            "decks": [
                {
                    "id": "kit",
                    "owner": "ada",
                    "zone": "ada.zone.hand",
                    "cards": ["lamp.template.blade"]
                }
            ],
            "object_types": [{"id": "weapon", "owner": "lamp", "fields": ["ada.field.might"]}],
            "templates": [
                {
                    "id": "blade",
                    "owner": "lamp",
                    "object_type": "lamp.type.weapon",
                    "abilities": [
                        {
                            "id": "swing",
                            "window": "action",
                            "costs": [],
                            "effects": [
                                {
                                    "op": "adjust",
                                    "account": "ada.track.harm",
                                    "delta": {"literal": 1}
                                }
                            ]
                        }
                    ]
                }
            ],
            "places": [],
            "connections": [],
            "climates": [],
            "conditions": [],
            "clocks": [],
            "tables": [],
            "values": [],
            "procedures": [],
            "actions": [],
            "seats": [
                {"id": "player", "owner": "ada", "role": "player"},
                {"id": "player", "owner": "bo", "role": "player"}
            ],
            "book_entries": [],
            "book_links": []
        }
    })
}

fn act(doc: &Value, steps: &Value, owner: &str, ident: &str, seat: &str, extra: Value) -> Value {
    let mut doc = doc.clone();
    let seat = if seat.is_empty() {
        &format!("{owner}.seat.player")
    } else {
        seat
    };
    let mut procedure = json!({
        "id": ident,
        "owner": owner,
        "access": "player",
        "automation_level": "automated",
        "steps": steps
    });
    procedure.update(&extra);
    doc["rules"]["procedures"].push(&procedure);
    doc["rules"]["actions"].push(json!({
        "id": ident,
        "owner": owner,
        "procedure": format!("{owner}.procedure.{ident}"),
        "seat": seat
    }));
    doc.clone()
}

fn command(seat: &str, action: &str, positions: &Value, extra: Value) -> Value {
    let mut case = json!({
        "seed": 1,
        "commands": [
            {
                "kind": "play",
                "seat": seat,
                "action": action,
                "positions": positions.or(json!([]))
            }
        ]
    });
    case.update(&extra);
    case.clone()
}

fn harm(amount: i64) -> Value {
    json!({
        "op": "effect",
        "effect": {"op": "adjust", "account": "ada.track.harm", "delta": {"literal": amount}}
    })
}

fn check(against: &Value) -> Value {
    json!({
        "op": "check",
        "die": "ada.die.coin",
        "against": against,
        "capture": "roll",
        "output": "ok"
    })
}

fn swing() -> Value {
    json!({"op": "invoke", "ability": "lamp.template.blade.ability.swing", "window": "action"})
}

fn owners() -> Value {
    let doc = |scope: &str| {
        let mut body = blank();
        body["rules"]["owners"][0]["scope"] = json!(scope);
        act(&body, &json!([harm(1)]), "ada", "act", "", json!({}))
    };
    json!([
        "owners",
        doc("character"),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({})),
        doc("object"),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({}))
    ])
}

fn fields_of() -> Value {
    let doc = |number: i64| {
        let mut body = blank();
        body["rules"]["fields"][0]["initial"]["number"] = json!(number);
        act(
            &body,
            &json!([check(&json!({"read": "ada.field.might"}))]),
            "ada",
            "act",
            "",
            json!({}),
        )
    };
    let case = command("ada.seat.player", "ada.action.act", &json!([1]), json!({}));
    json!(["fields", doc(2), case, doc(3), case.clone()])
}

fn facts() -> Value {
    let doc = |owner: &str| {
        let mut body = blank();
        body["rules"]["facts"] = json!([{"id": "chart", "owner": owner}]);
        act(
            &body,
            &json!([harm(1)]),
            "ada",
            "act",
            "",
            json!({"available": {"kind": "fact", "fact": format!("{owner}.fact.chart")}}),
        )
    };
    json!([
        "facts",
        doc("ada"),
        command(
            "ada.seat.player",
            "ada.action.act",
            &Value::Null,
            json!({"facts": ["ada.fact.chart"]})
        ),
        doc("bo"),
        command(
            "ada.seat.player",
            "ada.action.act",
            &Value::Null,
            json!({"facts": ["bo.fact.chart"]})
        )
    ])
}

fn tracks() -> Value {
    let doc = |maximum: i64| {
        let mut body = blank();
        body["rules"]["tracks"][0]["max"] = json!(maximum);
        act(&body, &json!([harm(1)]), "ada", "act", "", json!({}))
    };
    json!([
        "tracks",
        doc(6),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({})),
        doc(0),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({}))
    ])
}

fn resources() -> Value {
    let doc = |initial: i64| {
        let mut body = blank();
        body["rules"]["resources"][0]["initial"] = json!(initial);
        act(
            &body,
            &json!([harm(1)]),
            "ada",
            "act",
            "",
            json!({"costs": [{"account": "ada.resource.oil", "amount": {"literal": 1}}]}),
        )
    };
    json!([
        "resources",
        doc(2),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({})),
        doc(0),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({}))
    ])
}

fn dice() -> Value {
    let doc = |face: i64| {
        let mut body = blank();
        body["rules"]["dice"][0]["faces"] = json!([{"value": {"number": face}, "weight": 1}]);
        act(
            &body,
            &json!([check(&json!({"literal": 4}))]),
            "ada",
            "act",
            "",
            json!({}),
        )
    };
    let case = command("ada.seat.player", "ada.action.act", &json!([1]), json!({}));
    json!(["dice", doc(4), case, doc(1), case.clone()])
}

fn cards_of() -> Value {
    let doc = |icons: i64| {
        let mut body = blank();
        body["rules"]["cards"] = json!([
            {"id": "notes", "owner": "ada", "label": "Notes", "icons": {"scroll": icons}}
        ]);
        act(
            &body,
            &json!([
                {
                    "op": "effect",
                    "effect": {
                        "op": "adjust",
                        "account": "ada.track.harm",
                        "delta": {"read": "ada.card.notes", "reading": "icons", "at": "scroll"}
                    }
                }
            ]),
            "ada",
            "act",
            "",
            json!({}),
        )
    };
    json!([
        "cards",
        doc(2),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({})),
        doc(0),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({}))
    ])
}

fn zones() -> Value {
    let doc = |visibility: &str| {
        let mut body = blank();
        body["rules"]["zones"][0]["visibility"] = json!(visibility);
        act(
            &body,
            &json!([swing()]),
            "bo",
            "draw",
            "bo.seat.player",
            json!({}),
        )
    };
    let case = command("bo.seat.player", "bo.action.draw", &Value::Null, json!({}));
    json!(["zones", doc("public"), case, doc("owner"), case.clone()])
}

fn decks() -> Value {
    let doc = |cards: &Value| {
        let mut body = blank();
        body["rules"]["decks"][0]["cards"] = cards.clone();
        act(&body, &json!([swing()]), "ada", "act", "", json!({}))
    };
    json!([
        "decks",
        doc(&json!(["lamp.template.blade"])),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({})),
        doc(&json!([])),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({}))
    ])
}

fn object_types() -> Value {
    let doc = |fields: &Value| {
        let mut body = blank();
        body["rules"]["object_types"][0]["fields"] = fields.clone();
        body["rules"]["templates"][0]["abilities"][0]["effects"] = json!([
            {"op": "adjust", "account": "ada.track.harm", "delta": {"read": "ada.field.might"}}
        ]);
        act(&body, &json!([swing()]), "ada", "act", "", json!({}))
    };
    json!([
        "object_types",
        doc(&json!(["ada.field.might"])),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({})),
        doc(&json!(["ada.field.other"])),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({}))
    ])
}

fn templates() -> Value {
    let doc = |amount: i64| {
        let mut body = blank();
        body["rules"]["templates"][0]["abilities"][0]["effects"][0]["delta"] =
            json!({"literal": amount});
        act(&body, &json!([swing()]), "ada", "act", "", json!({}))
    };
    json!([
        "templates",
        doc(1),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({})),
        doc(3),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({}))
    ])
}

fn road(amount: i64, cost: i64) -> Value {
    let mut body = blank();
    body["rules"]["places"] = json!([
        {"id": "pier", "owner": "port", "on_enter": []},
        {
            "id": "ship",
            "owner": "port",
            "on_enter": if amount != 0 { json!([
                {"op": "adjust", "account": "ada.track.harm", "delta": {"literal": amount}}
            ]) } else { json!([]) }
        }
    ]);
    let mut costs = json!([]);
    if cost != 0 {
        costs = json!([{"account": "ada.resource.oil", "amount": {"literal": cost}}]);
    }
    body["rules"]["connections"] = json!([
        {
            "id": "board",
            "owner": "port",
            "from": "port.place.pier",
            "to": "port.place.ship",
            "costs": costs
        }
    ]);
    act(
        &body,
        &json!([{"op": "travel", "connection": "port.connection.board"}]),
        "ada",
        "act",
        "",
        json!({}),
    )
}

fn places() -> Value {
    let case = command(
        "ada.seat.player",
        "ada.action.act",
        &Value::Null,
        json!({"locations": {"ada": "port.place.pier"}}),
    );
    json!(["places", road(1, 0), case, road(3, 0), case.clone()])
}

fn connections() -> Value {
    let case = command(
        "ada.seat.player",
        "ada.action.act",
        &Value::Null,
        json!({"locations": {"ada": "port.place.pier"}}),
    );
    json!(["connections", road(0, 1), case, road(0, 5), case.clone()])
}

fn climates() -> Value {
    let doc = |delta: i64| {
        let mut body = blank();
        body["rules"]["climates"] = json!([
            {
                "id": "fog",
                "owner": "port",
                "modifiers": [{"target": "ada.field.might", "delta": {"literal": delta}}]
            }
        ]);
        act(
            &body,
            &json!([check(&json!({"read": "ada.field.might"}))]),
            "ada",
            "act",
            "",
            json!({}),
        )
    };
    let case = command(
        "ada.seat.player",
        "ada.action.act",
        &json!([1]),
        json!({"climates": ["port.climate.fog"]}),
    );
    json!(["climates", doc(0), case, doc(1), case.clone()])
}

fn conditions() -> Value {
    let doc = |delta: i64| {
        let mut body = blank();
        body["rules"]["conditions"] = json!([
            {
                "id": "hurt",
                "owner": "ada",
                "modifiers": [{"target": "ada.field.might", "delta": {"literal": delta}}],
                "turns": 1
            }
        ]);
        act(
            &body,
            &json!([
                {"op": "effect", "effect": {"op": "apply", "condition": "ada.condition.hurt"}},
                check(&json!({"read": "ada.field.might"}))
            ]),
            "ada",
            "act",
            "",
            json!({}),
        )
    };
    let case = command("ada.seat.player", "ada.action.act", &json!([1]), json!({}));
    json!(["conditions", doc(0), case, doc(2), case.clone()])
}

fn clocks() -> Value {
    let doc = |segments: i64| {
        let mut body = blank();
        body["rules"]["clocks"] = json!([
            {
                "id": "tide",
                "owner": "port",
                "segments": segments,
                "complete": [
                    {"op": "adjust", "account": "ada.track.harm", "delta": {"literal": 1}}
                ]
            }
        ]);
        act(
            &body,
            &json!([{"op": "tick", "clock": "port.clock.tide", "amount": {"literal": 1}}]),
            "ada",
            "act",
            "",
            json!({}),
        )
    };
    json!([
        "clocks",
        doc(1),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({})),
        doc(2),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({}))
    ])
}

fn tables() -> Value {
    let doc = |text: &str| {
        let mut body = blank();
        body["rules"]["tables"] = json!([
            {
                "id": "odds",
                "owner": "port",
                "min": 1,
                "max": 1,
                "rows": [{"low": 1, "high": 1, "result": {"text": text}}]
            }
        ]);
        act(
            &body,
            &json!([{"op": "lookup", "table": "port.table.odds", "input": {"literal": 1}}]),
            "ada",
            "act",
            "",
            json!({}),
        )
    };
    json!([
        "tables",
        doc("even"),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({})),
        doc("odd"),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({}))
    ])
}

fn values() -> Value {
    let doc = |number: i64| {
        let mut body = blank();
        body["rules"]["values"] =
            json!([{"id": "bonus", "owner": "ada", "initial": {"number": number}}]);
        act(
            &body,
            &json!([check(&json!({"read": "ada.value.bonus"}))]),
            "ada",
            "act",
            "",
            json!({}),
        )
    };
    let case = command("ada.seat.player", "ada.action.act", &json!([1]), json!({}));
    json!(["values", doc(2), case, doc(4), case.clone()])
}

fn procedures() -> Value {
    json!([
        "procedures",
        act(&blank(), &json!([harm(1)]), "ada", "act", "", json!({})),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({})),
        act(&blank(), &json!([harm(3)]), "ada", "act", "", json!({})),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({}))
    ])
}

fn actions() -> Value {
    let doc = |target: &str| {
        let small = act(&blank(), &json!([harm(1)]), "ada", "small", "", json!({}));
        let mut body = act(&small, &json!([harm(3)]), "ada", "large", "", json!({}));
        body["rules"]["actions"] = json!([
            {
                "id": "act",
                "owner": "ada",
                "procedure": format!("ada.procedure.{target}"),
                "seat": "ada.seat.player"
            }
        ]);
        body.clone()
    };
    let case = command("ada.seat.player", "ada.action.act", &Value::Null, json!({}));
    json!(["actions", doc("small"), case, doc("large"), case.clone()])
}

fn seats() -> Value {
    let doc = |seat_id: &str| {
        let mut body = blank();
        body["rules"]["seats"][0]["id"] = json!(seat_id);
        act(
            &body,
            &json!([harm(1)]),
            "ada",
            "act",
            &format!("ada.seat.{seat_id}"),
            json!({}),
        )
    };
    json!([
        "seats",
        doc("player"),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({})),
        doc("hero"),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({}))
    ])
}

fn book_entries() -> Value {
    let doc = |chapter: &str| {
        let mut body = blank();
        body["rules"]["book_entries"] = json!([{"chapter": chapter, "id": "act"}]);
        body["rules"]["book_links"] =
            json!([{"procedure": "ada.procedure.act", "chapter": chapter, "entry": "act"}]);
        act(&body, &json!([harm(1)]), "ada", "act", "", json!({}))
    };
    json!([
        "book_entries",
        doc("play"),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({})),
        doc("gm"),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({}))
    ])
}

fn book_links() -> Value {
    let doc = |linked: bool| {
        let mut body = blank();
        body["rules"]["book_entries"] = json!([{"chapter": "gm", "id": "act"}]);
        if linked {
            body["rules"]["book_links"] =
                json!([{"procedure": "ada.procedure.act", "chapter": "gm", "entry": "act"}]);
        }
        act(&body, &json!([harm(1)]), "ada", "act", "", json!({}))
    };
    json!([
        "book_links",
        doc(false),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({})),
        doc(true),
        command("ada.seat.player", "ada.action.act", &Value::Null, json!({}))
    ])
}

fn scenarios() -> Value {
    let built = json!([
        owners(),
        fields_of(),
        facts(),
        tracks(),
        resources(),
        dice(),
        cards_of(),
        zones(),
        decks(),
        object_types(),
        templates(),
        places(),
        connections(),
        climates(),
        conditions(),
        clocks(),
        tables(),
        values(),
        procedures(),
        actions(),
        seats(),
        book_entries(),
        book_links()
    ]);
    built.clone()
}

fn play(doc: &Value, case: &Value) -> Value {
    call("rehearse", json!([doc, case]))["receipts"][0].clone()
}

fn signature(receipt: &Value) -> Value {
    let trace = receipt["trace"].or(json!([]));
    json!([
        receipt["accepted"],
        receipt["reason"],
        receipt["state"]["balances"],
        receipt["state"]["locations"].or(json!({})),
        receipt["outputs"].or(json!({})),
        list(
            trace
                .rows()
                .iter()
                .filter(|event| event.has("result"))
                .map(|event| &event["result"])
        ),
        list(
            trace
                .rows()
                .iter()
                .filter(|event| event.has("book"))
                .map(|event| &event["book"])
        )
    ])
}

fn opening(doc: &Value) -> Value {
    let mut balances = json!({});
    for (kind, rows) in [
        ("track", doc["rules"]["tracks"].clone()),
        ("resource", doc["rules"]["resources"].clone()),
    ] {
        for row in rows.rows() {
            balances[format!("{}.{kind}.{}", text(&row["owner"]), text(&row["id"]))] =
                row["initial"].clone();
        }
    }
    balances.clone()
}

/// Stop after the authored effect so the author store can reopen the same play.
fn with_choice(doc: &Value, case: &Value) -> Value {
    let mut doc = doc.clone();
    let played = &case["commands"][0];
    let named = |row: &&Value| {
        format!("{}.action.{}", row["owner"].s(), row["id"].s()) == played["action"].s()
    };
    let action = doc["rules"]["actions"].rows().iter().find(named).unwrap();
    let procedure = action["procedure"].s().to_string();
    let (owner, name) = procedure.split_once(".procedure.").unwrap();
    let mut procedures = doc["rules"]["procedures"].rows_mut().iter_mut();
    let procedure = procedures
        .find(|row| row["owner"] == owner && row["id"] == name)
        .unwrap();
    procedure["steps"].push(json!({
        "op": "choice",
        "seat": played["seat"],
        "prompt": "Note it?",
        "options": [
            {"id": "yes", "label": "Yes", "effects": []},
            {"id": "no", "label": "No", "effects": []}
        ]
    }));
    doc
}

/// P1A-12. Mutating the field changes a later play, and a refusal keeps state.
#[test]
fn each_authored_field_changes_play() {
    let mut shown = json!({});
    for row in scenarios().rows() {
        let left = play(&row[1], &row[2]);
        let right = play(&row[3], &row[4]);
        shown[row[0].s()] = json!([signature(&left), signature(&right)]);
        assert_ne!(shown[row[0].s()][0], shown[row[0].s()][1], "{}", row[0]);
        for (doc, case, receipt) in [
            (row[1].clone(), row[2].clone(), left.clone()),
            (row[3].clone(), row[4].clone(), right.clone()),
        ] {
            if receipt.on("accepted") {
                continue;
            }
            assert_eq!(receipt["state"]["balances"], opening(&doc), "{}", row[0]);
            if case.has("locations") {
                assert_eq!(
                    receipt["state"]["locations"], case["locations"],
                    "{}",
                    row[0]
                );
            }
        }
    }
    assert_eq!(set(shown.pairs().keys()), set(executable_fields().rows()));
}

/// P1A-12. An unrelated consumer is unchanged, and advice stays presentation.
#[test]
fn an_unrelated_play_stays_when_a_field_changes() {
    let document = |might: i64, scope: &str, advice: &str| {
        let mut body = blank();
        body["presentation"]["advice"] = json!([advice]);
        body["rules"]["owners"][0]["scope"] = json!(scope);
        body["rules"]["fields"][0]["initial"]["number"] = json!(might);
        body = act(
            &body,
            &json!([check(&json!({"read": "ada.field.might"}))]),
            "ada",
            "search",
            "",
            json!({}),
        );
        body = act(
            &body,
            &json!([check(&json!({"literal": 1}))]),
            "ada",
            "glance",
            "",
            json!({}),
        );
        body = act(
            &body,
            &json!([harm_for("bo.resource.spare")]),
            "bo",
            "keep",
            "bo.seat.player",
            json!({}),
        );
        body
    };

    let low = document(2, "character", "Leave this.");
    let high = document(5, "character", "Leave this.");
    let search = command(
        "ada.seat.player",
        "ada.action.search",
        &json!([1]),
        json!({}),
    );
    let glance = command(
        "ada.seat.player",
        "ada.action.glance",
        &json!([2]),
        json!({}),
    );
    let keep = command("bo.seat.player", "bo.action.keep", &Value::Null, json!({}));
    assert!(play(&low, &search)["outputs"].on("ok"));
    assert!(play(&high, &search)["outputs"].off("ok"));
    assert_eq!(
        play(&low, &glance)["outputs"],
        play(&high, &glance)["outputs"]
    );
    assert!(play(&high, &glance)["outputs"].on("ok"));

    let noted = document(2, "character", "Look in the hall.");
    assert_eq!(
        call("author", json!([low]))["digest"],
        call("author", json!([noted]))["digest"]
    );
    assert_eq!(
        play(&low, &search)["outputs"],
        play(&noted, &search)["outputs"]
    );
    assert_eq!(
        play(&low, &glance)["outputs"],
        play(&noted, &glance)["outputs"]
    );

    let blocked = document(2, "object", "Leave this.");
    let refused = play(&blocked, &search);
    assert!(refused.off("accepted"));
    assert_eq!(refused["state"]["balances"], opening(&blocked));
    assert_eq!(
        play(&blocked, &keep)["state"]["balances"]["bo.resource.spare"],
        1
    );
    assert_eq!(
        play(&low, &keep)["state"]["balances"]["bo.resource.spare"],
        1
    );
}

/// P1A-12. The edit survives save and reload and still changes play.
#[test]
fn an_authored_field_survives_save_and_reopen() {
    let shelf = &Shelf::new();
    for row in scenarios().rows() {
        let left = play(&row[1], &row[2]);
        let right = play(&row[3], &row[4]);
        assert_ne!(signature(&left), signature(&right), "{}", row[0]);
        for (label, doc, case, direct) in [
            ("left", row[1].clone(), row[2].clone(), left.clone()),
            ("right", row[3].clone(), row[4].clone(), right.clone()),
        ] {
            let saved = reopen(
                &shelf.path().join(format!("{}-{label}.json", text(&row[0]))),
                &doc,
                &case,
                &direct,
            );
            assert_eq!(
                signature(&saved),
                signature(&direct),
                "{} {label}",
                text(&row[0])
            );
        }
    }
}

/// Save the book and what was played, open both again, and finish the play.
fn reopen(path: &std::path::Path, doc: &Value, case: &Value, direct: &Value) -> Value {
    let waits = &direct["accepted"];
    let stored = json!({
        "document": if waits.truthy() { with_choice(doc, case) } else { doc.clone() },
        "case": case
    });
    std::fs::write(path, stored.to_string()).unwrap();
    let mut kept = read_json(path);
    let opened = play(&kept["document"], &kept["case"]);
    assert_eq!(opened, play(&stored["document"], &stored["case"]));
    if !waits.truthy() {
        assert!(opened.off("accepted"));
        return opened.clone();
    }
    assert_eq!(opened["pending"]["prompt"], "Note it?");
    let seat = &case["commands"][0]["seat"];
    kept["case"]["commands"]
        .push(json!({"kind": "answer", "seat": seat, "ticket": 1, "option": "yes"}));
    call("rehearse", json!([kept["document"], kept["case"]]))["receipts"]
        .rows()
        .last()
        .unwrap()
        .clone()
}

fn harm_for(account: &str) -> Value {
    json!({
        "op": "effect",
        "effect": {"op": "adjust", "account": account, "delta": {"literal": 1}}
    })
}
