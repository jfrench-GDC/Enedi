//! Requirement 24: every recorded question about a built-in game gets the answer
//! that the Python rules agreed with. `engine/tests/record_play.py` keeps them.

use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use enedi_core::catalogue_play::act;
use lzma_rust2::XzReader;
use regex::{Captures, Regex};
use serde_json::{json, Map, Value};

/// `old` with the recorded change made to it.
fn change(old: &Value, told: &Value) -> Value {
    if told.is_null() {
        return old.clone();
    }
    if let Some(new) = told.get("is") {
        return new.clone();
    }
    if let Some(rows) = told.get("keys").and_then(Value::as_object) {
        let mut new = old.as_object().unwrap().clone();
        for key in told["gone"].as_array().into_iter().flatten() {
            new.shift_remove(key.as_str().unwrap());
        }
        for (key, row) in rows {
            let made = change(new.get(key).unwrap_or(&Value::Null), row);
            new.insert(key.clone(), made);
        }
        if let Some(order) = told["order"].as_array() {
            let mut sorted = Map::new();
            for key in order {
                let key = key.as_str().unwrap();
                sorted.insert(key.into(), new.shift_remove(key).unwrap());
            }
            new = sorted;
        }
        return Value::Object(new);
    }
    let place = |key: &str| told[key].as_u64().unwrap() as usize;
    if let Some(old) = old.as_str() {
        let old: Vec<char> = old.chars().collect();
        let (start, end) = (place("at"), place("at") + place("cut"));
        let put = told["put"].as_str().unwrap();
        let new: String = old[..start]
            .iter()
            .copied()
            .chain(put.chars())
            .chain(old[end..].iter().copied())
            .collect();
        return json!(new);
    }
    let old = old.as_array().unwrap();
    if told.get("rows").is_some() {
        // A row past the end is told from the last one.
        let row = |at: usize| change(&old[at.min(old.len() - 1)], &told["rows"][at.to_string()]);
        return (0..place("long")).map(row).collect();
    }
    let mut new = old.clone();
    let at = place("at");
    new.splice(
        at..at + place("cut"),
        told["put"].as_array().unwrap().iter().cloned(),
    );
    Value::Array(new)
}

fn made_id() -> &'static Regex {
    static FOUND: OnceLock<Regex> = OnceLock::new();
    FOUND.get_or_init(|| {
        Regex::new(r"\b(ev|f|r|roll|st|atk|utt|omen|enemy-[\w -]+?)_[0-9a-f]{8,}\b").unwrap()
    })
}

fn stamp() -> &'static Regex {
    static FOUND: OnceLock<Regex> = OnceLock::new();
    FOUND.get_or_init(|| Regex::new(r"\d{4}-\d\d-\d\dT[0-9:.]+(?:Z|\+00:00)?").unwrap())
}

/// Two answers side by side. New ids and times differ each time a game is
/// played, so words that differ are compared again without them.
#[derive(Default)]
struct Compared {
    /// What each new event or spoken line is called: its place in the campaign.
    names: HashMap<String, String>,
    found: Vec<String>,
}

impl Compared {
    fn new(ours: &Value, kept: &Value) -> Compared {
        let mut compared = Compared::default();
        for answer in [ours, kept] {
            let rows = |key: &str| answer["campaign"][key].as_array().into_iter().flatten();
            for (at, row) in rows("event_log").chain(rows("utterances")).enumerate() {
                let id = row["id"].as_str().unwrap_or_default();
                compared.names.insert(id.into(), format!("row-{at}"));
            }
        }
        compared.look(ours, kept, "");
        compared
    }

    fn plain(&self, text: &str) -> String {
        let text = made_id().replace_all(text, |found: &Captures| {
            let named = self.names.get(&found[0]).cloned();
            named.unwrap_or_else(|| format!("{}_new", &found[1]))
        });
        stamp().replace_all(&text, "then").into_owned()
    }

    /// Collect every place the two differ, so that a failure names the field.
    fn look(&mut self, ours: &Value, kept: &Value, path: &str) {
        match (ours, kept) {
            (Value::Object(a), Value::Object(b)) => {
                if a.keys().any(|key| !b.contains_key(key)) || a.len() != b.len() {
                    // Something may be filed under an id of its own.
                    let named = |rows: &Map<String, Value>| {
                        let rows = rows.iter().filter(|row| row.0 != "last_turn_ms");
                        rows.map(|(key, row)| (self.plain(key), row.clone()))
                            .collect::<Map<_, _>>()
                    };
                    let (a, b) = (named(a), named(b));
                    for key in b.keys().filter(|key| !a.contains_key(*key)) {
                        self.found.push(format!("{path}.{key}: not there now"));
                    }
                    for (key, row) in &a {
                        match b.get(key) {
                            Some(kept) => self.look(row, kept, &format!("{path}.{key}")),
                            None => self.found.push(format!("{path}.{key}: not there before")),
                        }
                    }
                    return;
                }
                for (key, row) in a {
                    // These only tell one showing of a card from the next.
                    let showing = match key.as_str() {
                        "last_turn_ms" => true,
                        "event_id" | "decision" => row.is_null() == b[key].is_null(),
                        _ => false,
                    };
                    if !showing {
                        self.look(row, &b[key], &format!("{path}.{key}"));
                    }
                }
            }
            (Value::Array(a), Value::Array(b)) if path == ".campaign.edges" => {
                let sorted = |rows: &[Value]| {
                    let mut rows: Vec<_> = rows
                        .iter()
                        .map(|row| self.plain(&row.to_string()))
                        .collect();
                    rows.sort();
                    rows
                };
                if a != b && sorted(a) != sorted(b) {
                    self.found.push(format!("{path}: other links"));
                }
            }
            (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
                for (at, (a, b)) in a.iter().zip(b).enumerate() {
                    if a != b {
                        self.look(a, b, &format!("{path}[{at}]"));
                    }
                }
            }
            (Value::String(a), Value::String(b)) if a == b || self.plain(a) == self.plain(b) => {}
            _ if ours == kept => {}
            _ => self.found.push(format!("{path}: now {ours}, kept {kept}")),
        }
    }
}

