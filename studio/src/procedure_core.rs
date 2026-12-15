//! Native preview of written numeric checks. The Book remains the only editable copy.
//! Compile on request, never while drawing a frame.
use super::*;
use enedi_core::{migration, model::Ruleset, rehearsal};

fn eligible(s: &Studio) -> bool {
    s.open_book_doc().is_some_and(|b| {
        b.family == "blank"
            && !b.built_in
            && b.kernels.is_none()
            && matches!(b.runtime_status.as_str(), "" | "book_only" | "procedures")
    })
}

fn inputs(s: &Studio, id: &str) -> Result<Value, String> {
    if !eligible(s) {
        return Err("This ruleset uses its own executor.".into());
    }
    let mut doc = Value::Object(document_map(s));
    if let Some(values) = doc["values"].as_array_mut() {
        for v in values {
            if let Some(n) = v["id"].as_str().and_then(|k| s.mechanic(k)) {
                if !n.is_i64() {
                    return Err(format!("{} needs a whole number.", pid(v)));
                }
                v["initial"] = n;
            }
        }
    }
    let proc = doc["procedures"]
        .as_array()
        .and_then(|a| a.iter().find(|p| pid(p) == id))
        .ok_or("Choose a saved or draft check.")?;
    let capture = proc["steps"][0]["as"].as_str().unwrap_or("");
    let face = preview_number(s, &preview_key(s, id, &format!("face-{capture}")));
    Ok(json!({"document":doc,"procedure":id,"face":face}))
}

fn resolve(input: &Value) -> Result<String, String> {
    let source = json!({"family":"blank","sheet":"written","procedures":input["document"]});
    let imported = migration::import_checks(&source)?;
    let doc: Ruleset =
        serde_json::from_value(imported["draft"].clone()).map_err(|e| e.to_string())?;
    let id = input["procedure"].as_str().ok_or("Missing procedure")?;
    let positions: Vec<i64> = input["face"].as_i64().into_iter().collect();
    let seed = if positions.is_empty() {
        getrandom::u64().map_err(|_| "Could not seed the test roll")?
    } else {
        1
    };
    let case = json!({"seed":seed,"commands":[{"kind":"play","seat":"actor.seat.player",
        "action":format!("actor.action.{id}"),"positions":positions}]});
    let result = rehearsal::rehearse(
        &doc,
        serde_json::from_value(case).map_err(|e| e.to_string())?,
    )?;
    let receipt = &result["receipts"][0];
    if receipt["accepted"] != true {
        return Err(receipt["reason"].as_str().unwrap_or("Check refused").into());
    }
    let reading = receipt["trace"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r.get("margin").is_some()))
        .ok_or("No check reading")?;
    let success = receipt["outputs"]
        .as_object()
        .and_then(|m| m.values().next())
        .and_then(Value::as_bool)
        .ok_or("Missing result")?;
    let outcome = if success { "Passed" } else { "Failed" };
    Ok(format!(
        "{outcome} · rolled {} against {} · margin {:+}",
        reading["value"],
        reading["threshold"],
        reading["margin"].as_i64().ok_or("Missing margin")?
    ))
}

fn run(s: &mut Studio, id: &str) {
    let key = preview_key(s, id, "native");
    let input = match inputs(s, id) {
        Ok(input) => input,
        Err(e) => {
            s.status = e;
            return;
        }
    };
    let message = resolve(&input).unwrap_or_else(|e| format!("Cannot rehearse this draft · {e}"));
    remember(
        s,
        &key,
        &json!({"input":input,"message":message}).to_string(),
    );
}

pub(super) fn controls(s: &Studio, k: &Kit, proc: &Value) -> Option<El> {
    if !eligible(s) {
        return None;
    }
    let step = &proc["steps"][0];
    if step["op"] != "roll" || step["count"]["lit"] != 1 {
        return None;
    }
    let sides = step["sides"].as_i64().filter(|v| (2..=1000).contains(v))?;
    let name = step["as"].as_str()?;
    let id = pid(proc);
    let key = preview_key(s, &id, &format!("face-{name}"));
    let saved = preview_key(s, &id, "native");
    let face = preview_number(s, &key);
    let mut panel = col()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .key("native-check")
        .child(shell::kicker(k, "Native check"))
        .child(shell::prose(
            k,
            "Test a numeric check in Rust. Leave the face empty to roll.",
        ));
    if let Some(setting) = step["against"]["ref"]
        .as_str()
        .and_then(|r| r.strip_prefix("value."))
    {
        let value = s
            .mechanic(setting)
            .and_then(|v| v.as_i64())
            .map(|v| v.to_string())
            .unwrap_or_else(|| "See draft".into());
        let target = setting.to_owned();
        panel = panel
            .child(inspector_pair(k, &pretty(setting), &value))
            .child(crate::paper::side_button(
                k,
                "Edit shared value",
                "native-values",
                false,
                move |s| author::open_definitions(s, "index", &target),
            ));
    }
    let pick = id.clone();
    panel = panel
        .child(crate::pickers::number_opt(
            k,
            s,
            &format!("{key}-native"),
            &format!("Fixed d{sides} face"),
            face,
            1..=sides,
            true,
            move |s, n| remember(s, &key, &n.map(|v| v.to_string()).unwrap_or_default()),
        ))
        .child(crate::paper::side_button(
            k,
            "Test in Rust",
            "native-run",
            false,
            move |s| run(s, &pick),
        ));
    if let Some(result) = s
        .drafts
        .get(&saved)
        .and_then(|v| serde_json::from_str::<Value>(&v.text).ok())
    {
        let current = inputs(s, &id).is_ok_and(|input| input == result["input"]);
        let message = if current {
            result["message"].as_str().unwrap_or("")
        } else {
            "Inputs changed. Run again."
        };
        panel = panel.child(shell::prose(k, message).key(if current {
            "native-result"
        } else {
            "native-stale"
        }));
    }
    Some(panel)
}
