//! Compile a rule book into a version-1 procedure document.
//!
//! A blank book compiles. Prose does not. Catalogue owner names stay in
//! [`crate::catalogues`].

use crate::catalogues;
use crate::procedure_check::diagnose;
use crate::store::canonical_json;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

const CHAPTERS: &[&str] = &[
    "sheet",
    "resolution",
    "reading",
    "price",
    "turn",
    "clocks",
    "growth",
    "scene",
    "play",
    "run",
];
const KINDS: &[&str] = &[
    "rule",
    "resolution",
    "stats",
    "track",
    "clock",
    "card",
    "table",
    "bound",
];
const OWNERS: &[&str] = &[
    "personal", "shared", "party", "opponent", "location", "global",
];
const TARGETS: &[&str] = &["self", "ally", "opponent", "object", "everyone", "random"];
const SCOPES: &[&str] = &[
    "procedure",
    "parent",
    "turn",
    "encounter",
    "session",
    "campaign",
];
const OPS: &[&str] = &[
    "roll",
    "read",
    "compare",
    "set",
    "adjust",
    "condition",
    "choice",
    "wait",
    "call",
    "repeat",
    "branch",
    "commit",
    "cancel",
    "draw",
    "shuffle",
    "move",
    "face",
    "pool",
    "react",
    "strike",
    "reveal",
    "search",
    "exchange",
    "exhaust",
    "ready",
    "token_draw",
    "token_transfer",
    "token_face",
    "token_return",
    "effect",
    "emit",
    "end",
    "advance",
    "unlock",
    "target",
    "reroll",
];
const EXECUTION_ROLES: &[&str] = &[
    "procedure",
    "adjudication",
    "resolution",
    "clock",
    "card",
    "ailment",
    "table",
];
const REVISION: &str = "book-plan";
const PROSE_COST: &str = "a prose cost is not an evaluator";
const NEEDS_CONSUMER: &str = "every band needs a consumer";

#[derive(Clone)]
struct Record {
    id: String,
    kind: String,
    chapter: String,
    role: String,
    title: String,
    text: String,
    stored_runs: bool,
    diagnostics: Vec<Value>,
    requires: Vec<(String, String)>,
    resources: Vec<Value>,
    tracks: Vec<Value>,
    procedure: Option<Value>,
    procedures: Vec<Value>,
    execution: bool,
    published: bool,
    runs: bool,
    grants_action: bool,
    consumes: HashSet<String>,
    extra: Map<String, Value>,
    blocked: bool,
}

/// A version-1 plan for `book`.
pub fn compile(book: &Value) -> Value {
    let rows = rows(book);
    let mut records: Vec<Record> = rows
        .into_iter()
        .map(|(chapter, raw)| prepare(&chapter, &raw))
        .collect();
    claim_ids(&mut records);
    let owners = resource_owners(&records);
    let snapshot = records.clone();
    for index in 0..records.len() {
        link(&mut records, index, &snapshot, &owners);
    }
    block_broken_links(&mut records);
    let mut document = document(&mut records, &owners, REVISION);
    sync_player_actions(&mut records, &document);
    mark_runs(&mut records, &document);
    let problems = if document
        .get("procedures")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty())
    {
        diagnose(&document)
    } else {
        Vec::new()
    };
    if !problems.is_empty() {
        for item in &problems {
            let mut item = item.clone();
            if item.get("severity").is_none() {
                item.as_object_mut()
                    .unwrap()
                    .insert("severity".into(), json!("error"));
            }
            for record in &mut records {
                if record.execution && record.published {
                    record.diagnostics.push(item.clone());
                    record.published = false;
                    record.runs = false;
                    record.grants_action = false;
                }
            }
        }
        let kept: Vec<Record> = records
            .iter()
            .filter(|record| {
                record.published || !record.resources.is_empty() || !record.tracks.is_empty()
            })
            .cloned()
            .collect();
        let mut kept = kept;
        document = document_from(&mut kept, &owners, REVISION);
        sync_player_actions(&mut records, &document);
        if !diagnose(&document).is_empty() {
            document
                .as_object_mut()
                .unwrap()
                .insert("procedures".into(), json!([]));
            document.as_object_mut().unwrap().remove("presents");
            for record in &mut records {
                record.published = false;
                record.runs = false;
                record.grants_action = false;
            }
        }
    }
    let entries: Vec<Value> = records.iter().map(report).collect();
    let diagnostics: Vec<Value> = entries
        .iter()
        .flat_map(|entry| {
            entry
                .get("diagnostics")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        })
        .collect();
    let mut running = entries.iter().any(|entry| {
        truthy_opt(entry.get("runs"))
            && EXECUTION_ROLES.contains(&entry.get("role").and_then(Value::as_str).unwrap_or(""))
    });
    let mut complete = document
        .get("procedures")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty())
        && diagnose(&document).is_empty()
        && running;
    let mut entries = entries;
    if !complete {
        for entry in &mut entries {
            if EXECUTION_ROLES.contains(&entry.get("role").and_then(Value::as_str).unwrap_or("")) {
                entry
                    .as_object_mut()
                    .unwrap()
                    .insert("runs".into(), json!(false));
                entry
                    .as_object_mut()
                    .unwrap()
                    .insert("grants_action".into(), json!(false));
            }
        }
        running = false;
        if document
            .get("procedures")
            .and_then(Value::as_array)
            .is_none_or(|rows| rows.is_empty())
        {
            for entry in &mut entries {
                if !EXECUTION_ROLES
                    .contains(&entry.get("role").and_then(Value::as_str).unwrap_or(""))
                {
                    entry
                        .as_object_mut()
                        .unwrap()
                        .insert("runs".into(), json!(false));
                }
            }
        }
        complete = false;
    }
    json!({
        "version": 1,
        "revision": REVISION,
        "document": document,
        "entries": entries,
        "diagnostics": diagnostics,
        "complete": complete,
        "runs": complete && running,
    })
}

fn rows(book: &Value) -> Vec<(String, Value)> {
    let Some(map) = book.as_object() else {
        return Vec::new();
    };
    let mut chapters: Vec<String> = CHAPTERS
        .iter()
        .filter(|chapter| map.contains_key(**chapter))
        .map(|chapter| (*chapter).to_string())
        .collect();
    for key in map.keys() {
        if !chapters.iter().any(|chapter| chapter == key) {
            chapters.push(key.clone());
        }
    }
    let mut found = Vec::new();
    for chapter in chapters {
        let Some(rows) = map.get(&chapter).and_then(Value::as_array) else {
            continue;
        };
        for raw in rows {
            if raw.is_object() {
                found.push((chapter.clone(), raw.clone()));
            }
        }
    }
    found
}

fn prepare(chapter: &str, raw: &Value) -> Record {
    let kind = raw
        .get("kind")
        .and_then(Value::as_str)
        .filter(|kind| KINDS.contains(kind))
        .unwrap_or("")
        .to_string();
    let mut record = Record {
        id: text(raw.get("id")).trim().to_string(),
        kind: kind.clone(),
        chapter: chapter.to_string(),
        role: "guidance".into(),
        title: text(raw.get("title")).trim().to_string(),
        text: text(raw.get("text")),
        stored_runs: truthy_opt(raw.get("runs")),
        diagnostics: Vec::new(),
        requires: Vec::new(),
        resources: Vec::new(),
        tracks: Vec::new(),
        procedure: None,
        procedures: Vec::new(),
        execution: false,
        published: false,
        runs: false,
        grants_action: false,
        consumes: HashSet::new(),
        extra: Map::new(),
        blocked: false,
    };
    if kind.is_empty() {
        error(&mut record, "book", "an entry needs a kind");
        return record;
    }
    match kind.as_str() {
        "rule" => prepare_rule(&mut record, raw),
        "resolution" => prepare_resolution(&mut record, raw),
        "stats" => prepare_stats(&mut record, raw),
        "track" => prepare_track(&mut record, raw),
        "clock" => prepare_clock(&mut record, raw),
        "card" => prepare_card(&mut record, raw),
        "table" => prepare_table(&mut record, raw),
        "bound" => prepare_bound(&mut record, raw),
        _ => {}
    }
    if record.stored_runs && !record.execution {
        let path = if record.id.is_empty() {
            kind
        } else {
            record.id.clone()
        };
        warn(&mut record, &path, "a stored runs badge is not proof");
    }
    record
}

