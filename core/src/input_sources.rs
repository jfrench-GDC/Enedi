//! Where a player action's numbers come from.
//!
//! A document with binding version 2 names the source of each number an action
//! takes. A resource or value that shares the input's name is unrelated. A
//! document without a binding version keeps its earlier contract, where the
//! table fills an input from the resource or value of the same name.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

pub const VERSION: i64 = 2;

/// One problem, at the row the author has to change.
pub(crate) struct Fault {
    pub row: usize,
    pub place: Place,
    pub message: String,
}

pub(crate) enum Place {
    Input {
        slot: usize,
        name: String,
    },
    /// A call that supplies a number the called action already reads for itself.
    Call {
        name: String,
    },
}

/// True when the document names its sources instead of matching names.
pub fn explicit(document: &Value) -> bool {
    document["binding_version"] == VERSION
}

fn rows<'a>(node: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    node[key].as_array().into_iter().flatten()
}

fn is_player_number(row: &Value, slot: &Value) -> bool {
    row["player_action"] == true && slot["type"] == "number" && slot["name"] != "actor"
}

/// Every number an action may read: a balance, or a numeric Engine value.
fn numbers(document: &Value) -> BTreeSet<String> {
    let balances = rows(document, "resources")
        .filter_map(|row| Some(format!("resource.{}", row["id"].as_str()?)));
    let values = rows(document, "values")
        .filter(|row| row["type"].as_str().unwrap_or("number") == "number")
        .filter_map(|row| Some(format!("value.{}", row["id"].as_str()?)));
    balances.chain(values).collect()
}

pub(crate) fn faults(document: &Value) -> Vec<Fault> {
    let known = numbers(document);
    let explicit = explicit(document);
    let mut out = Vec::new();
    let mut bound: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (at, row) in rows(document, "procedures").enumerate() {
        let mut seen = BTreeSet::new();
        for (slot_at, slot) in rows(row, "inputs").enumerate() {
            let name = slot["name"].as_str().unwrap_or_default();
            let source = slot.get("source");
            let message = if !explicit {
                source.map(|_| "a chosen source needs binding version 2".to_string())
            } else if !is_player_number(row, slot) {
                source.map(|_| "only a player action's number has a source".to_string())
            } else if !seen.insert(name) {
                Some(format!("duplicate input {name}"))
            } else {
                bound
                    .entry(row["id"].as_str().unwrap_or_default())
                    .or_default()
                    .insert(name);
                let chosen = source
                    .and_then(Value::as_object)
                    .filter(|map| map.len() == 1)
                    .and_then(|map| map.get("ref"))
                    .and_then(Value::as_str);
                (name.is_empty()
                    || name.contains('.')
                    || !chosen.is_some_and(|reference| known.contains(reference)))
                .then(|| format!("choose the resource or value that {name} reads"))
            };
            if let Some(message) = message {
                out.push(Fault {
                    row: at,
                    place: Place::Input {
                        slot: slot_at,
                        name: name.into(),
                    },
                    message,
                });
            }
        }
    }
    if bound.is_empty() {
        return out;
    }
    for (at, row) in rows(document, "procedures").enumerate() {
        each_call(&row["steps"], &mut |call| {
            let own = call["procedure"].as_str().and_then(|id| bound.get(id));
            for name in call["inputs"]
                .as_object()
                .into_iter()
                .flat_map(|m| m.keys())
            {
                if own.is_some_and(|names| names.contains(name.as_str())) {
                    out.push(Fault {
                        row: at,
                        place: Place::Call { name: name.clone() },
                        message: format!("the called action reads {name} from its own source"),
                    });
                }
            }
        });
    }
    out
}

fn each_call(node: &Value, visit: &mut impl FnMut(&Value)) {
    match node {
        Value::Array(items) => items.iter().for_each(|item| each_call(item, visit)),
        Value::Object(map) if !map.contains_key("lit") => {
            if map.get("op").is_some_and(|op| op == "call") {
                visit(node);
            }
            map.values().for_each(|value| each_call(value, visit));
        }
        _ => {}
    }
}

