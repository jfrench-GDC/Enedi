//! What a built-in game asks of a scenario before a table starts with it.
//! [`crate::scenario_check`] holds the checks that any game needs. An issue that
//! starts with `warning:` is advice.

use serde_json::Value;

use super::start::{PHASES, VERBS};
use super::value::*;

const CLIMATES: &[&str] = &["pitch", "darkness", "fog", "dim", "lit"];
const BEATS: &[&str] = &[
    "break_item",
    "cast_off",
    "climate",
    "close_in",
    "draw",
    "effect",
    "emit_event",
    "note",
    "status",
    "unlock_ability",
    "wake",
];
const TIMED_VERBS: &[&str] = &[
    "equip",
    "examine",
    "glance",
    "improvise",
    "look",
    "react",
    "read",
    "recall_mark",
    "resolve_pending",
    "roll_round",
    "strike",
    "study_mark",
    "take",
    "talk",
    "unequip",
    "use_ability",
];
const DICE: &[i64] = &[4, 6, 8, 10, 12, 20, 100];

pub(crate) fn issues(document: &Value, profile: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for meeting in rows(&document["encounters"]) {
        for foe in rows(&meeting["enemies"]) {
            enemy(foe, &named(meeting), profile, &mut out);
        }
    }
    for place in rows(&document["locations"]) {
        let climate = text(&place["environment"]).to_lowercase();
        if !climate.is_empty() && !CLIMATES.contains(&climate.as_str()) {
            out.push(format!(
                "location {} has environment {}, which is not a known status (darkness / fog / \
                 dim / lit) — it will behave as 'dim'",
                named(place),
                quoted(&climate)
            ));
        }
    }
    for place in rows(&document["locations"]) {
        clock(place, document, profile, &mut out);
    }
    reactions(document, &mut out);
    phases(&document["verb_phase"], &mut out);
    for person in rows(&document["npcs"]) {
        blade(person, &mut out);
    }
    out
}

fn named(row: &Value) -> String {
    quoted(&either(raw_text(&row["name"]), raw_text(&row["id"])))
}

fn enemy(foe: &Value, meeting: &str, profile: &Value, out: &mut Vec<String>) {
    let book = &profile["procedures"]["journeys"]["fight"]["foes"];
    let template = [&foe["template_id"], &foe["template"]];
    let template = template.into_iter().find(|id| truthy(id));
    let in_book = template.is_some_and(|id| rows(book).iter().any(|row| row["id"] == *id));
    if foe.get("ac").is_none() && in_book {
        // The book's own fight rules give this foe its health and moves.
        if foe.get("name").is_none() {
            out.push(format!("enemy in {meeting} missing 'name'"));
        }
        return;
    }
    let name = foe.get("name").map_or("?".to_string(), raw_text);
    let pools = profile["family"] == "storyteller";
    let needs: &[&str] = if pools {
        &["name", "hp"]
    } else {
        &["name", "hp", "ac"]
    };
    for need in needs.iter().filter(|need| foe.get(**need).is_none()) {
        out.push(format!(
            "enemy in {meeting} ({name}) missing {}",
            quoted(need)
        ));
    }
    if truthy(&foe["attacks"]) || truthy(&foe["attack_choice"]) {
        let mut wrong = Vec::new();
        attacks(foe, &mut wrong);
        out.extend(
            wrong
                .into_iter()
                .map(|why| format!("enemy {name} in {meeting}: {why}")),
        );
    } else if pools {
        let blank = |key: &str| foe[key].is_null() || foe[key] == "";
        if blank("pool") && blank("damage") {
            out.push(format!("enemy {name} in {meeting} has no dice pool"));
        }
    } else if foe.get("damage").is_none() {
        out.push(format!("enemy {name} in {meeting} has no damage formula"));
    }
}