fn prepare_rule(record: &mut Record, raw: &Value) {
    let procedure = raw.get("procedure");
    let adjudication = raw.get("adjudication");
    if procedure.is_some_and(Value::is_object) {
        let procedure = procedure.unwrap();
        let path = format!(
            "rule.{}",
            if record.id.is_empty() {
                "rule"
            } else {
                &record.id
            }
        );
        let Some(steps) = steps(record, procedure.get("steps"), &path) else {
            record.role = "procedure".into();
            return;
        };
        let mut proc = construct(
            if record.id.is_empty() {
                "rule"
            } else {
                &record.id
            },
            if !record.title.is_empty() {
                &record.title
            } else if !record.id.is_empty() {
                &record.id
            } else {
                "Rule"
            },
            steps.clone(),
            procedure
                .get("inputs")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            procedure
                .get("outputs")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            procedure.get("cost").and_then(Value::as_array).cloned(),
            procedure.get("reads").and_then(Value::as_array).cloned(),
            procedure.get("available").cloned(),
            procedure
                .get("actor")
                .and_then(Value::as_str)
                .unwrap_or("self"),
        );
        record.role = "procedure".into();
        record.execution = true;
        record.grants_action = procedure
            .get("player_action")
            .map(|value| value == &json!(true))
            .unwrap_or(true);
        if procedure.get("player_action").is_some() {
            proc.as_object_mut()
                .unwrap()
                .insert("player_action".into(), json!(record.grants_action));
        }
        if procedure
            .get("visibility")
            .and_then(Value::as_str)
            .unwrap_or("public")
            != "public"
        {
            proc.as_object_mut().unwrap().insert(
                "visibility".into(),
                procedure.get("visibility").cloned().unwrap(),
            );
            record.grants_action = false;
        }
        record.procedure = Some(proc.clone());
        record.procedures = vec![proc];
        record.requires.extend(call_sites(
            &steps,
            &format!("{}.procedure.steps", record.id),
        ));
        if raw.get("zones").is_some_and(Value::is_array) {
            record
                .extra
                .insert("zones".into(), raw.get("zones").cloned().unwrap());
        }
        return;
    }
    if procedure.is_some_and(Value::is_string) {
        let path = if record.id.is_empty() {
            "rule".into()
        } else {
            record.id.clone()
        };
        error(record, &path, "source text cannot grant an action");
        record.role = "guidance".into();
        return;
    }
    if adjudication.is_some_and(Value::is_object) {
        let adjudication = adjudication.unwrap();
        let resolution = text(adjudication.get("resolution")).trim().to_string();
        record.role = "adjudication".into();
        record.extra.insert(
            "adjudication".into(),
            json!({
                "resolution": resolution,
                "action": text(adjudication.get("action")).trim(),
            }),
        );
        if resolution.is_empty() {
            let path = if record.id.is_empty() {
                "rule".into()
            } else {
                record.id.clone()
            };
            error(record, &path, "a typed adjudication names a resolution");
            return;
        }
        require(
            record,
            &resolution,
            &format!("{}.adjudication.resolution", record.id),
        );
        record.grants_action = true;
        return;
    }
    if adjudication.is_some() {
        let path = if record.id.is_empty() {
            "rule".into()
        } else {
            record.id.clone()
        };
        error(record, &path, "an adjudication is typed");
    }
    record.role = "guidance".into();
    record.grants_action = false;
    record.execution = false;
}

fn prepare_resolution(record: &mut Record, raw: &Value) {
    record.role = "resolution".into();
    let dice = raw.get("dice");
    if let Some(dice) = dice {
        record.extra.insert("dice".into(), dice.clone());
    }
    record.extra.insert(
        "shape".into(),
        json!(raw.get("shape").and_then(Value::as_str).unwrap_or("")),
    );
    if let Some(Value::String(shown)) = dice {
        let shown = shown.split_whitespace().collect::<Vec<_>>().join(" ");
        error(
            record,
            &format!("{}.dice", record.id),
            &format!("ambiguous dice string kept: '{shown}'"),
        );
        return;
    }
    let Some(dice) = dice.filter(|value| value.is_object()) else {
        error(
            record,
            &format!("{}.dice", record.id),
            "dice is a die, a count, and a rating",
        );
        return;
    };
    let die = whole(dice.get("die"));
    let count = whole(dice.get("count"));
    if die.is_none() || count.is_none() || dice.get("rating").is_none() {
        error(
            record,
            &format!("{}.dice", record.id),
            "dice is a die, a count, and a rating",
        );
        return;
    }
    if dice.get("die").is_some_and(Value::is_string)
        || dice.get("count").is_some_and(Value::is_string)
    {
        error(
            record,
            &format!("{}.dice", record.id),
            "ambiguous dice string kept",
        );
        return;
    }
    let die = die.unwrap();
    let count = count.unwrap();
    if !(2..=1000).contains(&die) || !(1..=40).contains(&count) {
        error(
            record,
            &format!("{}.dice", record.id),
            "the die and the count are out of range",
        );
        return;
    }
    let rating = dice.get("rating").cloned().unwrap_or(Value::Null);
    if whole(Some(&rating)).is_none() && rating.as_str().is_none_or(|text| text.trim().is_empty()) {
        error(
            record,
            &format!("{}.rating", record.id),
            "a rating is a number or a stat",
        );
        return;
    }
    let target = raw.get("target").cloned().unwrap_or(Value::Null);
    if whole(Some(&target)).is_none()
        && target.get("ref").is_none()
        && target.as_str().is_none_or(|text| text.trim().is_empty())
    {
        error(
            record,
            &format!("{}.target", record.id),
            "a resolution names its target",
        );
        return;
    }
    let bands = raw
        .get("bands")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut cleaned = Vec::new();
    for (index, band) in bands.iter().enumerate() {
        if !band.is_object() {
            error(
                record,
                &format!("{}.bands.{index}", record.id),
                "a band is a range with a consumer",
            );
            continue;
        }
        let low = whole(band.get("min"));
        let high = whole(band.get("max"));
        let consumer = text(band.get("consumer")).trim().to_string();
        let name = {
            let named = text(band.get("name")).trim().to_string();
            if named.is_empty() {
                format!("band-{}", index + 1)
            } else {
                named
            }
        };
        if low.is_none() || high.is_none() {
            error(
                record,
                &format!("{}.bands.{name}", record.id),
                "a band covers a numeric range",
            );
            continue;
        }
        if consumer.is_empty() {
            error(
                record,
                &format!("{}.bands.{name}", record.id),
                NEEDS_CONSUMER,
            );
            continue;
        }
        cleaned.push(json!({
            "name": name,
            "min": low.unwrap(),
            "max": high.unwrap(),
            "consumer": consumer,
        }));
        require(
            record,
            &consumer,
            &format!("{}.bands.{name}.consumer", record.id),
        );
    }
    if cleaned.is_empty() {
        error(
            record,
            &format!("{}.bands", record.id),
            "a resolution needs outcome bands",
        );
        return;
    }
    record.extra.insert("die".into(), json!(die));
    record.extra.insert("count".into(), json!(count));
    record.extra.insert("rating".into(), rating.clone());
    record.extra.insert("target".into(), target);
    record.extra.insert("bands".into(), json!(cleaned));
    if let Some(name) = rating.as_str() {
        require(record, name.trim(), &format!("{}.rating", record.id));
    }
    record.execution = true;
    record.grants_action = true;
}

