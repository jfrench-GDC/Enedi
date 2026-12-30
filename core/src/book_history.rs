//! What happened at a table that plays by its rulebook, told for Stats.
//!
//! The table keeps every settled command and nothing else, so play never waits
//! for a history. Stats tells it from those commands when somebody looks.

use serde_json::{json, Map, Value};

use crate::store::Store;

/// One settled command as Stats keeps it.
pub(crate) struct Told {
    /// What was asked, with the seat that asked it.
    pub spec: Value,
    pub events: Vec<Value>,
    pub rolls: Vec<Value>,
}

fn word<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

/// Tell one receipt of a table's settled commands.
pub(crate) fn told(receipt: &Value) -> Told {
    let scenario = receipt["kind"] == "scenario";
    let mut spec = receipt[if scenario { "command" } else { "payload" }].clone();
    if scenario && spec.is_object() && !word(receipt, "seat").is_empty() {
        spec["actor"] = receipt["seat"].clone();
    }
    let who = word(&spec, "actor");
    let mut events = Vec::new();
    let mut tell = |kind: &str, mut about: Value| {
        about["actor"] = json!(who);
        events.push(json!({"type": kind, "payload": about}));
    };
    match word(&spec, "type") {
        "move" | "travel" | "teleport" => tell("move", json!({"to": spec["location"]})),
        "examine" => tell("examine", json!({"feature": spec["feature"]})),
        "take" | "read" => tell(word(&spec, "type"), json!({"item": spec["item"]})),
        "talk" => tell("talk", json!({"npc": spec["npc"]})),
        "objective" => tell(
            "objective",
            json!({"name": spec["name"], "status": spec["status"]}),
        ),
        "play" => tell(
            "play",
            json!({"action": spec["procedure"], "target": spec["target"]}),
        ),
        kind @ ("answer" | "cancel" | "end_turn") => tell(kind, json!({"choice": spec["choice"]})),
        _ => {}
    }
    let applied = &receipt["applied"];
    for event in applied["events"].as_array().into_iter().flatten() {
        let about = &event["payload"];
        match event["id"].as_str().filter(|_| event["for"] == "scenario") {
            Some("aim") => tell(
                "objective",
                json!({"name": about["aim"], "status": about["status"]}),
            ),
            Some("find") => tell("examine", json!({"feature": about["feature"]})),
            _ => {}
        }
    }
    let rolls = applied["rolled"].as_array().into_iter().flatten();
    let mut rolls: Vec<Value> = rolls.map(roll).collect();
    // The last dice of a rule settle whether it came off.
    let hit = receipt.pointer("/applied/receipt/resolution/hit");
    if let (Some(last), Some(hit)) = (rolls.last_mut(), hit.and_then(Value::as_bool)) {
        if last["outcome"].is_null() {
            last["outcome"] = json!(if hit { "success" } else { "fail" });
        }
    }
    Told {
        events,
        rolls,
        spec,
    }
}

fn roll(thrown: &Value) -> Value {
    let dice: Vec<&Value> = thrown["dice"].as_array().into_iter().flatten().collect();
    let mut sizes: Vec<(i64, usize)> = Vec::new();
    for die in &dice {
        let sides = die["sides"].as_i64().unwrap_or(0);
        match sizes.iter_mut().find(|row| row.0 == sides) {
            Some(row) => row.1 += 1,
            None => sizes.push((sides, 1)),
        }
    }
    let formula: Vec<String> = sizes.iter().map(|(d, n)| format!("{n}d{d}")).collect();
    let faces: Vec<&Value> = dice.iter().map(|die| &die["face"]).collect();
    json!({
        "actor": word(thrown, "owner"),
        "formula": formula.join("+"),
        "total": thrown["total"].as_i64().unwrap_or(0),
        "dice": faces,
        "modifier": thrown["bonus"].as_i64().unwrap_or(0),
        "purpose": thrown["label"].as_str().unwrap_or_else(|| word(thrown, "name")),
        "outcome": thrown["level"],
    })
}

/// How the campaign's aims stand, in the words Stats counts.
pub(crate) fn aims(campaign: &Value) -> Value {
    let aims = campaign["progress"]["objectives"].as_object();
    let aims = aims.into_iter().flatten();
    Value::Object(
        aims.map(|(name, status)| (name.clone(), json!({"status": status})))
            .collect::<Map<_, _>>(),
    )
}

/// Write out what the tables in this file did since Stats last looked.
pub(crate) fn catch_up(store: &mut Store) -> Result<(), String> {
    for id in store.hosted_campaigns()? {
        let commands = store.settled_commands(&id)?;
        let kept = store.told_commands(&id)?;
        let goes_on = commands.starts_with(&kept);
        if goes_on && kept.len() == commands.len() {
            continue;
        }
        let Some(state) = store.load_session_host(&id)? else {
            continue;
        };
        let state: Value = serde_json::from_str(&state).map_err(|err| err.to_string())?;
        let campaign = &state["campaigns"][&id];
        if campaign["document"]["procedures"].as_array().is_none() {
            continue;
        }
        store.write_history(&id, campaign, if goes_on { kept.len() } else { 0 })?;
    }
    Ok(())
}