/// A foe with several attacks needs a die that says which one it uses.
fn attacks(foe: &Value, out: &mut Vec<String>) {
    let (listed, choice) = (&foe["attacks"], &foe["attack_choice"]);
    let mut ids: Vec<String> = Vec::new();
    if !truthy(listed) {
        out.push("attack_choice needs attacks to choose from".into());
    } else if !listed.is_array() {
        out.push("attacks must be a list".into());
    }
    for (row, number) in rows(listed).iter().zip(1..) {
        if !row.is_object() {
            out.push(format!("attack {number} must be a mapping"));
            continue;
        }
        let id = text(&row["id"]);
        if id.is_empty() {
            out.push(format!("attack {number} has no id"));
        } else if !slug(&id) {
            out.push(format!(
                "attack id {} must be lowercase letters, digits and dashes",
                quoted(&id)
            ));
        } else if has(&ids, &id) {
            out.push(format!("attack id {} is defined twice", quoted(&id)));
        } else {
            ids.push(id.clone());
        }
        let label = quoted(&either(id, format!("#{number}")));
        let damage = text(&row["damage"]);
        if damage.is_empty() {
            out.push(format!("attack {label} has no damage formula"));
        } else if let Err(why) = super::dice::reads(&damage) {
            out.push(format!("attack {label} damage: {why}"));
        }
        if !row["sanity"].is_null() && !row["sanity"].is_i64() {
            out.push(format!("attack {label} sanity must be a whole number"));
        }
    }
    if !truthy(choice) {
        if rows(listed).len() > 1 {
            out.push("several attacks need an attack_choice to say which one is used".into());
        }
        return;
    }
    if truthy(&foe["attack_table"]) {
        out.push("attack_choice and attack_table are two selection rules; keep one".into());
    }
    if !choice.is_object() {
        out.push("attack_choice must be a mapping with a die and a table".into());
        return;
    }
    let sides = die(&choice["die"]);
    if sides.is_none() {
        let known: Vec<String> = DICE.iter().map(|sides| format!("d{sides}")).collect();
        out.push(format!(
            "attack_choice die {} is not supported (use one of {})",
            shown(&choice["die"]),
            known.join(", ")
        ));
    }
    if rows(&choice["table"]).is_empty() {
        out.push("attack_choice table needs at least one row".into());
        return;
    }
    faces(rows(&choice["table"]), sides, &ids, out);
}

/// Every face of the die has to name one attack.
fn faces(table: &[Value], sides: Option<i64>, ids: &[String], out: &mut Vec<String>) {
    let mut seen: std::collections::BTreeMap<i64, i64> = Default::default();
    for (row, number) in table.iter().zip(1..) {
        if !row.is_object() {
            out.push(format!("attack_choice row {number} must be a mapping"));
            continue;
        }
        let attack = text(&row["attack"]);
        if attack.is_empty() {
            out.push(format!("attack_choice row {number} names no attack"));
        } else if !has(ids, &attack) {
            out.push(format!(
                "attack_choice row {number} names unknown attack {}",
                quoted(&attack)
            ));
        }
        let Some((low, high)) = span(&row["range"]) else {
            out.push(format!(
                "attack_choice row {number} range {} must be [from, to] whole numbers",
                shown(&row["range"])
            ));
            continue;
        };
        if low > high {
            out.push(format!(
                "attack_choice row {number} range {low}-{high} runs backwards"
            ));
            continue;
        }
        let most = sides.unwrap_or(100);
        if sides.is_some() && (low < 1 || high > most) {
            out.push(format!(
                "attack_choice row {number} range {low}-{high} falls outside 1-{most}"
            ));
        }
        for face in low.max(1)..=high.min(most) {
            if let Some(other) = seen.get(&face) {
                out.push(format!(
                    "attack_choice face {face} is covered by rows {other} and {number}"
                ));
            } else {
                seen.insert(face, number);
            }
        }
    }
    let Some(sides) = sides else { return };
    let bare: Vec<i64> = (1..=sides)
        .filter(|face| !seen.contains_key(face))
        .collect();
    if !bare.is_empty() {
        let word = if bare.len() == 1 { "face" } else { "faces" };
        out.push(format!(
            "attack_choice leaves {word} {} uncovered on the d{sides}",
            runs(&bare)
        ));
    }
}

fn runs(faces: &[i64]) -> String {
    let mut out: Vec<(i64, i64)> = Vec::new();
    for face in faces {
        match out.last_mut() {
            Some((_, last)) if *last + 1 == *face => *last = *face,
            _ => out.push((*face, *face)),
        }
    }
    let shown = out.iter().map(|(first, last)| {
        if first == last {
            first.to_string()
        } else {
            format!("{first}-{last}")
        }
    });
    shown.collect::<Vec<_>>().join(", ")
}

