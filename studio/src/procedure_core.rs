//! Native preview of written checks, dice, choices and conditional effects.
//! The Book remains the only editable copy. Compile on request, never while drawing a frame.
//! The live runner is not called and is not given these results.
use super::*;
use enedi_core::{
    commitments, executor, migration, model::Ruleset, questions, rehearsal, selection,
};

fn eligible(s: &Studio) -> bool {
    s.open_book_doc().is_some_and(|b| {
        b.holds_its_rules()
            && !b.built_in
            && b.kernels.is_none()
            && matches!(b.runtime_status.as_str(), "" | "book_only" | "procedures")
    })
}

fn instrument_faces(s: &Studio, step: &Value) -> Option<Vec<Value>> {
    let id = step["instrument"].as_str()?;
    document_map(s)
        .get("instruments")?
        .as_array()?
        .iter()
        .find(|row| pid(row) == id)?
        .get("faces")?
        .as_array()
        .cloned()
}

fn face_count(s: &Studio, step: &Value) -> Option<i64> {
    if let Some(faces) = instrument_faces(s, step) {
        return i64::try_from(faces.len()).ok().filter(|n| *n >= 1);
    }
    step["sides"].as_i64().filter(|v| (2..=1000).contains(v))
}

fn choice_step(proc: &Value) -> Option<&Value> {
    proc["steps"].as_array()?.iter().find(|step| {
        step["op"] == "choice" && step.get("external").is_none() && step["options"].is_array()
    })
}

fn helper_choice<'a>(doc: &'a Value, proc: &Value) -> Option<&'a Value> {
    let helper = window_step(proc)?["procedure"].as_str()?;
    let row = doc["procedures"]
        .as_array()?
        .iter()
        .find(|row| pid(row) == helper)?;
    choice_step(row)
}

