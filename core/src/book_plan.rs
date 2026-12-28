//! The procedures a rule book's typed entries describe.
//!
//! A blank book compiles. Prose does not become a rule, and a stored `runs`
//! badge is not proof that anything runs. An entry that names a step which is
//! not there is not published, and the diagnostic names the missing id and the
//! field that cites it. Nothing here repairs or rewrites the book.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

use crate::pack_harvest::slug;
use crate::procedure_diagnose::{diagnose, step_keys, OPS, OWNERS, SCOPES, TARGETS};
use crate::rule_words::digest;

/// The order a book is read in. A chapter the author added comes after these.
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
const RUNS_PLAY: &[&str] = &[
    "procedure",
    "adjudication",
    "resolution",
    "clock",
    "card",
    "ailment",
    "table",
];

const OTHER_SHAPE: &str = "A die and a target say a roll over, a roll under or a kept highest die. Build this one in Engine.";

#[derive(Default)]
struct Record {
    id: String,
    kind: String,
    chapter: String,
    role: &'static str,
    title: String,
    text: String,
    diagnostics: Vec<Value>,
    /// Each id this entry needs, and the field that names it.
    requires: Vec<(String, String)>,
    resources: Vec<Value>,
    tracks: Vec<Value>,
    procedures: Vec<Value>,
    execution: bool,
    published: bool,
    runs: bool,
    grants_action: bool,
    consumes: BTreeSet<String>,
    extra: Map<String, Value>,
    blocked: bool,
}

impl Record {
    fn error(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.note("error", path.into(), message.into());
    }

    fn warn(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.note("warning", path.into(), message.into());
    }

    fn note(&mut self, severity: &str, path: String, message: String) {
        self.diagnostics
            .push(json!({"path": path, "message": message, "severity": severity}));
    }

    fn faulty(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|row| row["severity"] == "error")
    }

    fn broken(&self) -> bool {
        self.blocked || self.faulty()
    }

    fn need(&mut self, id: &str, field: String) {
        self.requires.push((id.to_string(), field));
    }

    fn missing(&mut self, field: &str, id: &str) {
        self.diagnostics.push(json!({
            "path": field,
            "message": format!("missing step {id} referenced by {field}"),
            "severity": "error",
            "repair": {"field": field, "missing": id},
        }));
    }

    fn name(&self) -> String {
        if self.title.is_empty() {
            self.id.clone()
        } else {
            self.title.clone()
        }
    }

    fn drop_procedures(&mut self) {
        self.execution = false;
        self.procedures.clear();
    }
}

/// The plan for `book`, a map of chapters to entries. `owners` are the sections
/// a bound entry may show that no entry in the book writes.
///
/// `document` may hold no procedures. `complete` is true only when it checks
/// clean and a supported path runs.
pub fn compile(book: &Value, owners: &BTreeSet<String>, revision: &str) -> Value {
    let mut chapters: Vec<(&String, &Value)> = book.as_object().into_iter().flatten().collect();
    chapters.sort_by_key(|(chapter, _)| {
        let known = CHAPTERS.iter().position(|id| id == chapter);
        known.unwrap_or(CHAPTERS.len())
    });
    let mut records: Vec<Record> = chapters
        .into_iter()
        .filter_map(|(chapter, rows)| Some((chapter, rows.as_array()?)))
        .flat_map(|(chapter, rows)| rows.iter().map(move |row| (chapter, row)))
        .filter(|(_, row)| row.is_object())
        .map(|(chapter, row)| prepare(chapter, row))
        .collect();
    claim_ids(&mut records);
    let writers = resource_owners(&records);
    for at in 0..records.len() {
        link(&mut records, at, &writers, owners);
    }
    block_missing(&mut records);

    let every: Vec<usize> = (0..records.len()).collect();
    let mut document = assemble(&mut records, &every, &writers, revision);
    mark_runs(&mut records, &document);
    let problems = faults(&document);
    if !problems.is_empty() {
        for record in &mut records {
            if record.execution && record.published {
                record.diagnostics.extend(problems.iter().cloned());
                record.published = false;
                record.runs = false;
                record.grants_action = false;
            }
        }
        let kept: Vec<usize> = every
            .iter()
            .copied()
            .filter(|at| {
                let record = &records[*at];
                record.published || !record.resources.is_empty() || !record.tracks.is_empty()
            })
            .collect();
        document = assemble(&mut records, &kept, &writers, revision);
        if !diagnose(&document).is_empty() {
            document["procedures"] = json!([]);
            if let Some(document) = document.as_object_mut() {
                document.remove("presents");
            }
            for record in &mut records {
                record.published = false;
                record.runs = false;
                record.grants_action = false;
            }
        }
    }

    let empty = rows(&document, "procedures").next().is_none();
    let running = records
        .iter()
        .any(|record| record.runs && RUNS_PLAY.contains(&record.role));
    let complete = !empty && running && diagnose(&document).is_empty();
    let mut entries: Vec<Value> = records.iter().map(report).collect();
    if !complete {
        for (entry, record) in entries.iter_mut().zip(&records) {
            if RUNS_PLAY.contains(&record.role) {
                entry["runs"] = json!(false);
                entry["grants_action"] = json!(false);
            } else if empty {
                entry["runs"] = json!(false);
            }
        }
    }
    let diagnostics: Vec<Value> = records
        .iter()
        .flat_map(|record| record.diagnostics.iter().cloned())
        .collect();
    json!({
        "version": 1,
        "revision": revision,
        "document": document,
        "entries": entries,
        "diagnostics": diagnostics,
        "complete": complete,
        "runs": complete,
    })
}

/// Move a book's executable entries into a procedure document that has none.
///
/// Returns the document, and the book with those entries left as prose. A rule
/// is then written in one place. `None` when nothing in the book runs.
pub fn adopt(book: &Value) -> Option<(Value, Value)> {
    let plan = compile(book, &BTreeSet::new(), "book-plan");
    let mut document = plan["document"].clone();
    rows(&document, "procedures").next()?;
    let mut book = book.clone();
    let mut links = Map::new();
    for made in rows(&plan, "entries").filter(|row| row["published"] == true) {
        let (chapter, id) = (text(&made["chapter"]), text(&made["id"]));
        let Some(entry) = book[chapter.as_str()]
            .as_array_mut()
            .and_then(|rows| rows.iter_mut().find(|row| text(&row["id"]) == id))
        else {
            continue;
        };
        for procedure in procedure_ids(&plan, made) {
            links.insert(procedure, json!({"chapter": chapter, "entry": id}));
        }
        watch_threshold(&mut document, entry);
        leave_prose(entry);
    }
    document["presents"]["studio_book"] = Value::Object(links);
    Some((document, book))
}

/// A track's threshold becomes the document's event. An event fires once by its
/// id, so two tracks that name the same outcome keep separate ids.
fn watch_threshold(document: &mut Value, entry: &Value) {
    let (track, threshold) = (text(&entry["id"]), &entry["threshold"]);
    let Some(at) = whole(&threshold["at"]).filter(|_| entry["kind"] == "track") else {
        return;
    };
    let named = text(&threshold["subscribe"]);
    let taken = rows(document, "events").any(|row| row["id"] == named.as_str());
    let id = if taken {
        format!("{track}-{named}")
    } else {
        named
    };
    let event = json!({"id": id, "for": "narrative", "when": {"track": track, "at": at}});
    match document["events"].as_array_mut() {
        Some(events) => events.push(event),
        None => document["events"] = json!([event]),
    }
}

