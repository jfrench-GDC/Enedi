//! The GM's desk: notes, calendar, weather, roll tables, initiative, battle
//! map, player screen and sound. None of it is game state, so the same desk
//! serves a table whose rules run here and one whose builtins run in Python.
//!
//! The host supplies the scene (who and what is where) and the dice. A power
//! that needs a die says which one, and the host asks again with the draw.
//! Players see only [`shown`].

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use serde_json::{json, Map, Value};

use crate::gm_words::{
    Words, CIVIL_MONTHS, GENRES, INVENTED_MONTHS, LOOKS, MOTIVATIONS, TRAITS, VOICES,
};

const DAY_MINUTES: i64 = 24 * 60;
const DAYS_PER_MONTH: i64 = 30;
const SHOW_KINDS: &[&str] = &["card", "handout", "map", "battle", "title", "image"];
pub const ENVIRONMENTS: &[&str] = &["", "lit", "dim", "fog", "darkness"];

/// Why a power did not finish.
#[derive(Debug)]
pub enum Stop {
    Refused(String),
    /// A die the host must roll, as `{sides}` or `{formula}`, with its purpose.
    Draw(Value),
}

impl From<String> for Stop {
    fn from(message: String) -> Self {
        Self::Refused(message)
    }
}

impl From<&str> for Stop {
    fn from(message: &str) -> Self {
        Self::Refused(message.into())
    }
}

/// Whether the desk itself answers this power.
pub fn is_desk_op(op: &str) -> bool {
    matches!(
        op,
        "map_pos"
            | "time"
            | "calendar"
            | "weather_roll"
            | "weather_set"
            | "roll"
            | "table_roll"
            | "table_save"
            | "table_delete"
            | "generate_npc"
            | "generate_shop"
            | "init_roll"
            | "init_set"
            | "init_drop"
            | "init_next"
            | "init_prev"
            | "init_clear"
            | "note_save"
            | "note_delete"
            | "sticky_save"
            | "sticky_delete"
            | "narrate"
            | "show"
            | "show_clear"
            | "curtain"
            | "set_save"
            | "set_apply"
            | "set_delete"
            | "sound"
            | "sound_clear"
    ) || op.starts_with("battle_")
}

/// The scene's genre, or fantasy where it names none this desk knows.
fn genre_of(scene: &Value) -> &'static str {
    words(scene["genre"].as_str().unwrap_or("")).genre
}

fn words(genre: &str) -> &'static Words {
    GENRES
        .iter()
        .find(|words| words.genre == genre)
        .unwrap_or(&GENRES[0])
}

/// Invented months only for fantasy. Period and modern play use civil months.
fn months_for(genre: &str) -> &'static [&'static str] {
    if genre == "fantasy" {
        INVENTED_MONTHS
    } else {
        CIVIL_MONTHS
    }
}

fn blank(genre: &str) -> Value {
    json!({
        "notes": [],
        "stickies": [],
        "tables": [],
        // The players see the date only once the GM shares it. An untouched
        // default calendar is not the scenario's date.
        "calendar": {
            "day": 1, "minute": 8 * 60, "months": months_for(genre),
            "travel_minutes": 30, "share": false, "share_set": false,
        },
        "weather": {"label": "", "climate": ""},
        "map": {"pos": {}},
        "battle": {},
        "initiative": no_initiative(),
        "show": no_show(),
        "curtain": false,
        "sets": [],
        "sound": {"ambience": "", "music": ""},
        "rolls": [],
        "generated": {"npc": null, "shop": null},
    })
}

fn no_show() -> Value {
    json!({"kind": "", "ref": "", "title": "", "text": "", "art": ""})
}

fn no_initiative() -> Value {
    json!({"order": [], "turn": 0, "round": 0})
}

/// A desk as saved, with anything missing or misshapen put back.
pub fn open(saved: &Value, genre: &str) -> Value {
    let mut desk = blank(genre);
    let fresh = desk["calendar"].clone();
    for (key, value) in desk.as_object_mut().into_iter().flatten() {
        let found = &saved[key.as_str()];
        if std::mem::discriminant(found) == std::mem::discriminant(value) {
            *value = found.clone();
        }
    }
    let calendar = &mut desk["calendar"];
    if calendar.get("share_set").is_none() {
        // Saved before sharing was a GM choice: it was on by default.
        calendar["share"] = json!(false);
    }
    if genre != "fantasy" && calendar["months"] == json!(INVENTED_MONTHS) {
        calendar["months"] = json!(months_for(genre));
    }
    for (key, value) in fresh.as_object().into_iter().flatten() {
        if calendar.get(key).is_none() {
            calendar[key.as_str()] = value.clone();
        }
    }
    desk
}

fn text(row: &Value, key: &str) -> String {
    match &row[key] {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

fn flag(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(rows) => !rows.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

fn number(value: &Value) -> Result<i64, Stop> {
    match value {
        Value::Null => Ok(0),
        Value::Bool(flag) => Ok(i64::from(*flag)),
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|number| number as i64))
            .ok_or_else(|| "that number is too large".into()),
        Value::String(text) if text.trim().is_empty() => Ok(0),
        Value::String(text) => text
            .trim()
            .parse()
            .map_err(|_| Stop::Refused(format!("{} is not a whole number", quoted(text)))),
        _ => Err("a whole number is required".into()),
    }
}

/// A saved number, or `other` where nothing usable was saved.
fn saved(value: &Value, other: i64) -> i64 {
    number(value)
        .ok()
        .filter(|found| *found != 0)
        .unwrap_or(other)
}

fn need(body: &Value, key: &str) -> Result<String, Stop> {
    let value = text(body, key).trim().to_string();
    if value.is_empty() {
        return Err(Stop::Refused(format!("{key} is required")));
    }
    Ok(value)
}

fn quoted(text: &str) -> String {
    format!("'{text}'")
}

fn rows<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}

fn rows_mut<'a>(value: &'a mut Value, key: &str) -> &'a mut Vec<Value> {
    if !value[key].is_array() {
        value[key] = json!([]);
    }
    value[key].as_array_mut().expect("a list was just put here")
}

fn has_id(row: &Value, id: &str) -> bool {
    row["id"].as_str() == Some(id)
}

fn drop_id(desk: &mut Value, list: &str, id: &str) {
    rows_mut(desk, list).retain(|row| !has_id(row, id));
}

/// The row's own id, or a new one.
fn own_id(body: &Value, prefix: &str) -> String {
    let id = text(body, "id");
    if id.is_empty() {
        new_id(prefix)
    } else {
        id
    }
}

fn new_id(prefix: &str) -> String {
    let mut bytes = [0u8; 6];
    let _ = getrandom::getrandom(&mut bytes);
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{prefix}_{hex}")
}