fn read(file: &Path) -> HashMap<String, Value> {
    let packed = BufReader::new(File::open(file).unwrap());
    let kept = BufReader::new(XzReader::new(packed, false));
    serde_json::from_reader(kept).unwrap()
}

/// The answer that was kept for a question. `known` holds the latest of each part
/// of an answer, which the next one is told from.
fn kept_answer(question: &Value, step: &Value, known: &mut Map<String, Value>) -> Value {
    let Some(parts) = step[4].as_array() else {
        return change(&Value::Null, &step[2]);
    };
    for key in ["campaign", "memory"] {
        if let Some(row) = question.get(key) {
            known.insert(key.into(), row.clone());
        }
    }
    // A refusal shows the screen inside another answer.
    let refused = step[5] == true;
    if refused {
        let screen = known.remove("body").unwrap_or_default();
        known.insert("body".into(), json!({ "state": screen }));
    }
    let from: Map<_, _> = parts
        .iter()
        .map(|key| key.as_str().unwrap().to_string())
        .map(|key| (key.clone(), known.get(&key).cloned().unwrap_or_default()))
        .collect();
    let answer = change(&Value::Object(from), &step[2]);
    let short = step[3].as_array().unwrap();
    for (key, row) in answer.as_object().unwrap() {
        if !short.iter().any(|name| name == key) {
            known.insert(key.clone(), row.clone());
        }
    }
    if refused {
        let screen = known["body"]["state"].clone();
        known.insert("body".into(), screen);
    }
    answer
}

/// Ask one game's questions again. The count of them, or the first difference.
fn play(steps: &Value, rules: &HashMap<String, Value>) -> Result<usize, String> {
    let steps = steps.as_array().unwrap();
    let mut asked = json!({});
    let mut known = Map::new();
    for (at, step) in steps.iter().enumerate() {
        let mut from = asked;
        if step[0] == true {
            for key in ["campaign", "memory"] {
                if let Some(row) = known.get(key) {
                    from[key] = row.clone();
                }
            }
        }
        let question = change(&from, &step[1]);
        let kept = kept_answer(&question, step, &mut known);
        let mut whole = question.clone();
        for key in ["profile", "rules"] {
            if let Some(name) = question[key].as_str() {
                whole[key] = rules[&format!("rules/{name}.json")].clone();
            }
        }
        let ours = act(whole);
        let mut found = Compared::new(&ours, &kept).found;
        if !found.is_empty() {
            found.truncate(5);
            let what = [&question["request"], &question["spec"]];
            return Err(format!("step {at}, {what:?}: {found:#?}"));
        }
        asked = question;
    }
    Ok(steps.len())
}

/// The recordings, in four parts that run beside each other.
fn part(number: usize) {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/recorded");
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    let (mut played, mut wrong) = (0, Vec::new());
    for file in files.into_iter().skip(number).step_by(4) {
        let kept = read(&file);
        let mut games: Vec<_> = kept
            .iter()
            .filter(|row| !row.0.starts_with("rules/"))
            .collect();
        games.sort_by_key(|row| row.0);
        for (name, steps) in games {
            match play(steps, &kept) {
                Ok(steps) => played += steps,
                Err(why) => wrong.push(format!("{name}, {why}")),
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(played > 0, "nothing was recorded");
}

#[test]
fn requirement_24_recorded_games_play_the_same_1_of_4() {
    part(0);
}

#[test]
fn requirement_24_recorded_games_play_the_same_2_of_4() {
    part(1);
}

#[test]
fn requirement_24_recorded_games_play_the_same_3_of_4() {
    part(2);
}

#[test]
fn requirement_24_recorded_games_play_the_same_4_of_4() {
    part(3);
}

/// The comparison leaves out new ids and times, and nothing else.
#[test]
fn a_different_answer_is_noticed() {
    let kept = json!({"campaign": {"hp": 9, "event_log": [{"id": "ev_0123456789ab", "ts": "2026-01-01T00:00:00Z"}],
        "edges": [["pc", "knows", "ev_0123456789ab"], ["pc", "at", "yard"]]}});
    let mut ours = json!({"campaign": {"hp": 9, "event_log": [{"id": "ev_ba9876543210", "ts": "2026-02-02T00:00:00Z"}],
        "edges": [["pc", "at", "yard"], ["pc", "knows", "ev_ba9876543210"]]}});
    assert!(Compared::new(&ours, &kept).found.is_empty());
    ours["campaign"]["hp"] = json!(8);
    ours["campaign"]["edges"][0][2] = json!("gate");
    ours["campaign"]["new"] = json!(true);
    let found = Compared::new(&ours, &kept).found;
    assert_eq!(found.len(), 3, "{found:?}");
}