/// Move one entry into a procedure document that may already hold others.
///
/// Returns the document and the entry left as prose, or why the entry cannot
/// move. Nothing changes on a refusal.
pub fn lift(entry: &Value, chapter: &str, document: &Value) -> Result<(Value, Value), String> {
    let mut document = match document {
        Value::Null => json!({"version": 1, "revision": "1", "procedures": []}),
        held => held.clone(),
    };
    let before: BTreeSet<String> = diagnose(&document)
        .into_iter()
        .map(|row| row.message)
        .collect();
    let raw = typed(entry);
    let mut record = if raw["kind"] == "resolution" && rows(&raw, "bands").next().is_none() {
        let mut record = Record {
            id: text(&raw["id"]),
            title: text(&raw["title"]),
            ..Record::default()
        };
        plain_attempt(&mut record, &raw, &document);
        record
    } else {
        let mut record = prepare(chapter, &raw);
        if record.role == "resolution" && !record.faulty() {
            banded_attempt(&mut record, &document);
        }
        record
    };
    if let Some(fault) = record
        .diagnostics
        .iter()
        .find(|row| row["severity"] == "error")
    {
        return Err(fault["message"].as_str().unwrap_or_default().into());
    }
    if record.procedures.is_empty() {
        return Err("Nothing in this entry runs yet.".into());
    }
    if !document["presents"].is_object() {
        document["presents"] = json!({});
    }
    let called: Vec<String> = {
        let mut sites = Vec::new();
        for made in rows(&document, "procedures") {
            call_sites(
                made["steps"].as_array().map_or(&[], Vec::as_slice),
                "",
                &mut sites,
            );
        }
        sites.into_iter().map(|(id, _)| id).collect()
    };
    for made in &mut record.procedures {
        let id = text(&made["id"]);
        if record.grants_action && !called.contains(&id) {
            made["player_action"] = json!(true);
        }
        document["presents"]["studio_book"][id.as_str()] =
            json!({"chapter": chapter, "entry": raw["id"]});
        if !document["procedures"].is_array() {
            document["procedures"] = json!([]);
        }
        let held = document["procedures"].as_array_mut().expect("a list");
        if !add(held, made) {
            return Err(format!("Engine already has a procedure named {id}."));
        }
    }
    if let Some(fault) = diagnose(&document)
        .into_iter()
        .find(|row| !before.contains(&row.message))
    {
        return Err(fault.message);
    }
    let mut entry = entry.clone();
    leave_prose(&mut entry);
    Ok((document, entry))
}

/// The procedures one reported entry made.
fn procedure_ids(plan: &Value, entry: &Value) -> Vec<String> {
    let of_plays = rows(entry, "abilities").map(|play| text(&play["id"]));
    let named = std::iter::once(text(&entry["procedure"]));
    named
        .chain(of_plays)
        .filter(|id| rows(&plan["document"], "procedures").any(|made| made["id"] == id.as_str()))
        .collect()
}

/// Keep what a reader reads. The rule itself is in the procedure document.
fn leave_prose(entry: &mut Value) {
    let Some(entry) = entry.as_object_mut() else {
        return;
    };
    for key in [
        "adjudication",
        "bands",
        "dice",
        "die_count",
        "die_sides",
        "procedure",
        "rating",
        "shape",
        "target",
        "zones",
    ] {
        entry.remove(key);
    }
    let numbers: &[&str] = match entry.get("kind").and_then(Value::as_str) {
        Some("resolution") => &[],
        Some("table") => &["die", "input", "lookup", "rows"],
        Some("clock") => &["completion", "scope", "segments", "size", "tick"],
        Some("track") => &["changes", "initial", "max", "min", "size", "threshold"],
        Some("stats") => &["fields"],
        _ => return leave_plays(entry),
    };
    if entry["kind"] == "table" {
        keep_row_words(entry);
    }
    for key in numbers {
        entry.remove(*key);
    }
    entry.insert("kind".into(), json!("rule"));
    leave_plays(entry);
}

/// A table's rows go to the document as ranges and outputs. What the author
/// called each result, and wrote about it, stays with the entry as text.
fn keep_row_words(entry: &mut Map<String, Value>) {
    let mut lines = vec![entry.get("text").map(text).unwrap_or_default()];
    for row in entry
        .get("rows")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let name = or(&text(&row["result"]), &text(&row["name"]));
        let said: Vec<&str> = row
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(key, _)| !matches!(key.as_str(), "result" | "output" | "min" | "max"))
            .filter_map(|(_, value)| value.as_str().map(str::trim))
            .filter(|words| !words.is_empty() && *words != name)
            .collect();
        lines.push(match said.as_slice() {
            [] => name,
            said => format!("{name}: {}", said.join(" ")),
        });
    }
    lines.retain(|line| !line.is_empty());
    entry.insert("text".into(), json!(lines.join("\n")));
}

fn leave_plays(entry: &mut Map<String, Value>) {
    for play in entry
        .get_mut("plays")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object_mut)
    {
        for key in ["cost", "effect"] {
            if play.get(key).is_some_and(Value::is_object) {
                play.insert(key.into(), json!(""));
            }
        }
    }
}

/// An entry with its numbers as numbers. Studio's fields hold what was typed.
fn typed(entry: &Value) -> Value {
    fn number(value: &Value) -> Value {
        match value
            .as_str()
            .and_then(|text| text.trim().parse::<i64>().ok())
        {
            Some(number) => json!(number),
            None => value.clone(),
        }
    }
    let mut raw = entry.clone();
    if raw["kind"] != "resolution" {
        return raw;
    }
    if whole(&number(&raw["die_sides"])).is_some() {
        let count = match text(&raw["die_count"]).as_str() {
            "" => json!(1),
            _ => number(&raw["die_count"]),
        };
        let rating = match text(&raw["rating"]).as_str() {
            "" => json!(0),
            _ => number(&raw["rating"]),
        };
        raw["dice"] = json!({"die": number(&raw["die_sides"]), "count": count, "rating": rating});
    }
    raw["target"] = number(&raw["target"]);
    for band in raw["bands"].as_array_mut().into_iter().flatten() {
        for key in ["min", "max"] {
            band[key] = number(&band[key]);
        }
    }
    raw
}

/// A roll against a target, with no outcome bands.
fn plain_attempt(record: &mut Record, raw: &Value, document: &Value) {
    let id = record.id.clone();
    let shape = &raw["shape"];
    if !says_attempt(shape) {
        return record.error(id, OTHER_SHAPE);
    }
    let dice = &raw["dice"];
    let (Some(die), Some(count)) = (whole(&dice["die"]), whole(&dice["count"])) else {
        return record.error(id, "Give this check a die and a count.");
    };
    if !(2..=1000).contains(&die) || !(1..=40).contains(&count) {
        return record.error(id, "the die and the count are out of range");
    }
    if text(&raw["target"]).is_empty() && !raw["target"].is_object() {
        return record.error(id, "Give this check a target.");
    }
    let (Some(against), Some(rating)) = (
        amount(document, &raw["target"]),
        amount(document, &dice["rating"]),
    ) else {
        return record.error(
            id,
            "The rating or the target names a value that Engine does not have. Add it there first.",
        );
    };
    let modifier = (rating != json!({"lit": 0}))
        .then(|| json!({"label": "rating", "value": rating, "source": id}));
    let steps = attempt(&id, (count, die), modifier, against, shape, &[]);
    let outputs = json!([{"name": "success", "type": "boolean"}]);
    record.procedures = vec![procedure(&id, &record.name(), steps, outputs)];
    record.grants_action = true;
}

/// A roll whose bands call procedures the document already holds.
fn banded_attempt(record: &mut Record, document: &Value) {
    let id = record.id.clone();
    let extra = record.extra.clone();
    let number = |key: &str| extra[key].as_i64().unwrap_or(0);
    let (die, count) = (number("die"), number("count"));
    let (Some(against), Some(rating)) = (
        amount(document, &extra["target"]),
        amount(document, &extra["rating"]),
    ) else {
        return record.error(
            id,
            "The rating or the target names a value that Engine does not have. Add it there first.",
        );
    };
    let (low, high) = match rating["lit"].as_i64() {
        Some(rating) => (rating, rating),
        None => reach(document, &rating),
    };
    let bands = extra["bands"].as_array().cloned().unwrap_or_default();
    let (least, most) = faces((count, die), &extra["shape"]);
    cover(record, &bands, least + low, most + high);
    let modifier = (rating != json!({"lit": 0}))
        .then(|| json!({"label": "rating", "value": rating, "source": id}));
    let steps = attempt(
        &id,
        (count, die),
        modifier,
        against,
        &extra["shape"],
        &bands,
    );
    let outputs = json!([{"name": "success", "type": "boolean"}]);
    record.procedures = vec![procedure(&id, &record.name(), steps, outputs)];
}

