use enedi_core::executor::apply_command;
use enedi_core::migration::import_checks;
use enedi_core::offers::offers;
use serde_json::{json, Value};

fn submit(session: &str, command: &str) -> Result<String, String> {
    let mut value: Value = serde_json::from_str(command).unwrap();
    value
        .as_object_mut()
        .unwrap()
        .entry("schema")
        .or_insert(json!(1));
    apply_command(session, &value.to_string())
}

fn document() -> Value {
    json!({
        "version": 1,
        "revision": "scene-target",
        "resources": [{
            "id": "effort", "label": "Effort", "min": 0, "max": 3, "initial": 2,
            "owner": "personal"
        }],
        "tracks": [{
            "id": "resolve", "label": "Resolve", "min": 0, "max": 3, "initial": 2,
            "owner": "personal", "other_write": true
        }, {
            "id": "alarm", "label": "Alarm", "min": 0, "max": 4, "initial": 0
        }],
        "zones": [{
            "id": "hand", "initial": ["lantern_notes"],
            "owner": "personal", "visibility": "owner",
            "opposed_icons": ["scroll"]
        }, {
            "id": "spent", "initial": [],
            "owner": "personal", "visibility": "owner"
        }],
        "cards": [{
            "id": "lantern_notes", "label": "Lantern Notes",
            "icons": {"scroll": 2, "tentacle": 1}
        }, {
            "id": "tangled_mark", "label": "Tangled Mark",
            "icons": {"scroll": 1, "tentacle": 2}
        }],
        "procedures": [{
            "id": "interpret",
            "label": "Interpret the mark",
            "player_action": true,
            "target": "other_actor",
            "cost": [{"resource": "effort", "amount": 1}],
            "steps": [
                {"op": "move", "card": "lantern_notes", "from": "hand", "to": "spent"},
                {"op": "compare", "as": "margin",
                 "left": {"ref": "card.lantern_notes", "reading": "icons", "at": {"lit": "scroll"}},
                 "right": {"ref": "aim.zone.hand", "reading": "icons", "at": {"lit": "scroll"}}},
                {"op": "branch", "when": {"calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}]},
                 "then": [{"op": "advance", "track": "resolve", "amount": -1, "target": "other"}]},
                {"op": "commit"}
            ]
        }, {
            "id": "rest",
            "label": "Rest",
            "player_action": true,
            "steps": [{"op": "adjust", "resource": "effort", "amount": {"lit": 1}}]
        }]
    })
}

fn view(extra: Value) -> Value {
    let mut body = json!({
        "actor": "ada",
        "kind": "pc",
        "present": true,
        "alive": true,
        "ended": false,
        "location": "archive",
        "seats": [
            {"id": "ada", "name": "Ada", "kind": "pc", "alive": true, "location": "archive", "hidden": false},
            {"id": "bo", "name": "Bo", "kind": "pc", "alive": true, "location": "archive", "hidden": false}
        ],
        "scene_actors": [
            {"id": "ada", "name": "Ada", "kind": "pc", "alive": true, "location": "archive", "hidden": false},
            {"id": "bo", "name": "Bo", "kind": "pc", "alive": true, "location": "archive", "hidden": false},
            {"id": "mark", "name": "Tangled Mark", "kind": "npc", "alive": true, "location": "archive", "hidden": false}
        ],
        "procedures": document()["procedures"],
        "resources": {"effort": document()["resources"][0]},
        "tracks": {
            "resolve": document()["tracks"][0],
            "alarm": document()["tracks"][1]
        },
        "zones": {
            "ada/hand": ["lantern_notes"],
            "ada/spent": [],
            "bo/hand": ["lantern_notes"],
            "bo/spent": [],
            "mark/hand": ["tangled_mark"],
            "mark/spent": []
        },
        "zone_meta": document()["zones"],
        "cards": document()["cards"],
        "values": {
            "[\"ada\", \"effort\"]": 2,
            "[\"bo\", \"effort\"]": 2,
            "[\"track\", \"ada\", \"resolve\"]": 2,
            "[\"track\", \"mark\", \"resolve\"]": 2,
            "[\"track\", \"alarm\"]": 0
        },
        "profile": {},
        "known_facts": [],
        "scenario_facts": [],
        "done_procs": []
    });
    if let Some(map) = extra.as_object() {
        for (key, value) in map {
            body[key] = value.clone();
        }
    }
    body
}

fn session(zones: Value) -> String {
    json!({
        "document": document(),
        "zones": zones,
        "values": {
            "[\"ada\", \"effort\"]": 2,
            "[\"track\", \"ada\", \"resolve\"]": 2,
            "[\"track\", \"mark\", \"resolve\"]": 2,
            "[\"track\", \"alarm\"]": 0
        }
    })
    .to_string()
}

fn play(session: &str, target: &str, view: &Value) -> Result<Value, String> {
    let out = submit(
        session,
        &json!({
            "id": "interpret-1",
            "type": "play",
            "procedure": "interpret",
            "actor": "ada",
            "target": target,
            "inputs": {},
            "view": view
        })
        .to_string(),
    )?;
    Ok(serde_json::from_str(&out).unwrap())
}

#[test]
fn a_scene_target_reads_only_the_permitted_icon_total_and_writes_that_track() {
    let opening = session(json!({
        "ada/hand": ["lantern_notes"],
        "ada/spent": [],
        "mark/hand": ["tangled_mark"],
        "mark/spent": []
    }));
    let offered: Value =
        serde_json::from_str(&offers(&view(json!({})).to_string()).unwrap()).unwrap();
    let interpret = offered["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "interpret")
        .unwrap();
    assert_eq!(interpret["target"], "other");
    let targets: Vec<&str> = interpret["targets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap())
        .collect();
    assert!(targets.contains(&"mark"), "{targets:?}");
    assert!(targets.contains(&"bo"), "{targets:?}");
    let rest = offered["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "rest")
        .unwrap();
    assert_eq!(rest["target"], "self");
    assert_eq!(rest["targets"], json!([]));

    let won = play(&opening, "mark", &view(json!({}))).expect("win");
    assert_eq!(won["status"], "completed");
    assert_eq!(won["session"]["zones"]["ada/hand"], json!([]));
    assert_eq!(
        won["session"]["zones"]["ada/spent"],
        json!(["lantern_notes"])
    );
    assert_eq!(
        won["session"]["zones"]["mark/hand"],
        json!(["tangled_mark"])
    );
    assert_eq!(
        won["session"]["values"]["[\"track\", \"mark\", \"resolve\"]"],
        1
    );
    assert_eq!(
        won["session"]["values"]["[\"track\", \"ada\", \"resolve\"]"],
        2
    );
    assert_eq!(won["session"]["values"]["[\"track\", \"alarm\"]"], 0);
    assert_eq!(won["session"]["values"]["[\"ada\", \"effort\"]"], 1);
}

#[test]
fn a_denied_or_hidden_target_leaves_the_piles_and_tracks_unchanged() {
    let opening = session(json!({
        "ada/hand": ["lantern_notes"],
        "ada/spent": [],
        "mark/hand": ["tangled_mark"],
        "mark/spent": []
    }));
    let before: Value = serde_json::from_str(&opening).unwrap();
    let hidden = view(json!({
        "scene_actors": [
            {"id": "ada", "name": "Ada", "kind": "pc", "alive": true, "location": "archive", "hidden": false},
            {"id": "mark", "name": "Tangled Mark", "kind": "npc", "alive": true, "location": "archive", "hidden": true}
        ]
    }));
    let err = play(&opening, "mark", &hidden).expect_err("hidden");
    assert!(err.contains("No available target"), "{err}");
    let away = view(json!({
        "scene_actors": [
            {"id": "ada", "name": "Ada", "kind": "pc", "alive": true, "location": "archive", "hidden": false},
            {"id": "mark", "name": "Tangled Mark", "kind": "npc", "alive": true, "location": "stacks", "hidden": false}
        ]
    }));
    let err = play(&opening, "mark", &away).expect_err("away");
    assert!(err.contains("No available target"), "{err}");
    let after: Value = serde_json::from_str(&opening).unwrap();
    assert_eq!(after["zones"], before["zones"]);
    assert_eq!(after["values"], before["values"]);
}

#[test]
fn an_unlisted_icon_or_a_shared_pile_is_not_an_opposed_read() {
    let mut doc = document();
    doc["procedures"][0]["steps"][1]["right"]["at"] = json!({"lit": "tentacle"});
    let opening = json!({
        "document": doc,
        "zones": {
            "ada/hand": ["lantern_notes"],
            "ada/spent": [],
            "mark/hand": ["tangled_mark"],
            "opposition": ["tangled_mark"]
        },
        "values": {
            "[\"ada\", \"effort\"]": 2,
            "[\"track\", \"mark\", \"resolve\"]": 2
        }
    })
    .to_string();
    let err = play(&opening, "mark", &view(json!({}))).expect_err("unlisted icon");
    assert!(err.contains("No available target"), "{err}");

    let mut shared = document();
    shared["zones"][0]["opposed_icons"] = json!([]);
    let opening = json!({
        "document": shared,
        "zones": {
            "ada/hand": ["lantern_notes"],
            "ada/spent": [],
            "opposition": ["tangled_mark"]
        },
        "values": {
            "[\"ada\", \"effort\"]": 2,
            "[\"track\", \"mark\", \"resolve\"]": 2
        }
    })
    .to_string();
    let err = play(&opening, "mark", &view(json!({}))).expect_err("no opposed icons");
    assert!(err.contains("No available target"), "{err}");
}

#[test]
fn renamed_keys_keep_the_same_scene_permissions() {
    let mut doc = document();
    doc["zones"][0]["id"] = json!("grip");
    doc["zones"][1]["id"] = json!("used");
    doc["tracks"][0]["id"] = json!("nerve");
    doc["procedures"][0]["steps"][0]["from"] = json!("grip");
    doc["procedures"][0]["steps"][0]["to"] = json!("used");
    doc["procedures"][0]["steps"][1]["right"]["ref"] = json!("aim.zone.grip");
    doc["procedures"][0]["steps"][2]["then"][0]["track"] = json!("nerve");
    let opening = json!({
        "document": doc,
        "zones": {
            "ada/grip": ["lantern_notes"],
            "ada/used": [],
            "mark/grip": ["tangled_mark"],
            "mark/used": []
        },
        "values": {
            "[\"ada\", \"effort\"]": 2,
            "[\"track\", \"ada\", \"nerve\"]": 2,
            "[\"track\", \"mark\", \"nerve\"]": 2
        }
    })
    .to_string();
    let mut shown = view(json!({}));
    shown["procedures"] = doc["procedures"].clone();
    shown["tracks"] = json!({"nerve": doc["tracks"][0], "alarm": doc["tracks"][1]});
    shown["zone_meta"] = doc["zones"].clone();
    shown["zones"] = json!({
        "ada/grip": ["lantern_notes"],
        "ada/used": [],
        "mark/grip": ["tangled_mark"]
    });
    shown["values"] = json!({
        "[\"ada\", \"effort\"]": 2,
        "[\"track\", \"ada\", \"nerve\"]": 2,
        "[\"track\", \"mark\", \"nerve\"]": 2
    });
    let won = play(&opening, "mark", &shown).expect("renamed");
    assert_eq!(
        won["session"]["values"]["[\"track\", \"mark\", \"nerve\"]"],
        1
    );
    assert_eq!(
        won["session"]["zones"]["mark/grip"],
        json!(["tangled_mark"])
    );
}

#[test]
fn a_personal_pile_starts_each_actor_from_the_authored_map() {
    let doc = json!({
        "version": 1,
        "revision": "starts",
        "zones": [{
            "id": "hand", "initial": ["lantern_notes"],
            "owner": "personal", "visibility": "owner",
            "opposed_icons": ["scroll"],
            "starts": {"ada": ["lantern_notes"], "mark": ["tangled_mark"]}
        }],
        "cards": [
            {"id": "lantern_notes", "icons": {"scroll": 2}},
            {"id": "tangled_mark", "icons": {"scroll": 1}}
        ],
        "procedures": [{
            "id": "rest", "label": "Rest", "player_action": true,
            "steps": [{"op": "adjust", "resource": "effort", "amount": {"lit": 1}}]
        }],
        "resources": [{
            "id": "effort", "label": "Effort", "min": 0, "max": 3, "initial": 2,
            "owner": "personal"
        }]
    });
    let mut zones = serde_json::Map::new();
    enedi_core::piles::seed_personal(&doc, &mut zones, "ada");
    enedi_core::piles::seed_personal(&doc, &mut zones, "mark");
    assert_eq!(zones["ada/hand"], json!(["lantern_notes"]));
    assert_eq!(zones["mark/hand"], json!(["tangled_mark"]));
}

#[test]
fn import_accepts_compare_and_set_and_refuses_a_shared_opposed_pile() {
    let imported = import_checks(&json!({
        "family": "blank",
        "sheet": "written",
        "name": "Scene",
        "procedures": {
            "version": 1,
            "revision": "1",
            "resources": [{
                "id": "effort", "label": "Effort", "min": 0, "max": 3, "initial": 2,
                "owner": "personal"
            }],
            "tracks": [{
                "id": "resolve", "label": "Resolve", "min": 0, "max": 3, "initial": 2,
                "owner": "personal", "other_write": true
            }],
            "zones": [{
                "id": "hand", "initial": ["lantern_notes"],
                "owner": "personal", "visibility": "owner",
                "opposed_icons": ["scroll"],
                "starts": {"ada": ["lantern_notes"], "mark": ["tangled_mark"]}
            }, {
                "id": "spent", "initial": [],
                "owner": "personal", "visibility": "owner"
            }],
            "cards": [{"id": "lantern_notes", "icons": {"scroll": 2}}],
            "procedures": [{
                "id": "interpret",
                "label": "Interpret",
                "player_action": true,
                "target": "other_actor",
                "outputs": [
                    {"name": "margin", "type": "number"},
                    {"name": "success", "type": "boolean"}
                ],
                "steps": [
                    {"op": "move", "card": "lantern_notes", "from": "hand", "to": "spent"},
                    {"op": "compare", "as": "margin",
                     "left": {"ref": "card.lantern_notes", "reading": "icons", "at": {"lit": "scroll"}},
                     "right": {"ref": "aim.zone.hand", "reading": "icons", "at": {"lit": "scroll"}}},
                    {"op": "set", "name": "success", "type": "boolean",
                     "value": {"calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}]}},
                    {"op": "branch", "when": {"ref": "success"},
                     "then": [{"op": "advance", "track": "resolve", "amount": {"lit": -1}, "target": "other"}]}
                ]
            }]
        }
    }))
    .expect("compare import");
    let steps = &imported["draft"]["rules"]["procedures"][0]["steps"];
    assert_eq!(steps[1]["name"], "margin");
    assert_eq!(steps[2]["name"], "success");
    assert_eq!(
        imported["draft"]["rules"]["zones"][0]["starts"]["mark"],
        json!(["tangled_mark"])
    );
    let survey = import_checks(&json!({
        "family": "blank",
        "sheet": "written",
        "name": "Scene",
        "procedures": {
            "version": 1,
            "revision": "1",
            "tracks": [{
                "id": "alarm", "label": "Alarm", "min": 0, "max": 4, "initial": 0,
                "owner": "personal", "other_write": true
            }],
            "procedures": [{
                "id": "survey",
                "label": "Survey",
                "player_action": true,
                "steps": [
                    {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
                    {"op": "branch", "when": {"all": [
                        {"calc": "gte", "of": [{"read": "die", "reading": "sum"}, {"lit": 1}]},
                        {"calc": "lte", "of": [{"read": "die", "reading": "sum"}, {"lit": 2}]}
                    ]}, "then": [{"op": "advance", "track": "alarm", "amount": {"lit": 2}}]}
                ]
            }]
        }
    }))
    .expect("survey import");
    let steps = &survey["draft"]["rules"]["procedures"][0]["steps"];
    assert_eq!(steps[0]["op"], "sum");
    assert_eq!(steps[1]["op"], "when_calc");
}

#[test]
fn import_accepts_the_scene_fields_and_refuses_a_shared_opposed_pile() {
    let imported = import_checks(&json!({
        "family": "blank",
        "sheet": "written",
        "name": "Scene",
        "procedures": {
            "version": 1,
            "revision": "1",
            "tracks": [{
                "id": "resolve", "label": "Resolve", "min": 0, "max": 3, "initial": 2,
                "owner": "personal", "other_write": true
            }],
            "zones": [{
                "id": "hand", "initial": ["lantern_notes"],
                "owner": "personal", "visibility": "owner",
                "opposed_icons": ["scroll"]
            }],
            "cards": [{"id": "lantern_notes", "icons": {"scroll": 2}}],
            "procedures": [{
                "id": "press",
                "label": "Press",
                "player_action": true,
                "target": "other_actor",
                "steps": [{"op": "advance", "track": "resolve", "amount": {"lit": -1}, "target": "other"}]
            }]
        }
    }))
    .expect("import");
    let draft = &imported["draft"];
    assert_eq!(draft["rules"]["tracks"][0]["per_character"], true);
    assert_eq!(draft["rules"]["tracks"][0]["other_write"], true);
    assert_eq!(
        draft["rules"]["zones"][0]["opposed_icons"],
        json!(["scroll"])
    );
    assert_eq!(draft["rules"]["procedures"][0]["target"], "other_actor");

    let err = import_checks(&json!({
        "family": "blank",
        "sheet": "written",
        "name": "Scene",
        "procedures": {
            "version": 1,
            "revision": "1",
            "zones": [{
                "id": "opposition", "initial": ["tangled_mark"],
                "owner": "opposition", "visibility": "owner",
                "opposed_icons": ["scroll"]
            }],
            "procedures": [{
                "id": "press",
                "label": "Press",
                "player_action": true,
                "steps": [{"op": "adjust", "resource": "effort", "amount": {"lit": 1}}]
            }],
            "resources": [{
                "id": "effort", "label": "Effort", "min": 0, "max": 3, "initial": 2
            }]
        }
    }))
    .unwrap_err();
    assert!(err.contains("owner-visible personal pile"), "{err}");
}