fn prepare_stats(record: &mut Record, raw: &Value) {
    record.role = "stats".into();
    let Some(fields) = raw.get("fields").and_then(Value::as_array) else {
        let names = raw
            .get("names")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .map(|name| json!(text(Some(name))))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        record.extra.insert("names".into(), json!(names));
        record.extra.insert(
            "rating".into(),
            json!(raw.get("rating").and_then(Value::as_str).unwrap_or("")),
        );
        if !names.is_empty() || !text(record.extra.get("rating")).is_empty() {
            warn(
                record,
                &record.id.clone(),
                "legacy stats are kept and are not typed fields",
            );
        } else {
            error(record, &record.id.clone(), "stats need typed fields");
        }
        return;
    };
    let mut kept = Vec::new();
    for (index, field) in fields.iter().enumerate() {
        if !field.is_object() {
            error(
                record,
                &format!("{}.fields.{index}", record.id),
                "a stat field is typed",
            );
            continue;
        }
        let name = text(field.get("name")).trim().to_string();
        let ident = slug(&name);
        let owner = text(field.get("owner")).trim().to_string();
        let kind = text(field.get("type")).trim().to_string();
        let default = whole(field.get("default"));
        let low = whole(field.get("min"));
        let high = whole(field.get("max"));
        let readers: Vec<String> = field
            .get("readers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|reader| text(Some(reader)).trim().to_string())
            .filter(|reader| !reader.is_empty())
            .collect();
        let path = format!(
            "{}.{}",
            record.id,
            if ident.is_empty() {
                index.to_string()
            } else {
                ident.clone()
            }
        );
        if ident.is_empty() {
            error(record, &path, "a stat field needs a name");
            continue;
        }
        if kind != "number" {
            error(record, &path, "a published stat is a number");
            continue;
        }
        if !OWNERS.contains(&owner.as_str()) {
            error(record, &path, "a stat names its owner");
            continue;
        }
        if default.is_none() || low.is_none() || high.is_none() {
            error(record, &path, "a stat has a default and constraints");
            continue;
        }
        let default = default.unwrap();
        let low = low.unwrap();
        let high = high.unwrap();
        if low > high || default < low || default > high {
            error(record, &path, "the default does not fit the constraints");
            continue;
        }
        kept.push(json!({
            "name": name,
            "id": ident,
            "type": "number",
            "owner": owner,
            "default": default,
            "min": low,
            "max": high,
            "readers": readers,
        }));
        for reader in &readers {
            require(record, reader, &format!("{path}.readers"));
        }
        record.resources.push(json!({
            "id": ident,
            "label": if name.is_empty() { ident.clone() } else { name.chars().take(80).collect::<String>() },
            "min": low,
            "max": high,
            "initial": default,
            "owner": owner,
        }));
    }
    record.extra.insert("fields".into(), json!(kept));
    if kept.is_empty() {
        error(record, &record.id.clone(), "stats need typed fields");
    }
}

fn prepare_track(record: &mut Record, raw: &Value) {
    record.role = "track".into();
    let mut high = whole(raw.get("max"));
    if high.is_none() {
        high = whole(raw.get("size"));
    }
    let initial = whole(raw.get("initial"));
    let changes = raw.get("changes").and_then(Value::as_array);
    let threshold = raw.get("threshold").filter(|value| value.is_object());
    if high.is_none() || initial.is_none() || changes.is_none() || threshold.is_none() {
        if whole(raw.get("size")).is_some() && raw.get("initial").is_none() {
            warn(
                record,
                &record.id.clone(),
                "legacy track bound kept; it has no initial value, authorised change, or threshold",
            );
        } else {
            error(
                record,
                &record.id.clone(),
                "a track needs a bound, an initial value, authorised changes, and a threshold",
            );
        }
        return;
    }
    let low = whole(raw.get("min")).unwrap_or(0);
    let high = high.unwrap();
    let initial = initial.unwrap();
    let threshold = threshold.unwrap();
    let subscribe = text(threshold.get("subscribe")).trim().to_string();
    let at = whole(threshold.get("at"));
    let named: Vec<String> = changes
        .unwrap()
        .iter()
        .map(|item| text(Some(item)).trim().to_string())
        .filter(|item| !item.is_empty())
        .collect();
    if at.is_none() || subscribe.is_empty() || named.is_empty() {
        error(
            record,
            &record.id.clone(),
            "a track subscribes a threshold and names who may change it",
        );
        return;
    }
    let at = at.unwrap();
    if low > high || initial < low || initial > high || at < low || at > high {
        error(
            record,
            &record.id.clone(),
            "the track values do not fit the bound",
        );
        return;
    }
    record.tracks.push(json!({
        "id": record.id,
        "label": if record.title.is_empty() { record.id.clone() } else { record.title.clone() },
        "min": low,
        "max": high,
        "initial": initial,
    }));
    for name in &named {
        require(record, name, &format!("{}.changes", record.id));
    }
    require(
        record,
        &subscribe,
        &format!("{}.threshold.subscribe", record.id),
    );
    record.extra.insert(
        "threshold".into(),
        json!({"at": at, "subscribe": subscribe}),
    );
    record.extra.insert("changes".into(), json!(named));
    record.consumes.extend(named);
    record.consumes.insert(subscribe);
}

fn prepare_clock(record: &mut Record, raw: &Value) {
    record.role = "clock".into();
    let mut segments = whole(raw.get("segments"));
    if segments.is_none() {
        segments = whole(raw.get("size"));
    }
    let tick = text(raw.get("tick")).trim().to_string();
    let scope = text(raw.get("scope")).trim().to_string();
    let completion = text(raw.get("completion")).trim().to_string();
    if truthy_opt(raw.get("do")) && tick.is_empty() && completion.is_empty() {
        warn(
            record,
            &record.id.clone(),
            "a legacy clock verb is not a tick source",
        );
    }
    if segments.is_none() || tick.is_empty() || scope.is_empty() || completion.is_empty() {
        error(
            record,
            &record.id.clone(),
            "a clock needs segments, a tick source, a scope, and a completion event",
        );
        return;
    }
    let segments = segments.unwrap();
    if !(2..=24).contains(&segments) {
        error(
            record,
            &record.id.clone(),
            "clock segments are between 2 and 24",
        );
        return;
    }
    if !SCOPES.contains(&scope.as_str()) {
        error(record, &record.id.clone(), "unknown clock scope");
        return;
    }
    record.extra.insert("segments".into(), json!(segments));
    record.extra.insert("tick".into(), json!(tick));
    record.extra.insert("scope".into(), json!(scope));
    record
        .extra
        .insert("completion".into(), json!(completion.clone()));
    require(record, &tick, &format!("{}.tick", record.id));
    record.tracks.push(json!({
        "id": record.id,
        "label": if record.title.is_empty() { record.id.clone() } else { record.title.clone() },
        "min": 0,
        "max": segments,
        "initial": 0,
    }));
    record.execution = true;
    let proc = construct(
        &record.id,
        if record.title.is_empty() {
            &record.id
        } else {
            &record.title
        },
        vec![
            json!({"op": "advance", "track": record.id, "amount": 1, "scope": scope, "source": record.id}),
            json!({
                "op": "branch",
                "source": record.id,
                "when": {"calc": "gte", "of": [{"ref": format!("track.{}", record.id)}, {"lit": segments}]},
                "then": [{"op": "emit", "event": completion, "for": "narrative", "source": record.id}],
            }),
        ],
        vec![],
        vec![],
        None,
        None,
        None,
        "self",
    );
    record.procedure = Some(proc.clone());
    record.procedures = vec![proc];
}

fn prepare_card(record: &mut Record, raw: &Value) {
    let card_type = text(raw.get("type")).trim().to_string();
    record.role = if card_type.to_lowercase() == "ailment" {
        "ailment".into()
    } else {
        "card".into()
    };
    record.extra.insert("type".into(), json!(card_type));
    record
        .extra
        .insert("cure".into(), json!(text(raw.get("cure"))));
    let plays = raw
        .get("plays")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut abilities = Vec::new();
    let mut procedures_out = Vec::new();
    for (index, play) in plays.iter().enumerate() {
        if !play.is_object() {
            error(
                record,
                &format!("{}.plays.{index}", record.id),
                "a play is an ability",
            );
            continue;
        }
        let (ability, proc, needs) = ability(record, play, index);
        abilities.push(ability);
        if let Some(proc) = proc {
            procedures_out.push(proc);
            record.execution = true;
            record.grants_action = true;
        }
        record.requires.extend(needs);
    }
    record.extra.insert("abilities".into(), json!(abilities));
    record.procedures = procedures_out;
    if plays.is_empty() && record.role == "ailment" {
        record.execution = false;
    }
}

fn ability(
    record: &mut Record,
    play: &Value,
    index: usize,
) -> (Value, Option<Value>, Vec<(String, String)>) {
    let name = {
        let named = text(play.get("name")).trim().to_string();
        if named.is_empty() {
            format!("Play {}", index + 1)
        } else {
            named
        }
    };
    let ident = {
        let built = slug(&format!("{}-{}", record.id, name));
        if built.is_empty() {
            format!(
                "{}-play-{}",
                if record.id.is_empty() {
                    "card"
                } else {
                    &record.id
                },
                index + 1
            )
        } else {
            built
        }
    };
    let timing = text(play.get("timing")).trim().to_string();
    let target = text(play.get("target")).trim().to_string();
    let effect = play.get("effect");
    let cost = play.get("cost");
    let mut ability = json!({
        "id": ident,
        "name": name,
        "timing": timing,
        "target": target,
    });
    let zone = text(play.get("zone")).trim().to_string();
    if !zone.is_empty() {
        ability
            .as_object_mut()
            .unwrap()
            .insert("zone".into(), json!(zone));
    }
    let mut needs = Vec::new();
    if let Some(cost) = cost.filter(|value| value.is_object()) {
        let resource = text(cost.get("resource")).trim().to_string();
        let amount = whole(cost.get("amount"));
        ability.as_object_mut().unwrap().insert(
            "cost".into(),
            json!({"resource": resource, "amount": amount}),
        );
        if !resource.is_empty() {
            needs.push((resource.clone(), format!("{ident}.cost.resource")));
        }
        if resource.is_empty() || amount.is_none() || amount.unwrap() < 1 {
            error(record, &ident, "a cost is a resource and a positive amount");
            return (ability, None, needs);
        }
    } else if cost
        .and_then(Value::as_str)
        .is_some_and(|text| !text.trim().is_empty())
    {
        ability.as_object_mut().unwrap().insert(
            "legacy_cost".into(),
            json!(cost
                .and_then(Value::as_str)
                .unwrap()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")),
        );
        error(record, &ident, PROSE_COST);
        return (ability, None, needs);
    } else {
        error(record, &ident, "a play names its cost");
        return (ability, None, needs);
    }
    if timing.is_empty() {
        error(record, &ident, "a play names its timing");
        return (ability, None, needs);
    }
    if !TARGETS.contains(&target.as_str()) {
        error(record, &ident, "a play names its target");
        return (ability, None, needs);
    }
    if let Some(prose) = effect.and_then(Value::as_str) {
        ability
            .as_object_mut()
            .unwrap()
            .insert("legacy_effect".into(), json!(prose.trim()));
        error(record, &ident, "a prose effect is not an evaluator");
        return (ability, None, needs);
    }
    let Some(effect) = effect.filter(|value| value.is_object()) else {
        error(
            record,
            &ident,
            "an effect is operation, target, amount, and parameters",
        );
        return (ability, None, needs);
    };
    let operation = text(effect.get("operation")).trim().to_string();
    let effect_target = text(effect.get("target")).trim().to_string();
    let amount = whole(effect.get("amount"));
    let parameters = effect.get("parameters");
    if parameters.is_none()
        && effect
            .as_object()
            .is_some_and(|map| map.contains_key("parameters"))
    {
        // parameters present but we'll check type below
    }
    if parameters.is_some() && !parameters.unwrap().is_object() {
        error(record, &ident, "effect parameters are a map");
        return (ability, None, needs);
    }
    if effect.get("parameters").is_some() && parameters.is_some_and(|value| !value.is_object()) {
        error(record, &ident, "effect parameters are a map");
        return (ability, None, needs);
    }
    let versioned = json!({
        "operation": operation,
        "target": effect_target,
        "amount": amount,
        "parameters": parameters.cloned().unwrap_or_else(|| json!({})),
    });
    ability
        .as_object_mut()
        .unwrap()
        .insert("effect".into(), versioned.clone());
    if !OPS.contains(&operation.as_str()) {
        error(
            record,
            &ident,
            &format!(
                "no evaluator for {}",
                if operation.is_empty() {
                    "effect"
                } else {
                    &operation
                }
            ),
        );
        return (ability, None, needs);
    }
    if amount.is_none() || effect_target.is_empty() {
        error(record, &ident, "an effect names a target and an amount");
        return (ability, None, needs);
    }
    let Some(step) = effect_step(
        &operation,
        &effect_target,
        amount.unwrap(),
        versioned.get("parameters").unwrap(),
        &ident,
    ) else {
        error(record, &ident, &format!("no book binding for {operation}"));
        return (ability, None, needs);
    };
    if let Some(resource) = step.get("resource").and_then(Value::as_str) {
        needs.push((resource.to_string(), format!("{ident}.effect.target")));
    }
    if let Some(track) = step.get("track").and_then(Value::as_str) {
        needs.push((track.to_string(), format!("{ident}.effect.target")));
    }
    let mut proc = construct(
        &ident,
        &name,
        vec![
            json!({"op": "target", "who": target, "as": "mark", "source": record.id}),
            step,
        ],
        vec![],
        vec![],
        Some(vec![json!({
            "resource": ability["cost"]["resource"],
            "amount": ability["cost"]["amount"],
        })]),
        None,
        None,
        "self",
    );
    proc.as_object_mut()
        .unwrap()
        .insert("when".into(), json!(timing));
    (ability, Some(proc), needs)
}

fn effect_step(
    operation: &str,
    target: &str,
    amount: i64,
    parameters: &Value,
    source: &str,
) -> Option<Value> {
    match operation {
        "adjust" => {
            let mut step = json!({"op": "adjust", "amount": {"lit": amount}, "source": source});
            if truthy_opt(parameters.get("track")) {
                step.as_object_mut()
                    .unwrap()
                    .insert("track".into(), json!(target));
            } else {
                step.as_object_mut()
                    .unwrap()
                    .insert("resource".into(), json!(target));
            }
            Some(step)
        }
        "set" => {
            let built = slug(target);
            Some(json!({
                "op": "set",
                "name": if built.is_empty() { target.to_string() } else { built },
                "type": "number",
                "value": {"lit": amount},
                "source": source,
            }))
        }
        "advance" => {
            Some(json!({"op": "advance", "track": target, "amount": amount, "source": source}))
        }
        "emit" => {
            Some(json!({"op": "emit", "event": target, "for": "narrative", "source": source}))
        }
        "condition" => {
            Some(json!({"op": "condition", "id": target, "target": "self", "source": source}))
        }
        _ => None,
    }
}

fn prepare_table(record: &mut Record, raw: &Value) {
    record.role = "table".into();
    let incoming = raw.get("input").filter(|value| value.is_object());
    let rows = raw
        .get("rows")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let structured = incoming.is_some()
        || rows
            .iter()
            .any(|row| row.is_object() && whole(row.get("min")).is_some());
    let die = raw.get("die");
    if die
        .and_then(Value::as_str)
        .is_some_and(|text| !text.trim().is_empty())
        && !structured
    {
        let shown = die
            .and_then(Value::as_str)
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        warn(
            record,
            &format!("{}.die", record.id),
            &format!("ambiguous dice string kept: '{shown}'"),
        );
        record.extra.insert("die".into(), json!(shown));
        return;
    }
    if !structured {
        error(
            record,
            &record.id.clone(),
            "a table is one lookup of a typed input",
        );
        return;
    }
    let lookup = {
        let named = text(raw.get("lookup")).trim().to_string();
        if named.is_empty() {
            record.id.clone()
        } else {
            named
        }
    };
    if lookup.is_empty() || raw.get("lookup").is_some_and(Value::is_array) {
        error(record, &record.id.clone(), "a table has one lookup");
        return;
    }
    if incoming.is_none() || incoming.unwrap().get("type").and_then(Value::as_str) != Some("number")
    {
        error(record, &record.id.clone(), "a table input is a number");
        return;
    }
    let incoming = incoming.unwrap();
    let low = whole(incoming.get("min"));
    let high = whole(incoming.get("max"));
    if low.is_none() || high.is_none() || low.unwrap() > high.unwrap() {
        error(
            record,
            &record.id.clone(),
            "a table input names its coverage",
        );
        return;
    }
    let low = low.unwrap();
    let high = high.unwrap();
    if low != 1 || high < 2 {
        error(
            record,
            &record.id.clone(),
            "this lookup covers a die from 1",
        );
        return;
    }
    let mut cleaned = Vec::new();
    let mut seen = HashSet::new();
    for (index, row) in rows.iter().enumerate() {
        if !row.is_object() {
            error(
                record,
                &format!("{}.rows.{index}", record.id),
                "one row per result",
            );
            continue;
        }
        let start = whole(row.get("min"));
        let end = whole(row.get("max"));
        let result = {
            let named = text(row.get("result")).trim().to_string();
            if named.is_empty() {
                text(row.get("name")).trim().to_string()
            } else {
                named
            }
        };
        let output = row.get("output");
        let mut output_id = output
            .and_then(Value::as_str)
            .map(|text| text.trim().to_string())
            .unwrap_or_default();
        if output.is_some_and(Value::is_object) && output.unwrap().get("ref").is_some() {
            output_id = text(output.unwrap().get("ref")).trim().to_string();
        }
        let path = format!(
            "{}.rows.{}",
            record.id,
            if result.is_empty() {
                index.to_string()
            } else {
                result.clone()
            }
        );
        if result.is_empty() {
            error(record, &path, "one row per result");
            continue;
        }
        if !seen.insert(result.clone()) {
            error(record, &path, &format!("one row per result {result}"));
            continue;
        }
        if start.is_none() || end.is_none() {
            error(record, &path, "a row covers a numeric range");
            continue;
        }
        if output_id.is_empty() {
            error(record, &path, "a row binds an output");
            continue;
        }
        cleaned.push(json!({
            "result": result,
            "min": start.unwrap(),
            "max": end.unwrap(),
            "output": output_id,
        }));
        require(record, &output_id, &format!("{path}.output"));
    }
    coverage_errors(record, &cleaned, low, high, &record.id.clone());
    if record
        .diagnostics
        .iter()
        .any(|item| item.get("severity").and_then(Value::as_str) == Some("error"))
    {
        record.extra.insert("rows".into(), json!(cleaned));
        return;
    }
    let roll = {
        let built = slug(&lookup);
        if built.is_empty() {
            "face".into()
        } else {
            built
        }
    };
    let mut steps = vec![json!({
        "op": "roll", "as": roll, "count": {"lit": 1}, "sides": high,
        "mode": "sum", "source": record.id,
    })];
    for row in &cleaned {
        steps.push(json!({
            "op": "branch",
            "source": record.id,
            "when": {"all": [
                {"calc": "gte", "of": [{"read": roll, "reading": "sum"}, {"lit": row["min"]}]},
                {"calc": "lte", "of": [{"read": roll, "reading": "sum"}, {"lit": row["max"]}]},
            ]},
            "then": [{
                "op": "set",
                "name": "result",
                "type": "entity",
                "value": {"lit": row["output"], "type": "entity"},
                "source": record.id,
            }],
        }));
    }
    let proc = construct(
        &record.id,
        if record.title.is_empty() {
            &record.id
        } else {
            &record.title
        },
        steps,
        vec![],
        vec![json!({"name": "result", "type": "entity"})],
        None,
        None,
        None,
        "self",
    );
    record.procedure = Some(proc.clone());
    record.procedures = vec![proc];
    record.execution = true;
    record.extra.insert("rows".into(), json!(cleaned));
    record.extra.insert(
        "input".into(),
        json!({"type": "number", "min": low, "max": high}),
    );
    record.extra.insert("lookup".into(), json!(lookup));
}

fn prepare_bound(record: &mut Record, raw: &Value) {
    record.role = "view".into();
    let section = text(raw.get("section")).trim().to_string();
    record.extra.insert("section".into(), json!(section));
    if section.is_empty() {
        let path = if record.id.is_empty() {
            "bound".into()
        } else {
            record.id.clone()
        };
        error(record, &path, "a bound view names its owner");
        return;
    }
    if record.id != section {
        let path = if record.id.is_empty() {
            section.clone()
        } else {
            record.id.clone()
        };
        error(record, &path, "a bound view uses the owner's id");
        return;
    }
    require(record, &section, &format!("{}.section", record.id));
}

fn link(
    records: &mut [Record],
    index: usize,
    snapshot: &[Record],
    owners: &HashMap<String, String>,
) {
    if records[index].role == "view" {
        let section = text(records[index].extra.get("section"));
        if records[index].id != section {
            return;
        }
        let writer = writer(snapshot, &section, Some(index));
        if writer.is_none() && !catalogues::book_catalog_owners().contains(&section.as_str()) {
            let path = format!("{}.section", records[index].id);
            let id = records[index].id.clone();
            broken_link(&mut records[index], &path, &section);
            let _ = id;
        } else if writer
            .as_ref()
            .is_some_and(|row| row.id == records[index].id)
        {
            records[index]
                .extra
                .insert("owner".into(), json!(writer.unwrap().id));
        } else {
            records[index].extra.insert("owner".into(), json!(section));
        }
        records[index].resources.clear();
        records[index].tracks.clear();
        records[index].procedures.clear();
        records[index].procedure = None;
        records[index].execution = false;
        records[index].requires.clear();
        return;
    }
    let rewritten: Vec<(String, String)> = records[index]
        .requires
        .iter()
        .map(|(dep, field)| {
            if owners
                .get(dep)
                .is_some_and(|owner| owner != &records[index].id)
            {
                (owners[dep].clone(), field.clone())
            } else {
                (dep.clone(), field.clone())
            }
        })
        .collect();
    let mut seen = HashSet::new();
    records[index].requires = rewritten
        .into_iter()
        .filter(|row| seen.insert(row.clone()))
        .collect();
    if records[index].role == "resolution"
        && records[index].execution
        && records[index].diagnostics.is_empty()
    {
        finish_resolution(records, index, snapshot, owners);
    }
}

fn finish_resolution(
    records: &mut [Record],
    index: usize,
    snapshot: &[Record],
    owners: &HashMap<String, String>,
) {
    let die = records[index]
        .extra
        .get("die")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let count = records[index]
        .extra
        .get("count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rating = records[index]
        .extra
        .get("rating")
        .cloned()
        .unwrap_or(Value::Null);
    let (low, high, modifier) = if let Some(name) = rating.as_str() {
        let owner = owners.get(name.trim()).cloned();
        let field = owner
            .as_deref()
            .and_then(|owner| field(snapshot, owner, name.trim()));
        let Some(field) = field else {
            let path = format!("{}.rating", records[index].id);
            broken_link(&mut records[index], &path, name.trim());
            records[index].execution = false;
            records[index].procedures.clear();
            return;
        };
        let low = count + field.get("min").and_then(Value::as_i64).unwrap_or(0);
        let high = die * count + field.get("max").and_then(Value::as_i64).unwrap_or(0);
        let modifier = json!({
            "label": field.get("name"),
            "value": {"ref": format!("resource.{}", text(field.get("id")))},
            "source": field.get("id"),
        });
        (low, high, Some(modifier))
    } else {
        let rating = rating.as_i64().unwrap_or(0);
        let low = count + rating;
        let high = die * count + rating;
        let modifier = if rating != 0 {
            Some(json!({"label": "rating", "value": {"lit": rating}, "source": records[index].id}))
        } else {
            None
        };
        (low, high, modifier)
    };
    let bands = records[index]
        .extra
        .get("bands")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let path = records[index].id.clone();
    coverage_errors(&mut records[index], &bands, low, high, &path);
    if records[index]
        .diagnostics
        .iter()
        .any(|item| item.get("severity").and_then(Value::as_str) == Some("error"))
    {
        records[index].execution = false;
        records[index].procedures.clear();
        return;
    }
    let target = records[index]
        .extra
        .get("target")
        .cloned()
        .unwrap_or(Value::Null);
    let against = if let Some(number) = whole(Some(&target)) {
        json!({"lit": number})
    } else if target.get("ref").is_some() {
        json!({"ref": text(target.get("ref"))})
    } else {
        json!({"ref": format!("resource.{}", slug(&text(Some(&target))))})
    };
    let roll = {
        let built = slug(&records[index].id);
        if built.is_empty() {
            "roll".into()
        } else {
            built
        }
    };
    let mut step = json!({
        "op": "roll",
        "as": roll,
        "count": {"lit": count},
        "sides": die,
        "mode": "sum",
        "against": against,
        "source": records[index].id,
    });
    if let Some(modifier) = modifier {
        step.as_object_mut()
            .unwrap()
            .insert("modifiers".into(), json!([modifier]));
    }
    let shape = text(records[index].extra.get("shape"));
    let mut steps = vec![
        step,
        json!({"op": "set", "name": "success", "type": "boolean",
            "value": {"calc": if shape == "under" { "lte" } else { "gte" }, "of": [
                {"read": roll, "reading": "margin"}, {"lit": 0}]}}),
    ];
    for band in &bands {
        steps.push(json!({
            "op": "branch",
            "source": records[index].id,
            "when": {"all": [
                {"calc": "gte", "of": [{"read": roll, "reading": "successes"}, {"lit": band["min"]}]},
                {"calc": "lte", "of": [{"read": roll, "reading": "successes"}, {"lit": band["max"]}]},
            ]},
            "then": [{"op": "call", "procedure": band["consumer"], "max_depth": 4, "source": records[index].id}],
        }));
    }
    let proc = construct(
        &records[index].id,
        if records[index].title.is_empty() {
            &records[index].id
        } else {
            &records[index].title
        },
        steps,
        vec![],
        vec![json!({"name": "success", "type": "boolean"})],
        None,
        None,
        None,
        "self",
    );
    records[index].procedure = Some(proc.clone());
    records[index].procedures = vec![proc];
}

fn coverage_errors(record: &mut Record, rows: &[Value], low: i64, high: i64, path: &str) {
    for (suffix, message) in coverage_messages(rows, low, high) {
        error(record, &format!("{path}{suffix}"), &message);
    }
}

fn coverage_messages(rows: &[Value], low: i64, high: i64) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut intervals = Vec::new();
    for row in rows {
        let name = row
            .get("name")
            .or_else(|| row.get("result"))
            .and_then(Value::as_str)
            .unwrap_or("row");
        let start = row.get("min").and_then(Value::as_i64).unwrap_or(0);
        let end = row.get("max").and_then(Value::as_i64).unwrap_or(0);
        if start > end {
            found.push((
                format!(".{name}"),
                format!("reversed coverage {start}–{end}"),
            ));
            continue;
        }
        if start < low || end > high {
            found.push((
                format!(".{name}"),
                format!("{name} is outside {low}–{high}"),
            ));
        }
        intervals.push((start, end, name.to_string()));
    }
    intervals.sort();
    for window in intervals.windows(2) {
        let (start, end, name) = &window[0];
        let (nxt, _, other) = &window[1];
        let _ = start;
        if nxt <= end {
            found.push((
                String::new(),
                format!("overlapping coverage {name} and {other}"),
            ));
        }
    }
    let mut cursor = low;
    for (start, end, _) in &intervals {
        if *start > cursor {
            found.push((
                String::new(),
                format!("missing coverage {cursor}–{}", start - 1),
            ));
        }
        cursor = cursor.max(end + 1);
    }
    if cursor <= high {
        found.push((String::new(), format!("missing coverage {cursor}–{high}")));
    }
    found
}

fn block_broken_links(records: &mut [Record]) {
    let mut changed = true;
    while changed {
        changed = false;
        let blocked: HashSet<String> = records
            .iter()
            .filter(|record| broken(record))
            .map(|record| record.id.clone())
            .collect();
        let mut owners = HashMap::new();
        for record in records.iter() {
            if broken(record) {
                continue;
            }
            for proc in &record.procedures {
                if let Some(id) = proc.get("id").and_then(Value::as_str) {
                    owners.insert(id.to_string(), record.id.clone());
                }
            }
        }
        for index in 0..records.len() {
            if broken(&records[index]) {
                continue;
            }
            let requires = records[index].requires.clone();
            for (dep, field) in requires {
                if available(&dep, records, &blocked, &owners) {
                    continue;
                }
                broken_link(&mut records[index], &field, &dep);
                records[index].blocked = true;
                records[index].execution = false;
                records[index].procedures.clear();
                records[index].procedure = None;
                records[index].grants_action = false;
                changed = true;
                break;
            }
        }
    }
}

fn available(
    dep: &str,
    records: &[Record],
    blocked: &HashSet<String>,
    owners: &HashMap<String, String>,
) -> bool {
    if blocked.contains(dep) {
        return false;
    }
    for record in records {
        if record.id != dep || record.role == "view" {
            continue;
        }
        if broken(record) || record.role == "guidance" {
            return false;
        }
        return true;
    }
    owners
        .get(dep)
        .is_some_and(|owner| !blocked.contains(owner))
}

fn document(records: &mut [Record], owners: &HashMap<String, String>, revision: &str) -> Value {
    document_from(records, owners, revision)
}

fn document_from(
    records: &mut [Record],
    owners: &HashMap<String, String>,
    revision: &str,
) -> Value {
    let mut procedures_out = Vec::new();
    let mut resources = Vec::new();
    let mut tracks = Vec::new();
    let mut seen_proc = HashSet::new();
    let mut seen_res = HashSet::new();
    let mut seen_track = HashSet::new();
    let mut zones = Vec::new();
    let mut seen_zone = HashSet::new();
    let mut actions = Vec::new();
    for record in records.iter_mut() {
        if broken(record) {
            record.published = false;
            continue;
        }
        let mut include = record.role != "view"
            && (!record.procedures.is_empty()
                || !record.resources.is_empty()
                || !record.tracks.is_empty());
        if record.role == "guidance" {
            include = false;
        }
        if record.role == "adjudication" {
            include = true;
        }
        record.published = include || (record.role == "view" && !broken(record));
        if record.role == "view" {
            continue;
        }
        for proc in &mut record.procedures {
            let id = text(proc.get("id"));
            if !seen_proc.insert(id.clone()) {
                continue;
            }
            procedures_out.push(proc.clone());
            if record.grants_action {
                actions.push(id);
            }
        }
        for resource in &record.resources {
            let id = text(resource.get("id"));
            if !seen_res.insert(id) {
                continue;
            }
            resources.push(resource.clone());
        }
        for track in &record.tracks {
            let id = text(track.get("id"));
            if !seen_track.insert(id) {
                continue;
            }
            tracks.push(track.clone());
        }
        for zone in record
            .extra
            .get("zones")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = text(zone.get("id"));
            if !zone.is_object() || id.is_empty() || !seen_zone.insert(id) {
                continue;
            }
            zones.push(zone.clone());
        }
    }
    let called: HashSet<String> = procedures_out
        .iter()
        .flat_map(|proc| {
            calls(
                proc.get("steps")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]),
            )
        })
        .collect();
    for proc in &mut procedures_out {
        let id = text(proc.get("id"));
        if actions.iter().any(|action| action == &id)
            && called.contains(&id)
            && proc.get("player_action") != Some(&json!(true))
        {
            actions.retain(|action| action != &id);
        }
        if actions.iter().any(|action| action == &id) {
            proc.as_object_mut()
                .unwrap()
                .insert("player_action".into(), json!(true));
        }
    }
    let live: HashSet<String> = records
        .iter()
        .filter(|record| record.published)
        .map(|record| record.id.clone())
        .collect();
    resources.retain(|resource| {
        let id = text(resource.get("id"));
        owners.get(&id).is_some_and(|owner| live.contains(owner)) || live.contains(&id)
    });
    let mut doc = json!({
        "version": 1,
        "revision": revision,
        "procedures": procedures_out,
    });
    if !resources.is_empty() {
        doc.as_object_mut()
            .unwrap()
            .insert("resources".into(), json!(resources));
    }
    if !tracks.is_empty() {
        doc.as_object_mut()
            .unwrap()
            .insert("tracks".into(), json!(tracks));
    }
    if !zones.is_empty() {
        doc.as_object_mut()
            .unwrap()
            .insert("zones".into(), json!(zones));
    }
    if !actions.is_empty() {
        doc.as_object_mut()
            .unwrap()
            .insert("presents".into(), json!({"kit_action": actions}));
    }
    doc
}

