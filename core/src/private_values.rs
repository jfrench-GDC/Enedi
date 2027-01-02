//! What a player's app is sent of the numbers a table holds.
//!
//! Every screen leaves out a number its seat may not see. The saved table goes to
//! the apps too, so the same numbers have to leave it before it is sent.
//! What a seat can press is worked out from the table itself and not from this copy.

use serde_json::Value;

/// Take out every number this seat may not see, and the copies the rules keep to
/// go back to.
pub fn hide(shown: &mut Value, document: &Value, seat: &str) {
    match shown {
        Value::Object(map) => {
            // Whoever had the state of the chance could work out the next throw.
            for key in ["snapshots", "rng", "seed", "roller_state"] {
                map.remove(key);
            }
            if let Some(values) = map.get_mut("values").and_then(Value::as_object_mut) {
                values.retain(|key, _| {
                    let parts = serde_json::from_str(key).unwrap_or(Value::Null);
                    may_see(&parts, document, seat)
                });
            }
            if let Some(rows) = map.get_mut("mutations").and_then(Value::as_array_mut) {
                // What moved between piles goes by the piles.
                rows.retain(|row| row["key"][0] == "zone" || may_see(&row["key"], document, seat));
            }
            let inner = map.iter_mut().filter(|(key, _)| *key != "document");
            inner.for_each(|(_, row)| hide(row, document, seat));
        }
        Value::Array(rows) => rows.iter_mut().for_each(|row| hide(row, document, seat)),
        _ => {}
    }
}

/// Whether a seat may see the number kept under this key. What the rules keep for
/// themselves is no number of the game, and no seat's to see.
fn may_see(key: &Value, document: &Value, seat: &str) -> bool {
    let parts: Vec<&str> = (key.as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .collect();
    let row = |section: &str, id: &str| {
        let mut rows = document[section].as_array().into_iter().flatten();
        rows.find(|row| row["id"] == id)
    };
    let (keeper, held) = match parts[..] {
        ["track", id] => ("", row("tracks", id)),
        ["track", keeper, id] => (keeper, row("tracks", id)),
        [keeper, id] => (
            keeper,
            crate::sheet::balance_of(|id| row("resources", id), id),
        ),
        _ => return false,
    };
    let Some(held) = held else {
        return false;
    };
    let shared = !matches!(held["owner"].as_str(), None | Some("personal"));
    match held["visibility"].as_str() {
        None | Some("public") => true,
        Some("owner" | "selected") => {
            keeper == seat || keeper.is_empty() || (shared && !keeper.starts_with("place:"))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    /// The secret numbers in one answer, and where they stand.
    fn found(node: &Value, path: &str, out: &mut Vec<String>) {
        match node {
            Value::Object(map) => map.iter().for_each(|(key, row)| {
                found(row, &format!("{path}/{key}"), out);
            }),
            Value::Array(rows) => rows.iter().enumerate().for_each(|(at, row)| {
                found(row, &format!("{path}/{at}"), out);
            }),
            other => {
                let said = other.to_string();
                let words = said.split(|at: char| !at.is_ascii_digit());
                let secret = |word: &str| {
                    word.len() == 4
                        && ["73", "62", "44"]
                            .iter()
                            .any(|start| word.starts_with(start))
                };
                if words.into_iter().any(secret) && !path.contains("/document/") {
                    out.push(format!("{path} = {said}"));
                }
            }
        }
    }

    #[test]
    fn no_answer_to_a_player_holds_a_number_they_may_not_see() {
        let name = format!("enedi-private-{}.sqlite", std::process::id());
        let path = std::env::temp_dir().join(name);
        let path = path.to_str().unwrap();
        let _ = std::fs::remove_file(path);
        let number = |id: &str, seen: &str, start: i64| {
            json!({"id": id, "label": id, "owner": "personal", "visibility": seen,
                "initial": start, "min": 0, "max": 9999})
        };
        let more = |id: &str| json!({"op": "adjust", "resource": id, "amount": {"lit": 1}});
        let steps = json!([
            more("mood"), more("purse"), more("fame"),
            {"op": "advance", "track": "doom", "amount": {"lit": 1}},
            {"op": "choice", "as": "go", "prompt": "Go on?", "options": [
                {"id": "yes", "label": "Yes"}, {"id": "no", "label": "No"}]},
            more("mood"), more("purse"), more("fame"),
        ]);
        let campaign = json!({"id": "t", "seats": ["ada", "bo"], "document": {
            "version": 1, "journeys": {"version": 1},
            "resources": [number("mood", "gm", 7300), number("purse", "owner", 6200),
                number("fame", "public", 5100)],
            "tracks": [{"id": "doom", "label": "Doom", "visibility": "gm", "initial": 4400,
                "min": 0, "max": 9999}],
            "procedures": [{"id": "play", "label": "Play", "player_action": true, "steps": steps}]}});
        let host = crate::native_host::NativeHost::open(path, "t", campaign).unwrap();
        host.request(json!({"op": "tokens", "host_token": "h", "guest_token": "g"}))
            .unwrap();
        let ask = |seat: &str, mut request: Value, token: &Value| {
            request["connection_token"] = token.clone();
            request["connection_id"] = json!(seat);
            request["seat"] = json!(seat);
            let said = host.client_request(request).unwrap();
            assert_eq!(said["ok"], true, "{said}");
            said
        };
        let joined = |seat| {
            ask(seat, json!({"op": "join", "token": "g"}), &Value::Null)["connection_token"].clone()
        };
        let (ada, bo) = (joined("ada"), joined("bo"));
        let submit = |id: &str, mut command: Value| {
            command["schema"] = json!(1);
            command["id"] = json!(id);
            command["actor"] = json!("ada");
            ask("ada", json!({"op": "submit", "command": command}), &ada)
        };
        let check = |what: &str, seat: &str, said: &Value| {
            let mut out = vec![];
            found(said, "", &mut out);
            let own = |line: &String| seat == "ada" && line.contains(" = 62");
            out.retain(|line| !own(line));
            assert!(out.is_empty(), "{what}: {out:#?}");
            let said = said.to_string();
            for chance in ["\"rng\"", "\"seed\""] {
                assert!(!said.contains(chance), "{what}: {chance}");
            }
            let holds = |name: &str| said.contains(&format!("[\\\"ada\\\", \\\"{name}\\\"]"));
            assert!(holds("fame"), "{what}: everyone sees this one");
            assert_eq!(holds("purse"), seat == "ada", "{what}");
        };
        check(
            "c1",
            "ada",
            &submit("c1", json!({"type": "play", "procedure": "play"})),
        );
        check("view", "ada", &ask("ada", json!({"op": "view"}), &ada));
        check("view", "bo", &ask("bo", json!({"op": "view"}), &bo));
        let pause = host.table()["campaigns"]["t"]["pending"]["decision"].clone();
        let said = submit(
            "c2",
            json!({"type": "answer", "decision": pause, "choice": "yes"}),
        );
        check("c2", "ada", &said);
        check(
            "again",
            "ada",
            &submit(
                "c2",
                json!({"type": "answer", "decision": pause, "choice": "yes"}),
            ),
        );
        check("view", "ada", &ask("ada", json!({"op": "view"}), &ada));
        check("view", "bo", &ask("bo", json!({"op": "view"}), &bo));
        let _ = std::fs::remove_file(path);
    }
}