fn window_step(proc: &Value) -> Option<&Value> {
    proc["steps"].as_array()?.iter().find(|step| {
        step["op"] == "wait"
            && matches!(
                step["kind"].as_str(),
                Some("before") | Some("after") | Some("reaction")
            )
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
    let doc = crate::procedure_ui::journeys_page::dealt(s, doc);
    let proc = doc["procedures"]
        .as_array()
        .and_then(|a| a.iter().find(|p| pid(p) == id))
        .ok_or("Choose a saved or draft check.")?
        .clone();
    let helper_pick = helper_choice(&doc, &proc).and_then(|_| {
        s.drafts
            .get(&preview_key(s, id, "helper-choice"))
            .map(|edit| edit.text.clone())
            .filter(|text| !text.is_empty())
    });
    let capture = proc["steps"]
        .as_array()
        .and_then(|steps| steps.iter().find(|step| step["op"] == "roll"))
        .and_then(|step| step["as"].as_str())
        .unwrap_or("");
    let face = preview_number(s, &preview_key(s, id, &format!("face-{capture}")));
    let option = s
        .drafts
        .get(&preview_key(s, id, "choice"))
        .map(|edit| edit.text.clone())
        .filter(|text| !text.is_empty());
    let window = s
        .drafts
        .get(&preview_key(s, id, "window"))
        .map(|edit| edit.text.clone())
        .filter(|text| !text.is_empty());
    let mut answers = serde_json::Map::new();
    if let Some(step) = choice_step(&proc) {
        for seat in named_choice_seats(step) {
            if let Some(option) = s
                .drafts
                .get(&preview_key(s, id, &format!("choice-{seat}")))
                .map(|edit| edit.text.clone())
                .filter(|text| !text.is_empty())
            {
                answers.insert(seat, json!(option));
            }
        }
    }
    let target = s
        .drafts
        .get("@try.target")
        .map(|edit| edit.text.clone())
        .filter(|text| !text.is_empty());
    Ok(
        json!({"document":doc,"procedure":id,"face":face,"option":option,"answers":answers,"window":window,"helper_choice":helper_pick,"target":target}),
    )
}

fn named_choice_seats(step: &Value) -> Vec<String> {
    step.get("participants")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect()
}

fn rehearsal_seat(name: &str) -> String {
    if name.contains(".seat.") {
        name.to_string()
    } else {
        format!("{name}.seat.player")
    }
}

fn seat_label(s: &Studio, seat: &str) -> String {
    s.open_book_doc()
        .and_then(|book| {
            book.characters.iter().find_map(|person| {
                let id = person.get("id").and_then(Value::as_str)?;
                if id != seat {
                    return None;
                }
                Some(
                    person
                        .get("name")
                        .and_then(Value::as_str)
                        .filter(|text| !text.is_empty())
                        .unwrap_or(id)
                        .to_string(),
                )
            })
        })
        .unwrap_or_else(|| seat.to_string())
}

fn face_text(value: &Value) -> String {
    if let Some(number) = value.get("number").and_then(Value::as_i64) {
        return number.to_string();
    }
    if let Some(symbol) = value.get("symbol").and_then(Value::as_str) {
        return symbol.to_string();
    }
    if value == "blank" {
        return "blank".into();
    }
    value.to_string()
}

fn describe(receipt: &Value) -> Result<String, String> {
    if receipt["pending"].is_object() {
        let prompt = receipt["pending"]["prompt"]
            .as_str()
            .unwrap_or("Choose an answer");
        return Ok(format!("Waiting · {prompt}"));
    }
    if receipt["accepted"] != true {
        return Err(receipt["reason"].as_str().unwrap_or("Check refused").into());
    }
    let trace = receipt["trace"].as_array();
    let mut message = if let Some(reading) =
        trace.and_then(|rows| rows.iter().find(|row| row.get("margin").is_some()))
    {
        let success = receipt["outputs"]
            .as_object()
            .and_then(|map| map.values().next())
            .and_then(Value::as_bool)
            .ok_or("Missing result")?;
        let outcome = if success { "Passed" } else { "Failed" };
        format!(
            "{outcome} · rolled {} against {} · margin {:+}",
            reading["value"],
            reading["threshold"],
            reading["margin"].as_i64().ok_or("Missing margin")?
        )
    } else if let Some(face) =
        trace.and_then(|rows| rows.iter().find(|row| row.get("face").is_some()))
    {
        format!("Rolled {}", face_text(&face["face"]))
    } else {
        "Ran".into()
    };
    let mut extra = Vec::new();
    for row in trace.into_iter().flatten() {
        if let (Some(account), Some(before), Some(after)) = (
            row["account"].as_str(),
            row["before"].as_i64(),
            row["after"].as_i64(),
        ) {
            let name = pretty(account.rsplit('.').next().unwrap_or(account));
            extra.push(format!("{name} {before} → {after}"));
        }
        if let Some(applied) = row["applied"].as_str() {
            extra.push(format!(
                "Applied {}",
                pretty(applied.rsplit('.').next().unwrap_or(applied))
            ));
        }
    }
    if !extra.is_empty() {
        message.push_str(" · ");
        message.push_str(&extra.join(" · "));
    }
    Ok(message)
}

/// A try happens at an empty place, so an action that counts the foes near finds none.
fn nobody_near(value: &mut Value) {
    if value["ref"] == enedi_core::journeys::FOES_NEAR {
        *value = json!({"lit": 0});
        return;
    }
    match value {
        Value::Array(rows) => rows.iter_mut().for_each(nobody_near),
        Value::Object(map) => map.values_mut().for_each(nobody_near),
        _ => {}
    }
}

fn resolve(input: &Value) -> Result<String, String> {
    let mut document = input["document"].clone();
    if let Some(map) = document.as_object_mut() {
        // This page tries one written action. The Play tab has its own table.
        map.remove("journeys");
    }
    nobody_near(&mut document);
    let source = json!({"family":"blank","sheet":"written","procedures":document});
    let imported = match migration::import_checks(&source) {
        Ok(imported) => imported,
        // The table runs a sound document as it is written, whatever a check draft can hold.
        // A die whose faces are not numbers cannot be compared, so that fault still shows.
        Err(error)
            if !error.contains("NON_NUMERIC_DIE")
                && enedi_core::procedure_diagnose::diagnose(&source["procedures"]).is_empty() =>
        {
            return preview_procedure(input, &source["procedures"]);
        }
        Err(error) => return Err(error),
    };
    if imported.get("scope").and_then(Value::as_str) == Some("procedure_document") {
        return preview_procedure(input, &imported["document"]);
    }
    let doc: Ruleset =
        serde_json::from_value(imported["draft"].clone()).map_err(|e| e.to_string())?;
    let id = input["procedure"].as_str().ok_or("Missing procedure")?;
    let positions: Vec<i64> = input["face"].as_i64().into_iter().collect();
    let seed = if positions.is_empty() {
        getrandom::u64().map_err(|_| "Could not seed the test roll")?
    } else {
        1
    };
    let mut play = json!({"kind":"play","seat":"actor.seat.player",
        "action":format!("actor.action.{id}"),"positions":positions});
    let mut case = json!({"seed":seed});
    if let Some(target) = input["target"].as_str().filter(|text| !text.is_empty()) {
        play["target"] = json!(target);
        case["target_view"] = json!({
            "actor": "actor",
            "kind": "pc",
            "location": "try",
            "alive": true,
            "present": true,
            "ended": false,
            "scene_actors": [
                {"id": "actor", "kind": "pc", "alive": true, "location": "try", "hidden": false},
                {"id": target, "kind": "enemy", "alive": true, "location": "try", "hidden": false}
            ]
        });
    }
    let mut commands = vec![play];
    let proc = input["document"]["procedures"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| pid(row) == id));
    let together = proc
        .and_then(choice_step)
        .map(named_choice_seats)
        .unwrap_or_default();
    let mut ticket = 1;
    if let Some(steps) = proc.and_then(|row| row["steps"].as_array()) {
        for step in steps {
            if step["op"] == "choice" && step.get("external").is_none() {
                if together.len() >= 2 {
                    if let Some(answers) = input["answers"].as_object() {
                        for seat in &together {
                            if let Some(option) = answers.get(seat).and_then(Value::as_str) {
                                commands.push(json!({
                                    "kind":"answer",
                                    "seat": rehearsal_seat(seat),
                                    "ticket": ticket,
                                    "option": option
                                }));
                            }
                        }
                    }
                } else if let Some(option) =
                    input["option"].as_str().filter(|text| !text.is_empty())
                {
                    commands.push(json!({
                        "kind":"answer",
                        "seat":"actor.seat.player",
                        "ticket": ticket,
                        "option": option
                    }));
                }
                ticket += 1;
            } else if step["op"] == "wait"
                && matches!(
                    step["kind"].as_str(),
                    Some("before") | Some("after") | Some("reaction")
                )
            {
                if let Some(option) = input["window"].as_str().filter(|text| !text.is_empty()) {
                    commands.push(json!({
                        "kind":"answer",
                        "seat":"actor.seat.player",
                        "ticket": ticket,
                        "option": option
                    }));
                    if option == "play" {
                        if let Some(choice) = input["helper_choice"]
                            .as_str()
                            .filter(|text| !text.is_empty())
                        {
                            ticket += 1;
                            commands.push(json!({
                                "kind":"answer",
                                "seat":"actor.seat.player",
                                "ticket": ticket,
                                "option": choice
                            }));
                        }
                    }
                }
                ticket += 1;
            }
        }
    } else if together.len() >= 2 {
        if let Some(answers) = input["answers"].as_object() {
            for seat in &together {
                if let Some(option) = answers.get(seat).and_then(Value::as_str) {
                    commands.push(json!({
                        "kind":"answer",
                        "seat": rehearsal_seat(seat),
                        "ticket":1,
                        "option": option
                    }));
                }
            }
        }
    } else if let Some(option) = input["option"].as_str().filter(|text| !text.is_empty()) {
        commands
            .push(json!({"kind":"answer","seat":"actor.seat.player","ticket":1,"option":option}));
    }
    case["commands"] = json!(commands);
    let result = rehearsal::rehearse(
        &doc,
        serde_json::from_value(case).map_err(|e| e.to_string())?,
    )?;
    let receipt = result["receipts"]
        .as_array()
        .and_then(|rows| rows.last())
        .ok_or("No rehearsal result")?;
    describe(receipt)
}

/// Run the same procedure document the pin stores. A fixed face is forced on
/// the named roll so the preview and a later seated roll can be compared.
fn preview_procedure(input: &Value, document: &Value) -> Result<String, String> {
    let id = input["procedure"].as_str().ok_or("Missing procedure")?;
    let mut force = serde_json::Map::new();
    if let Some(face) = input["face"].as_i64() {
        let capture = document["procedures"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == id))
            .and_then(|row| row["steps"].as_array())
            .and_then(|steps| steps.iter().find(|step| step["op"] == "roll"))
            .and_then(|step| step["as"].as_str())
            .unwrap_or("roll");
        force.insert(capture.to_string(), json!([face]));
    }
    let mut session = json!({
        "document": document,
        "seed_state": {"state": 1},
        "force": force,
    });
    if questions::used(document) || selection::used(document) {
        // Two stand-ins sit beside the character being tried, so a question has
        // somebody to go to.
        session["seats"] = json!(["table", "second", "third"]);
        session["aim"] = json!("second");
    }
    let inputs = match input
        .get("option")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
    {
        Some(option) => json!({"choice": option}),
        None => json!({}),
    };
    let raw = executor::start(
        &session.to_string(),
        id,
        &inputs.to_string(),
        "table",
        "[]",
        false,
    )?;
    let mut result: Value = serde_json::from_str(&raw).map_err(|error| error.to_string())?;
    // Every seat a rule asks gives the answer chosen on this page.
    for _ in 0..60 {
        let pause = &result["waiting"];
        if pause["launch"].is_object() {
            let board = &pause["launch"];
            let pieces = board["pieces"].as_array().cloned().unwrap_or_default();
            let push = enedi_core::skill_tests::simplest(board, &pieces).to_value();
            let session = result["session"].to_string();
            let raw = executor::resume(&session, &json!({ "push": push }).to_string(), false)?;
            result = serde_json::from_str(&raw).map_err(|error| error.to_string())?;
            continue;
        }
        if pause["pick"].is_object() {
            // Nobody is here to pick, so the simplest answer stands in for them.
            let options = pause["options"].as_array().cloned().unwrap_or_default();
            let picked = selection::simplest(&selection::Limits::of(&pause["pick"]), &options);
            let choice = json!({"picked": picked, "actor": pause["recipient"]});
            let session = result["session"].to_string();
            let raw = executor::resume(&session, &choice.to_string(), false)?;
            result = serde_json::from_str(&raw).map_err(|error| error.to_string())?;
            continue;
        }
        let seats = ["table", "second", "third"];
        let waits = |seat: &&str| questions::waits_for(pause, seat) == Some(true);
        let Some(seat) = seats.into_iter().find(waits) else {
            break;
        };
        let option = input["option"].as_str().filter(|text| !text.is_empty());
        let choice = match (commitments::stand_in(pause, seat, option), option) {
            (Some(choice), _) => choice,
            (None, Some(option)) => json!({"option": option, "actor": seat}),
            (None, None) => break,
        };
        let session = result["session"].to_string();
        let raw = executor::resume(&session, &choice.to_string(), false)?;
        result = serde_json::from_str(&raw).map_err(|error| error.to_string())?;
    }
    let status = result.get("status").and_then(Value::as_str).unwrap_or("");
    if status == "refused" {
        let reason = result
            .get("reason")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .unwrap_or("The procedure refused this draft.");
        return Err(reason.to_string());
    }
    let outputs = result.get("outputs").cloned().unwrap_or(json!({}));
    if questions::waits_for(&result["waiting"], "").is_some() {
        let prompt = result["waiting"]["prompt"].as_str().unwrap_or("");
        return Ok(format!("Waiting for another player · {prompt}"));
    }
    if status.starts_with("waiting_") {
        return Ok(format!("Waiting · {status}"));
    }
    Ok(format!("Ran · {status} · {outputs}"))
}

