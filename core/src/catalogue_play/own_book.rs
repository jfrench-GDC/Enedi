//! The rules of a game whose rulebook someone changed or copied.
//!
//! A saved rulebook holds only what its author wrote. It is laid over the
//! rules it started from: the shipped game of the same id, or the family it
//! belongs to. What the author left out keeps its usual value.

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use super::creation;
use super::live::Stop;
use super::value::*;
use super::{own_pool, pool};
use crate::store;

const FLAGS: [&str; 6] = [
    "pool",
    "hands",
    "improvised",
    "reactions",
    "sanity",
    "conditions",
];
const MOST_REACTIONS: i64 = 9;
/// As many as Studio lets an author write.
const MOST_OF_A_DIE: i64 = 1000;

/// Where each block of the screen sits before anyone moves it: its id, the
/// player's zone, the table runner's zone, and what the rules must have.
const BLOCKS: [(&str, &str, &str, &str); 20] = [
    ("scene", "play", "", ""),
    ("seen", "play", "", ""),
    ("improvised", "play", "", "improvised"),
    ("actions", "play", "", ""),
    ("reactions", "play", "", "reactions"),
    ("sheet", "hero", "table", ""),
    ("conditions", "hero", "", "conditions"),
    ("pack", "pack", "", ""),
    ("journal", "journal", "", ""),
    ("hands", "hands", "", "hands"),
    ("narration", "", "scene", ""),
    ("advance", "", "scene", ""),
    ("readouts", "", "table", ""),
    ("combatants", "", "table", ""),
    ("portrait", "off", "off", ""),
    ("character_name", "off", "off", ""),
    ("authored_resources", "play", "off", "authored"),
    ("authored_actions", "play", "", "authored"),
    ("dice_pool", "off", "", "own dice"),
    ("quorum_frame", "off", "off", "quorum"),
];
const PLAYER_ZONES: [&str; 6] = ["play", "hero", "pack", "journal", "hands", "off"];
const GM_ZONES: [&str; 3] = ["scene", "table", "off"];

/// The rules to play `book` by. `base` is what the host holds for the game or
/// the family it started from, and `usual` the values any rulebook starts with.
pub(super) fn rules(id: &str, book: &Value, base: &Value, usual: &Value) -> Result<Value, Stop> {
    let wrong = |why: &str| Stop::Failed(format!("The rulebook {} {why}", quoted(id)));
    if !book.is_object() {
        return Err(wrong("could not be read."));
    }
    let start = if base["bare"].is_object() {
        &base["bare"]
    } else {
        &base["profile"]
    };
    let sheet = &book["sheet"];
    if truthy(sheet) && *sheet != start["sheet"] {
        return Err(wrong(
            "uses a character sheet that its game does not play with.",
        ));
    }
    let shipped = truthy(&base["shipped"]);
    let profile = profile(id, book, start, &base["kit"], usual);
    let many = |key: &str| whole(&profile["rules"][key]) > MOST_OF_A_DIE;
    if ["die_count", "die_sides", "face_cap"].into_iter().any(many) {
        return Err(wrong(
            "cannot be played. It has over 1,000 dice, or sides or points on a die.",
        ));
    }
    let runtime = runtime(id, book, &profile, &base["runtime"], shipped)
        .map_err(|why| wrong(&format!("could not be used. {why}")))?;
    let mut out = json!({
        "runtime": runtime,
        "genre": base["genre"],
        "sheet_schema": creation::sheet(&base["form"], &profile),
    });
    [out["premades"], out["unfit"]] = creation::ready(
        &text(&out["sheet_schema"]["template"]),
        &profile,
        rows(&base["premades"]),
    );
    out["profile"] = profile;
    Ok(out)
}

