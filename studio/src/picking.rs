//! The control a player uses to pick from a collection: choose some, share a
//! number out, or give each thing a job.
//!
//! The live table and the page that tries a book both draw this one, and the
//! rules' own check says when an answer is complete, so the button that sends it
//! opens exactly when the table would take it.
use crate::{Studio, pickers, shell};
use enedi_core::selection::{self, Limits};
use rune::*;
use rune_kit::*;
use serde_json::{Value, json};

/// Where a half-made answer waits until it is sent.
pub fn draft_key(action: &str) -> String {
    format!("@pick:{action}")
}

/// What has been picked so far, without anything that is no longer there.
pub fn picked(s: &Studio, action: &Value) -> Vec<Value> {
    let kept = s
        .drafts
        .get(&draft_key(action["id"].as_str().unwrap_or("")));
    let rows = kept.and_then(|kept| serde_json::from_str::<Value>(&kept.text).ok());
    let rows = rows.as_ref().and_then(Value::as_array);
    let things = things(action);
    (rows.into_iter().flatten())
        .filter(|row| things.iter().any(|thing| thing["id"] == row["id"]))
        .cloned()
        .collect()
}

fn things(action: &Value) -> Vec<Value> {
    let rows = action["pick"]["things"].as_array();
    rows.cloned().unwrap_or_default()
}

fn keep(s: &mut Studio, key: &str, rows: Vec<Value>) {
    let text = Value::Array(rows).to_string();
    s.drafts.insert(key.to_owned(), TextEdit::new(text));
}

/// Why the answer cannot be sent yet, in the rules' own words.
pub fn unfinished(s: &Studio, action: &Value) -> Option<String> {
    let limits = Limits::of(&action["pick"]);
    let rows = Value::Array(picked(s, action));
    selection::check(&limits, &things(action), &rows).err()
}

fn counted(n: i64, one: &str, several: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { several })
}

/// What the player is asked to do, and how far along they are.
fn says(limits: &Limits, rows: &[Value]) -> String {
    let held = rows.len() as i64;
    match limits.how.as_str() {
        "share" => {
            let spent: i64 = rows.iter().filter_map(|row| row["amount"].as_i64()).sum();
            format!(
                "Share out {}. {} left.",
                limits.total,
                (limits.total - spent).max(0)
            )
        }
        "assign" => "Give each one a job.".into(),
        _ if limits.most == 0 => "There is nothing left to choose.".into(),
        _ if limits.least == limits.most => {
            format!("Choose {}. {held} chosen.", limits.most)
        }
        _ if limits.least == 0 => format!("Choose up to {}. {held} chosen.", limits.most),
        _ => format!(
            "Choose {} to {}. {held} chosen.",
            limits.least,
            counted(limits.most, "thing", "things")
        ),
    }
}

/// Every thing there is to pick, and what the player has done with it.
pub fn panel(s: &Studio, k: &Kit, action: &Value) -> El {
    let id = action["id"].as_str().unwrap_or("");
    let key = draft_key(id);
    let limits = Limits::of(&action["pick"]);
    let rows = picked(s, action);
    let things = things(action);
    let mut panel = col()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .key(key.clone())
        .child(shell::prose(k, &says(&limits, &rows)));
    if !matches!(limits.how.as_str(), "share" | "assign") {
        return panel.child(chips(k, &key, &limits, &things, rows));
    }
    for thing in &things {
        let (id, label) = (
            thing["id"].as_str().unwrap_or("").to_owned(),
            thing["label"].as_str().unwrap_or(""),
        );
        let now = rows.iter().find(|row| row["id"] == id.as_str());
        let others: Vec<Value> = (rows.iter().filter(|row| row["id"] != id.as_str()))
            .cloned()
            .collect();
        let (at, key) = (format!("{key}/{id}"), key.clone());
        if limits.how == "share" {
            let now = now.and_then(|row| row["amount"].as_i64()).unwrap_or(0);
            let most = limits.each_most;
            panel = panel.child(pickers::number(
                k,
                s,
                &at,
                label,
                now,
                0..=most,
                move |s, n| {
                    let mut rows = others.clone();
                    if n > 0 {
                        rows.push(json!({"id": id, "amount": n}));
                    }
                    keep(s, &key, rows);
                },
            ));
            continue;
        }
        let jobs: Vec<(String, String)> = (limits.slots.iter())
            .map(|job| {
                let id = job["id"].as_str().unwrap_or("");
                (id.into(), job["label"].as_str().unwrap_or(id).into())
            })
            .collect();
        let now = now.and_then(|row| row["slot"].as_str()).unwrap_or("");
        let held = now.to_owned();
        panel = panel.child(pickers::choice_chips(
            k,
            label,
            &at,
            &jobs,
            &[now.to_owned()],
            move |s, job| {
                let mut rows = others.clone();
                // Pressing the same job again takes it back.
                if job != held {
                    rows.push(json!({"id": id, "slot": job}));
                }
                keep(s, &key, rows);
            },
        ));
    }
    panel
}

fn chips(k: &Kit, key: &str, limits: &Limits, things: &[Value], rows: Vec<Value>) -> El {
    let chosen: Vec<String> = (rows.iter())
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .collect();
    let options: Vec<(String, String)> = (things.iter())
        .map(|thing| {
            let id = thing["id"].as_str().unwrap_or("").to_owned();
            let label = thing["label"].as_str().unwrap_or(&id);
            let label = match chosen.iter().position(|row| *row == id) {
                Some(at) if limits.ordered => format!("{}. {label}", at + 1),
                _ => label.to_owned(),
            };
            (id, label)
        })
        .collect();
    let (store, one, now) = (key.to_owned(), limits.most == 1, chosen.clone());
    let asked = if limits.ordered {
        "In the order you press them"
    } else {
        "To choose from"
    };
    pickers::choice_chips(k, asked, key, &options, &chosen, move |s, id| {
        let mut next = now.clone();
        match next.iter().position(|row| row == id) {
            Some(at) => {
                next.remove(at);
            }
            None => {
                if one {
                    next.clear();
                }
                next.push(id.to_owned());
            }
        }
        let rows = next.iter().map(|id| json!({"id": id})).collect();
        keep(s, &store, rows);
    })
}
