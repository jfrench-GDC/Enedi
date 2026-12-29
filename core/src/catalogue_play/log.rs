//! What a table writes down about each play, so that Stats can replay it and a
//! repeated command is not played twice.

use serde_json::{json, Map, Value};

use super::table::Table;
use super::value::*;

pub(crate) const CONFLICT: &str = "command payload conflict";

/// What the host rebuilds around a command. It is not part of what was asked.
const CONTEXT: &[&str] = &[
    "view",
    "listeners",
    "break_after_pay",
    "facts",
    "rolls",
    "digest",
    "ts",
    "timestamp",
    "updated_at",
    "created_at",
    "captured_at",
];

/// How many rolls of this game are only in its saved log.
const EARLIER: &str = "earlier_rolls";

/// What a live table keeps at hand of each log.
const AT_HAND: usize = 60;

/// Leave a game's history in its save. A table keeps the latest of it, and the
/// events its rules and its GM go back to: who argued what, and the places seen.
pub(crate) fn recent(campaign: &mut Value) {
    if let Some(rolls) = campaign["roll_log"].as_array_mut() {
        let past = rolls.len().saturating_sub(AT_HAND);
        rolls.drain(..past);
        campaign[EARLIER] = json!(whole(&campaign[EARLIER]) + past as i64);
    }
    // The save lists every command by its id. These are the game's own notes of them.
    let commands = campaign.pointer_mut("/procedure_state/command_log");
    if let Some(commands) = commands.and_then(Value::as_object_mut) {
        let past = commands.len().saturating_sub(AT_HAND);
        let mut told: Vec<i64> = commands.values().map(|row| whole(&row["seq"])).collect();
        told.sort_unstable();
        if past > 0 {
            commands.retain(|_, row| whole(&row["seq"]) >= told[past]);
        }
    }
    let Some(events) = campaign["event_log"].as_array_mut() else {
        return;
    };
    let mut seen = std::collections::HashSet::new();
    let mut kept: Vec<Value> = Vec::new();
    while let Some(event) = events.pop() {
        let kind = &event["type"];
        let new_place = kind == "move" && seen.insert(raw_text(&event["payload"]["to"]));
        if kept.len() < AT_HAND || new_place || kind == "quorum_move" {
            kept.push(event);
        }
    }
    kept.reverse();
    *events = kept;
}

/// The player's own part of a command.
pub(crate) fn asked(spec: &Value) -> Map<String, Value> {
    fields(spec)
        .into_iter()
        .filter(|(key, _)| !CONTEXT.contains(&key.as_str()))
        .collect()
}

pub(crate) fn digest(spec: &Value) -> String {
    let mut spec = asked(spec);
    spec.remove("command_id");
    crate::rule_words::digest(&Value::Object(spec))
}

/// Whether the player sent the command that is already waiting for its dice.
pub(crate) fn same_command(spec: &Value, held: &Value) -> bool {
    held.is_object() && asked(spec) == asked(held)
}

/// One row for the action log. A play that still waits for its dice leaves its
/// command id free, because the throw is what settles it.
pub(crate) fn step(table: &Table, spec: &Value, result: &Value, settled: bool) -> Value {
    let id = &spec["command_id"];
    let pending = &table.campaign["procedure_state"]["pending"];
    let mut receipt = result.clone();
    drop_key(&mut receipt, "own");
    if truthy(&pending["decision"]) && receipt.get("decision").is_none() {
        receipt["decision"] = pending["decision"].clone();
    }
    if pending["kind"] == "waiting_roll" {
        receipt["status"] = json!("waiting_roll");
    }
    if truthy(id) && receipt.get("id").is_none() {
        receipt["id"] = id.clone();
    }
    let mut step = json!({"spec": spec, "receipt": receipt, "state": seated(table)});
    if settled && id.is_string() && truthy(id) {
        step["digest"] = json!(digest(spec));
        step["result"] = result.clone();
    }
    step
}

/// The row for a play that was refused. The same command is refused again, and is
/// not played, however the table has changed since.
pub(crate) fn refused(table: &Table, spec: &Value, reason: &str) -> Value {
    let refusal = json!({"ok": false, "error": reason});
    let mut step = step(table, spec, &refusal, true);
    step["refused"] = json!(reason);
    // It waits for nothing, whatever the table waits for.
    for key in ["status", "decision", "id"] {
        drop_key(&mut step["receipt"], key);
    }
    step
}