/// A number, or the document's own value of that name.
fn amount(document: &Value, named: &Value) -> Option<Value> {
    if let Some(number) = whole(named) {
        return Some(json!({"lit": number}));
    }
    let name = or(&text(named), &text(&named["ref"]));
    if name.is_empty() {
        return Some(json!({"lit": 0}));
    }
    for (list, kind) in [
        ("resources", "resource"),
        ("tracks", "track"),
        ("values", "value"),
    ] {
        let short = name.strip_prefix(&format!("{kind}.")).unwrap_or(&name);
        let ident = slug(short);
        let held = rows(document, list).find(|row| {
            row["id"] == short || row["id"] == ident.as_str() || slug(&text(&row["label"])) == ident
        });
        if let Some(held) = held {
            return Some(json!({"ref": format!("{kind}.{}", text(&held["id"]))}));
        }
    }
    None
}

/// The lowest and highest number a resource or a track can hold.
fn reach(document: &Value, named: &Value) -> (i64, i64) {
    let name = text(&named["ref"]);
    let (kind, id) = name.split_once('.').unwrap_or(("", ""));
    let held = rows(document, &format!("{kind}s")).find(|row| row["id"] == id);
    let bound = |key: &str| held.and_then(|row| whole(&row[key]));
    let start = bound("initial").unwrap_or(0);
    (bound("min").unwrap_or(start), bound("max").unwrap_or(start))
}

/// One procedure, in the shape a procedure document stores.
fn procedure(id: &str, label: &str, steps: Vec<Value>, outputs: Value) -> Value {
    json!({
        "id": id, "label": label, "actor": "self", "steps": steps,
        "inputs": [], "outputs": outputs,
    })
}

fn faults(document: &Value) -> Vec<Value> {
    if rows(document, "procedures").next().is_none() {
        return Vec::new();
    }
    diagnose(document)
        .into_iter()
        .map(|row| json!({"path": row.path, "message": row.message, "severity": "error"}))
        .collect()
}

fn prepare(chapter: &str, raw: &Value) -> Record {
    let kind = raw["kind"].as_str().unwrap_or("");
    let mut record = Record {
        id: text(&raw["id"]),
        chapter: chapter.into(),
        role: "guidance",
        title: text(&raw["title"]),
        text: raw["text"].as_str().unwrap_or("").into(),
        ..Record::default()
    };
    if !KINDS.contains(&kind) {
        record.error("book", "an entry needs a kind");
        return record;
    }
    record.kind = kind.into();
    match kind {
        "rule" => prepare_rule(&mut record, raw),
        "resolution" => prepare_resolution(&mut record, raw),
        "stats" => prepare_stats(&mut record, raw),
        "track" => prepare_track(&mut record, raw),
        "clock" => prepare_clock(&mut record, raw),
        "card" => prepare_card(&mut record, raw),
        "table" => prepare_table(&mut record, raw),
        _ => prepare_bound(&mut record, raw),
    }
    if raw["runs"] == json!(true) && !record.execution {
        let path = if record.id.is_empty() {
            kind
        } else {
            &record.id
        }
        .to_string();
        record.warn(path, "a stored runs badge is not proof");
    }
    record
}

fn prepare_rule(record: &mut Record, raw: &Value) {
    let written = &raw["procedure"];
    let adjudication = &raw["adjudication"];
    let path = or(&record.id, "rule");
    if written.is_object() {
        record.role = "procedure";
        let Some(steps) = typed_steps(record, &written["steps"], &format!("rule.{path}")) else {
            return;
        };
        let mut made = procedure(&path, &or(&record.name(), "Rule"), steps, json!([]));
        for key in ["inputs", "outputs", "cost", "reads"] {
            if let Some(list) = written[key].as_array().filter(|list| !list.is_empty()) {
                made[key] = json!(list);
            }
        }
        if truthy(&written["available"]) {
            made["available"] = written["available"].clone();
        }
        if let Some(actor) = written["actor"].as_str() {
            made["actor"] = json!(actor);
        }
        record.execution = true;
        record.grants_action = written.get("player_action").is_none_or(|on| on == true);
        if written.get("player_action").is_some() {
            made["player_action"] = json!(record.grants_action);
        }
        if let Some(seen) = written.get("visibility").filter(|seen| *seen != "public") {
            made["visibility"] = seen.clone();
            record.grants_action = false;
        }
        let steps = made["steps"].as_array().cloned().unwrap_or_default();
        call_sites(
            &steps,
            &format!("{}.procedure.steps", record.id),
            &mut record.requires,
        );
        record.procedures = vec![made];
        if raw["zones"].is_array() {
            record.extra.insert("zones".into(), raw["zones"].clone());
        }
    } else if written.is_string() {
        record.error(path, "source text cannot grant an action");
    } else if adjudication.is_object() {
        let resolution = text(&adjudication["resolution"]);
        record.role = "adjudication";
        record.extra.insert(
            "adjudication".into(),
            json!({"resolution": resolution, "action": text(&adjudication["action"])}),
        );
        if resolution.is_empty() {
            record.error(path, "a typed adjudication names a resolution");
            return;
        }
        let field = format!("{}.adjudication.resolution", record.id);
        record.need(&resolution, field);
        record.grants_action = true;
    } else if !adjudication.is_null() {
        record.error(path, "an adjudication is typed");
    }
}

fn prepare_resolution(record: &mut Record, raw: &Value) {
    record.role = "resolution";
    let id = record.id.clone();
    let dice = &raw["dice"];
    record.extra.insert("dice".into(), dice.clone());
    record
        .extra
        .insert("shape".into(), json!(raw["shape"].as_str().unwrap_or("")));
    if !says_attempt(&raw["shape"]) {
        return record.error(format!("{id}.shape"), OTHER_SHAPE);
    }
    let unread = "dice is a die, a count, and a rating";
    if let Some(phrase) = dice.as_str() {
        let phrase = phrase.split_whitespace().collect::<Vec<_>>().join(" ");
        return record.error(
            format!("{id}.dice"),
            format!("ambiguous dice string kept: '{phrase}'"),
        );
    }
    let (Some(die), Some(count), Some(rating)) = (
        whole(&dice["die"]),
        whole(&dice["count"]),
        dice.get("rating"),
    ) else {
        return record.error(format!("{id}.dice"), unread);
    };
    if !(2..=1000).contains(&die) || !(1..=40).contains(&count) {
        return record.error(
            format!("{id}.dice"),
            "the die and the count are out of range",
        );
    }
    let stat = text(rating);
    if whole(rating).is_none() && (!rating.is_string() || stat.is_empty()) {
        return record.error(format!("{id}.rating"), "a rating is a number or a stat");
    }
    let target = &raw["target"];
    let named = whole(target).is_some()
        || truthy(&target["ref"])
        || target.as_str().is_some_and(|name| !name.trim().is_empty());
    if !named {
        return record.error(format!("{id}.target"), "a resolution names its target");
    }
    let mut bands = Vec::new();
    for (index, band) in rows(raw, "bands").enumerate() {
        if !band.is_object() {
            record.error(
                format!("{id}.bands.{index}"),
                "a band is a range with a consumer",
            );
            continue;
        }
        let consumer = text(&band["consumer"]);
        let name = or(&text(&band["name"]), &format!("band-{}", index + 1));
        let path = format!("{id}.bands.{name}");
        let (Some(low), Some(high)) = (whole(&band["min"]), whole(&band["max"])) else {
            record.error(path, "a band covers a numeric range");
            continue;
        };
        if consumer.is_empty() {
            record.error(path, "every band needs a consumer");
            continue;
        }
        record.need(&consumer, format!("{path}.consumer"));
        bands.push(json!({"name": name, "min": low, "max": high, "consumer": consumer}));
    }
    if bands.is_empty() {
        return record.error(format!("{id}.bands"), "a resolution needs outcome bands");
    }
    if rating.is_string() {
        record.need(&stat, format!("{id}.rating"));
    }
    for (key, value) in [
        ("die", json!(die)),
        ("count", json!(count)),
        ("rating", rating.clone()),
        ("target", target.clone()),
        ("bands", json!(bands)),
    ] {
        record.extra.insert(key.into(), value);
    }
    record.execution = true;
    record.grants_action = true;
}