/// What the author chose for this test. The rule itself is compared by its basis.
fn answers_of(mut input: Value) -> Value {
    if let Some(input) = input.as_object_mut() {
        input.remove("document");
    }
    input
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
    let answers = answers_of(input);
    let rule = s.procedure_basis(id);
    remember(
        s,
        &key,
        &json!({"answers":answers,"rule":rule,"message":message}).to_string(),
    );
}

pub(super) fn controls(s: &Studio, k: &Kit, proc: &Value) -> Option<El> {
    if !eligible(s) {
        return None;
    }
    let roll = proc["steps"]
        .as_array()
        .and_then(|steps| steps.iter().find(|step| step["op"] == "roll"));
    let choice = choice_step(proc);
    let window = window_step(proc);
    let document = Value::Object(document_map(s));
    let helper = helper_choice(&document, proc);
    let faces = roll.and_then(|step| {
        if step["count"]["lit"] == 1 {
            face_count(s, step)
        } else {
            None
        }
    });
    if proc["steps"].as_array().is_none_or(Vec::is_empty) {
        return None;
    }
    let id = pid(proc);
    let saved = preview_key(s, &id, "native");
    let mut panel = col()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .key("native-check")
        .child(shell::kicker(k, "Native check"))
        .child(shell::prose(
            k,
            if roll.is_some() {
                "Test this draft in Rust. The table still rolls the numbered die."
            } else {
                "Test this draft in Rust."
            },
        ));
    if let Some(step) = roll {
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
        if let Some(span) = faces {
            let name = step["as"].as_str().unwrap_or("roll");
            let key = preview_key(s, &id, &format!("face-{name}"));
            let face = preview_number(s, &key);
            let label = if let Some(instrument) = step["instrument"].as_str() {
                format!("Fixed {} face", pretty(instrument))
            } else {
                format!("Fixed d{span} face")
            };
            if step["instrument"].is_string() {
                panel = panel.child(shell::prose(
                    k,
                    "This test reads the instrument's faces. Leave the face empty to roll.",
                ));
            }
            panel = panel.child(crate::pickers::number_opt(
                k,
                s,
                &format!("{key}-native"),
                &label,
                face,
                1..=span,
                true,
                move |s, n| remember(s, &key, &n.map(|v| v.to_string()).unwrap_or_default()),
            ));
        }
    }
    if let Some(step) = choice {
        let together = named_choice_seats(step);
        if together.len() >= 2 {
            for seat in together {
                let key = preview_key(s, &id, &format!("choice-{seat}"));
                panel = panel.child(shell::kicker(k, &seat_label(s, &seat)));
                for option in step["options"].as_array().into_iter().flatten() {
                    let Some(value) = option["id"].as_str().map(str::to_owned) else {
                        continue;
                    };
                    let label = option["label"].as_str().unwrap_or(&value).to_string();
                    let draft = key.clone();
                    let selected = s.drafts.get(&key).is_some_and(|edit| edit.text == value);
                    let seat_key = seat.clone();
                    panel = panel.child(crate::paper::side_button(
                        k,
                        &label,
                        format!("native-option-{seat_key}-{value}"),
                        selected,
                        move |s| remember(s, &draft, if selected { "" } else { &value }),
                    ));
                }
            }
        } else {
            let key = preview_key(s, &id, "choice");
            panel = panel.child(shell::kicker(k, "Answer"));
            for option in step["options"].as_array().into_iter().flatten() {
                let Some(value) = option["id"].as_str().map(str::to_owned) else {
                    continue;
                };
                let label = option["label"].as_str().unwrap_or(&value).to_string();
                let draft = key.clone();
                let selected = s.drafts.get(&key).is_some_and(|edit| edit.text == value);
                panel = panel.child(crate::paper::side_button(
                    k,
                    &label,
                    format!("native-option-{value}"),
                    selected,
                    move |s| remember(s, &draft, if selected { "" } else { &value }),
                ));
            }
        }
    }
    if let Some(step) = window {
        let key = preview_key(s, &id, "window");
        panel = panel.child(shell::kicker(k, "Window"));
        let can_pass = step.get("kind").and_then(Value::as_str) != Some("reaction")
            || step.get("optional") != Some(&json!(false));
        let answers: &[(&str, &str)] = if can_pass {
            &[("play", "Play"), ("pass", "Pass")]
        } else {
            &[("play", "Play")]
        };
        for (value, label) in answers {
            let draft = key.clone();
            let selected = s.drafts.get(&key).is_some_and(|edit| edit.text == *value);
            let value = *value;
            panel = panel.child(crate::paper::side_button(
                k,
                label,
                format!("native-window-{value}"),
                selected,
                move |s| remember(s, &draft, if selected { "" } else { value }),
            ));
        }
    }
    if let Some(step) = helper {
        let key = preview_key(s, &id, "helper-choice");
        panel = panel.child(shell::kicker(k, "Helper choice"));
        for option in step["options"].as_array().into_iter().flatten() {
            let Some(value) = option["id"].as_str().map(str::to_owned) else {
                continue;
            };
            let label = option["label"].as_str().unwrap_or(&value).to_string();
            let draft = key.clone();
            let selected = s.drafts.get(&key).is_some_and(|edit| edit.text == value);
            panel = panel.child(crate::paper::side_button(
                k,
                &label,
                format!("native-helper-option-{value}"),
                selected,
                move |s| remember(s, &draft, if selected { "" } else { &value }),
            ));
        }
    }
    let pick = id.clone();
    panel = panel.child(crate::paper::side_button(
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
        let current = result["rule"] == s.procedure_basis(&id)
            && inputs(s, &id).is_ok_and(|input| answers_of(input) == result["answers"]);
        let message = if current {
            result["message"].as_str().unwrap_or("")
        } else {
            "The rule or an answer changed. Run again."
        };
        panel = panel.child(shell::prose(k, message).key(if current {
            "native-result"
        } else {
            "native-stale"
        }));
    }
    Some(panel)
}