/// The table as a replay has to find it, without tickets and times.
pub(crate) fn seated(table: &Table) -> Value {
    let campaign = &table.campaign;
    let people: Vec<&Value> = table.entities().collect();
    let state = &campaign["procedure_state"];
    let session = fields(&state["pending"]["session"]);
    let top = rows(session.get("frames").unwrap_or(&Value::Null)).last();
    let list = |row: &Value, key: &str| json!(rows(&row[key]));
    let snapshot = json!({
        "state": fields(state),
        "rolls": rows(&campaign["roll_log"]).iter().map(|row| {
            let kept = ["actor", "formula", "total", "dice", "purpose", "outcome"];
            kept.iter().map(|key| ((*key).to_string(), row[*key].clone())).collect()
        }).collect::<Vec<Map<String, Value>>>(),
        "facts": rows(&campaign["facts"]).iter()
            .map(|fact| json!({"id": fact_id(fact), "known_by": list(fact, "known_by")}))
            .collect::<Vec<_>>(),
        "inventories": people.iter()
            .map(|row| json!({"id": row["id"], "items": list(&row["data"], "inventory")}))
            .collect::<Vec<_>>(),
        "entities": people.iter().map(|row| json!({
            "id": row["id"], "kind": row["kind"], "name": row["name"],
            "data": without_tickets(&row["data"]),
        })).collect::<Vec<_>>(),
        "offers": offers(table),
        "seat_source": {
            "session": session, "events": list(&json!(session), "events"),
            "outputs": top.map_or(json!({}), |top| json!(fields(&top["outputs"]))),
            "people": table.ids_of("pc"),
        },
    });
    let mut seated = crate::replay::fingerprint_of(&snapshot);
    // Earlier rolls are in earlier rows, and would make a long game's save grow
    // with the square of its length.
    let before = usize::try_from(whole(&campaign[EARLIER])).unwrap_or(0) + table.rolled_before;
    if before > 0 {
        if let Some(rolls) = seated["rolls"].as_array_mut() {
            rolls.drain(..table.rolled_before.min(rolls.len()));
            seated["rolls_before"] = json!(before);
        }
    }
    seated
}

fn offers(table: &Table) -> Value {
    let mut out = json!({});
    if table.book().is_none() || !truthy(&table.campaign["procedure_state"]) {
        return out;
    }
    for who in table.ids_of("pc") {
        out[who.as_str()] = match table.book_panel(&who) {
            Ok(panel) => json!({
                "waiting": raw_text(&panel["waiting"]),
                "actions": rows(&panel["actions"]).iter()
                    .map(|row| json!({"id": row["id"], "blocked": raw_text(&row["blocked"])}))
                    .collect::<Vec<_>>(),
                "resources": rows(&panel["resources"]), "tracks": rows(&panel["tracks"]),
            }),
            Err(_) => json!({"waiting": "INVALID_SHEET_BINDING", "actions": [], "resources": [],
                             "tracks": []}),
        };
    }
    out
}

/// `f_0123456789ab`: a ticket this table made up, and the word before it.
pub(crate) fn ticket(text: &str) -> Option<&str> {
    let (kind, number) = text.split_once('_')?;
    let made = !kind.is_empty()
        && kind.bytes().all(|byte| byte.is_ascii_lowercase())
        && number.len() == 12
        && number
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    made.then_some(kind)
}

/// A written fact goes by its id, and one the table recorded by what it says.
fn fact_id(fact: &Value) -> Value {
    let id = raw_text(&fact["id"]);
    if ticket(&id) == Some("f") {
        return json!(format!(
            "{}:{}",
            raw_text(&fact["kind"]),
            raw_text(&fact["text"])
        ));
    }
    fact["id"].clone()
}

fn without_tickets(value: &Value) -> Value {
    match value {
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| (key.clone(), without_tickets(value)))
            .collect(),
        Value::Array(list) => list.iter().map(without_tickets).collect(),
        Value::String(text) => json!(ticket(text).unwrap_or(text)),
        value => value.clone(),
    }
}