/// Anything in play by id, or by its name in any case.
fn find<'a>(scene: &'a Value, wanted: &str) -> Result<&'a Value, Stop> {
    let all = rows(scene, "entities");
    all.iter()
        .find(|row| has_id(row, wanted))
        .or_else(|| {
            let name = wanted.to_lowercase();
            all.iter().find(|row| {
                text(row, "kind") != "feature" && text(row, "name").to_lowercase() == name
            })
        })
        .ok_or_else(|| Stop::Refused(format!("there is nothing called {}", quoted(wanted))))
}

fn place(scene: &Value, wanted: &str) -> Result<Value, Stop> {
    let found = find(scene, wanted)?;
    if text(found, "kind") != "location" {
        return Err(Stop::Refused(format!(
            "there is nothing called {}",
            quoted(wanted)
        )));
    }
    Ok(found.clone())
}

/// The dice the host has rolled so far, taken in order.
struct Draws<'a>(std::slice::Iter<'a, Value>);

impl<'a> Draws<'a> {
    fn next(&mut self, wanted: impl FnOnce() -> Value) -> Result<&'a Value, Stop> {
        self.0.next().ok_or_else(|| Stop::Draw(wanted()))
    }

    fn die(&mut self, sides: usize, purpose: &str) -> Result<i64, Stop> {
        let draw = self.next(|| json!({"sides": sides, "purpose": purpose}))?;
        number(&draw["total"])
    }

    /// A place in a list. One row needs no die.
    fn index(&mut self, count: usize, purpose: &str) -> Result<usize, Stop> {
        if count <= 1 {
            return Ok(0);
        }
        let total = self.die(count, purpose)?;
        Ok((total - 1).clamp(0, count as i64 - 1) as usize)
    }

    fn pick(&mut self, list: &[&'static str], purpose: &str) -> Result<&'static str, Stop> {
        Ok(list[self.index(list.len(), purpose)?])
    }
}

/// Run one GM power on a copy of the desk. The answer has the new `desk`, the
/// `out` the GM reads, and the lines to `say` at the table.
pub fn act(desk: &Value, body: &Value, scene: &Value, draws: &[Value]) -> Result<Value, Stop> {
    let op = text(body, "op").trim().to_string();
    let genre = genre_of(scene);
    let mut desk = open(desk, genre);
    let d = &mut desk;
    let mut dice = Draws(draws.iter());
    let mut out = json!({"op": op});
    let mut say = Vec::new();
    let mut climate = Value::Null;
    let message = match op.as_str() {
        "map_pos" => {
            let at = place(scene, &need(body, "location")?)?;
            let on = |key: &str, low: f64, high: f64| {
                let at = match &body[key] {
                    Value::String(at) => at.trim().parse().unwrap_or(0.0),
                    at => at.as_f64().unwrap_or(0.0),
                };
                (at.clamp(low, high) * 1000.0).round() / 1000.0
            };
            d["map"]["pos"][text(&at, "id")] = json!([on("x", 0.03, 0.97), on("y", 0.05, 0.95)]);
            format!("Moved {} on the map.", text(&at, "name"))
        }
        "time" => {
            advance(&mut d["calendar"], number(&body["minutes"])?);
            calendar_label(&d["calendar"])
        }
        "calendar" => {
            calendar(&mut d["calendar"], body)?;
            calendar_label(&d["calendar"])
        }
        "weather_roll" => {
            let list = words(genre).weather;
            let (label, brings) = list[dice.index(list.len(), "weather")?];
            d["weather"] = json!({"label": label, "climate": brings});
            log_roll(d, "Weather", label, None);
            if flag(&body["apply"]) && !brings.is_empty() {
                climate = json!(brings);
            }
            label.to_string()
        }
        "weather_set" => {
            let label = text(body, "label");
            d["weather"] = json!({"label": label, "climate": text(body, "climate")});
            if label.is_empty() {
                "Weather cleared.".into()
            } else {
                label
            }
        }
        "roll" => {
            let formula = need(body, "formula")?;
            let label = text(body, "label");
            let named = |other: &str| {
                if label.is_empty() {
                    other.to_string()
                } else {
                    label.clone()
                }
            };
            let draw = dice.next(|| json!({"formula": formula, "purpose": named("GM roll")}))?;
            let total = number(&draw["total"])?;
            let faces: Vec<String> = rows(draw, "dice").iter().map(Value::to_string).collect();
            let line = format!("{formula} → {total} [{}]", faces.join(", "));
            out["roll"] = log_roll(d, &named(&formula), &line, Some(total));
            if flag(&body["public"]) {
                say.push(
                    json!({"role": "system", "text": format!("The GM rolls {formula}: {total}.")}),
                );
            }
            format!("{formula} = {total}")
        }
        "table_roll" => {
            let id = need(body, "table")?;
            let table = tables(d, scene)
                .into_iter()
                .find(|table| has_id(table, &id))
                .filter(|table| !rows(table, "rows").is_empty())
                .ok_or("that table is empty")?;
            let list = rows(&table, "rows");
            let picked = &list[dice.index(list.len(), &format!("table {id}"))?];
            let picked = picked.as_str().unwrap_or("").to_string();
            out["roll"] = log_roll(d, &text(&table, "name"), &picked, None);
            picked
        }
        "table_save" => {
            let name = need(body, "name")?;
            let list: Vec<String> = lines(&body["rows"]);
            if list.is_empty() {
                return Err("a table needs at least one row".into());
            }
            let id = own_id(body, "tbl");
            drop_id(d, "tables", &id);
            rows_mut(d, "tables").push(json!({"id": id, "name": name, "rows": list}));
            out["table"] = json!(id);
            format!("Saved table {name}.")
        }
        "table_delete" => {
            drop_id(d, "tables", &need(body, "table")?);
            "Table deleted.".into()
        }
        "generate_npc" => {
            let found = someone(&mut dice, words(genre))?;
            let name = text(&found, "name");
            d["generated"]["npc"] = found;
            name
        }
        "generate_shop" => {
            let size = saved(&body["size"], 5).max(1) as usize;
            let found = shop(&mut dice, words(genre), rows(scene, "stock"), size)?;
            let name = text(&found, "name");
            d["generated"]["shop"] = found;
            name
        }
        "note_save" => {
            let title = text(body, "title").trim().to_string();
            let title = if title.is_empty() {
                "Untitled note".to_string()
            } else {
                title
            };
            let id = own_id(body, "note");
            let pinned = match &body["pinned"] {
                Value::Null => rows(d, "notes")
                    .iter()
                    .any(|note| has_id(note, &id) && flag(&note["pinned"])),
                given => flag(given),
            };
            let note = json!({
                "id": id, "title": title, "body": text(body, "body"), "pinned": pinned,
                "updated": calendar_label(&d["calendar"]),
            });
            drop_id(d, "notes", &id);
            rows_mut(d, "notes").insert(0, note);
            out["note"] = json!(id);
            format!("Saved {title}.")
        }
        "note_delete" => {
            drop_id(d, "notes", &need(body, "id")?);
            "Note deleted.".into()
        }
        "sticky_save" => {
            let line = need(body, "text")?;
            let id = own_id(body, "sticky");
            drop_id(d, "stickies", &id);
            rows_mut(d, "stickies")
                .push(json!({"id": id, "text": line, "tone": text(body, "tone")}));
            "Sticky saved.".into()
        }
        "sticky_delete" => {
            drop_id(d, "stickies", &need(body, "id")?);
            "Sticky removed.".into()
        }
        "narrate" => {
            say.push(json!({"role": "gm", "text": need(body, "text")?}));
            "Narrated.".into()
        }
        "show" => {
            let kind = need(body, "kind")?;
            if !SHOW_KINDS.contains(&kind.as_str()) {
                return Err(Stop::Refused(format!("cannot show {}", quoted(&kind))));
            }
            let mut wanted = text(body, "ref");
            if kind == "card" {
                wanted = text(find(scene, &wanted)?, "id");
            }
            d["show"] = json!({
                "kind": kind, "ref": wanted, "title": text(body, "title"),
                "text": text(body, "text"), "art": text(body, "art"),
            });
            "Showing it to the players.".into()
        }
        "show_clear" => {
            d["show"] = no_show();
            "Player screen cleared.".into()
        }
        "curtain" => {
            let on = flag(&body["on"]);
            d["curtain"] = json!(on);
            if on { "Curtain down." } else { "Curtain up." }.into()
        }
        "set_save" => {
            let name = need(body, "name")?;
            let id = own_id(body, "set");
            let set = json!({"id": id, "name": name, "show": d["show"]});
            drop_id(d, "sets", &id);
            rows_mut(d, "sets").push(set);
            format!("Saved set {name}.")
        }
        "set_apply" => {
            let id = need(body, "id")?;
            let set = rows(d, "sets")
                .iter()
                .find(|set| has_id(set, &id))
                .cloned()
                .ok_or("there is no such set")?;
            d["show"] = if flag(&set["show"]) {
                set["show"].clone()
            } else {
                no_show()
            };
            d["curtain"] = json!(false);
            format!("Showing {}.", text(&set, "name"))
        }
        "set_delete" => {
            drop_id(d, "sets", &need(body, "id")?);
            "Set deleted.".into()
        }
        "sound" => {
            for key in ["ambience", "music"] {
                if body.get(key).is_some() {
                    let name = text(body, key).trim().to_string();
                    if name.contains(['/', '\\']) || name.starts_with('.') {
                        return Err("pick a sound from the table's audio".into());
                    }
                    d["sound"][key] = json!(name);
                }
            }
            "Sound updated.".into()
        }
        "sound_clear" => {
            d["sound"] = json!({"ambience": "", "music": ""});
            "Back to each place's own sound.".into()
        }
        _ if op.starts_with("init_") => initiative(d, &op, body, scene, &mut dice)?,
        _ if op.starts_with("battle_") => battle(d, &op, body, scene)?,
        _ => return Err(Stop::Refused(format!("unknown GM action {}", quoted(&op)))),
    };
    out["message"] = json!(message);
    Ok(json!({"desk": desk, "out": out, "say": say, "climate": climate}))
}

fn lines(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| match row {
            Value::String(text) => text.trim().to_string(),
            Value::Null => String::new(),
            other => other.to_string(),
        })
        .filter(|row| !row.is_empty())
        .collect()
}