/// Resolve every chosen source, once, before a table pins the document.
///
/// An action takes its numbers when it starts, before any cost is paid. A
/// source nothing changes is read where it is used. Any other keeps its input,
/// and [`at_start`] fills it from the source, never from a shared name.
/// Lowering a lowered document changes nothing. A procedure that is not a
/// player action keeps its call arguments.
pub fn lower(mut document: Value) -> Result<Value, String> {
    if document.get("binding_version").is_none() {
        return Ok(document);
    }
    if !explicit(&document) {
        return Err("/procedures/binding_version: unsupported binding version".into());
    }
    if let Some(fault) = faults(&document).first() {
        let at = fault.row;
        return Err(match &fault.place {
            Place::Input { slot, .. } => {
                format!("/procedures/{at}/inputs/{slot}/source: {}", fault.message)
            }
            Place::Call { name } => {
                format!("/procedures/{at}/steps/inputs/{name}: {}", fault.message)
            }
        });
    }
    let mut changes = BTreeSet::new();
    for (key, part) in document.as_object().into_iter().flatten() {
        if key != "resources" && key != "instruments" {
            changed_resources(part, &mut changes);
        }
    }
    let fixed = |source: &str| {
        source
            .strip_prefix("resource.")
            .is_none_or(|name| !changes.contains(name))
    };
    for row in document["procedures"].as_array_mut().into_iter().flatten() {
        let bindings: BTreeMap<String, String> = rows(row, "inputs")
            .filter_map(|slot| {
                let name = slot["name"].as_str()?;
                let source = slot["source"]["ref"].as_str()?;
                let read = if fixed(source) {
                    source.into()
                } else {
                    format!("input.{name}")
                };
                Some((name.into(), read))
            })
            .collect();
        if bindings.is_empty() {
            continue;
        }
        // A step may store its own result under the input's name. A bare
        // reference then means that result. Only `input.` is certain.
        let mut stored = BTreeSet::new();
        stored_names(&row["steps"], &mut stored);
        stored.extend(rows(row, "reads").filter_map(|read| read["name"].as_str().map(Into::into)));
        if let Some(inputs) = row["inputs"].as_array_mut() {
            inputs.retain(|slot| {
                slot["source"]["ref"]
                    .as_str()
                    .is_none_or(|source| !fixed(source))
            });
        }
        for key in ["steps", "available"] {
            if let Some(node) = row.get_mut(key) {
                bind(node, &bindings, &stored);
            }
        }
    }
    Ok(document)
}

/// The document with only `procedure` and the procedures it calls, so a try is
/// not stopped by an unfinished action elsewhere in the draft.
pub(crate) fn only(mut document: Value, procedure: &str) -> Value {
    let mut wanted = BTreeSet::from([procedure.to_string()]);
    let mut open = vec![procedure.to_string()];
    while let Some(id) = open.pop() {
        for row in rows(&document, "procedures").filter(|row| row["id"] == id.as_str()) {
            each_call(&row["steps"], &mut |call| {
                if let Some(name) = call["procedure"].as_str() {
                    if wanted.insert(name.into()) {
                        open.push(name.into());
                    }
                }
            });
        }
    }
    if let Some(list) = document["procedures"].as_array_mut() {
        list.retain(|row| row["id"].as_str().is_some_and(|id| wanted.contains(id)));
    }
    document
}

/// Every resource some step, cost, effect or clock can change.
fn changed_resources(node: &Value, out: &mut BTreeSet<String>) {
    match node {
        Value::Array(items) => items.iter().for_each(|item| changed_resources(item, out)),
        Value::Object(map) if !map.contains_key("lit") => {
            out.extend(
                map.get("resource")
                    .and_then(Value::as_str)
                    .map(String::from),
            );
            map.values().for_each(|value| changed_resources(value, out));
        }
        _ => {}
    }
}

/// The inputs an action starts with, and the resource or value each one reads.
pub(crate) fn at_start(procedure: &Value) -> Vec<(String, String)> {
    rows(procedure, "inputs")
        .filter_map(|slot| {
            let source = slot["source"]["ref"].as_str()?;
            Some((slot["name"].as_str()?.into(), source.into()))
        })
        .collect()
}

fn stored_names(node: &Value, out: &mut BTreeSet<String>) {
    match node {
        Value::Array(items) => items.iter().for_each(|item| stored_names(item, out)),
        Value::Object(map) if !map.contains_key("lit") => {
            for key in ["as", "name"] {
                out.extend(map.get(key).and_then(Value::as_str).map(String::from));
            }
            map.values().for_each(|value| stored_names(value, out));
        }
        _ => {}
    }
}