fn sync_player_actions(records: &mut [Record], document: &Value) {
    let flagged: HashSet<String> = document
        .get("procedures")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|proc| proc.get("player_action") == Some(&json!(true)))
        .map(|proc| text(proc.get("id")))
        .collect();
    for record in records {
        if let Some(procedure) = record.procedure.as_mut() {
            if flagged.contains(&text(procedure.get("id"))) {
                procedure
                    .as_object_mut()
                    .unwrap()
                    .insert("player_action".into(), json!(true));
            }
        }
        for procedure in &mut record.procedures {
            if flagged.contains(&text(procedure.get("id"))) {
                procedure
                    .as_object_mut()
                    .unwrap()
                    .insert("player_action".into(), json!(true));
            }
        }
    }
}

fn mark_runs(records: &mut [Record], document: &Value) {
    let mut consumed_resources = HashSet::new();
    let mut consumed_tracks = HashSet::new();
    for proc in document
        .get("procedures")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let (resources, tracks) = consumed(proc);
        consumed_resources.extend(resources);
        consumed_tracks.extend(tracks);
    }
    let published_ids: HashSet<String> = document
        .get("procedures")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|proc| text(proc.get("id")))
        .collect();
    let mut consumed_entries = HashSet::new();
    for record in records.iter() {
        if record.role != "table" {
            continue;
        }
        if record
            .procedures
            .iter()
            .any(|proc| published_ids.contains(&text(proc.get("id"))))
        {
            for row in record
                .extra
                .get("rows")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                consumed_entries.insert(text(row.get("output")));
            }
        }
    }
    for record in records.iter_mut() {
        record.runs = false;
        if record.role == "guidance" || record.role == "view" || broken(record) {
            record.grants_action = false;
            continue;
        }
        if record.role == "adjudication" {
            let resolution = text(
                record
                    .extra
                    .get("adjudication")
                    .and_then(|row| row.get("resolution")),
            );
            record.grants_action =
                !resolution.is_empty() && published_ids.contains(&resolution) && record.published;
            record.runs = record.grants_action;
            continue;
        }
        let owns_procedure = record
            .procedures
            .iter()
            .any(|proc| published_ids.contains(&text(proc.get("id"))));
        if owns_procedure && record.execution {
            record.grants_action = record
                .procedures
                .iter()
                .any(|proc| proc.get("player_action") == Some(&json!(true)));
            record.runs = true;
            continue;
        }
        let resource_ids: HashSet<String> = record
            .resources
            .iter()
            .map(|resource| text(resource.get("id")))
            .collect();
        let track_ids: HashSet<String> = record
            .tracks
            .iter()
            .map(|track| text(track.get("id")))
            .collect();
        let declared: HashSet<String> = record
            .consumes
            .intersection(&published_ids)
            .cloned()
            .collect();
        if resource_ids
            .intersection(&consumed_resources)
            .next()
            .is_some()
            || track_ids.intersection(&consumed_tracks).next().is_some()
            || !declared.is_empty()
            || consumed_entries.contains(&record.id)
        {
            record.runs = true;
        } else {
            record.runs = false;
            record.grants_action = false;
        }
    }
}