fn prepare_stats(record: &mut Record, raw: &Value) {
    record.role = "stats";
    let id = record.id.clone();
    let Some(fields) = raw["fields"].as_array() else {
        let names: Vec<String> = rows(raw, "names").map(text).collect();
        let rating = raw["rating"].as_str().unwrap_or("");
        if names.is_empty() && rating.is_empty() {
            record.error(id, "stats need typed fields");
        } else {
            record.warn(id, "legacy stats are kept and are not typed fields");
        }
        record.extra.insert("names".into(), json!(names));
        record.extra.insert("rating".into(), json!(rating));
        return;
    };
    let mut kept = Vec::new();
    for (index, field) in fields.iter().enumerate() {
        if !field.is_object() {
            record.error(format!("{id}.fields.{index}"), "a stat field is typed");
            continue;
        }
        let name = text(&field["name"]);
        let ident = slug(&name);
        let owner = text(&field["owner"]);
        let path = format!("{id}.{}", or(&ident, &index.to_string()));
        if ident.is_empty() {
            record.error(path, "a stat field needs a name");
            continue;
        }
        if text(&field["type"]) != "number" {
            record.error(path, "a published stat is a number");
            continue;
        }
        if !OWNERS.contains(&owner.as_str()) {
            record.error(path, "a stat names its owner");
            continue;
        }
        let (Some(start), Some(low), Some(high)) = (
            whole(&field["default"]),
            whole(&field["min"]),
            whole(&field["max"]),
        ) else {
            record.error(path, "a stat has a default and constraints");
            continue;
        };
        if low > high || !(low..=high).contains(&start) {
            record.error(path, "the default does not fit the constraints");
            continue;
        }
        let readers: Vec<String> = rows(field, "readers").map(text).collect();
        if readers.iter().any(String::is_empty) {
            record.error(path, "a reader is the id of an entry");
            continue;
        }
        for reader in &readers {
            record.need(reader, format!("{path}.readers"));
        }
        kept.push(json!({
            "name": name, "id": ident, "type": "number", "owner": owner,
            "default": start, "min": low, "max": high, "readers": readers,
        }));
        let label: String = name.chars().take(80).collect();
        record.resources.push(json!({
            "id": ident, "label": label, "min": low, "max": high,
            "initial": start, "owner": owner,
        }));
    }
    if kept.is_empty() {
        record.error(id, "stats need typed fields");
    }
    record.extra.insert("fields".into(), json!(kept));
}

fn prepare_track(record: &mut Record, raw: &Value) {
    record.role = "track";
    let id = record.id.clone();
    let high = whole(&raw["max"]).or_else(|| whole(&raw["size"]));
    let (Some(high), Some(initial), Some(changes), true) = (
        high,
        whole(&raw["initial"]),
        raw["changes"].as_array(),
        raw["threshold"].is_object(),
    ) else {
        if whole(&raw["size"]).is_some() && raw.get("initial").is_none() {
            record.warn(
                id,
                "legacy track bound kept; it has no initial value, authorised change, or threshold",
            );
        } else {
            record.error(
                id,
                "a track needs a bound, an initial value, authorised changes, and a threshold",
            );
        }
        return;
    };
    let low = whole(&raw["min"]).unwrap_or(0);
    let subscribe = text(&raw["threshold"]["subscribe"]);
    let named: Vec<String> = changes
        .iter()
        .map(text)
        .filter(|name| !name.is_empty())
        .collect();
    let at = whole(&raw["threshold"]["at"]);
    let (Some(at), false, false) = (at, subscribe.is_empty(), named.is_empty()) else {
        return record.error(
            id,
            "a track subscribes a threshold and names who may change it",
        );
    };
    if low > high || !(low..=high).contains(&initial) || !(low..=high).contains(&at) {
        return record.error(id, "the track values do not fit the bound");
    }
    record.tracks.push(
        json!({"id": id, "label": record.name(), "min": low, "max": high, "initial": initial}),
    );
    for name in &named {
        record.need(name, format!("{id}.changes"));
    }
    record.need(&subscribe, format!("{id}.threshold.subscribe"));
    record.extra.insert(
        "threshold".into(),
        json!({"at": at, "subscribe": subscribe}),
    );
    record.extra.insert("changes".into(), json!(named));
    record.consumes.extend(named);
    record.consumes.insert(subscribe);
}

fn prepare_clock(record: &mut Record, raw: &Value) {
    record.role = "clock";
    let id = record.id.clone();
    let segments = whole(&raw["segments"]).or_else(|| whole(&raw["size"]));
    let (tick, scope, completion) = (
        text(&raw["tick"]),
        text(&raw["scope"]),
        text(&raw["completion"]),
    );
    if truthy(&raw["do"]) && tick.is_empty() && completion.is_empty() {
        record.warn(&id, "a legacy clock verb is not a tick source");
    }
    let named = !tick.is_empty() && !scope.is_empty() && !completion.is_empty();
    let Some(segments) = segments.filter(|_| named) else {
        return record.error(
            id,
            "a clock needs segments, a tick source, a scope, and a completion event",
        );
    };
    if !(2..=24).contains(&segments) {
        return record.error(id, "clock segments are between 2 and 24");
    }
    if !SCOPES.contains(&scope.as_str()) {
        return record.error(id, "unknown clock scope");
    }
    record.need(&tick, format!("{id}.tick"));
    let label = record.name();
    record
        .tracks
        .push(json!({"id": id, "label": label, "min": 0, "max": segments, "initial": 0}));
    record.procedures = vec![procedure(
        &id,
        &label,
        vec![
            json!({"op": "advance", "track": id, "amount": 1, "scope": scope, "source": id}),
            json!({
                "op": "branch", "source": id,
                "when": {"calc": "gte", "of": [{"ref": format!("track.{id}")}, {"lit": segments}]},
                "then": [{"op": "emit", "event": completion, "for": "narrative", "source": id}],
            }),
        ],
        json!([]),
    )];
    record.execution = true;
}

fn prepare_card(record: &mut Record, raw: &Value) {
    let card_type = text(&raw["type"]);
    record.role = if card_type.eq_ignore_ascii_case("ailment") {
        "ailment"
    } else {
        "card"
    };
    record.extra.insert("type".into(), json!(card_type));
    record
        .extra
        .insert("cure".into(), json!(raw["cure"].as_str().unwrap_or("")));
    let mut abilities = Vec::new();
    for (index, play) in rows(raw, "plays").enumerate() {
        if !play.is_object() {
            record.error(
                format!("{}.plays.{index}", record.id),
                "a play is an ability",
            );
            continue;
        }
        let name = or(&text(&play["name"]), &format!("Play {}", index + 1));
        let mut ident = slug(&format!("{}-{name}", record.id));
        if ident.is_empty() {
            ident = format!("{}-play-{}", or(&record.id, "card"), index + 1);
        }
        let mut ability = json!({
            "id": ident, "name": name,
            "timing": text(&play["timing"]), "target": text(&play["target"]),
        });
        match play_procedure(record, play, &mut ability) {
            Ok(made) => {
                record.procedures.push(made);
                record.execution = true;
                record.grants_action = true;
            }
            Err(message) => record.error(ident, message),
        }
        abilities.push(ability);
    }
    record.extra.insert("abilities".into(), json!(abilities));
}