fn advance(calendar: &mut Value, minutes: i64) {
    let day = saved(&calendar["day"], 1);
    let now = (day - 1)
        .saturating_mul(DAY_MINUTES)
        .saturating_add(saved(&calendar["minute"], 0));
    let total = now.saturating_add(minutes).max(0);
    calendar["day"] = json!(total / DAY_MINUTES + 1);
    calendar["minute"] = json!(total % DAY_MINUTES);
}

fn calendar(calendar: &mut Value, body: &Value) -> Result<(), Stop> {
    for (key, least) in [("day", 1), ("minute", 0), ("travel_minutes", 0)] {
        if !body[key].is_null() {
            calendar[key] = json!(number(&body[key])?.max(least));
        }
    }
    if body["months"]
        .as_array()
        .is_some_and(|rows| !rows.is_empty())
    {
        let mut months = lines(&body["months"]);
        months.truncate(24);
        calendar["months"] = if months.is_empty() {
            json!(INVENTED_MONTHS)
        } else {
            json!(months)
        };
    }
    if !body["share"].is_null() {
        calendar["share"] = json!(flag(&body["share"]));
        calendar["share_set"] = json!(true);
    }
    Ok(())
}

pub fn calendar_label(calendar: &Value) -> String {
    let day = saved(&calendar["day"], 1).max(1);
    let minute = saved(&calendar["minute"], 0).rem_euclid(DAY_MINUTES);
    let mut months = lines(&calendar["months"]);
    if months.is_empty() {
        months = INVENTED_MONTHS.iter().map(ToString::to_string).collect();
    }
    let count = months.len() as i64;
    let month = &months[((day - 1) / DAYS_PER_MONTH % count) as usize];
    let year = (day - 1) / (DAYS_PER_MONTH * count) + 1;
    let date = (day - 1) % DAYS_PER_MONTH + 1;
    format!(
        "{date} {month}, year {year} · {:02}:{:02}",
        minute / 60,
        minute % 60
    )
}

fn log_roll(desk: &mut Value, label: &str, line: &str, total: Option<i64>) -> Value {
    let mut row = json!({"id": new_id("gr"), "label": label, "text": line});
    if let Some(total) = total {
        row["total"] = json!(total);
    }
    let rolls = rows_mut(desk, "rolls");
    rolls.insert(0, row.clone());
    rolls.truncate(40);
    row
}

