//! Outstanding play and GM command ids.
//!
//! A retry of the same path and payload reuses the id. Several commands can be
//! outstanding at once. A delivered response, including a rules refusal, closes
//! that one id. A dropped connection or a 5xx keeps it.

use std::collections::BTreeMap;

use enedi_core::protocol::tracks_command;
use serde_json::{Map, Value};

pub const STORAGE_KEY: &str = "dm-pending-command";

pub trait CommandStore {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str);
    fn remove(&self, key: &str);
    fn mint(&self) -> String;
}

#[derive(Default)]
pub struct MemoryStore {
    pub map: std::cell::RefCell<BTreeMap<String, String>>,
    pub next: std::cell::Cell<u32>,
}

impl CommandStore for MemoryStore {
    fn get(&self, key: &str) -> Option<String> {
        self.map.borrow().get(key).cloned()
    }
    fn set(&self, key: &str, value: &str) {
        self.map
            .borrow_mut()
            .insert(key.to_string(), value.to_string());
    }
    fn remove(&self, key: &str) {
        self.map.borrow_mut().remove(key);
    }
    fn mint(&self) -> String {
        let n = self.next.get() + 1;
        self.next.set(n);
        format!("cmd-{n}")
    }
}

fn object_body(body: &Value) -> Option<&Map<String, Value>> {
    body.as_object()
}

pub fn fingerprint(path: &str, body: &Value) -> String {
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

fn read_map(store: &dyn CommandStore) -> BTreeMap<String, String> {
    let Some(raw) = store.get(STORAGE_KEY) else {
        return BTreeMap::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&raw) else {
        return BTreeMap::new();
    };
    let Some(object) = value.as_object() else {
        return BTreeMap::new();
    };
    if let (Some(fingerprint), Some(command_id)) = (
        object.get("fingerprint").and_then(Value::as_str),
        object.get("command_id").and_then(Value::as_str),
    ) {
        let mut pending = BTreeMap::new();
        if !command_id.is_empty() {
            pending.insert(fingerprint.to_string(), command_id.to_string());
        }
        return pending;
    }
    let mut pending = BTreeMap::new();
    for (key, value) in object {
        if let Some(id) = value.as_str() {
            if !id.is_empty() {
                pending.insert(key.clone(), id.to_string());
            }
        }
    }
    pending
}

fn write_map(store: &dyn CommandStore, pending: &BTreeMap<String, String>) {
    if pending.is_empty() {
        store.remove(STORAGE_KEY);
        return;
    }
    if let Ok(text) = serde_json::to_string(pending) {
        store.set(STORAGE_KEY, &text);
    }
}

fn tracked(path: &str, body: &Value) -> bool {
    let op = object_body(body)
        .and_then(|object| object.get("op"))
        .and_then(Value::as_str);
    tracks_command(path, op)
}

pub fn stamp(store: &dyn CommandStore, path: &str, body: &Value) -> Value {
    if !tracked(path, body) {
        return body.clone();
    }
    let Some(object) = object_body(body) else {
        return body.clone();
    };
    if object
        .get("command_id")
        .and_then(Value::as_str)
        .is_some_and(|id| !id.is_empty())
    {
        return body.clone();
    }
    let mark = fingerprint(path, body);
    let mut pending = read_map(store);
    let command_id = pending.get(&mark).cloned().unwrap_or_else(|| store.mint());
    pending.insert(mark, command_id.clone());
    write_map(store, &pending);
    let mut copy = object.clone();
    copy.insert("command_id".into(), Value::String(command_id));
    Value::Object(copy)
}

pub fn settle(store: &dyn CommandStore, path: &str, body: &Value) {
    if !tracked(path, body) {
        return;
    }
    let mark = fingerprint(path, body);
    let mut pending = read_map(store);
    if pending.remove(&mark).is_some() {
        write_map(store, &pending);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_retry_reuses_the_id_and_another_command_keeps_its_own() {
        let store = MemoryStore::default();
        let play = json!({"type": "kernel_action", "action": "mark"});
        let other = json!({"type": "kernel_action", "action": "spend"});
        let first = stamp(&store, "/api/act", &play);
        let retry = stamp(&store, "/api/act", &play);
        assert_eq!(first["command_id"], "cmd-1");
        assert_eq!(retry["command_id"], "cmd-1");
        assert!(play.get("command_id").is_none());
        let second = stamp(&store, "/api/act", &other);
        assert_eq!(second["command_id"], "cmd-2");
        assert_eq!(stamp(&store, "/api/act", &play)["command_id"], "cmd-1");
        settle(&store, "/api/act", &first);
        assert_eq!(stamp(&store, "/api/act", &other)["command_id"], "cmd-2");
        assert_eq!(stamp(&store, "/api/act", &play)["command_id"], "cmd-3");
    }

    #[test]
    fn gm_answer_and_end_turn_keep_separate_ids() {
        let store = MemoryStore::default();
        let answer =
            json!({"op": "procedure_answer", "decision": "decision-a", "value": "Approve"});
        let pending = stamp(&store, "/api/gm/act", &answer);
        let end = stamp(&store, "/api/gm/act", &json!({"op": "end_turn"}));
        assert_ne!(pending["command_id"], end["command_id"]);
        settle(&store, "/api/gm/act", &end);
        assert_eq!(
            stamp(&store, "/api/gm/act", &answer)["command_id"],
            pending["command_id"]
        );
    }

    #[test]
    fn a_legacy_single_slot_map_is_kept() {
        let store = MemoryStore::default();
        let play = json!({"type": "kernel_action", "action": "mark"});
        let other = json!({"type": "kernel_action", "action": "spend"});
        let mark = fingerprint("/api/act", &play);
        store.set(
            STORAGE_KEY,
            &json!({"fingerprint": mark, "command_id": "kept"}).to_string(),
        );
        assert_eq!(stamp(&store, "/api/act", &play)["command_id"], "kept");
        let beside = stamp(&store, "/api/act", &other);
        assert_eq!(stamp(&store, "/api/act", &play)["command_id"], "kept");
        assert_eq!(beside["command_id"], "cmd-1");
    }

    #[test]
    fn an_untracked_path_is_left_alone() {
        let store = MemoryStore::default();
        let body = json!({"text": "look"});
        assert_eq!(stamp(&store, "/api/turn", &body), body);
    }
}