/// One printed play as a procedure: pay the cost, choose who, do one thing.
fn play_procedure(record: &mut Record, play: &Value, ability: &mut Value) -> Result<Value, String> {
    let ident = text(&ability["id"]);
    let zone = text(&play["zone"]);
    if !zone.is_empty() {
        ability["zone"] = json!(zone);
    }
    let cost = &play["cost"];
    if let Some(words) = cost.as_str().filter(|words| !words.trim().is_empty()) {
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        ability["legacy_cost"] = json!(words);
        return Err("a prose cost is not an evaluator".into());
    }
    if !cost.is_object() {
        return Err("a play names its cost".into());
    }
    let resource = text(&cost["resource"]);
    let price = whole(&cost["amount"]);
    ability["cost"] = json!({"resource": resource, "amount": price});
    if !resource.is_empty() {
        record.need(&resource, format!("{ident}.cost.resource"));
    }
    let Some(price) = price.filter(|price| *price >= 1 && !resource.is_empty()) else {
        return Err("a cost is a resource and a positive amount".into());
    };
    let timing = text(&play["timing"]);
    if timing.is_empty() {
        return Err("a play names its timing".into());
    }
    let target = text(&play["target"]);
    if !TARGETS.contains(&target.as_str()) {
        return Err("a play names its target".into());
    }
    let effect = &play["effect"];
    if let Some(words) = effect.as_str() {
        ability["legacy_effect"] = json!(words.trim());
        return Err("a prose effect is not an evaluator".into());
    }
    if !effect.is_object() {
        return Err("an effect is operation, target, amount, and parameters".into());
    }
    if effect.get("parameters").is_some_and(|map| !map.is_object()) {
        return Err("effect parameters are a map".into());
    }
    let operation = text(&effect["operation"]);
    let on = text(&effect["target"]);
    let amount = whole(&effect["amount"]);
    let parameters = effect.get("parameters").cloned().unwrap_or(json!({}));
    ability["effect"] = json!({
        "operation": operation, "target": on, "amount": amount, "parameters": parameters,
    });
    if !OPS.contains(&operation.as_str()) {
        let named = or(&operation, "effect");
        return Err(format!("no evaluator for {named}"));
    }
    let Some(amount) = amount.filter(|_| !on.is_empty()) else {
        return Err("an effect names a target and an amount".into());
    };
    let step = match operation.as_str() {
        "adjust" => {
            let field = if truthy(&parameters["track"]) {
                "track"
            } else {
                "resource"
            };
            record.need(&on, format!("{ident}.effect.target"));
            let mut step = json!({"op": "adjust", "amount": {"lit": amount}, "source": ident});
            step[field] = json!(on);
            step
        }
        "set" => json!({
            "op": "set", "name": or(&slug(&on), &on), "type": "number",
            "value": {"lit": amount}, "source": ident,
        }),
        "advance" => {
            record.need(&on, format!("{ident}.effect.target"));
            json!({"op": "advance", "track": on, "amount": amount, "source": ident})
        }
        "emit" => json!({"op": "emit", "event": on, "for": "narrative", "source": ident}),
        "condition" => json!({"op": "condition", "id": on, "target": "self", "source": ident}),
        _ => return Err(format!("no book binding for {operation}")),
    };
    let choose = json!({"op": "target", "who": target, "as": "mark", "source": record.id});
    let mut made = procedure(
        &ident,
        &text(&ability["name"]),
        vec![choose, step],
        json!([]),
    );
    made["cost"] = json!([{"resource": resource, "amount": price}]);
    made["when"] = json!(timing);
    Ok(made)
}

fn prepare_table(record: &mut Record, raw: &Value) {
    record.role = "table";
    let id = record.id.clone();
    let input = &raw["input"];
    let structured = input.is_object() || rows(raw, "rows").any(|row| whole(&row["min"]).is_some());
    if !structured {
        match raw["die"].as_str().filter(|die| !die.trim().is_empty()) {
            Some(die) => {
                let die = die.split_whitespace().collect::<Vec<_>>().join(" ");
                record.warn(
                    format!("{id}.die"),
                    format!("ambiguous dice string kept: '{die}'"),
                );
                record.extra.insert("die".into(), json!(die));
            }
            None => record.error(id, "a table is one lookup of a typed input"),
        }
        return;
    }
    let lookup = or(&text(&raw["lookup"]), &id);
    if lookup.is_empty() || raw["lookup"].is_array() {
        return record.error(id, "a table has one lookup");
    }
    if input["type"] != "number" {
        return record.error(id, "a table input is a number");
    }
    let (Some(low), Some(high)) = (whole(&input["min"]), whole(&input["max"])) else {
        return record.error(id, "a table input names its coverage");
    };
    if low > high {
        return record.error(id, "a table input names its coverage");
    }
    if low != 1 || high < 2 {
        return record.error(id, "this lookup covers a die from 1");
    }
    let mut kept: Vec<Value> = Vec::new();
    let mut seen = BTreeSet::new();
    for (index, row) in rows(raw, "rows").enumerate() {
        if !row.is_object() {
            record.error(format!("{id}.rows.{index}"), "one row per result");
            continue;
        }
        let result = or(&text(&row["result"]), &text(&row["name"]));
        let output = or(&text(&row["output"]), &text(&row["output"]["ref"]));
        let path = format!("{id}.rows.{}", or(&result, &index.to_string()));
        if result.is_empty() {
            record.error(path, "one row per result");
            continue;
        }
        if !seen.insert(result.clone()) {
            record.error(path, format!("one row per result {result}"));
            continue;
        }
        let (Some(start), Some(end)) = (whole(&row["min"]), whole(&row["max"])) else {
            record.error(path, "a row covers a numeric range");
            continue;
        };
        if output.is_empty() {
            record.error(path, "a row binds an output");
            continue;
        }
        record.need(&output, format!("{path}.output"));
        kept.push(json!({"result": result, "min": start, "max": end, "output": output}));
    }
    cover(record, &kept, low, high);
    record.extra.insert("rows".into(), json!(kept));
    if record.faulty() {
        return;
    }
    let roll = or(&slug(&lookup), "face");
    let mut steps = vec![json!({
        "op": "roll", "as": roll, "count": {"lit": 1}, "sides": high,
        "mode": "sum", "source": id,
    })];
    steps.extend(kept.iter().map(|row| {
        json!({
            "op": "branch", "source": id, "when": between(&roll, "sum", row),
            "then": [{
                "op": "set", "name": "result", "type": "entity",
                "value": {"lit": row["output"], "type": "entity"}, "source": id,
            }],
        })
    }));
    let outputs = json!([{"name": "result", "type": "entity"}]);
    record.procedures = vec![procedure(&id, &record.name(), steps, outputs)];
    record.execution = true;
    record.extra.insert(
        "input".into(),
        json!({"type": "number", "min": low, "max": high}),
    );
    record.extra.insert("lookup".into(), json!(lookup));
}

fn prepare_bound(record: &mut Record, raw: &Value) {
    record.role = "view";
    let section = text(&raw["section"]);
    record.extra.insert("section".into(), json!(section));
    if section.is_empty() {
        record.error(or(&record.id, "bound"), "a bound view names its owner");
    } else if record.id != section {
        record.error(or(&record.id, &section), "a bound view uses the owner's id");
    }
}

fn link(
    records: &mut [Record],
    at: usize,
    writers: &BTreeMap<String, String>,
    owners: &BTreeSet<String>,
) {
    if records[at].role == "view" {
        let section = text(records[at].extra.get("section").unwrap_or(&Value::Null));
        if records[at].id != section {
            return;
        }
        let written = records.iter().any(|record| {
            !matches!(record.role, "view" | "guidance")
                && (record.id == section
                    || record
                        .resources
                        .iter()
                        .chain(&record.tracks)
                        .any(|row| row["id"] == section.as_str()))
        });
        let record = &mut records[at];
        if written || owners.contains(&section) {
            record.extra.insert("owner".into(), json!(section));
        } else {
            record.missing(&format!("{section}.section"), &section);
        }
        return;
    }
    let record = &mut records[at];
    let mut seen = BTreeSet::new();
    record.requires = std::mem::take(&mut record.requires)
        .into_iter()
        .map(|(id, field)| match writers.get(&id) {
            Some(owner) if *owner != record.id => (owner.clone(), field),
            _ => (id, field),
        })
        .filter(|need| seen.insert(need.clone()))
        .collect();
    if record.role == "resolution" && record.execution && record.diagnostics.is_empty() {
        finish_resolution(records, at, writers);
    }
}

