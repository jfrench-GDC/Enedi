//! Play for the shipped catalogue games, over the same saved campaign the
//! Python table keeps. A rule this host does not have yet comes back marked
//! `missing`, with nothing changed, so the caller can leave the game where it is.

mod journal;
mod light;
mod scene;
mod table;
mod value;
mod view;

use serde_json::{json, Value};

use table::{missing, Play, Table};
use value::{raw_text, truthy};

pub use table::Refusal;

/// Apply one action to a saved campaign.
///
/// The request names the `profile`, the `campaign`, the `actor`, the `action`
/// and what it is about (`target`). A refused action returns the campaign as it
/// came in.
pub fn act(request: Value) -> Value {
    let Value::Object(mut request) = request else {
        return json!({"ok": false, "reason": "a request must be an object"});
    };
    let mut take = |key: &str| request.remove(key).unwrap_or(Value::Null);
    let (profile, campaign) = (take("profile"), take("campaign"));
    let (actor, action, target) = (
        raw_text(&take("actor")),
        raw_text(&take("action")),
        raw_text(&take("target")),
    );
    let mut table = Table::new(campaign.clone(), profile);
    match perform(&mut table, &actor, &action, &target) {
        Ok(mut result) => {
            if let Some(result) = result.as_object_mut() {
                result.insert("ok".into(), json!(true));
            }
            json!({
                "ok": true, "result": result, "results": table.results, "campaign": table.campaign,
            })
        }
        Err(refusal) => json!({
            "ok": false, "reason": refusal.reason, "told": refusal.told,
            "missing": refusal.missing, "campaign": campaign,
        }),
    }
}

fn perform(table: &mut Table, actor: &str, action: &str, target: &str) -> Play<Value> {
    // These change what walking, talking and looking do, so they are not
    // half-played here.
    for (kind, what) in [("pool", "play with a dice pool"), ("quorum", "debate play")] {
        if truthy(&table.profile[kind]) {
            return missing(what);
        }
    }
    match action {
        "glance" => table.glance(actor),
        "examine" => table.examine(actor, target),
        "take" => table.take(actor, target),
        "read" => table.read(actor, target),
        "talk" => table.talk(actor, target),
        "travel" => table.travel(actor, target),
        "review_journal" => table.review_journal(actor, target).map(|()| Value::Null),
        "note" => {
            table.note_mentions(actor, target);
            table.places_mentioned(actor, target);
            Ok(Value::Null)
        }
        "screen" => Ok(table.screen(actor, target == "gm")),
        _ => missing(&format!("the action {action}")),
    }
}