fn slug(id: &str) -> bool {
    id.len() <= 40
        && !id.starts_with('-')
        && id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

fn die(value: &Value) -> Option<i64> {
    let sides = match value {
        Value::String(text) => {
            let text = text.trim().to_ascii_lowercase();
            let text = text.strip_prefix('1').unwrap_or(&text);
            text.strip_prefix('d')?.parse().ok()?
        }
        value => value.as_i64()?,
    };
    DICE.contains(&sides).then_some(sides)
}

/// `[1, 5]`, `[6]`, `6` or `"1-5"`.
fn span(value: &Value) -> Option<(i64, i64)> {
    match value {
        Value::Array(ends) if (1..=2).contains(&ends.len()) => {
            Some((ends[0].as_i64()?, ends[ends.len() - 1].as_i64()?))
        }
        Value::String(text) => {
            let mut ends = text.splitn(2, ['-', '–']).map(|end| end.trim().parse());
            let low = ends.next()?.ok()?;
            Some((low, ends.next().unwrap_or(Ok(low)).ok()?))
        }
        value => value.as_i64().map(|face| (face, face)),
    }
}

fn shown(value: &Value) -> String {
    match value {
        Value::String(text) => quoted(text),
        Value::Null => "None".into(),
        value => value.to_string(),
    }
}

fn clock(place: &Value, document: &Value, profile: &Value, out: &mut Vec<String>) {
    let name = named(place);
    let known = |id: &str| {
        rows(&document["encounters"])
            .iter()
            .any(|meeting| either(raw_text(&meeting["id"]), raw_text(&meeting["name"])) == id)
    };
    let draws = raw_text(&place["draws"]);
    for beat in rows(&place["clock"]) {
        if !beat.is_object() {
            out.push(format!(
                "location {name} has a clock beat that is not a mapping"
            ));
            continue;
        }
        let verb = text(&beat["do"]);
        if verb.is_empty() {
            out.push(format!("location {name} has a clock beat with no do"));
            continue;
        }
        let mut verbs: Vec<String> = BEATS.iter().map(ToString::to_string).collect();
        verbs.extend(
            fields(&profile["world"]["clock_ops"])
                .into_iter()
                .map(|row| row.0),
        );
        verbs.sort();
        verbs.dedup();
        if !has(&verbs, &verb) {
            out.push(format!(
                "location {name} clock do {} is not supported (known: {})",
                quoted(&verb),
                verbs.join(", ")
            ));
        }
        if verb == "climate" && text(&beat["climate"]).is_empty() {
            out.push(format!("location {name} clock climate needs a climate id"));
        }
        let after = &beat["after_round"];
        let readable = match after {
            Value::String(text) => text.is_empty() || text.trim().parse::<i64>().is_ok(),
            Value::Array(_) | Value::Object(_) => !truthy(after),
            _ => true,
        };
        if !readable {
            out.push(format!(
                "location {name} clock after_round {} is not an int",
                shown(after)
            ));
        } else if whole(after) <= 0 {
            out.push(format!(
                "location {name} clock after_round must be a positive int"
            ));
        }
        if verb == "note" && text(&beat["text"]).is_empty() {
            out.push(format!("location {name} clock note needs a text line"));
        }
        if verb == "draw" {
            let meeting = either(raw_text(&beat["encounter"]), draws.clone());
            let meeting = meeting.trim();
            if meeting.is_empty() {
                out.push(format!(
                    "location {name} clock draw needs draws: or encounter:"
                ));
            } else if !known(meeting) {
                out.push(format!(
                    "location {name} clock draw references unknown encounter {}",
                    quoted(meeting)
                ));
            }
        }
        if verb == "cast_off" && place["id"] != "the-dock" {
            out.push(format!(
                "location {name} must not use cast_off (that verb belongs on the dock)"
            ));
        }
    }
    if !draws.is_empty() && !known(&draws) {
        out.push(format!(
            "location {name} draws unknown encounter {}",
            quoted(&draws)
        ));
    }
}

fn reactions(document: &Value, out: &mut Vec<String>) {
    let mut seen = Vec::new();
    for row in rows(&document["reactions"]) {
        if !row.is_object() {
            out.push("reaction entry is not a mapping".into());
            continue;
        }
        let id = raw_text(&row["id"]);
        if id.is_empty() {
            out.push("reaction missing an id".into());
            continue;
        }
        let name = quoted(&id);
        if has(&seen, &id) {
            out.push(format!("duplicate reaction id {name}"));
        }
        seen.push(id);
        if !truthy(&row["cost"]) {
            out.push(format!("reaction {name} has no dice cost"));
        }
        if whole(&row["defence"]) <= 0 {
            out.push(format!("reaction {name} has no defence value"));
        }
    }
}

fn phases(table: &Value, out: &mut Vec<String>) {
    if !truthy(table) {
        return;
    }
    if !table.is_object() {
        out.push("verb_phase must map verb names to combat, noncombat, or either".into());
    }
    for (verb, phase) in fields(table) {
        let own = VERBS.iter().find(|(other, _)| *other == verb);
        let own = own.map_or(verb.as_str(), |(_, own)| own);
        if !TIMED_VERBS.contains(&own) {
            out.push(format!("verb_phase names unknown verb {}", quoted(&verb)));
        }
        if !PHASES.contains(&text(&phase).to_lowercase().as_str()) {
            out.push(format!(
                "verb_phase {} must be one of {}",
                quoted(&verb),
                PHASES.join(", ")
            ));
        }
    }
}

/// Someone whose knife can be asked for has to bring it up first.
fn blade(person: &Value, out: &mut Vec<String>) {
    let routes = &person["knife"];
    if !routes.is_object() || !truthy(routes) {
        return;
    }
    let who = named(person);
    let topic = text(&routes["revealed_by"]).to_lowercase();
    let line = text(&person["lines"][topic.as_str()]);
    let about = quoted(&topic);
    let why = if topic.is_empty() {
        format!(
            "{who} has knife routes but no mention (knife.revealed_by); the knife can be asked \
             for from the start"
        )
    } else if topic != "ask" {
        format!(
            "{who} knife.revealed_by {about} is not a question topic; only 'ask' reveals the knife"
        )
    } else if line.is_empty() {
        format!("{who} knife.revealed_by {about} has no authored line")
    } else if !["knife", "blade"]
        .iter()
        .any(|word| names_word(&line.to_lowercase(), word))
    {
        format!("{who} line {about} never mentions the knife")
    } else {
        return;
    };
    out.push(format!("warning: {why}"));
}

/// How a look will find the things of a scene. None of it stops a save.
pub(crate) fn advice(document: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut open: Vec<(String, Vec<String>)> = Vec::new();
    let places = rows(&document["locations"]);
    let place = |id: &str| places.iter().find(|row| row["id"] == id);
    for item in rows(&document["items"]) {
        let at = raw_text(&item["at"]);
        let Some(here) = place(&at) else { continue };
        let name = either(
            either(raw_text(&item["name"]), raw_text(&item["id"])),
            "an item",
        );
        let on = truthy(&item["feature"]);
        if truthy(&item["tucked"]) && !on {
            out.push(format!(
                "warning: {name} is tucked away but not at a place, so a closer look cannot find it"
            ));
        }
        if !on && truthy(&here["features"]) {
            let here = either(raw_text(&here["name"]), &at);
            out.push(format!(
                "warning: {name} is at {here} but not at a place, so a look cannot reveal it"
            ));
        }
        if !truthy(&item["tucked"]) {
            match open.iter_mut().find(|(id, _)| *id == at) {
                Some((_, names)) => names.push(name),
                None => open.push((at, vec![name])),
            }
        }
    }
    for (at, names) in open.into_iter().filter(|(_, names)| names.len() > 1) {
        let here = place(&at).map_or(String::new(), |row| raw_text(&row["name"]));
        out.push(format!(
            "warning: {} has {} things in the open ({}). A successful look would put all of them within reach.",
            either(here, at),
            names.len(),
            names.join(", ")
        ));
    }
    out
}