fn finish_resolution(records: &mut [Record], at: usize, writers: &BTreeMap<String, String>) {
    let id = records[at].id.clone();
    let extra = records[at].extra.clone();
    let (die, count) = (
        extra["die"].as_i64().unwrap_or(0),
        extra["count"].as_i64().unwrap_or(0),
    );
    let (least, most) = faces((count, die), &extra["shape"]);
    let (low, high, modifier) = if let Some(stat) = extra["rating"].as_str().map(str::trim) {
        let field = writers.get(stat).and_then(|owner| {
            let owner = records.iter().find(|record| record.id == *owner)?;
            let fields = owner.extra.get("fields")?.as_array()?;
            fields.iter().find(|field| field["id"] == stat).cloned()
        });
        let Some(field) = field else {
            records[at].missing(&format!("{id}.rating"), stat);
            return records[at].drop_procedures();
        };
        (
            least + field["min"].as_i64().unwrap_or(0),
            most + field["max"].as_i64().unwrap_or(0),
            Some(json!({
                "label": field["name"], "value": {"ref": format!("resource.{stat}")},
                "source": stat,
            })),
        )
    } else {
        let rating = extra["rating"].as_i64().unwrap_or(0);
        let modifier = (rating != 0)
            .then(|| json!({"label": "rating", "value": {"lit": rating}, "source": id}));
        (least + rating, most + rating, modifier)
    };
    let bands = extra["bands"].as_array().cloned().unwrap_or_default();
    let record = &mut records[at];
    cover(record, &bands, low, high);
    if record.faulty() {
        return record.drop_procedures();
    }
    let target = &extra["target"];
    let against = if let Some(number) = whole(target) {
        json!({"lit": number})
    } else if truthy(&target["ref"]) {
        json!({"ref": text(&target["ref"])})
    } else {
        json!({"ref": format!("resource.{}", slug(&text(target)))})
    };
    let steps = attempt(
        &id,
        (count, die),
        modifier,
        against,
        &extra["shape"],
        &bands,
    );
    let outputs = json!([{"name": "success", "type": "boolean"}]);
    record.procedures = vec![procedure(&id, &record.name(), steps, outputs)];
}

/// Whether a die, a count and a target are all this shape needs.
fn says_attempt(shape: &Value) -> bool {
    matches!(
        shape.as_str(),
        None | Some("" | "over" | "under" | "highest")
    )
}

/// Roll the dice against a number, say whether it worked, and call the outcome
/// its band names.
fn attempt(
    id: &str,
    (count, die): (i64, i64),
    modifier: Option<Value>,
    against: Value,
    shape: &Value,
    bands: &[Value],
) -> Vec<Value> {
    let roll = or(&slug(id), "roll");
    let mut first = json!({
        "op": "roll", "as": roll, "count": {"lit": count}, "sides": die,
        "mode": if shape == "highest" { "highest" } else { "sum" },
        "against": against, "source": id,
    });
    if let Some(modifier) = modifier {
        first["modifiers"] = json!([modifier]);
    }
    let compare = if shape == "under" { "lte" } else { "gte" };
    let mut steps = vec![
        first,
        json!({"op": "set", "name": "success", "type": "boolean", "value": {
            "calc": compare, "of": [{"read": roll, "reading": "margin"}, {"lit": 0}],
        }}),
    ];
    steps.extend(bands.iter().map(|band| {
        json!({
            "op": "branch", "source": id, "when": between(&roll, "successes", band),
            "then": [{"op": "call", "procedure": band["consumer"], "max_depth": 4, "source": id}],
        })
    }));
    steps
}

fn between(roll: &str, reading: &str, row: &Value) -> Value {
    let read = json!({"read": roll, "reading": reading});
    json!({"all": [
        {"calc": "gte", "of": [read, {"lit": row["min"]}]},
        {"calc": "lte", "of": [read, {"lit": row["max"]}]},
    ]})
}

/// The lowest and highest the dice alone can show.
fn faces((count, die): (i64, i64), shape: &Value) -> (i64, i64) {
    if shape == "highest" {
        (1, die)
    } else {
        (count, die * count)
    }
}

/// Every number from `low` to `high` belongs to exactly one row.
fn cover(record: &mut Record, rows: &[Value], low: i64, high: i64) {
    let id = record.id.clone();
    let mut spans: Vec<(i64, i64, String)> = Vec::new();
    for row in rows {
        let name = or(&text(&row["name"]), &text(&row["result"]));
        let (start, end) = (
            row["min"].as_i64().unwrap_or(0),
            row["max"].as_i64().unwrap_or(0),
        );
        if start > end {
            record.error(
                format!("{id}.{name}"),
                format!("reversed coverage {start}–{end}"),
            );
            continue;
        }
        if start < low || end > high {
            record.error(
                format!("{id}.{name}"),
                format!("{name} is outside {low}–{high}"),
            );
        }
        spans.push((start, end, name));
    }
    spans.sort();
    for pair in spans.windows(2) {
        if pair[1].0 <= pair[0].1 {
            record.error(
                &id,
                format!("overlapping coverage {} and {}", pair[0].2, pair[1].2),
            );
        }
    }
    let mut next = low;
    for (start, end, _) in &spans {
        if *start > next {
            record.error(&id, format!("missing coverage {next}–{}", start - 1));
        }
        next = next.max(end + 1);
    }
    if next <= high {
        record.error(&id, format!("missing coverage {next}–{high}"));
    }
}

/// An entry that needs a refused entry is refused too.
fn block_missing(records: &mut [Record]) {
    loop {
        let blocked: BTreeSet<String> = records
            .iter()
            .filter(|record| record.broken())
            .map(|record| record.id.clone())
            .collect();
        let made: BTreeSet<String> = records
            .iter()
            .filter(|record| !record.broken())
            .flat_map(|record| record.procedures.iter().map(|made| text(&made["id"])))
            .collect();
        // Prose that happens to share a name is not a step.
        let there = |id: &str| {
            if blocked.contains(id) {
                return false;
            }
            match records
                .iter()
                .find(|record| record.id == id && record.role != "view")
            {
                Some(record) => record.role != "guidance",
                None => made.contains(id),
            }
        };
        let gaps: Vec<(usize, String, String)> = records
            .iter()
            .enumerate()
            .filter(|(_, record)| !record.broken())
            .filter_map(|(at, record)| {
                let (id, field) = record.requires.iter().find(|(id, _)| !there(id))?;
                Some((at, id.clone(), field.clone()))
            })
            .collect();
        if gaps.is_empty() {
            return;
        }
        for (at, id, field) in gaps {
            let record = &mut records[at];
            record.missing(&field, &id);
            record.blocked = true;
            record.grants_action = false;
            record.drop_procedures();
        }
    }
}

fn assemble(
    records: &mut [Record],
    kept: &[usize],
    writers: &BTreeMap<String, String>,
    revision: &str,
) -> Value {
    let (mut procedures, mut resources, mut tracks, mut zones) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut actions = Vec::new();
    for at in kept {
        let record = &mut records[*at];
        record.published = !record.broken()
            && match record.role {
                "view" | "adjudication" => true,
                "guidance" => false,
                _ => {
                    !record.procedures.is_empty()
                        || !record.resources.is_empty()
                        || !record.tracks.is_empty()
                }
            };
        if record.broken() || record.role == "view" {
            continue;
        }
        for made in &record.procedures {
            if add(&mut procedures, made) && record.grants_action {
                actions.push(text(&made["id"]));
            }
        }
        for row in &record.resources {
            add(&mut resources, row);
        }
        for row in &record.tracks {
            add(&mut tracks, row);
        }
        for zone in record
            .extra
            .get("zones")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|zone| truthy(&zone["id"]))
        {
            add(&mut zones, zone);
        }
    }
    // A called outcome must not be offered separately for free.
    let mut sites = Vec::new();
    for made in &procedures {
        call_sites(
            made["steps"].as_array().map_or(&[], Vec::as_slice),
            "steps",
            &mut sites,
        );
    }
    let called: BTreeSet<String> = sites.into_iter().map(|(id, _)| id).collect();
    actions.retain(|id| {
        !called.contains(id)
            || procedures
                .iter()
                .any(|made| made["id"] == id.as_str() && truthy(&made["player_action"]))
    });
    let offered = |made: &Value| {
        made["id"]
            .as_str()
            .is_some_and(|id| actions.iter().any(|action| action == id))
    };
    for made in procedures.iter_mut().filter(|made| offered(made)) {
        made["player_action"] = json!(true);
    }
    for record in records.iter_mut() {
        for made in record.procedures.iter_mut().filter(|made| offered(made)) {
            made["player_action"] = json!(true);
        }
    }
    let live: BTreeSet<&str> = kept
        .iter()
        .map(|at| &records[*at])
        .filter(|record| record.published)
        .map(|record| record.id.as_str())
        .collect();
    resources.retain(|row| {
        let id = row["id"].as_str().unwrap_or("");
        live.contains(id) || writers.get(id).is_some_and(|by| live.contains(by.as_str()))
    });
    let mut document = json!({"version": 1, "revision": revision, "procedures": procedures});
    for (key, rows) in [
        ("resources", resources),
        ("tracks", tracks),
        ("zones", zones),
    ] {
        if !rows.is_empty() {
            document[key] = json!(rows);
        }
    }
    if !actions.is_empty() {
        document["presents"] = json!({"kit_action": actions});
    }
    document
}