/// What a book with its own protocol starts from: the debate the host has, with
/// the moves, costs and ends the author wrote.
pub(super) fn protocol(
    book: &Value,
    debate: Option<Value>,
    families: &Value,
) -> Result<Value, String> {
    let own = &book["kernels"];
    let written = &own["protocol"];
    let mut base = debate
        .filter(|_| written.is_object())
        .ok_or("It has an engine this build does not play.")?;
    // The host's own debate has a cast and things on its shelves. A book's own has none.
    base["premades"] = json!([]);
    let bare = &families["blank"];
    let start = if base["bare"].is_object() {
        "bare"
    } else {
        "profile"
    };
    base["kit"] = bare["kit"].clone();
    base[start]["kit"] = bare["profile"]["kit"].clone();
    base[start]["kernels"] = own.clone();
    base[start]["kernel_host"] = own["host"].clone();
    base[start]["runtime_status"] = json!("declarative");
    base["shipped"] = json!(false);
    base["genre"] = bare["genre"].clone();

    let frame = &mut base["runtime"]["spec"]["frame"];
    let known = rows(&frame["moves"]).to_vec();
    let mut moves = Vec::new();
    for row in rows(&written["moves"]) {
        let by = if row["op"].is_null() { "id" } else { "op" };
        let mut own = known
            .iter()
            .find(|held| held[by] == row[by])
            .cloned()
            .ok_or_else(|| format!("Nothing here plays the move {}.", quoted(&text(&row["id"]))))?;
        own["id"] = row["id"].clone();
        own["cost"] = row["cost"]["Attention"].clone();
        own["discounts"] = json!(fields(&row["discounts"]));
        moves.push(own);
    }
    frame["moves"] = json!(moves);
    frame["scenario_drift"] = json!(false);
    frame["ordered_batch"] = json!(true);
    for ends in ["win", "lose"] {
        for (key, value) in fields(&written[ends]) {
            frame[key] = value;
        }
    }
    crate::frame::project(&json!({"type": "validate", "program": frame}).to_string())
        .map_err(|err| err.to_string())?;
    Ok(base)
}

fn profile(id: &str, book: &Value, start: &Value, shelf: &Value, usual: &Value) -> Value {
    let mut out = start.clone();
    out["id"] = json!(id);
    if truthy(&book["name"]) {
        out["name"] = json!(cut(&raw_text(&book["name"]), 80));
    }
    // What a debate's desk has on it goes with its engine, not with the book.
    let debate = out["runtime_status"] == "declarative";
    for flag in FLAGS.iter().filter(|_| !debate).copied() {
        if let Some(on) = book.get(flag) {
            out[flag] = json!(truthy(on));
        }
    }
    for (key, most) in [("notes", 500), ("voice", 2000)] {
        if let Some(words) = book[key].as_str() {
            out[key] = json!(cut(words, most));
        }
    }
    if let Some(art) = book["art"].as_str() {
        out["art"] = json!(cover(art));
    }
    if let Some(source) = book["forked_from"]
        .as_str()
        .filter(|source| !source.is_empty())
    {
        out["forked_from"] = json!(cut(source, 80));
    }
    for key in ["starter_party", "characters"] {
        if let Some(list) = book[key].as_array() {
            let kept: Vec<&Value> = list.iter().filter(|row| row.is_object()).collect();
            out[key] = json!(kept);
        }
    }
    for key in ["character", "pinned_check"] {
        if book[key].is_object() {
            out[key] = book[key].clone();
        }
    }
    if let Some(credit) = book.get("credit") {
        out["credit"] = credited(credit);
    }
    lay(&mut out["labels"], &book["labels"], |name, words| {
        let name = cut(name.trim(), 32);
        (!name.is_empty()).then(|| (name, cut(&raw_text(words), 80)))
    });
    let waits = usual["wait"].clone();
    lay(&mut out["wait"], &book["wait"], |name, words| {
        let words = cut(&text(words), 160);
        (waits.get(name.trim()).is_some() && !words.is_empty()).then(|| (name.trim().into(), words))
    });
    if let Some(kit) = book.get("kit") {
        out["kit"] = shelves(kit, shelf);
        let engine: Vec<&Value> = rows(&shelf["kinds"])
            .iter()
            .filter(|row| row["id"] == "items" || row["id"] == "enemies")
            .collect();
        let has = |field: &str| {
            engine
                .iter()
                .any(|row| ids(&row["fields"]).contains(&field.into()))
        };
        if !engine.is_empty() && !has("ac") {
            // An engine with no armour has no light or bonus to hit either, whatever the
            // author's file lists.
            for kind in out["kit"]["kinds"].as_array_mut().into_iter().flatten() {
                if let Some(same) = engine.iter().find(|row| row["id"] == kind["id"]) {
                    kind["fields"] = same["fields"].clone();
                }
            }
        }
    }
    if let Some(world) = book.get("world") {
        let mut whole = usual["world"].clone();
        for (key, value) in fields(world) {
            if truthy(&value) {
                whole[&key] = value;
            }
        }
        out["world"] = whole;
    }

    let posted = &book["rules"];
    out["rules"] = numbers(&start["rules"], posted, &text(&out["sheet"]));
    if out["sheet"] == "pool" && !truthy(&out["rules"]["attributes"]) {
        let names = stats_in(&book["book"]);
        if !names.is_empty() {
            out["rules"]["attributes"] = json!(names);
        }
    }
    attributes(&mut out, book);
    if posted["labels"].is_object() {
        let own = fields(&out["rules"]["labels"]);
        object_at(&mut out, "labels");
        for (key, value) in own {
            out["labels"][key] = value;
        }
    }

    let written = &book["procedures"];
    if written.is_object() {
        out["procedures"] = written.clone();
        let revision = text(&written["revision"]);
        let from_book = revision.starts_with("book-plan");
        out["procedures_origin"] = json!(if from_book { "book" } else { "authored" });
        out["procedures_revision"] = json!(revision);
    } else {
        // What a family's rules read like as procedures is for its own numbers.
        // Only the names on the sheet are read at a table.
        let sheet = out["procedures"]["sheet"].take();
        out["procedures"] = json!({"sheet": sheet});
        let names: Vec<String> = fields(&out["procedures"]["sheet"])
            .keys()
            .cloned()
            .collect();
        for name in names {
            if let Some(list) = out["rules"].get(&name).cloned() {
                out["procedures"]["sheet"][&name] = list;
            }
        }
    }
    if debate {
        out["procedures_revision"] = json!(format!("{}-{id}", text(&out["family"])));
    }
    if book["procedures_history"].is_array() {
        out["procedures_history"] = book["procedures_history"].clone();
    }
    if rows(&book["ruling_sections"]).iter().any(|_| true) {
        out["ruling_sections"] = book["ruling_sections"].clone();
    }
    out["layout"] = layout(&out, &book["layout"]);
    rail(&mut out, &book["rail"]);
    if let Some(list) = book["journal"].as_array() {
        let mut kept: Vec<String> = Vec::new();
        for pane in list.iter().map(text) {
            if ids(&usual["journal"]).contains(&pane) && !kept.contains(&pane) {
                kept.push(pane);
            }
        }
        if kept.is_empty() {
            kept = vec!["scenario".into(), "help".into()];
        }
        out["journal"] = json!(kept);
    }
    out
}