/// The tables the GM can roll on: built from the genre and the scene, then the
/// GM's own.
pub fn tables(desk: &Value, scene: &Value) -> Vec<Value> {
    let words = words(genre_of(scene));
    let names: Vec<String> = words
        .first
        .iter()
        .take(12)
        .flat_map(|first| {
            words.last[..2]
                .iter()
                .map(move |last| format!("{first} {last}"))
        })
        .collect();
    let weather: Vec<&str> = words.weather.iter().map(|(label, _)| *label).collect();
    let built = [
        ("names", "Names", json!(names)),
        ("weather", "Weather", json!(weather)),
        ("traits", "Personality", json!(TRAITS)),
        ("motives", "Motivations", json!(MOTIVATIONS)),
        ("encounters", "Encounters", json!(lines(&scene["foes"]))),
        ("loot", "Loot", json!(lines(&scene["loot"]))),
        ("rumours", "Rumours", json!(lines(&scene["rumours"]))),
    ];
    let mut out: Vec<Value> = built
        .into_iter()
        .filter(|(_, _, rows)| flag(rows))
        .map(|(id, name, rows)| json!({"id": id, "name": name, "rows": rows, "source": "built-in"}))
        .collect();
    for table in rows(desk, "tables") {
        let id = text(table, "id");
        if !id.is_empty() {
            let name = text(table, "name");
            let name = if name.is_empty() { "Table" } else { &name };
            out.push(json!({
                "id": id, "name": name, "rows": lines(&table["rows"]), "source": "gm",
            }));
        }
    }
    out
}

fn someone(dice: &mut Draws, words: &Words) -> Result<Value, Stop> {
    let first = dice.pick(words.first, "npc name")?;
    let last = dice.pick(words.last, "npc surname")?;
    Ok(json!({
        "name": format!("{first} {last}"),
        "role": dice.pick(words.roles, "npc role")?,
        "personality": dice.pick(TRAITS, "npc trait")?,
        "motivations": dice.pick(MOTIVATIONS, "npc motive")?,
        "look": dice.pick(LOOKS, "npc look")?,
        "voice": dice.pick(VOICES, "npc voice")?,
    }))
}

fn shop(dice: &mut Draws, words: &Words, stock: &[Value], size: usize) -> Result<Value, Stop> {
    let first = dice.pick(words.first, "shopkeeper")?;
    let last = dice.pick(words.last, "shopkeeper")?;
    let owner = format!("{first} {last}");
    let kind = dice.pick(words.shops, "shop kind")?;
    let mut shelf: Vec<&Value> = stock.iter().collect();
    shelf.sort_by_key(|row| text(row, "id"));
    let mut taken = HashSet::new();
    let mut goods = Vec::new();
    for _ in 0..size.min(shelf.len()) {
        let mut row = shelf[dice.index(shelf.len(), "shop stock")?];
        if taken.contains(&text(row, "id")) {
            row = shelf
                .iter()
                .find(|row| !taken.contains(&text(row, "id")))
                .unwrap_or(&row);
        }
        let id = text(row, "id");
        let base = match text(row, "kind").as_str() {
            "weapon" => 12,
            "armor" => 20,
            "consumable" => 3,
            "clue" => 1,
            "light" => 4,
            _ => 6,
        };
        let price = base + dice.index(base.max(2), "shop price")?;
        let name = text(row, "name");
        goods.push(json!({
            "id": id, "name": if name.is_empty() { &id } else { &name },
            "kind": text(row, "kind"), "price": price,
        }));
        taken.insert(id);
    }
    Ok(json!({"name": format!("{owner}'s {kind}"), "owner": owner, "kind": kind, "stock": goods}))
}

/// Highest first. A player character goes before a foe on a tie.
fn sort_order(order: &mut [Value]) {
    order.sort_by_key(|row| {
        (
            -saved(&row["value"], 0),
            text(row, "kind") != "pc",
            text(row, "name"),
        )
    });
}

fn initiative(
    desk: &mut Value,
    op: &str,
    body: &Value,
    scene: &Value,
    dice: &mut Draws,
) -> Result<String, Stop> {
    let here = text(scene, "here");
    let init = &mut desk["initiative"];
    Ok(match op {
        "init_roll" => {
            let all = rows(scene, "entities");
            let alive = |row: &&Value| row["alive"] != json!(false);
            let party = all.iter().filter(|row| text(row, "kind") == "pc");
            let foes = all
                .iter()
                .filter(|row| text(row, "kind") == "enemy" && text(row, "location") == here);
            let mut order = Vec::new();
            for row in party.filter(alive).chain(foes.filter(alive)) {
                let name = text(row, "name");
                let value = dice.die(20, &format!("initiative {name}"))?;
                order.push(json!({
                    "id": row["id"], "name": name, "kind": row["kind"], "value": value,
                }));
            }
            sort_order(&mut order);
            let found = !order.is_empty();
            *init = json!({"order": order, "turn": 0, "round": i64::from(found)});
            if found {
                "Initiative rolled."
            } else {
                "Nobody here to fight."
            }
            .into()
        }
        "init_set" => {
            let id = need(body, "id")?;
            let value = number(&body["value"])?;
            let turn = saved(&init["turn"], 0) as usize;
            let mut acting = rows(init, "order").get(turn).map(|row| text(row, "id"));
            let known =
                |init: &Value, id: &str| rows(init, "order").iter().any(|row| has_id(row, id));
            let id = if known(init, &id) {
                id
            } else {
                text(find(scene, &id)?, "id")
            };
            if !known(init, &id) {
                let row = find(scene, &id)?;
                let row = json!({
                    "id": row["id"], "name": row["name"], "kind": row["kind"], "value": 0,
                });
                acting = acting.or_else(|| Some(id.clone()));
                rows_mut(init, "order").push(row);
                init["round"] = json!(saved(&init["round"], 1));
            }
            let order = rows_mut(init, "order");
            let mut name = String::new();
            for row in order.iter_mut().filter(|row| has_id(row, &id)) {
                row["value"] = json!(value);
                name = text(row, "name");
            }
            sort_order(order);
            let turn = order
                .iter()
                .position(|row| Some(text(row, "id")) == acting)
                .unwrap_or(0);
            init["turn"] = json!(turn);
            format!("{name}: {value}.")
        }
        "init_drop" => {
            let id = need(body, "id")?;
            rows_mut(init, "order").retain(|row| !has_id(row, &id));
            let last = rows(init, "order").len().saturating_sub(1) as i64;
            init["turn"] = json!(saved(&init["turn"], 0).min(last));
            "Removed from the order.".into()
        }
        "init_next" | "init_prev" => {
            let count = rows(init, "order").len() as i64;
            if count == 0 {
                return Err("roll initiative first".into());
            }
            let mut turn = saved(&init["turn"], 0) + if op == "init_next" { 1 } else { -1 };
            let mut round = saved(&init["round"], 1);
            if turn >= count {
                turn = 0;
                round += 1;
            } else if turn < 0 {
                turn = count - 1;
                round = (round - 1).max(1);
            }
            init["turn"] = json!(turn);
            init["round"] = json!(round);
            let acting = text(&rows(init, "order")[turn as usize], "name");
            format!("Round {round}: {acting}.")
        }
        "init_clear" => {
            *init = no_initiative();
            "Initiative cleared.".into()
        }
        _ => return Err(Stop::Refused(format!("unknown GM action {}", quoted(op)))),
    })
}