fn report(record: &Record) -> Value {
    let mut entry = json!({
        "id": record.id,
        "kind": record.kind,
        "chapter": record.chapter,
        "role": record.role,
        "runs": record.runs,
        "grants_action": record.grants_action && record.runs,
        "published": record.published && !broken(record),
        "diagnostics": record.diagnostics,
        "text": record.text,
    });
    if let Some(procedure) = &record.procedure {
        entry.as_object_mut().unwrap().insert(
            "procedure_digest".into(),
            json!(procedure_digest(procedure)),
        );
    }
    for key in [
        "dice",
        "fields",
        "abilities",
        "type",
        "cure",
        "input",
        "lookup",
        "rows",
        "section",
        "owner",
    ] {
        if let Some(value) = record.extra.get(key) {
            entry
                .as_object_mut()
                .unwrap()
                .insert(key.into(), value.clone());
        }
    }
    if record.role == "guidance" {
        let map = entry.as_object_mut().unwrap();
        map.insert("text".into(), json!(record.text));
        map.insert("grants_action".into(), json!(false));
        map.insert("runs".into(), json!(false));
    }
    entry
}

fn procedure_digest(procedure: &Value) -> String {
    format!("{:x}", Sha256::digest(canonical_json(procedure).as_bytes()))
}

fn resource_owners(records: &[Record]) -> HashMap<String, String> {
    let mut owners = HashMap::new();
    for record in records {
        if broken(record) {
            continue;
        }
        for resource in &record.resources {
            owners
                .entry(text(resource.get("id")))
                .or_insert_with(|| record.id.clone());
        }
        for track in &record.tracks {
            owners
                .entry(text(track.get("id")))
                .or_insert_with(|| record.id.clone());
        }
    }
    owners
}