/// The pinned programs of the game this started from, with the author's numbers.
fn runtime(
    id: &str,
    book: &Value,
    profile: &Value,
    base: &Value,
    shipped: bool,
) -> Result<Value, String> {
    let settings = &profile["rules"];
    let mut out = base.clone();
    let written = &book["pinned_check"];
    if written.is_object() && !shipped {
        if written["version"] != 1 {
            return Err("Its check must be a version 1 program.".into());
        }
        out["spec"] = json!({"family": profile["family"], "program": written,
            "receipt": "outcome", "rules": settings});
    }
    let spec = &mut out["spec"];
    spec["ruleset"] = json!(id);
    tune(&mut spec["rules"], settings);
    for action in spec["actions"].as_object_mut().into_iter().flatten() {
        tune(&mut action.1["rules"], settings);
    }
    out["digest"] = json!(digest(&out["spec"]));
    if profile["runtime_status"] == "declarative" {
        // A protocol of the book's own is pinned whole, with its checks inside.
        let mut pin = json!({"kind": "declarative", "spec": profile["kernels"],
            "revision": digest(book), "check": out});
        pin["digest"] = json!(digest(&pin));
        return Ok(pin);
    }
    if base[pool::PIN]["document"].is_object() {
        let document = own_pool::document(&base[pool::PIN]["document"], profile);
        out[pool::PIN]["digest"] = json!(digest(&document));
        out[pool::PIN]["document"] = document;
        match own_pool::bargain(settings) {
            Some(bargain) => out[pool::PIN]["bargain"] = bargain,
            None => drop_key(&mut out[pool::PIN], "bargain"),
        }
    }
    if profile["procedures_origin"] == "authored" && out["procedures"].is_null() {
        let document = &profile["procedures"];
        if !rows(&document["procedures"]).is_empty() {
            return Err("It adds procedures to a shipped family.".into());
        }
    }
    Ok(out)
}