/// The grid for a place, with a token put down for everyone who is there.
fn lay_board(desk: &mut Value, scene: &Value, location: &str) {
    let board = &mut desk["battle"][location];
    for (key, value) in [
        ("cols", json!(16)),
        ("rows", json!(10)),
        ("cell_feet", json!(5)),
        ("fog", json!(false)),
        ("revealed", json!([])),
        ("tokens", json!({})),
        ("markers", json!([])),
    ] {
        if board[key].is_null() {
            board[key] = value;
        }
    }
    let cols = saved(&board["cols"], 16);
    let lines = saved(&board["rows"], 10);
    let mut counts: HashMap<String, i64> = HashMap::new();
    for row in present(scene, location) {
        let id = text(row, "id");
        if !board["tokens"][id.as_str()].is_null() {
            continue;
        }
        let kind = text(row, "kind");
        let (x, y, step) = match kind.as_str() {
            "pc" => (1, lines / 2, 1),
            "enemy" => (cols - 2, lines / 2, -1),
            _ => (cols / 2, 1, -1),
        };
        let hidden = kind == "enemy";
        let nth = counts.entry(kind).or_insert(0);
        board["tokens"][id] = json!({
            "x": (x + *nth / lines * step).clamp(0, cols - 1),
            "y": (y + *nth) % lines,
            "hidden": hidden,
        });
        *nth += 1;
    }
}

/// Who stands on a place's board: the party, then foes still up, then others.
fn present<'a>(scene: &'a Value, location: &str) -> Vec<&'a Value> {
    let here = text(scene, "here") == location;
    let of = |kind: &'static str| {
        rows(scene, "entities")
            .iter()
            .filter(move |row| text(row, "kind") == kind)
    };
    let at = |row: &&Value| text(row, "location") == location;
    let mut out: Vec<&Value> = of("pc").filter(|_| here).collect();
    out.extend(
        of("enemy")
            .filter(at)
            .filter(|row| row["alive"] != json!(false)),
    );
    out.extend(of("npc").filter(at));
    out
}

/// The board as the GM sees it. `desk` keeps the tokens this puts down.
pub fn board(desk: &mut Value, scene: &Value, location: &str) -> Value {
    lay_board(desk, scene, location);
    let board = &desk["battle"][location];
    let cols = saved(&board["cols"], 16);
    let lines = saved(&board["rows"], 10);
    // A token stays on the board after the grid shrinks.
    let on = |value: &Value, size: i64| saved(value, 0).clamp(0, size - 1);
    let standing: HashMap<String, &Value> = present(scene, location)
        .into_iter()
        .map(|row| (text(row, "id"), row))
        .collect();
    let mut tokens = Vec::new();
    for (id, token) in board["tokens"].as_object().into_iter().flatten() {
        let Some(row) = standing.get(id) else {
            continue;
        };
        tokens.push(json!({
            "id": id, "name": row["name"], "kind": row["kind"],
            "x": on(&token["x"], cols), "y": on(&token["y"], lines),
            "hidden": flag(&token["hidden"]),
            "hp": row["hp"], "max_hp": row["max_hp"], "art": text(row, "art"),
        }));
    }
    for marker in rows(board, "markers") {
        let label = text(marker, "label");
        tokens.push(json!({
            "id": marker["id"], "name": if label.is_empty() { "Marker" } else { &label },
            "kind": "marker",
            "x": on(&marker["x"], cols), "y": on(&marker["y"], lines),
            "hidden": flag(&marker["hidden"]), "hp": null, "max_hp": null, "art": "",
        }));
    }
    let at = find(scene, location).ok();
    json!({
        "location": location,
        "name": at.map_or(location.to_string(), |row| text(row, "name")),
        "art": at.map_or(String::new(), |row| text(row, "art")),
        "cols": cols, "rows": lines, "cell_feet": saved(&board["cell_feet"], 5),
        "fog": flag(&board["fog"]), "revealed": board["revealed"],
        "tokens": tokens,
    })
}

fn battle(desk: &mut Value, op: &str, body: &Value, scene: &Value) -> Result<String, Stop> {
    let asked = text(body, "location");
    let asked = if asked.is_empty() {
        text(scene, "here")
    } else {
        asked
    };
    let location = text(&place(scene, &asked)?, "id");
    lay_board(desk, scene, &location);
    let board = &mut desk["battle"][location.as_str()];
    let cols = saved(&board["cols"], 16);
    let lines = saved(&board["rows"], 10);
    let marker = |board: &Value, id: &str| {
        rows(board, "markers")
            .iter()
            .position(|marker| has_id(marker, id))
    };
    Ok(match op {
        "battle_grid" => {
            let cols = saved(&body["cols"], cols).clamp(4, 40);
            let lines = saved(&body["rows"], lines).clamp(4, 30);
            board["cols"] = json!(cols);
            board["rows"] = json!(lines);
            if !body["cell_feet"].is_null() {
                board["cell_feet"] = json!(number(&body["cell_feet"])?.max(1));
            }
            format!("Grid {cols} × {lines}.")
        }
        "battle_token" => {
            let id = need(body, "token")?;
            let x = json!(number(&body["x"])?.clamp(0, cols - 1));
            let y = json!(number(&body["y"])?.clamp(0, lines - 1));
            let token = match marker(board, &id) {
                Some(at) => &mut board["markers"][at],
                None => &mut board["tokens"][id],
            };
            token["x"] = x;
            token["y"] = y;
            "Token moved.".into()
        }
        "battle_hide" => {
            let id = need(body, "token")?;
            let hidden = flag(&body["hidden"]);
            let token = match marker(board, &id) {
                Some(at) => &mut board["markers"][at],
                None => &mut board["tokens"][id],
            };
            token["hidden"] = json!(hidden);
            if hidden {
                "Hidden from players."
            } else {
                "Shown to players."
            }
            .into()
        }
        "battle_fog" => {
            if !body["enabled"].is_null() {
                board["fog"] = json!(flag(&body["enabled"]));
            }
            let mut open: BTreeSet<(i64, i64)> = if flag(&body["clear"]) {
                BTreeSet::new()
            } else {
                cells(&board["revealed"])
            };
            if flag(&body["reveal_all"]) {
                open = (0..cols)
                    .flat_map(|x| (0..lines).map(move |y| (x, y)))
                    .collect();
            }
            let reveal = body["reveal"].is_null() || flag(&body["reveal"]);
            for cell in cells(&body["cells"]) {
                if reveal {
                    open.insert(cell);
                } else {
                    open.remove(&cell);
                }
            }
            board["revealed"] = open.into_iter().map(|(x, y)| json!([x, y])).collect();
            "Fog updated.".into()
        }
        "battle_marker" => {
            let label = need(body, "label")?;
            let row = json!({
                "id": new_id("mk"), "label": label, "x": number(&body["x"])?,
                "y": number(&body["y"])?, "hidden": flag(&body["hidden"]),
            });
            rows_mut(board, "markers").push(row);
            format!("Marker {label} placed.")
        }
        "battle_marker_remove" => {
            drop_id(board, "markers", &need(body, "token")?);
            "Marker removed.".into()
        }
        _ => {
            return Err(Stop::Refused(format!(
                "unknown battle action {}",
                quoted(op)
            )))
        }
    })
}