/// Whether the row was new.
fn add(list: &mut Vec<Value>, row: &Value) -> bool {
    let new = !list.iter().any(|held| held["id"] == row["id"]);
    if new {
        list.push(row.clone());
    }
    new
}

fn mark_runs(records: &mut [Record], document: &Value) {
    let mut resources = BTreeSet::new();
    let mut tracks = BTreeSet::new();
    let mut published = BTreeSet::new();
    for made in rows(document, "procedures") {
        published.insert(text(&made["id"]));
        consumed(&made["steps"], &mut resources, &mut tracks);
        resources.extend(rows(made, "cost").map(|cost| text(&cost["resource"])));
    }
    let owns = |record: &Record| {
        record
            .procedures
            .iter()
            .any(|made| published.contains(&text(&made["id"])))
    };
    let outputs: BTreeSet<String> = records
        .iter()
        .filter(|record| record.role == "table" && owns(record))
        .filter_map(|record| record.extra.get("rows")?.as_array())
        .flatten()
        .map(|row| text(&row["output"]))
        .collect();
    for record in records.iter_mut() {
        record.runs = false;
        if matches!(record.role, "guidance" | "view") || record.broken() {
            record.grants_action = false;
        } else if record.role == "adjudication" {
            let resolution = text(&record.extra["adjudication"]["resolution"]);
            record.runs = record.published && published.contains(&resolution);
            record.grants_action = record.runs;
        } else if owns(record) && record.execution {
            record.runs = true;
            record.grants_action = record
                .procedures
                .iter()
                .any(|made| made["player_action"] == true);
        } else {
            let used = |rows: &[Value], by: &BTreeSet<String>| {
                rows.iter().any(|row| by.contains(&text(&row["id"])))
            };
            record.runs = used(&record.resources, &resources)
                || used(&record.tracks, &tracks)
                || !record.consumes.is_disjoint(&published)
                || outputs.contains(&record.id);
            record.grants_action &= record.runs;
        }
    }
}

/// The resources and tracks that steps read or change.
fn consumed(node: &Value, resources: &mut BTreeSet<String>, tracks: &mut BTreeSet<String>) {
    match node {
        Value::Object(map) => {
            if let Some(name) = map.get("ref").and_then(Value::as_str) {
                if let Some(id) = name.strip_prefix("resource.") {
                    resources.insert(id.into());
                } else if let Some(id) = name.strip_prefix("track.") {
                    tracks.insert(id.into());
                }
            }
            let op = map.get("op").and_then(Value::as_str);
            if let Some(id) = map.get("resource").and_then(Value::as_str) {
                if op == Some("adjust") {
                    resources.insert(id.into());
                }
            }
            if let Some(id) = map.get("track").and_then(Value::as_str) {
                if matches!(op, Some("adjust" | "advance")) {
                    tracks.insert(id.into());
                }
            }
            for value in map.values() {
                consumed(value, resources, tracks);
            }
        }
        Value::Array(items) => {
            for item in items {
                consumed(item, resources, tracks);
            }
        }
        _ => {}
    }
}

fn report(record: &Record) -> Value {
    let guidance = record.role == "guidance";
    let mut entry = json!({
        "id": record.id,
        "kind": record.kind,
        "chapter": record.chapter,
        "role": record.role,
        "runs": record.runs && !guidance,
        "grants_action": record.grants_action && record.runs && !guidance,
        "published": record.published && !record.broken(),
        "diagnostics": record.diagnostics,
        "text": record.text,
    });
    // A card has a procedure for each play. Any other entry is one rule.
    if let Some(made) = record.procedures.first().filter(|_| record.kind != "card") {
        entry["procedure_digest"] = json!(digest(made));
        entry["procedure"] = made["id"].clone();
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
            entry[key] = value.clone();
        }
    }
    entry
}

fn resource_owners(records: &[Record]) -> BTreeMap<String, String> {
    let mut owners = BTreeMap::new();
    for record in records.iter().filter(|record| !record.broken()) {
        for row in record.resources.iter().chain(&record.tracks) {
            owners
                .entry(text(&row["id"]))
                .or_insert_with(|| record.id.clone());
        }
    }
    owners
}

/// One writer for each id. A second entry with the same id is refused.
fn claim_ids(records: &mut [Record]) {
    let mut seen = BTreeSet::new();
    for record in records.iter_mut() {
        if record.id.is_empty() {
            record.id = or(&slug(&record.title), &or(&record.kind, "entry"));
        }
        if record.role != "view" && !seen.insert(record.id.clone()) {
            record.error(
                record.id.clone(),
                format!("{} already has a writer", record.id),
            );
            record.blocked = true;
        }
    }
    let mut taken: BTreeSet<String> = records.iter().map(|record| record.id.clone()).collect();
    for record in records.iter_mut() {
        for made in &mut record.procedures {
            let mut ident = text(&made["id"]);
            // Only a card play is renamed. The entry's own rule keeps its id.
            if ident != record.id && taken.contains(&ident) {
                let base = or(&slug(&format!("{}-{ident}", record.id)), &ident);
                ident = std::iter::once(base.clone())
                    .chain((2..).map(|n| format!("{base}-{n}")))
                    .find(|name| !taken.contains(name))
                    .expect("an unused name");
                made["id"] = json!(ident);
            }
            taken.insert(ident);
        }
    }
}

fn typed_steps(record: &mut Record, steps: &Value, path: &str) -> Option<Vec<Value>> {
    let Some(steps) = steps.as_array().filter(|steps| !steps.is_empty()) else {
        record.error(path, "a procedure has steps");
        return None;
    };
    let mut kept = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let op = step["op"].as_str().unwrap_or("");
        let Some(fields) = step.as_object().filter(|_| OPS.contains(&op)) else {
            let named = or(op, "step");
            record.error(
                format!("{path}.{index}"),
                format!("no evaluator for {named}"),
            );
            return None;
        };
        let allowed = step_keys(op);
        let fields: Map<String, Value> = fields
            .iter()
            .filter(|(key, _)| allowed.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        kept.push(Value::Object(fields));
    }
    Some(kept)
}

/// Each call or wait, as the id it names and the field that names it.
fn call_sites(steps: &[Value], prefix: &str, found: &mut Vec<(String, String)>) {
    for (index, step) in steps.iter().enumerate() {
        let id = text(&step["procedure"]);
        if matches!(step["op"].as_str(), Some("call" | "wait")) && !id.is_empty() {
            found.push((id, format!("{prefix}.{index}.procedure")));
        }
        for key in ["steps", "then", "else"] {
            if let Some(inner) = step[key].as_array() {
                call_sites(inner, &format!("{prefix}.{index}.{key}"), found);
            }
        }
    }
}

fn rows<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value[key].as_array().into_iter().flatten()
}