fn digest(value: &Value) -> String {
    format!("{:x}", Sha256::digest(store::canonical_json(value)))
}

fn tune(held: &mut Value, settings: &Value) {
    for (key, value) in held.as_object_mut().into_iter().flatten() {
        if let Some(own) = settings.get(key) {
            *value = own.clone();
        }
    }
}

fn cut(words: &str, most: usize) -> String {
    words.chars().take(most).collect()
}

fn cover(art: &str) -> String {
    let art = art.trim();
    let parts: Vec<&str> = art.split('|').map(str::trim).collect();
    match parts[..] {
        [owner, name]
            if !owner.is_empty()
                && !name.is_empty()
                && !name.contains(['/', '\\'])
                && art.chars().count() <= 240 =>
        {
            format!("{owner}|{name}")
        }
        _ => String::new(),
    }
}

fn credited(credit: &Value) -> Value {
    let part = |words: &str| json!(cut(words.trim(), 80));
    let (designer, publisher) = match credit {
        Value::Object(_) => (text(&credit["designer"]), text(&credit["publisher"])),
        words => {
            let words = text(words);
            match words.split_once(" · ") {
                Some((one, two)) => (one.to_string(), two.to_string()),
                None => (words, String::new()),
            }
        }
    };
    let developer = either(text(&credit["developer"]), "Enedi");
    json!({"designer": part(&designer), "author": part(&text(&credit["author"])),
        "publisher": part(&publisher), "developer": part(&developer)})
}

/// Add an author's words to a map of words.
fn lay(held: &mut Value, posted: &Value, keep: impl Fn(&str, &Value) -> Option<(String, String)>) {
    if !held.is_object() {
        *held = json!({});
    }
    for (name, words) in posted.as_object().into_iter().flatten() {
        if let Some((name, words)) = keep(name, words) {
            held[name] = json!(words);
        }
    }
}

/// The shipped templates, with the author's own over any that have their id.
fn shelves(kit: &Value, shipped: &Value) -> Value {
    let mut out = shipped.clone();
    for (kind, own) in fields(kit).into_iter().filter(|(_, own)| truthy(own)) {
        if kind == "kinds" || !own.is_object() || !out[kind.as_str()].is_object() {
            out[kind] = own;
            continue;
        }
        // The author's own come first.
        let mut shelf = own;
        for (id, row) in fields(&out[kind.as_str()]) {
            if shelf.get(&id).is_none() {
                shelf[id] = row;
            }
        }
        out[kind] = shelf;
    }
    // A check that an ability asks for has a number to beat, also where its author gave none.
    for item in out["items"].as_object_mut().into_iter().flatten() {
        let abilities = item.1.get_mut("abilities").and_then(Value::as_array_mut);
        let checks = abilities.into_iter().flatten();
        for check in checks.filter_map(|row| row.get_mut("check")?.as_object_mut()) {
            for (key, usual) in [
                ("ability", json!("")),
                ("dc", json!(10)),
                ("partial", json!(0)),
                ("tag", json!("")),
            ] {
                if check.get(key).is_none_or(Value::is_null) {
                    check.insert(key.into(), usual);
                }
            }
        }
    }
    out
}

fn numbers(usual: &Value, posted: &Value, sheet: &str) -> Value {
    let mut out = usual.clone();
    if !posted.is_object() {
        return out;
    }
    for (key, value) in out.as_object_mut().into_iter().flatten() {
        if let Some(own) = posted.get(key) {
            *value = like(value, own);
        }
    }
    if out["verb_phase"].is_object() {
        let mut phases = usual["verb_phase"].clone();
        for (verb, phase) in fields(&posted["verb_phase"]) {
            let verb = match verb.trim() {
                "study" => "study_mark",
                "recall" => "recall_mark",
                "resolve" => "resolve_pending",
                verb => verb,
            };
            let phase = text(&phase).to_lowercase();
            if !verb.is_empty() && ["combat", "noncombat", "either"].contains(&phase.as_str()) {
                phases[verb] = json!(phase);
            }
        }
        out["verb_phase"] = phases;
    }
    if let Some(most) = out.get("reactions_per_round").map(whole) {
        out["reactions_per_round"] = json!(most.clamp(1, MOST_REACTIONS));
    }
    if sheet == "written" {
        for (key, value) in fields(posted) {
            if out.get(&key).is_none() {
                out[key] = value;
            }
        }
    }
    out
}