fn cells(value: &Value) -> BTreeSet<(i64, i64)> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|cell| match cell.as_array()?.as_slice() {
            [x, y] => Some((number(x).ok()?, number(y).ok()?)),
            _ => None,
        })
        .collect()
}

/// The player screen. It never carries a GM-only row.
pub fn shown(desk: &mut Value, scene: &Value) -> Value {
    let mut out = json!({"curtain": flag(&desk["curtain"])});
    if flag(&desk["calendar"]["share"]) {
        out["clock"] = json!(calendar_label(&desk["calendar"]));
        if flag(&desk["weather"]["label"]) {
            out["weather"] = desk["weather"]["label"].clone();
        }
    }
    let show = desk["show"].clone();
    let kind = text(&show, "kind");
    if flag(&out["curtain"]) || !SHOW_KINDS.contains(&kind.as_str()) {
        return out;
    }
    let mut view = json!({
        "kind": kind, "title": text(&show, "title"),
        "text": text(&show, "text"), "art": text(&show, "art"),
    });
    let wanted = text(&show, "ref");
    match kind.as_str() {
        "card" => {
            let card = &scene["card"];
            if card.is_object() {
                view["card_kind"] = card["kind"].clone();
                view["row"] = card["row"].clone();
                view["row"]["art_url"] = json!(art_url(&text(&card["row"], "art")));
                if text(&view, "title").is_empty() {
                    view["title"] = card["row"]["name"].clone();
                }
            }
        }
        "map" => view["map"] = known_map(desk, scene),
        "battle" => {
            let at = if wanted.is_empty() {
                text(scene, "here")
            } else {
                wanted
            };
            view["battle"] = open_board(board(desk, scene, &at));
        }
        _ => {}
    }
    view["art_url"] = json!(art_url(&text(&view, "art")));
    out["show"] = view;
    out
}

fn art_url(art: &str) -> String {
    let art = art.trim();
    if art.starts_with("https://") || art.starts_with("http://") {
        return art.to_string();
    }
    crate::media::portrait_safe_name(art).map_or(String::new(), |name| format!("/portrait/{name}"))
}

/// The board without hidden tokens, what the fog covers, or a foe's health.
fn open_board(mut board: Value) -> Value {
    let open = cells(&board["revealed"]);
    let fog = flag(&board["fog"]);
    let tokens = rows_mut(&mut board, "tokens");
    tokens.retain(|token| {
        let at = (saved(&token["x"], 0), saved(&token["y"], 0));
        !flag(&token["hidden"]) && (!fog || open.contains(&at))
    });
    for token in tokens {
        if text(token, "kind") == "enemy" {
            token["hp"] = Value::Null;
            token["max_hp"] = Value::Null;
        }
    }
    board
}

fn known_map(desk: &Value, scene: &Value) -> Value {
    let spots = layout(scene);
    let here = text(scene, "here");
    let mut known: Vec<&Value> = places(scene).filter(|row| flag(&row["known"])).collect();
    known.sort_by_key(|row| text(row, "name"));
    let ids: HashSet<String> = known.iter().map(|row| text(row, "id")).collect();
    let nodes: Vec<Value> = known
        .iter()
        .map(|row| {
            let id = text(row, "id");
            json!({
                "id": id, "name": row["name"], "here": id == here,
                "pos": spot(desk, &spots, &id),
            })
        })
        .collect();
    let edges: BTreeSet<[String; 2]> = known
        .iter()
        .flat_map(|row| {
            let from = text(row, "id");
            exits(row).map(move |to| {
                let mut edge = [from.clone(), to];
                edge.sort();
                edge
            })
        })
        .filter(|edge| edge.iter().all(|id| ids.contains(id)))
        .collect();
    json!({"nodes": nodes, "edges": edges})
}

fn places(scene: &Value) -> impl Iterator<Item = &Value> {
    rows(scene, "entities")
        .iter()
        .filter(|row| text(row, "kind") == "location")
}

fn exits(row: &Value) -> impl Iterator<Item = String> + '_ {
    rows(row, "exits")
        .iter()
        .filter_map(|to| to.as_str().map(str::to_string))
}

/// Where the GM put a place on the map, or where the layout does.
pub fn spot(desk: &Value, spots: &BTreeMap<String, [f64; 2]>, id: &str) -> Value {
    let moved = &desk["map"]["pos"][id];
    if flag(moved) {
        return moved.clone();
    }
    json!(spots.get(id).unwrap_or(&[0.5, 0.5]))
}

/// Columns by how many roads lead there from the start. Places nobody can
/// reach go last.
pub fn layout(scene: &Value) -> BTreeMap<String, [f64; 2]> {
    let all: HashMap<String, &Value> = places(scene).map(|row| (text(row, "id"), row)).collect();
    let mut depth: HashMap<String, usize> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut queue = VecDeque::new();
    let start = text(scene, "start");
    if all.contains_key(&start) {
        depth.insert(start.clone(), 0);
        queue.push_back(start);
    }
    while let Some(at) = queue.pop_front() {
        for to in exits(all[&at]) {
            if all.contains_key(&to) && !depth.contains_key(&to) {
                depth.insert(to.clone(), depth[&at] + 1);
                queue.push_back(to);
            }
        }
        order.push(at);
    }
    let last = depth.values().max().map_or(1, |deepest| deepest + 1);
    let mut lost: Vec<&Value> = places(scene)
        .filter(|row| !depth.contains_key(&text(row, "id")))
        .collect();
    lost.sort_by_key(|row| text(row, "name"));
    let mut columns: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for id in order {
        columns.entry(depth[&id]).or_default().push(id);
    }
    for (nth, row) in lost.into_iter().enumerate() {
        columns.entry(last + nth).or_default().push(text(row, "id"));
    }
    let width = columns.len().saturating_sub(1).max(1) as f64;
    let alone = columns.len() <= 1;
    let near = |value: f64| (value * 1000.0).round() / 1000.0;
    let mut out = BTreeMap::new();
    for (column, ids) in columns.into_values().enumerate() {
        let share = if alone { 0.5 } else { column as f64 / width };
        let count = ids.len() as f64 + 1.0;
        for (row, id) in ids.into_iter().enumerate() {
            let down = (row as f64 + 1.0) / count;
            out.insert(id, [near(0.08 + 0.84 * share), near(0.1 + 0.8 * down)]);
        }
    }
    out
}