/// A name as written. Anything else is no name.
fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_string(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

fn or(text: &str, other: &str) -> String {
    if text.is_empty() { other } else { text }.to_string()
}

fn whole(value: &Value) -> Option<i64> {
    value.as_i64()
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(on) => *on,
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
        Value::Number(number) => number.as_f64() != Some(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(book: Value) -> Value {
        compile(&book, &BTreeSet::new(), "test")
    }

    fn messages(plan: &Value) -> Vec<&str> {
        rows(plan, "diagnostics")
            .filter_map(|row| row["message"].as_str())
            .collect()
    }

    #[test]
    fn a_blank_book_compiles_and_runs_nothing() {
        let blank = plan(json!({}));
        assert_eq!(blank["complete"], false);
        assert_eq!(blank["diagnostics"], json!([]));
    }

    #[test]
    fn a_link_to_a_missing_entry_is_named_and_not_published() {
        let made = plan(json!({"clocks": [{
            "id": "doom", "kind": "clock", "title": "Doom", "segments": 4,
            "tick": "gone", "scope": "session", "completion": "falls",
        }]}));
        assert_eq!(
            messages(&made),
            ["missing step gone referenced by doom.tick"]
        );
        assert_eq!(made["document"]["procedures"], json!([]));
        assert_eq!(made["diagnostics"][0]["repair"]["missing"], "gone");
    }

    #[test]
    fn a_reader_that_is_not_a_name_is_refused() {
        let made = plan(json!({"sheet": [{
            "id": "body", "kind": "stats", "fields": [{
                "name": "Might", "type": "number", "owner": "personal",
                "default": 1, "min": 0, "max": 5, "readers": [{"lit": 1}],
            }],
        }]}));
        assert_eq!(
            messages(&made),
            ["a reader is the id of an entry", "stats need typed fields"]
        );
    }

    #[test]
    fn steps_that_are_not_a_list_are_refused() {
        let made = plan(json!({"play": [{
            "id": "gate", "kind": "rule", "title": "Gate", "procedure": {"steps": [
                {"op": "branch", "when": {"calc": "gte", "of": [{"lit": 1}, {"lit": 1}]}, "then": 7},
            ]},
        }]}));
        assert!(messages(&made).contains(&"steps are a list"));
        assert_eq!(made["document"]["procedures"], json!([]));
    }

    fn engine() -> Value {
        json!({
            "version": 1, "revision": "1",
            "resources": [{
                "id": "might", "label": "Might", "min": 0, "max": 5, "initial": 2,
                "owner": "personal",
            }],
            "procedures": [{
                "id": "fall", "label": "Fall", "actor": "self", "inputs": [], "outputs": [],
                "steps": [{"op": "emit", "event": "fell", "for": "narrative"}],
            }],
        })
    }

    fn climb() -> Value {
        json!({
            "id": "climb", "kind": "resolution", "title": "Climb", "text": "Go up.",
            "shape": "over", "dice": "", "die_sides": "20", "die_count": "1",
            "rating": "Might", "target": "12", "bands": [],
        })
    }

    #[test]
    fn requirement_23_an_entry_moves_into_the_engine_and_is_written_once() {
        let (document, entry) = lift(&climb(), "resolution", &engine()).unwrap();
        let made = &document["procedures"][1];
        assert_eq!(made["id"], "climb");
        assert_eq!(made["player_action"], true);
        assert_eq!(made["steps"][0]["against"], json!({"lit": 12}));
        assert_eq!(
            made["steps"][0]["modifiers"][0]["value"],
            json!({"ref": "resource.might"})
        );
        assert_eq!(
            document["presents"]["studio_book"]["climb"],
            json!({"chapter": "resolution", "entry": "climb"})
        );
        assert_eq!(entry["text"], "Go up.");
        assert_eq!(entry["kind"], "rule");
        assert!(entry.get("target").is_none());
        assert!(entry.get("die_sides").is_none());
        let again = lift(&entry, "resolution", &document).unwrap_err();
        assert_eq!(again, "Nothing in this entry runs yet.");
    }

    #[test]
    fn a_kept_highest_die_passes_on_the_highest_face() {
        let mut entry = climb();
        entry["shape"] = json!("highest");
        entry["die_count"] = json!("3");
        entry["rating"] = json!("1");
        let (document, _) = lift(&entry, "resolution", &engine()).unwrap();
        for (faces, passes) in [([2, 11, 5], true), ([10, 9, 10], false)] {
            let played = crate::try_it::dispatch(&json!({
                "command": "sample", "document": document, "procedure": "climb",
                "seed": 1, "force": {"climb": faces},
            }));
            assert_eq!(
                played["result"]["outputs"]["success"], passes,
                "{faces:?} {played}"
            );
        }
    }

    #[test]
    fn a_move_that_would_not_run_changes_nothing() {
        let mut entry = climb();
        entry["rating"] = json!("Luck");
        let refused = lift(&entry, "resolution", &engine()).unwrap_err();
        assert!(refused.contains("Add it there first"), "{refused}");
        entry["rating"] = json!("");
        entry["shape"] = json!("rank");
        assert!(lift(&entry, "resolution", &engine()).is_err());
        entry["shape"] = json!("over");
        entry["bands"] = json!([
            {"name": "Low", "min": "1", "max": "10", "consumer": "fall"},
            {"name": "High", "min": "11", "max": "20", "consumer": "gone"},
        ]);
        let refused = lift(&entry, "resolution", &engine()).unwrap_err();
        assert!(refused.contains("gone"), "{refused}");
        entry["bands"][1]["consumer"] = json!("fall");
        let (document, _) = lift(&entry, "resolution", &engine()).unwrap();
        assert_eq!(
            document["procedures"][1]["steps"].as_array().unwrap().len(),
            4
        );
    }

    #[test]
    fn requirement_23_a_book_with_no_document_becomes_one() {
        let book = json!({"play": [
            {"id": "mark", "kind": "rule", "title": "Mark", "text": "Make a mark.",
             "procedure": {"steps": [{"op": "emit", "event": "marked", "for": "narrative"}]}},
            {"id": "advice", "kind": "rule", "title": "Advice", "text": "Go slowly."},
        ]});
        let (document, prose) = adopt(&book).unwrap();
        assert_eq!(document["procedures"][0]["id"], "mark");
        assert_eq!(document["presents"]["studio_book"]["mark"]["entry"], "mark");
        assert!(prose["play"][0].get("procedure").is_none());
        assert_eq!(prose["play"][0]["text"], "Make a mark.");
        assert_eq!(prose["play"][1], book["play"][1]);
        assert!(adopt(&prose).is_none());
    }

    #[test]
    fn requirement_23_a_moved_table_clock_or_track_is_written_once() {
        let mark = json!({"id": "mark", "kind": "rule", "title": "Mark", "text": "Make a mark.",
            "procedure": {"steps": [
                {"op": "advance", "track": "water", "amount": 1, "scope": "session"},
                {"op": "emit", "event": "marked", "for": "narrative"}]}});
        let book = json!({
            "play": [mark],
            "price": [
                {"id": "water", "kind": "track", "title": "Water", "text": "It rises.",
                 "min": 0, "max": 6, "initial": 0, "changes": ["mark"],
                 "threshold": {"at": 3, "subscribe": "mark"}},
                {"id": "doom", "kind": "clock", "title": "Doom", "text": "It ticks.",
                 "segments": 4, "tick": "mark", "scope": "session", "completion": "doom-falls"},
            ],
            "tables": [
                {"id": "omen", "kind": "table", "title": "Omen", "text": "Roll for a sign.",
                 "input": {"type": "number", "min": 1, "max": 6}, "rows": [
                    {"result": "bad", "min": 1, "max": 3, "output": "mark", "effect": "The bell cracks."},
                    {"result": "good", "min": 4, "max": 6, "output": "mark"}]},
            ],
        });
        let (document, prose) = adopt(&book).unwrap();
        let faults = diagnose(&document);
        assert!(
            faults.is_empty(),
            "{:?}",
            faults.first().map(|row| &row.message)
        );
        assert_eq!(
            document["events"],
            json!([{"id": "mark", "for": "narrative", "when": {"track": "water", "at": 3}}]),
        );
        for (at, words) in [
            (&prose["price"][0], "It rises."),
            (&prose["price"][1], "It ticks."),
            (
                &prose["tables"][0],
                "Roll for a sign.\nbad: The bell cracks.\ngood",
            ),
        ] {
            let mut keys: Vec<&String> = at.as_object().unwrap().keys().collect();
            keys.sort();
            assert_eq!(keys, ["id", "kind", "text", "title"], "{at}");
            assert_eq!(at["kind"], "rule");
            assert_eq!(at["text"], words);
        }
        for id in ["doom", "omen"] {
            assert!(rows(&document, "procedures").any(|made| made["id"] == id));
        }
    }
}