fn claim_ids(records: &mut [Record]) {
    let mut seen: HashMap<String, usize> = HashMap::new();
    for record in records.iter_mut() {
        if record.id.is_empty() {
            let built = slug(&record.title);
            record.id = if !built.is_empty() {
                built
            } else if !record.kind.is_empty() {
                record.kind.clone()
            } else {
                "entry".into()
            };
        }
    }
    for (index, record) in records.iter_mut().enumerate() {
        if record.role == "view" {
            continue;
        }
        if seen.contains_key(&record.id) {
            let id = record.id.clone();
            error(record, &id, &format!("{id} already has a writer"));
            record.blocked = true;
            continue;
        }
        seen.insert(record.id.clone(), index);
    }
    let mut taken: HashSet<String> = records.iter().map(|record| record.id.clone()).collect();
    for record in records.iter_mut() {
        let mut kept = Vec::new();
        for mut proc in record.procedures.clone() {
            let mut ident = text(proc.get("id"));
            if ident != record.id && taken.contains(&ident) {
                let base = {
                    let built = slug(&format!("{}-{}", record.id, ident));
                    if built.is_empty() {
                        ident.clone()
                    } else {
                        built
                    }
                };
                ident = base.clone();
                let mut number = 2;
                while taken.contains(&ident) {
                    ident = format!("{base}-{number}");
                    number += 1;
                }
                proc.as_object_mut()
                    .unwrap()
                    .insert("id".into(), json!(ident.clone()));
            }
            taken.insert(ident);
            kept.push(proc);
        }
        record.procedures = kept;
    }
}