/// Everything the GM's screen reads from the desk.
pub fn world(desk: &Value, scene: &Value) -> Value {
    let genre = genre_of(scene);
    let mut desk = open(desk, genre);
    let mut battles = Map::new();
    for row in places(scene) {
        let id = text(row, "id");
        battles.insert(id.clone(), board(&mut desk, scene, &id));
    }
    let spots = layout(scene);
    let spots: Map<String, Value> = places(scene)
        .map(|row| text(row, "id"))
        .map(|id| (id.clone(), spot(&desk, &spots, &id)))
        .collect();
    json!({
        "genre": genre,
        "environments": ENVIRONMENTS,
        "calendar_label": calendar_label(&desk["calendar"]),
        "tables": tables(&desk, scene),
        "battles": battles,
        "public": shown(&mut desk, scene),
        "positions": spots,
        "desk": desk,
    })
}

/// The session as a document the GM can keep.
pub fn session_log(title: &str, desk: &Value, transcript: &[Value]) -> String {
    let mut out = format!("# {title}\n\n_{}_\n", calendar_label(&desk["calendar"]));
    for row in transcript {
        let who = match text(row, "role").as_str() {
            "gm" => "GM".to_string(),
            "system" => "Table".into(),
            "player" => {
                let who = text(row, "who");
                if who.is_empty() {
                    "Player".into()
                } else {
                    who
                }
            }
            other => other.to_string(),
        };
        let line = text(row, "text")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !line.is_empty() {
            out.push_str(&format!("\n**{who}:** {line}\n"));
        }
    }
    if !rows(desk, "notes").is_empty() {
        out.push_str("\n## GM notes\n");
        for note in rows(desk, "notes") {
            out.push_str(&format!(
                "\n### {}\n\n{}\n",
                text(note, "title"),
                text(note, "body")
            ));
        }
    }
    out
}

/// Who and what is where on a table whose rules run here.
pub fn table_scene(campaign: &Value) -> Value {
    let world = crate::scenario_play::world(campaign);
    let document = &campaign["scenario"];
    let mut defeated = lines(&campaign["progress"]["defeated"]);
    defeated.extend(lines(&campaign["session"]["journey"]["down"]));
    let named = |row: &Value| {
        let name = text(row, "name");
        if name.is_empty() {
            text(row, "id")
        } else {
            name
        }
    };
    let mut entities = Vec::new();
    for row in rows(&world, "locations") {
        let id = text(row, "id");
        let art = rows(document, "locations")
            .iter()
            .find(|place| has_id(place, &id))
            .map_or(String::new(), |place| text(place, "art"));
        let exits: Vec<Value> = rows(row, "exits")
            .iter()
            .map(|to| to["id"].clone())
            .collect();
        entities.push(json!({
            "id": id, "name": row["name"], "kind": "location", "art": art,
            "exits": exits, "known": row["known"],
        }));
    }
    let person = |row: &Value, kind: &str, location: &Value, alive: bool| {
        let hp = &row["hp"];
        let most = if row["max_hp"].is_null() {
            hp
        } else {
            &row["max_hp"]
        };
        let art = match text(row, "portrait") {
            art if art.is_empty() => text(row, "art"),
            art => art,
        };
        json!({
            "id": row["id"], "name": named(row), "kind": kind, "location": location,
            "alive": alive, "hp": hp, "max_hp": most, "art": art,
        })
    };
    for seat in crate::scenario_play::seats(campaign) {
        let sheet = rows(document, "party")
            .iter()
            .find(|row| has_id(row, &seat) || text(row, "name") == seat);
        let mut row = sheet.cloned().unwrap_or(json!({}));
        row["id"] = json!(seat);
        entities.push(person(&row, "pc", &Value::Null, true));
    }
    let mut foes = BTreeSet::new();
    for fight in rows(&world, "encounters") {
        for foe in rows(fight, "enemies") {
            let id = foe_id(foe);
            let beaten = text(fight, "state") == "defeated"
                || defeated.contains(&id)
                || defeated.contains(&text(foe, "name"));
            let mut row = person(foe, "enemy", &fight["location"], !beaten);
            if row["id"].is_null() {
                row["id"] = json!(id);
            }
            entities.push(row);
            foes.insert(named(foe));
        }
    }
    for row in rows(&world, "npcs") {
        entities.push(person(row, "npc", &row["location"], true));
    }
    let mut stock = Vec::new();
    for row in rows(&world, "items") {
        let (id, name) = (text(row, "id"), named(row));
        entities.push(json!({"id": id, "name": name, "kind": "object"}));
        stock.push(json!({"id": id, "name": name, "kind": text(row, "kind")}));
    }
    let loot: BTreeSet<String> = stock.iter().map(|row| text(row, "name")).collect();
    let rumours: Vec<String> = rows(&world, "facts")
        .iter()
        .filter(|fact| {
            matches!(text(fact, "kind").as_str(), "" | "world" | "uncertain")
                && rows(fact, "known_by").is_empty()
        })
        .map(|fact| text(fact, "text"))
        .collect();
    let start = match text(document, "starting_location") {
        start if start.is_empty() => text(campaign, "current_location"),
        start => start,
    };
    json!({
        "genre": campaign["scenario"]["genre"],
        "here": text(campaign, "current_location"),
        "start": start,
        "entities": entities,
        "stock": stock, "foes": foes, "loot": loot, "rumours": rumours,
        "card": public_card(&world, &text(&campaign["gm_desk"]["show"], "ref")),
    })
}

/// A foe without an id of its own goes by its name.
fn foe_id(foe: &Value) -> String {
    match text(foe, "id") {
        id if id.is_empty() => format!("enemy-{}", text(foe, "name")),
        id => id,
    }
}

