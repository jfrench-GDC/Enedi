//! Outstanding play command ids for the wasm and native desks.
//!
//! A retry of the same path and payload reuses the id. A delivered response
//! closes that id and keeps it as the last command, so the first matching
//! action after a reload can replay it. A dropped connection keeps the pending id.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use enedi_core::protocol::tracks_command;
use serde_json::{Map, Value};

const PENDING_KEY: &str = "dm-pending-command";
const LAST_KEY: &str = "dm-last-command";
thread_local! {
    static MEMORY: RefCell<BTreeMap<String, String>> = const { RefCell::new(BTreeMap::new()) };
    static RESTORED: Cell<bool> = const { Cell::new(false) };
    static LAST_SENT: RefCell<Option<(String, Value)>> = const { RefCell::new(None) };
}

fn object_body(body: &Value) -> Option<&Map<String, Value>> {
    body.as_object()
}

fn fingerprint(path: &str, body: &Value) -> String {
    let mut copy = Map::new();
    if let Some(object) = object_body(body) {
        let mut keys: Vec<&String> = object.keys().collect();
        keys.sort();
        for key in keys {
            if key != "command_id" {
                copy.insert(key.clone(), object[key].clone());
            }
        }
    }
    format!("{path}\n{}", Value::Object(copy))
}

fn tracked(path: &str, body: &Value) -> bool {
    let op = object_body(body)
        .and_then(|object| object.get("op"))
        .and_then(Value::as_str);
    tracks_command(path, op)
}

fn get(key: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(value) = crate::net::session_stored(key) {
            return Some(value);
        }
    }
    MEMORY.with(|memory| memory.borrow().get(key).cloned())
}

fn set(key: &str, value: Option<&str>) {
    MEMORY.with(|memory| {
        let mut memory = memory.borrow_mut();
        match value {
            Some(value) => {
                memory.insert(key.to_string(), value.to_string());
            }
            None => {
                memory.remove(key);
            }
        }
    });
    #[cfg(target_arch = "wasm32")]
    {
        let _ = crate::net::session_store(key, value);
    }
}

fn read_map(key: &str) -> BTreeMap<String, String> {
    let Some(raw) = get(key) else {
        return BTreeMap::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&raw) else {
        return BTreeMap::new();
    };
    let Some(object) = value.as_object() else {
        return BTreeMap::new();
    };
    let mut pending = BTreeMap::new();
    for (mark, id) in object {
        if let Some(id) = id.as_str() {
            if !id.is_empty() {
                pending.insert(mark.clone(), id.to_string());
            }
        }
    }
    pending
}

fn write_map(key: &str, pending: &BTreeMap<String, String>) {
    if pending.is_empty() {
        set(key, None);
        return;
    }
    if let Ok(text) = serde_json::to_string(pending) {
        set(key, Some(&text));
    }
}

fn mint() -> String {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).expect("command id entropy");
    let id = bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!("cmd-{id}")
}

fn restore_last_once() {
    if RESTORED.get() {
        return;
    }
    RESTORED.set(true);
    let last = read_map(LAST_KEY);
    if last.is_empty() {
        return;
    }
    let mut pending = read_map(PENDING_KEY);
    for (mark, id) in last {
        pending.entry(mark).or_insert(id);
    }
    write_map(PENDING_KEY, &pending);
}

pub fn stamp(path: &str, body: &Value) -> Value {
    if !tracked(path, body) {
        LAST_SENT.with(|slot| *slot.borrow_mut() = None);
        return body.clone();
    }
    let Some(object) = object_body(body) else {
        return body.clone();
    };
    restore_last_once();
    let mut copy = object.clone();
    if copy
        .get("command_id")
        .and_then(Value::as_str)
        .is_none_or(|id| id.is_empty())
    {
        let mark = fingerprint(path, body);
        let mut pending = read_map(PENDING_KEY);
        let command_id = pending.get(&mark).cloned().unwrap_or_else(mint);
        pending.insert(mark, command_id.clone());
        write_map(PENDING_KEY, &pending);
        copy.insert("command_id".into(), Value::String(command_id));
    }
    let stamped = Value::Object(copy);
    LAST_SENT.with(|slot| *slot.borrow_mut() = Some((path.to_string(), stamped.clone())));
    stamped
}

pub fn settle_last(delivered: bool) {
    let Some((path, body)) = LAST_SENT.with(|slot| slot.borrow_mut().take()) else {
        return;
    };
    if !delivered || !tracked(&path, &body) {
        if !delivered {
            LAST_SENT.with(|slot| *slot.borrow_mut() = Some((path, body)));
        }
        return;
    }
    let mark = fingerprint(&path, &body);
    let command_id = body
        .get("command_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut pending = read_map(PENDING_KEY);
    pending.remove(&mark);
    write_map(PENDING_KEY, &pending);
    if command_id.is_empty() {
        return;
    }
    let last = read_map(LAST_KEY);
    if last.get(&mark).is_some_and(|held| held == &command_id) {
        set(LAST_KEY, None);
        return;
    }
    let mut kept = BTreeMap::new();
    kept.insert(mark, command_id);
    write_map(LAST_KEY, &kept);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reset() {
        MEMORY.with(|memory| memory.borrow_mut().clear());
        RESTORED.set(false);
        LAST_SENT.with(|slot| *slot.borrow_mut() = None);
    }

    #[test]
    fn a_retry_reuses_the_id_and_a_reload_replays_the_last_mark() {
        reset();
        let play = json!({"type": "kernel_action", "action": "mark"});
        let first = stamp("/api/act", &play);
        let retry = stamp("/api/act", &play);
        assert_eq!(first["command_id"], retry["command_id"]);
        settle_last(true);
        RESTORED.set(false);
        let replay = stamp("/api/act", &play);
        assert_eq!(replay["command_id"], first["command_id"]);
        settle_last(true);
        let next = stamp("/api/act", &play);
        assert_ne!(next["command_id"], first["command_id"]);
    }
}