/// `value`, kept to the kind of thing `sample` is.
fn like(sample: &Value, value: &Value) -> Value {
    match sample {
        Value::Bool(_) => json!(truthy(value)),
        Value::Number(n) if n.is_f64() => {
            let read = value
                .as_f64()
                .or_else(|| value.as_str().and_then(|words| words.trim().parse().ok()));
            read.map_or(sample.clone(), |read| json!(read))
        }
        Value::Number(_) => integer(value).map_or(sample.clone(), |read| json!(read)),
        Value::String(_) => json!(cut(
            &if value.is_null() {
                String::new()
            } else {
                raw_text(value)
            },
            500
        )),
        Value::Array(list) if list.first().is_some_and(Value::is_array) => {
            let band = |row: &Value| {
                Some(json!([
                    integer(row.get(0)?)?,
                    integer(row.get(1)?)?,
                    cut(&raw_text(row.get(2)?), 24),
                    integer(row.get(3)?)?
                ]))
            };
            let bands: Vec<Value> = rows(value).iter().filter_map(band).collect();
            if bands.is_empty() {
                sample.clone()
            } else {
                json!(bands)
            }
        }
        Value::Array(_) => {
            let lines: Vec<String> = rows(value)
                .iter()
                .map(text)
                .filter(|line| !line.is_empty())
                .map(|line| cut(&line, 40))
                .take(64)
                .collect();
            if lines.is_empty() {
                sample.clone()
            } else {
                json!(lines)
            }
        }
        Value::Object(held) => match value.as_object() {
            Some(posted) => like_map(held, posted),
            None => sample.clone(),
        },
        Value::Null => Value::Null,
    }
}

fn like_map(held: &Map<String, Value>, posted: &Map<String, Value>) -> Value {
    let first = held.values().next().cloned().unwrap_or(json!(0));
    let name = |key: &str| Some(cut(key.trim(), 32)).filter(|key| !key.is_empty());
    if first.is_object() {
        let mut out = held.clone();
        for (key, row) in posted {
            let (Some(key), Some(row)) = (name(key), row.as_object()) else {
                continue;
            };
            let mut entry = out.get(&key).cloned().unwrap_or(first.clone());
            for (field, value) in row {
                let Some(field) = name(field) else { continue };
                match (entry.get(&field), value) {
                    (Some(sample), value) => entry[&field] = like(sample, value),
                    (None, Value::String(words)) => entry[&field] = json!(cut(words, 80)),
                    (None, Value::Number(_) | Value::Bool(_)) => entry[&field] = value.clone(),
                    _ => {}
                }
            }
            out.insert(key, entry);
        }
        return json!(out);
    }
    let mut out = Map::new();
    for (key, value) in posted {
        let Some(key) = name(key) else { continue };
        let sample = held.get(&key).unwrap_or(&first);
        if sample.is_i64() || sample.is_boolean() {
            if let Some(read) = integer(value) {
                out.insert(key, json!(read));
            }
        } else {
            out.insert(key, json!(cut(&raw_text(value), 80)));
        }
    }
    if out.is_empty() {
        json!(held)
    } else {
        json!(out)
    }
}

fn integer(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|n| n as i64)),
        Value::Bool(yes) => Some(i64::from(*yes)),
        Value::String(words) => words.trim().parse().ok(),
        _ => None,
    }
}