fn writer<'a>(records: &'a [Record], ident: &str, ignore: Option<usize>) -> Option<&'a Record> {
    for (index, record) in records.iter().enumerate() {
        if ignore == Some(index) || record.role == "view" || record.role == "guidance" {
            continue;
        }
        if record.id == ident
            || record
                .resources
                .iter()
                .any(|resource| text(resource.get("id")) == ident)
            || record
                .tracks
                .iter()
                .any(|track| text(track.get("id")) == ident)
        {
            return Some(record);
        }
    }
    None
}

fn field<'a>(records: &'a [Record], owner: &str, ident: &str) -> Option<&'a Value> {
    for record in records {
        if record.id != owner {
            continue;
        }
        for field in record
            .extra
            .get("fields")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if text(field.get("id")) == ident {
                return Some(field);
            }
        }
    }
    None
}

fn steps(record: &mut Record, steps: Option<&Value>, path: &str) -> Option<Vec<Value>> {
    let Some(rows) = steps.and_then(Value::as_array) else {
        error(record, path, "a procedure has steps");
        return None;
    };
    if rows.is_empty() {
        error(record, path, "a procedure has steps");
        return None;
    }
    let mut cleaned = Vec::new();
    for (index, step) in rows.iter().enumerate() {
        let op = step.get("op").and_then(Value::as_str).unwrap_or("");
        if !step.is_object() || !OPS.contains(&op) {
            error(
                record,
                &format!("{path}.{index}"),
                &format!(
                    "no evaluator for {}",
                    if op.is_empty() { "step" } else { op }
                ),
            );
            return None;
        }
        let allowed = step_keys(op);
        let mut kept = Map::new();
        if let Some(map) = step.as_object() {
            for (key, value) in map {
                if allowed.contains(&key.as_str()) {
                    kept.insert(key.clone(), value.clone());
                }
            }
        }
        cleaned.push(Value::Object(kept));
    }
    Some(cleaned)
}