/// The side of a card that players may read.
fn public_card(world: &Value, id: &str) -> Value {
    let foes: Vec<&Value> = rows(world, "encounters")
        .iter()
        .flat_map(|fight| rows(fight, "enemies"))
        .collect();
    let find = |list: Vec<&Value>| list.into_iter().find(|row| has_id(row, id)).cloned();
    let foe = foes.into_iter().find(|foe| foe_id(foe) == id).cloned();
    let (kind, found) = if let Some(foe) = foe {
        ("enemies", foe)
    } else if let Some(person) = find(rows(world, "npcs").iter().collect()) {
        ("npcs", person)
    } else if let Some(item) = find(rows(world, "items").iter().collect()) {
        ("items", item)
    } else {
        return Value::Null;
    };
    let mut row = json!({"id": id, "name": found["name"]});
    for key in ["tier", "art", "kind", "portrait"] {
        if flag(&found[key]) {
            row[key] = found[key].clone();
        }
    }
    // A person's notes and an item's page stay with the GM until play finds them.
    if kind == "enemies" && flag(&found["journal"]) {
        row["text"] = found["journal"].clone();
    }
    if kind == "npcs" && !flag(&row["art"]) {
        row["art"] = json!(text(&found, "portrait"));
    }
    json!({"kind": kind, "row": row})
}

/// Run one power on a table kept here. The dice come from the operating system.
pub fn act_at_table(campaign: &Value, body: &Value) -> Result<Value, String> {
    let scene = table_scene(campaign);
    let mut draws = Vec::new();
    loop {
        match act(&campaign["gm_desk"], body, &scene, &draws) {
            Ok(done) => return Ok(done),
            Err(Stop::Refused(message)) => return Err(message),
            Err(Stop::Draw(draw)) => {
                let formula = match draw["sides"].as_i64() {
                    Some(sides) => format!("1d{sides}"),
                    None => text(&draw, "formula"),
                };
                draws.push(
                    roll(&formula, random_face)
                        .map_err(|why| format!("cannot roll {}: {why}", quoted(&formula)))?,
                );
            }
        }
    }
}

pub(crate) fn random_face(sides: i64) -> Result<i64, String> {
    let mut bytes = [0u8; 8];
    getrandom::getrandom(&mut bytes).map_err(|err| err.to_string())?;
    Ok((u64::from_le_bytes(bytes) % sides as u64) as i64 + 1)
}

/// `2d6+3`, `d20`, or `4d6kh3` for the highest three.
fn roll(formula: &str, face: impl Fn(i64) -> Result<i64, String>) -> Result<Value, String> {
    let wrong = || format!("Malformed dice formula: {}", quoted(formula));
    let whole = |part: &str| part.parse::<i64>().map_err(|_| wrong());
    let line = formula.trim().to_lowercase();
    let (line, keep) = match line.split_once('k') {
        Some((line, keep)) => (line.trim_end(), Some(keep)),
        None => (line.as_str(), None),
    };
    let (count, rest) = line.split_once('d').ok_or_else(wrong)?;
    let count = if count.is_empty() { 1 } else { whole(count)? };
    let (sides, bonus) = match rest.find(['+', '-']) {
        Some(at) => (&rest[..at], whole(&rest[at..])?),
        None => (rest, 0),
    };
    let sides = whole(sides)?;
    if !(1..=1000).contains(&count) || !(1..=1_000_000).contains(&sides) {
        return Err("Roll 1 to 1000 dice with 1 to 1000000 sides".into());
    }
    let dice = (0..count)
        .map(|_| face(sides))
        .collect::<Result<Vec<_>, _>>()?;
    let mut kept = dice.clone();
    if let Some(keep) = keep {
        kept.sort_unstable();
        let number = whole(keep.get(1..).unwrap_or("").trim())?;
        if !(1..=count).contains(&number) {
            return Err(format!("Keep 1 to {count} of the dice"));
        }
        if keep.starts_with('h') {
            kept.reverse();
        } else if !keep.starts_with('l') {
            return Err(wrong());
        }
        kept.truncate(number as usize);
    }
    let total = kept
        .iter()
        .sum::<i64>()
        .checked_add(bonus)
        .ok_or("That bonus is too large")?;
    Ok(json!({"total": total, "dice": dice}))
}

/// The desk as a JSON call, for a host that keeps play somewhere else.
pub fn gm_desk(request: &str) -> Result<String, String> {
    let request: Value = serde_json::from_str(request).map_err(|err| err.to_string())?;
    let (desk, scene) = (&request["desk"], &request["scene"]);
    let genre = genre_of(scene);
    let answer = match text(&request, "call").as_str() {
        "open" => json!({"desk": open(desk, &text(&request, "genre"))}),
        "label" => json!({"label": calendar_label(&request["calendar"])}),
        "world" => world(desk, scene),
        "shown" => {
            let mut desk = open(desk, genre);
            json!({"shown": shown(&mut desk, scene), "battle": desk["battle"]})
        }
        "board" => {
            let mut desk = open(desk, genre);
            let board = board(&mut desk, scene, &text(&request, "location"));
            json!({"board": board, "battle": desk["battle"]})
        }
        "log" => json!({
            "text": session_log(&text(&request, "title"), desk, rows(&request, "transcript")),
        }),
        "act" => match act(desk, &request["body"], scene, rows(&request, "draws")) {
            Ok(done) => done,
            Err(Stop::Refused(error)) => json!({"error": error}),
            Err(Stop::Draw(draw)) => json!({"draw": draw}),
        },
        other => return Err(format!("unknown desk call {other}")),
    };
    Ok(answer.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scenario_may_name_every_genre_the_desk_has_words_for() {
        let named: Vec<&str> = GENRES.iter().map(|words| words.genre).collect();
        assert_eq!(named, crate::content::GENRES);
    }

    #[test]
    fn a_formula_reads_as_the_table_reads_it() {
        let top = |formula| roll(formula, Ok).map(|rolled| rolled["total"].clone());
        assert_eq!(top("d12"), Ok(json!(12)));
        assert_eq!(top(" 2D6+3 "), Ok(json!(15)));
        assert_eq!(top("1d8-1"), Ok(json!(7)));
        assert_eq!(top("4d6 kh 3"), Ok(json!(18)));
        assert_eq!(top("4d6kl2"), Ok(json!(12)));
        for wrong in [
            "",
            "six",
            "d",
            "0d6",
            "2d0",
            "2d6kh3",
            "2d6kx1",
            "2d6k",
            "2dé",
            "1d20+9223372036854775807",
            "1d20+99999999999999999999",
        ] {
            assert!(top(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_power_names_the_die_it_needs_and_changes_nothing_until_it_lands() {
        let scene = json!({"entities": [
            {"id": "ada", "name": "Ada", "kind": "pc", "alive": true},
        ]});
        let ask = json!({"op": "init_roll"});
        let Err(Stop::Draw(draw)) = act(&json!({}), &ask, &scene, &[]) else {
            panic!("initiative needs a die");
        };
        assert_eq!(draw, json!({"sides": 20, "purpose": "initiative Ada"}));
        let done = act(&json!({}), &ask, &scene, &[json!({"total": 14})]).unwrap();
        assert_eq!(done["desk"]["initiative"]["order"][0]["value"], 14);
    }
}