/// The names of the first list of stats in a written book.
fn stats_in(book: &Value) -> Vec<String> {
    const CHAPTERS: [&str; 10] = [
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
    CHAPTERS
        .iter()
        .flat_map(|chapter| rows(&book[chapter]))
        .filter(|entry| entry["kind"] == "stats")
        .map(|entry| {
            let names = rows(&entry["names"]).iter().map(text);
            let names = names.filter(|name| !name.is_empty());
            names
                .map(|name| cut(&name, 24))
                .take(12)
                .collect::<Vec<_>>()
        })
        .find(|names| !names.is_empty())
        .unwrap_or_default()
}

fn attributes(out: &mut Value, book: &Value) {
    let from = |key: &str, rules: &Value| Some(rules[key].clone()).filter(truthy);
    let (rules, posted) = (&out["rules"], &book["rules"]);
    let tuned = from("attributes", rules).or_else(|| from("abilities", rules));
    let own = book["attributes"].is_array().then(|| {
        let names = rows(&book["attributes"]).iter().map(text);
        let names = names.filter(|name| !name.is_empty());
        json!(names
            .map(|name| cut(&name, 24))
            .take(12)
            .collect::<Vec<_>>())
    });
    let changed = ["attributes", "abilities"]
        .iter()
        .find(|key| truthy(&posted[**key]))
        .map(|key| rules[*key].clone());
    if let Some(names) = changed.or(own).or(tuned) {
        out["attributes"] = names;
    }
}

fn rail(out: &mut Value, posted: &Value) {
    object_at(out, "rail");
    for (key, words) in fields(posted) {
        out["rail"][key] = if words.is_null() {
            Value::Null
        } else {
            json!(raw_text(&words))
        };
    }
    if !truthy(&out["hands"]) {
        out["rail"]["hands"] = Value::Null;
    } else if !truthy(&out["rail"]["hands"]) {
        out["rail"]["hands"] = json!(either(raw_text(&out["labels"]["hands"]), "Hands"));
    }
}

/// Keep a saved arrangement, drop what these rules no longer have, and put
/// anything new where it usually sits.
fn layout(profile: &Value, posted: &Value) -> Value {
    let offered = |needs: &str| match needs {
        "" => true,
        "authored" => {
            let kind = &profile["runtime_status"];
            (kind == "declarative" || kind == "procedures") && !truthy(&profile["quorum"])
        }
        "own dice" => profile["id"] == pool::PIN && truthy(&profile["pool"]),
        flag => truthy(&profile[flag]),
    };
    let mut out = json!({});
    for (face, zones) in [("player", &PLAYER_ZONES[..]), ("gm", &GM_ZONES[..])] {
        let player = face == "player";
        let home = |block: &(&'static str, &'static str, &'static str, &'static str)| {
            if player {
                block.1
            } else {
                block.2
            }
        };
        let allowed: Vec<_> = BLOCKS
            .iter()
            .filter(|block| !home(block).is_empty() && offered(block.3))
            .collect();
        let mut placed: Vec<(&str, Vec<String>)> =
            zones.iter().map(|zone| (*zone, Vec::new())).collect();
        let mut seen: Vec<String> = Vec::new();
        for zone in zones {
            for block in rows(&posted[face][*zone]).iter().map(raw_text) {
                if seen.contains(&block) || !allowed.iter().any(|row| row.0 == block) {
                    continue;
                }
                let own_tab = ["hands", "journal"].contains(&block.as_str());
                let zone = if player && *zone == "play" && own_tab {
                    block.as_str()
                } else {
                    zone
                };
                if player && zone == "hands" && !truthy(&profile["hands"]) {
                    continue;
                }
                if let Some(at) = placed.iter_mut().find(|row| row.0 == zone) {
                    at.1.push(block.clone());
                    seen.push(block);
                }
            }
        }
        for block in allowed {
            if seen.iter().any(|id| id == block.0) {
                continue;
            }
            let beside = placed
                .iter_mut()
                .find(|row| player && block.3 == "authored" && has(&row.1, "actions"));
            if let Some((_, list)) = beside {
                let after = if block.0 == "authored_actions" && has(list, "authored_resources") {
                    "authored_resources"
                } else {
                    "actions"
                };
                let at = list.iter().position(|id| id == after).unwrap_or(0);
                list.insert(at + 1, block.0.into());
            } else if let Some(at) = placed.iter_mut().find(|row| row.0 == home(block)) {
                at.1.push(block.0.into());
            }
        }
        out[face] = json!(placed
            .into_iter()
            .map(|(zone, list)| (zone.to_string(), json!(list)))
            .collect::<Map<_, _>>());
    }
    out
}