fn bind(node: &mut Value, bindings: &BTreeMap<String, String>, stored: &BTreeSet<String>) {
    match node {
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| bind(item, bindings, stored)),
        // Literal data is never an expression.
        Value::Object(map) if !map.contains_key("lit") => {
            let source =
                map.get("ref")
                    .and_then(Value::as_str)
                    .and_then(|reference| match reference.strip_prefix("input.") {
                        Some(name) => bindings.get(name),
                        None if stored.contains(reference) => None,
                        None => bindings.get(reference),
                    });
            if let Some(source) = source.cloned() {
                map.insert("ref".into(), json!(source));
            }
            map.values_mut()
                .for_each(|value| bind(value, bindings, stored));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(inputs: Value, steps: Value) -> Value {
        json!({"id": "push", "label": "Push", "player_action": true, "inputs": inputs, "steps": steps})
    }

    fn book(procedures: Value) -> Value {
        json!({
            "version": 1, "revision": "1", "binding_version": 2,
            "resources": [{"id": "force"}, {"id": "focus"}],
            "values": [
                {"id": "limit", "type": "number", "initial": 2},
                {"id": "open", "type": "switch", "initial": true}
            ],
            "procedures": procedures
        })
    }

    fn force(source: &str) -> Value {
        json!([{"name": "force", "type": "number", "source": {"ref": source}}])
    }

    #[test]
    fn a_chosen_source_wins_over_a_resource_with_the_input_name() {
        let mut doc = book(json!([action(
            force("resource.focus"),
            json!([
                {"op": "adjust", "resource": "force", "amount": {"ref": "input.force"}},
                {"op": "set", "name": "kept", "value": {"lit": {"ref": "input.force"}}},
                {"op": "set", "name": "bare", "value": {"ref": "force"}}
            ])
        )]));
        doc["procedures"][0]["available"] =
            json!({"calc": "gte", "of": [{"ref": "input.force"}, {"lit": 1}]});
        let lowered = lower(doc).unwrap();
        let row = &lowered["procedures"][0];
        assert_eq!(row["inputs"], json!([]));
        assert_eq!(row["steps"][0]["amount"]["ref"], "resource.focus");
        assert_eq!(row["steps"][0]["resource"], "force");
        assert_eq!(row["steps"][1]["value"]["lit"]["ref"], "input.force");
        assert_eq!(row["steps"][2]["value"]["ref"], "resource.focus");
        assert_eq!(row["available"]["of"][0]["ref"], "resource.focus");
        assert_eq!(lower(lowered.clone()).unwrap(), lowered);
    }

    #[test]
    fn a_step_result_with_the_input_name_stays_the_step_result() {
        let doc = book(json!([action(
            force("resource.focus"),
            json!([
                {"op": "roll", "as": "force", "sides": {"lit": 6}},
                {"op": "adjust", "resource": "focus", "amount": {"ref": "force"}},
                {"op": "adjust", "resource": "focus", "amount": {"ref": "input.force"}}
            ])
        )]));
        let lowered = lower(doc).unwrap();
        let row = &lowered["procedures"][0];
        assert_eq!(row["steps"][1]["amount"]["ref"], "force");
        // The action changes Focus, so the number is the one it started with.
        assert_eq!(row["steps"][2]["amount"]["ref"], "input.force");
        assert_eq!(
            at_start(row),
            [("force".to_string(), "resource.focus".to_string())]
        );
        assert_eq!(lower(lowered.clone()).unwrap(), lowered);
    }

    #[test]
    fn a_missing_unknown_or_repeated_source_names_its_row() {
        let steps = json!([{"op": "commit"}]);
        for source in [
            "resource.gone",
            "value.force",
            "value.open",
            "track.force",
            "focus",
        ] {
            let error = lower(book(json!([action(force(source), steps.clone())]))).unwrap_err();
            assert!(
                error.starts_with("/procedures/0/inputs/0/source: "),
                "{error}"
            );
        }
        let missing = json!([{"name": "force", "type": "number"}]);
        assert!(lower(book(json!([action(missing, steps.clone())]))).is_err());
        let mut twice = force("resource.focus");
        twice
            .as_array_mut()
            .unwrap()
            .push(force("value.limit")[0].clone());
        let error = lower(book(json!([action(twice, steps.clone())]))).unwrap_err();
        assert_eq!(
            error,
            "/procedures/0/inputs/1/source: duplicate input force"
        );
        assert!(lower(book(json!([action(force("value.limit"), steps)]))).is_ok());
    }

    #[test]
    fn a_helper_takes_its_caller_and_an_action_keeps_its_source() {
        let mut helper = action(json!([{"name": "force", "type": "number"}]), json!([]));
        helper["id"] = json!("helper");
        helper["player_action"] = json!(false);
        let call = |id: &str| json!([{"op": "call", "procedure": id, "inputs": {"force": {"ref": "input.force"}}}]);
        let doc = book(json!([
            action(force("resource.focus"), call("helper")),
            helper.clone()
        ]));
        let lowered = lower(doc).unwrap();
        assert_eq!(
            lowered["procedures"][0]["steps"][0]["inputs"]["force"]["ref"],
            "resource.focus"
        );
        assert_eq!(lowered["procedures"][1], helper);

        helper["steps"] = call("push");
        let doc = book(json!([action(force("resource.focus"), json!([])), helper]));
        let error = lower(doc).unwrap_err();
        assert!(error.contains("reads force from its own source"), "{error}");
    }

    #[test]
    fn an_older_document_is_left_alone() {
        let mut doc = book(json!([action(
            json!([{"name": "force", "type": "number"}]),
            json!([{"op": "adjust", "resource": "focus", "amount": {"ref": "input.force"}}])
        )]));
        doc.as_object_mut().unwrap().remove("binding_version");
        assert!(faults(&doc).is_empty());
        assert_eq!(lower(doc.clone()).unwrap(), doc);
        doc["binding_version"] = json!(3);
        assert!(lower(doc).is_err());
    }
}