fn step_keys(op: &str) -> Vec<&'static str> {
    let mut keys = vec![
        "op",
        "as",
        "scope",
        "lifetime",
        "visibility",
        "label",
        "source",
        "version",
    ];
    keys.extend(match op {
        "roll" => vec![
            "count",
            "sides",
            "mode",
            "instrument",
            "difficulty",
            "again",
            "cancel_ones",
            "botch",
            "marginal_at",
            "complete_at",
            "exceptional_at",
            "success_at",
            "modifiers",
            "against",
            "extra",
            "keep",
            "keep_n",
            "explode",
            "zero",
            "family",
            "call",
            "with",
        ],
        "read" => vec!["roll", "reading", "at"],
        "compare" => vec!["left", "right", "lower_wins"],
        "set" => vec!["name", "value", "type"],
        "adjust" => vec!["resource", "track", "amount", "set", "target"],
        "condition" => vec!["id", "target", "duration", "remove"],
        "choice" => vec!["options", "type", "participant", "prompt", "external"],
        "wait" => vec!["kind", "procedure", "optional", "prompt"],
        "call" => vec!["procedure", "inputs", "max_depth"],
        "repeat" => vec!["max", "steps", "stop_when", "over"],
        "branch" => vec!["when", "then", "else"],
        "cancel" => vec!["refund", "stop"],
        "draw" => vec!["from", "to", "count", "reshuffle_from"],
        "shuffle" => vec!["zone", "into"],
        "move" => vec!["card", "from", "to"],
        "face" => vec!["die", "index", "attribute", "resource"],
        "react" => vec!["die", "blow", "attribute", "cost", "defence"],
        "strike" => vec![
            "attribute",
            "damage",
            "ac",
            "sides",
            "cost",
            "auto_hit",
            "auto_miss",
        ],
        "reveal" => vec!["card", "zone"],
        "search" => vec!["zone", "card"],
        "exchange" => vec!["left", "right"],
        "exhaust" | "ready" => vec!["card"],
        "token_draw" => vec!["from", "reveal"],
        "token_transfer" => vec!["token", "to"],
        "token_face" => vec!["token", "face"],
        "token_return" => vec!["token", "to"],
        "effect" => vec![
            "id",
            "priority",
            "while",
            "listen",
            "resource",
            "add",
            "duration",
            "when_other",
            "owner",
            "on_expire",
        ],
        "emit" => vec!["event", "for", "payload"],
        "end" => vec!["outcome"],
        "advance" => vec!["track", "amount"],
        "unlock" => vec!["ability", "target"],
        "target" => vec!["who", "of"],
        "reroll" => vec!["roll", "count", "indices", "success_at", "sides"],
        _ => vec![],
    });
    keys
}

fn call_sites(steps: &[Value], prefix: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        if !step.is_object() {
            continue;
        }
        let op = step.get("op").and_then(Value::as_str).unwrap_or("");
        if (op == "call" || op == "wait") && step.get("procedure").is_some() {
            found.push((
                text(step.get("procedure")),
                format!("{prefix}.{index}.procedure"),
            ));
        }
        for key in ["steps", "then", "else"] {
            if let Some(rows) = step.get(key).and_then(Value::as_array) {
                found.extend(call_sites(rows, &format!("{prefix}.{index}.{key}")));
            }
        }
    }
    found
}

fn calls(steps: &[Value]) -> Vec<String> {
    call_sites(steps, "steps")
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

fn consumed(proc: &Value) -> (HashSet<String>, HashSet<String>) {
    let mut found = HashSet::new();
    walk_refs(proc.get("steps").unwrap_or(&Value::Null), &mut found);
    for cost in proc
        .get("cost")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(resource) = cost.get("resource").and_then(Value::as_str) {
            found.insert(format!("resource.{resource}"));
        }
    }
    let mut resources: HashSet<String> = found
        .iter()
        .filter_map(|item| item.strip_prefix("resource.").map(str::to_string))
        .collect();
    let mut tracks: HashSet<String> = found
        .iter()
        .filter_map(|item| item.strip_prefix("track.").map(str::to_string))
        .collect();
    for step in flat_steps(
        proc.get("steps")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]),
    ) {
        if step.get("op").and_then(Value::as_str) == Some("adjust") {
            if let Some(resource) = step.get("resource").and_then(Value::as_str) {
                resources.insert(resource.to_string());
            }
        }
        let op = step.get("op").and_then(Value::as_str).unwrap_or("");
        if (op == "adjust" || op == "advance") && step.get("track").is_some() {
            tracks.insert(text(step.get("track")));
        }
    }
    (resources, tracks)
}

fn flat_steps(steps: &[Value]) -> Vec<Value> {
    let mut found = Vec::new();
    for step in steps {
        if !step.is_object() {
            continue;
        }
        found.push(step.clone());
        for key in ["steps", "then", "else"] {
            if let Some(rows) = step.get(key).and_then(Value::as_array) {
                found.extend(flat_steps(rows));
            }
        }
    }
    found
}

fn walk_refs(node: &Value, found: &mut HashSet<String>) {
    match node {
        Value::Object(map) => {
            if let Some(Value::String(name)) = map.get("ref") {
                found.insert(name.clone());
            }
            for value in map.values() {
                walk_refs(value, found);
            }
        }
        Value::Array(rows) => {
            for value in rows {
                walk_refs(value, found);
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn construct(
    id: &str,
    label: &str,
    steps: Vec<Value>,
    inputs: Vec<Value>,
    outputs: Vec<Value>,
    cost: Option<Vec<Value>>,
    reads: Option<Vec<Value>>,
    available: Option<Value>,
    actor: &str,
) -> Value {
    let mut proc = json!({
        "id": id,
        "label": label,
        "actor": actor,
        "steps": steps,
        "inputs": inputs,
        "outputs": outputs,
    });
    if let Some(cost) = cost.filter(|rows| !rows.is_empty()) {
        proc.as_object_mut()
            .unwrap()
            .insert("cost".into(), json!(cost));
    }
    if let Some(available) = available.filter(truthy) {
        proc.as_object_mut()
            .unwrap()
            .insert("available".into(), available);
    }
    if let Some(reads) = reads.filter(|rows| !rows.is_empty()) {
        proc.as_object_mut()
            .unwrap()
            .insert("reads".into(), json!(reads));
    }
    proc
}

fn broken(record: &Record) -> bool {
    record.blocked
        || record
            .diagnostics
            .iter()
            .any(|item| item.get("severity").and_then(Value::as_str) == Some("error"))
}

fn require(record: &mut Record, missing: &str, field: &str) {
    record
        .requires
        .push((missing.to_string(), field.to_string()));
}

fn broken_link(record: &mut Record, field: &str, missing: &str) {
    record.diagnostics.push(json!({
        "path": field,
        "message": format!("missing step {missing} referenced by {field}"),
        "severity": "error",
        "repair": {"field": field, "missing": missing},
    }));
}

fn error(record: &mut Record, path: &str, message: &str) {
    record.diagnostics.push(json!({
        "path": path,
        "message": message,
        "severity": "error",
    }));
}

fn warn(record: &mut Record, path: &str, message: &str) {
    record.diagnostics.push(json!({
        "path": path,
        "message": message,
        "severity": "warning",
    }));
}

fn whole(value: Option<&Value>) -> Option<i64> {
    value.and_then(Value::as_i64)
}

fn slug(value: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in value.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            dash = false;
        } else if !out.is_empty() && !dash {
            out.push('-');
            dash = true;
        }
    }
    out.trim_matches('-').chars().take(64).collect()
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(rows) => !rows.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

fn truthy_opt(value: Option<&Value>) -> bool {
    value.is_some_and(truthy)
}

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_book_compiles_without_a_family_or_a_starter() {
        let plan = compile(&json!({}));
        assert_eq!(plan["document"]["version"], 1);
        assert_eq!(plan["document"]["procedures"], json!([]));
        assert_eq!(plan["complete"], false);
        assert_eq!(plan["runs"], false);
    }

    #[test]
    fn advice_does_not_grant_an_action() {
        let plan = compile(&json!({"reading": [{
            "id": "advice",
            "kind": "rule",
            "title": "Advice",
            "text": "You may strike the moon with a teaspoon.",
            "runs": true,
        }]}));
        let advice = plan["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["id"] == "advice")
            .unwrap();
        assert_eq!(advice["role"], "guidance");
        assert_eq!(advice["runs"], false);
        assert_eq!(advice["grants_action"], false);
        assert!(
            !plan.to_string().contains("teaspoon") || plan["document"]["procedures"] == json!([])
        );
        assert_eq!(plan["document"]["procedures"], json!([]));
    }
}
