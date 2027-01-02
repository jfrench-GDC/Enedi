//! What the rules have made of a table, in words anyone sitting at it may hear,
//! and a short record of what the players just did.
//!
//! The desk shows each seat its own numbers. The AI GM speaks to every seat, so
//! it is given only the numbers that all of them may read.

use serde_json::{json, Value};

use crate::scenario_play;
use crate::{offers, piles, seat_view};

/// How many of the latest moves and presses a table remembers in words.
const REMEMBERED: usize = 40;
/// How many cards of one open pile are named.
const CARDS_NAMED: usize = 12;

/// One thing the rules keep count of. `who` is empty for the table's own.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Standing {
    pub who: String,
    pub label: String,
    pub now: String,
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

fn rows<'a>(row: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    row[key].as_array().into_iter().flatten()
}

pub(crate) fn seat_name(campaign: &Value, seat: &str) -> String {
    rows(scenario_play::document(campaign), "party")
        .find(|row| text(row, "id") == seat)
        .map(|row| text(row, "name"))
        .filter(|name| !name.is_empty())
        .unwrap_or(seat)
        .to_string()
}

/// What anyone who stands there sees of a player's character.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Looks {
    pub seat: String,
    /// What they hold and wear, under the author's name for where it goes.
    pub gear: Vec<(String, Vec<String>)>,
    /// The same things by their ids.
    pub shown: Vec<String>,
    /// How hurt they are, without the number. It is empty when nothing says.
    pub hurt: &'static str,
    /// The states they are in, such as poisoned.
    pub states: String,
}

/// How hurt somebody with `now` of `most` health looks.
fn hurt(now: i64, most: i64, out_at: i64) -> &'static str {
    let (now, most) = (now - out_at, most - out_at);
    match () {
        _ if most <= 0 => "",
        _ if now <= 0 => "down",
        _ if now >= most => "not hurt",
        _ if now * 2 > most => "a little hurt",
        _ => "badly hurt",
    }
}

/// What one slot holds, in words. An empty one is said to be empty, since a
/// model fills in what it is not told.
pub(crate) fn on_show(items: &[String]) -> String {
    match items {
        [] => "nothing".into(),
        items => items.join(", "),
    }
}

/// What a character has equipped, by slot, with the empty slots too. What is in a
/// pack is not in it.
fn gear(document: &Value, journey: &Value) -> Vec<(String, Vec<String>)> {
    let book = &document["journeys"];
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for slot in rows(book, "slots") {
        let label = text(slot, "label");
        if !label.is_empty() && !out.iter().any(|(at, _)| at == label) {
            out.push((label.to_string(), Vec::new()));
        }
    }
    for row in rows(journey, "items").filter(|row| row["worn"] == true) {
        let slot = rows(book, "items")
            .find(|item| item["id"] == row["item"])
            .map_or("", |item| text(item, "slot"));
        let label = rows(book, "slots")
            .find(|kind| text(kind, "id") == slot)
            .map_or("", |kind| text(kind, "label"));
        let label = if label.is_empty() {
            "Has on show"
        } else {
            label
        };
        let item = text(row, "label").to_string();
        match out.iter_mut().find(|(at, _)| at == label) {
            Some((_, items)) => items.push(item),
            None => out.push((label.to_string(), vec![item])),
        }
    }
    out
}

/// Every count that all the players may read: their own, the foes', the clocks
/// and the open piles.
pub(crate) fn standings(campaign: &Value) -> Vec<Standing> {
    readings(campaign).0
}

/// The same, with how each player's character looks to the others.
pub(crate) fn readings(campaign: &Value) -> (Vec<Standing>, Vec<Looks>) {
    let mut looks = Vec::new();
    let document = seat_view::document_of(campaign);
    let health = rows(&document, "resources").find(|row| crate::sheet::is_health(row));
    let seats = scenario_play::seats(campaign);
    let mut out: Vec<Standing> = Vec::new();
    let mut add = |who: &str, label: &str, now: String| {
        if !label.is_empty() && !out.iter().any(|row| row.who == who && row.label == label) {
            out.push(Standing {
                who: who.into(),
                label: label.into(),
                now,
            });
        }
    };
    for seat in &seats {
        let Ok(view) = seat_view::view(campaign, seat, "pc", &Value::Null) else {
            continue;
        };
        let Ok(desk) = offers::standing(&view) else {
            continue;
        };
        let name = seat_name(campaign, seat);
        // A lone player's own numbers are news to nobody.
        let open = |id: &str| {
            seats.len() == 1
                || matches!(
                    view["resources"][id]["visibility"].as_str(),
                    None | Some("public")
                )
        };
        for row in rows(&desk, "resources").filter(|row| open(text(row, "id"))) {
            add(&name, text(row, "label"), row["current"].to_string());
        }
        let journey = &desk["journey"];
        let said = |key: &str, field: Option<&str>| {
            rows(journey, key)
                .filter_map(|row| field.map_or(row, |field| &row[field]).as_str())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let statuses = said("statuses", None);
        let wounds = health.and_then(|health| {
            let row = rows(&desk, "resources").find(|row| row["id"] == health["id"])?;
            let sheet = rows(scenario_play::document(campaign), "party")
                .find(|sheet| text(sheet, "id") == seat);
            let most = sheet
                .and_then(|sheet| sheet["max_hp"].as_i64())
                .or(row["maximum"].as_i64())?;
            let out_at = health["out_at"].as_i64().unwrap_or(0);
            Some(hurt(row["current"].as_i64()?, most, out_at))
        });
        let gear = gear(&document, journey);
        for (slot, items) in &gear {
            add(&name, slot, on_show(items));
        }
        looks.push(Looks {
            seat: seat.clone(),
            gear,
            shown: rows(journey, "items")
                .filter(|row| row["worn"] == true)
                .map(|row| text(row, "item").to_string())
                .collect(),
            hurt: wounds.unwrap_or(""),
            states: statuses.clone(),
        });
        if !statuses.is_empty() {
            add(&name, "State", statuses);
        }
        let kit = said("items", Some("label"));
        if seats.len() == 1 && !kit.is_empty() {
            add(&name, "Carries", kit);
        }
        for foe in rows(journey, "foes") {
            let health = &foe["health"];
            let state = match (foe["down"] == true, foe["calm"] == true) {
                (true, _) => "down, out of the fight".to_string(),
                (_, true) => "stands down, no longer fighting".to_string(),
                _ if health.is_object() => {
                    format!("{} {}", text(health, "label"), health["current"])
                }
                _ => "still standing".to_string(),
            };
            add(text(foe, "name"), "Foe", state);
        }
        for row in rows(&desk, "tracks") {
            let now = format!("{} of {}", row["current"], row["maximum"]);
            add("", text(row, "label"), now);
        }
        let light = text(&journey["climate"], "label");
        add(
            "",
            if light.is_empty() { "" } else { "Around them" },
            light.into(),
        );
        let doc = json!({"zones": view["zone_meta"]});
        for pile in rows(&desk, "zones") {
            let open = piles::zone_meta(&doc, text(pile, "id"))
                .is_some_and(|zone| !piles::personal(zone) && piles::visible(zone, "", false));
            let cards: Vec<&str> = rows(pile, "cards")
                .map(|card| text(card, "label"))
                .filter(|label| !label.is_empty())
                .take(CARDS_NAMED)
                .collect();
            if open && pile["cards"].is_array() {
                let now = match cards.is_empty() {
                    true => "empty".to_string(),
                    false => cards.join("; "),
                };
                add("", text(pile, "label"), now);
            }
        }
    }
    (out, looks)
}

/// What changed between two readings, in words.
fn changes(before: &[Standing], after: &[Standing]) -> Vec<String> {
    after
        .iter()
        .filter_map(|row| {
            let old = before
                .iter()
                .find(|old| old.who == row.who && old.label == row.label);
            let what = match (row.who.as_str(), row.label.as_str()) {
                ("", label) => label.to_string(),
                (who, "Foe") => who.to_string(),
                (who, label) => format!("{who}'s {label}"),
            };
            match old {
                Some(old) if old.now == row.now => None,
                // A blow that fells a foe found it standing.
                Some(old) if row.label == "Foe" && row.now.starts_with("down") => {
                    Some(format!("{what}: was {}, now {}", old.now, row.now))
                }
                Some(old) => Some(format!("{what}: {}, was {}", row.now, old.now)),
                None => Some(format!("{what}: {}", row.now)),
            }
        })
        .collect()
}

/// What the dice came to, in a line: "Total 11 with +3 · against 10", or the symbols they show.
pub(crate) fn roll_words(roll: &Value) -> String {
    if roll["total"].is_null() {
        let mut found: Vec<(String, i64)> = Vec::new();
        for (name, count) in roll["dice"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|die| die["shows"].as_object())
            .flatten()
        {
            let count = count.as_i64().unwrap_or(0);
            match found.iter_mut().find(|row| row.0 == *name) {
                Some(row) => row.1 += count,
                None => found.push((name.clone(), count)),
            }
        }
        let shown: Vec<String> = found
            .iter()
            .map(|(name, n)| format!("{name} {n}"))
            .collect();
        return if shown.is_empty() {
            "Nothing shows.".into()
        } else {
            shown.join(" · ")
        };
    }
    let total = roll["total"].as_i64().unwrap_or(0);
    let mut words = match (roll["counts"] == json!(true), total) {
        (true, 1) => "1 success".to_string(),
        (true, _) => format!("{total} successes"),
        _ => format!("Total {total}"),
    };
    if let Some(bonus) = roll["bonus"].as_i64() {
        words.push_str(&format!(" with {bonus:+}"));
    }
    if let Some(against) = roll["against"].as_i64() {
        words.push_str(&format!(" · against {against}"));
    }
    words
}

/// The dice of one command that everybody at the table may see.
fn open_rolls<'a>(saved: &'a Value, applied: &Value, alone: bool) -> Vec<&'a Value> {
    if applied["rolled"].as_array().is_none_or(Vec::is_empty) {
        return Vec::new();
    }
    rows(&saved["last_rolls"], "rolls")
        .filter(|roll| match roll["visibility"].as_str() {
            Some("gm") => false,
            Some("owner" | "selected") => alone,
            _ => true,
        })
        .collect()
}

/// Whether a roll came to less than it was against.
fn fell_short(roll: &Value) -> bool {
    let number = |key: &str| roll[key].as_i64();
    matches!((number("total"), number("against")), (Some(total), Some(against)) if total < against)
}

/// The words an author wrote for what a rule just did, which the table reads,
/// after any sealed answers that it opened.
pub(crate) fn told(campaign: &Value, applied: &Value, said: usize) -> Vec<String> {
    let clock = crate::timers::told(applied, said, |seat| seat_name(campaign, seat));
    let seen = crate::table_talk::lines(applied, said, |seat| seat_name(campaign, seat));
    let opened = crate::commitments::told(applied, said, |seat| seat_name(campaign, seat));
    let said = rows(applied, "events")
        .skip(said)
        .filter(|event| event["id"] == "say" && event["for"] == "narrative")
        .map(|event| text(&event["payload"], "text").trim().to_string())
        .filter(|words| !words.is_empty());
    clock
        .into_iter()
        .chain(seen)
        .chain(opened)
        .chain(said)
        .collect()
}

fn open_question(campaign: &Value) -> &Value {
    let pending = &campaign["pending"];
    [&pending["session"]["pause"], &pending["pause"]]
        .into_iter()
        .find(|pause| pause.is_object())
        .unwrap_or(&Value::Null)
}

/// Whether this answers a question that a rule put to named seats. The others see
/// at most that it was answered, so what was answered is not repeated either.
fn in_private(campaign: &Value, command: &Value) -> bool {
    // The table itself says what a clock did.
    command["type"] == "clock"
        || (command["type"] == "answer"
            && (crate::questions::waits_for(open_question(campaign), "").is_some()
                || open_question(campaign)["tell"] == true))
}

/// What a command did, by its name on the desk.
fn done(before: &Value, command: &Value) -> (String, String) {
    if command["type"] == "answer" {
        let pause = open_question(before);
        let choice = &command["choice"];
        let label = rows(pause, "options")
            .find(|row| row["id"] == choice["option"])
            .map_or("", |row| text(row, "label"));
        let words = if label.is_empty() {
            text(choice, "text")
        } else {
            label
        };
        return (words.to_string(), String::new());
    }
    if command["type"] == "end_turn" {
        return ("End turn".into(), String::new());
    }
    let doc = seat_view::document_of(before);
    let rule = rows(&doc, "procedures").find(|row| row["id"] == command["procedure"]);
    let Some(rule) = rule else {
        return Default::default();
    };
    (
        text(rule, "label").to_string(),
        offers::spoken_to(rule).unwrap_or("").to_string(),
    )
}

/// Whether a table's actions are done in the open. The buttons of an adventure
/// are. In a game of the table's own rules one may be a secret, such as a vote.
fn in_the_open(campaign: &Value) -> bool {
    let journeys = |doc: &Value| !doc["journeys"].is_null();
    scenario_play::seats(campaign).len() == 1
        || journeys(&campaign["document"])
        || journeys(&campaign["session"]["document"])
}

/// The name of a foe or a person, or of a seat.
fn named(campaign: &Value, id: &str) -> String {
    let here = text(campaign, "current_location");
    let foe = scenario_play::foes_at(campaign, here)
        .into_iter()
        .find(|(row, _)| text(row, "id") == id)
        .map(|(row, _)| text(&row, "name").to_string());
    foe.unwrap_or_else(|| seat_name(campaign, id))
}

/// Remember what a press did, in words every seat may hear. `at` is how much of
/// the transcript came before it, and `heard` how much of a rule that still runs did. A `typed` one was already said to the table.
/// Returns what was done and what its dice came to, in a line.
pub(crate) fn remember_press(
    before: &Value,
    saved: &mut Value,
    command: &Value,
    applied: &Value,
    (at, heard): (usize, usize),
    typed: bool,
) -> String {
    if !saved["scenario"].is_object() {
        return String::new();
    }
    let mut entry = json!({"at": at, "place": before["current_location"]});
    let who = seat_name(before, text(command, "actor"));
    let alone = scenario_play::seats(before).len() == 1;
    if (typed || in_the_open(before)) && !in_private(before, command) {
        let (label, with) = done(before, command);
        entry["who"] = json!(who);
        entry["did"] = json!(label);
        entry["with"] = json!(with);
        let target = text(command, "target");
        if !target.is_empty() {
            let here = scenario_play::foes_at(before, text(before, "current_location"));
            entry["target"] = json!(named(before, target));
            entry["at_foe"] = json!(here.iter().any(|(row, _)| text(row, "id") == target));
        }
    }
    // A roll with the name of its own button does not say the name again.
    let again = format!("{}: ", text(&entry, "did"));
    // Whose dice they were goes with them, for a foe may answer in the same press.
    let actor = text(command, "actor");
    let (mut rolls, mut own, mut theirs) = (Vec::new(), Vec::new(), Vec::new());
    let mut last = "";
    for roll in open_rolls(saved, applied, alone) {
        let label = text(roll, "label");
        let gap = if label.is_empty() { "" } else { ": " };
        let words = format!("{label}{gap}{}", roll_words(roll));
        let words = words.strip_prefix(&again).unwrap_or(&words).to_string();
        let short = fell_short(roll);
        let beat = !short && !roll["against"].is_null();
        // What a foe's blow does is rolled after it, with nothing to beat, and the
        // table saves that die as the player's.
        let follows = last != actor && !last.is_empty() && roll["against"].is_null();
        let owner = if follows { last } else { text(roll, "owner") };
        // A blow that missed does nothing, so no such die comes after it.
        last = if fell_short(roll) { actor } else { owner };
        match owner {
            owner if !owner.is_empty() && owner != actor => theirs.push(json!({
                "who": named(before, owner), "roll": words, "short": short, "beat": beat})),
            _ => own.push(json!({"roll": words, "short": short})),
        }
        rolls.push(words);
    }
    entry["rolls"] = json!(rolls);
    entry["own_rolls"] = json!(own);
    entry["their_rolls"] = json!(theirs);
    entry["changes"] = json!(changes(&standings(before), &standings(saved)));
    entry["foes"] = json!(rows(applied, "events")
        .skip(heard)
        .filter(|event| event["id"] == "foe_move")
        .map(|event| {
            let foe = named(before, text(&event["payload"], "actor"));
            format!("{foe}: {}", text(&event["payload"], "text"))
        })
        .collect::<Vec<_>>());
    entry["said"] = json!(told(before, applied, heard));
    let empty = |key: &str| entry[key].as_array().is_none_or(Vec::is_empty);
    if text(&entry, "did").is_empty() && ["rolls", "changes", "foes", "said"].into_iter().all(empty)
    {
        return String::new();
    }
    let line: Vec<String> = std::iter::once(deed(&entry))
        .chain(rows(&entry, "rolls").filter_map(|row| row.as_str().map(str::to_string)))
        .filter(|words| !words.is_empty())
        .collect();
    remember(saved, entry);
    line.join(" ")
}

/// What a seat did with a place, a thing or a feature, in a line.
pub(crate) fn handled(before: &Value, seat: &str, command: &Value, after: &Value) -> String {
    let who = seat_name(before, seat);
    let doc = scenario_play::document(before);
    let thing = |list: &str, id: &str| {
        rows(doc, list)
            .find(|row| text(row, "id") == id)
            .map_or(String::new(), |row| text(row, "name").to_string())
    };
    match text(command, "type") {
        "move" => format!(
            "The party goes to {}.",
            scenario_play::place_name(after, text(after, "current_location"))
        ),
        "examine" => {
            let feature = scenario_play::place(before, text(before, "current_location"))
                .into_iter()
                .flat_map(|place| rows(place, "features"))
                .find(|row| row["id"] == command["feature"])
                .map_or(String::new(), |row| text(row, "name").to_string());
            format!("{who} looks closely at {feature}.")
        }
        "take" => format!("{who} takes {}.", thing("items", text(command, "item"))),
        "read" => format!("{who} reads {}.", thing("items", text(command, "item"))),
        _ => String::new(),
    }
}

/// Remember that the party went somewhere.
pub(crate) fn remember_move(before: &Value, saved: &mut Value, at: usize) {
    let (from, to) = (
        text(before, "current_location"),
        text(saved, "current_location"),
    );
    if from == to || !saved["scenario"].is_object() {
        return;
    }
    let entry = json!({
        "at": at, "place": to, "moved": true,
        "from": scenario_play::place_name(before, from),
        "to": scenario_play::place_name(before, to),
    });
    remember(saved, entry);
}

fn remember(saved: &mut Value, entry: Value) {
    let mut kept = saved["lately"].as_array().cloned().unwrap_or_default();
    kept.push(entry);
    let old = kept.len().saturating_sub(REMEMBERED);
    saved["lately"] = json!(kept.split_off(old));
}

/// The deeds a table remembers since it held `count` of them, the last being
/// `last`. A full memory drops its oldest, so the count alone cannot tell.
pub(crate) fn newer<'a>(campaign: &'a Value, count: usize, last: Option<&Value>) -> Vec<&'a Value> {
    let rows: Vec<&Value> = lately(campaign).collect();
    let from = match last {
        Some(last) => rows
            .iter()
            .rposition(|row| *row == last)
            .map_or(0, |at| at + 1),
        None => count,
    };
    rows[from..].to_vec()
}

/// The latest things done at a table, oldest first.
pub(crate) fn lately(campaign: &Value) -> impl DoubleEndedIterator<Item = &Value> {
    campaign["lately"].as_array().into_iter().flatten()
}

/// Who did what, without what came of it: "Ada: Attack, at Guard Halven".
pub(crate) fn deed(entry: &Value) -> String {
    if entry["moved"] == true {
        return format!("The party goes to {}.", text(entry, "to"));
    }
    let (who, did) = (text(entry, "who"), text(entry, "did"));
    if did.is_empty() {
        return String::new();
    }
    match text(entry, "target") {
        "" => format!("{who}: {did}."),
        target => format!("{who}: {did}, at {target}."),
    }
}

/// The author's words that a deed showed the table.
pub(crate) fn said(entry: &Value) -> impl Iterator<Item = String> + '_ {
    rows(entry, "said").filter_map(|row| row.as_str().map(str::to_string))
}

/// What one person has told the players here, in the author's own words.
pub(crate) fn said_by(campaign: &Value, person: &str) -> Vec<String> {
    lately(campaign)
        .filter(|entry| text(entry, "with") == person)
        .flat_map(said)
        .collect()
}

/// Said of a roll that came to too little. A model reads the two numbers wrong.
pub(crate) const FAILED: &str = "That is too low, so the attempt FAILED.";

/// One thing that happened, whole, for the GM's model.
pub(crate) fn happened(entry: &Value) -> String {
    let mut out = vec![deed(entry)];
    let (who, target) = (text(entry, "who"), text(entry, "target"));
    let changed = |name: &str| {
        rows(entry, "changes").any(|row| row.as_str().is_some_and(|row| row.starts_with(name)))
    };
    let at_foe = entry["at_foe"] == true;
    for roll in rows(entry, "own_rolls") {
        out.push(format!("{}.", text(roll, "roll")));
        if roll["short"] == true {
            out.push(FAILED.into());
        }
    }
    // A model may take a hit for a miss. Someone talked round was not hit.
    let hurt = |row: &str| row.starts_with(target) && !row.contains("stands down");
    let rolled = rows(entry, "rolls").next().is_some();
    if at_foe && rolled && rows(entry, "changes").filter_map(Value::as_str).any(hurt) {
        out.push(format!("{who} HIT {target}."));
    }
    let foes: Vec<&str> = rows(entry, "foes").filter_map(Value::as_str).collect();
    out.extend(foes.iter().map(|row| format!("{row}.")));
    for roll in rows(entry, "their_rolls") {
        let foe = text(roll, "who");
        out.push(format!("{foe} rolls: {}.", text(roll, "roll")));
        if roll["short"] == true {
            out.push(format!("That is too low, so {foe} FAILED."));
        } else if roll["beat"] == true && changed(who) {
            out.push(format!("{foe} HIT {who}."));
        }
    }
    out.extend(rows(entry, "changes").filter_map(|row| Some(format!("{}.", row.as_str()?))));
    out.retain(|words| !words.is_empty());
    if at_foe && foes.is_empty() {
        out.push(format!("{target} did NOT strike back at {who}."));
    }
    if !who.is_empty() && !changed(who) {
        let mut names: Vec<&str> = foes
            .iter()
            .filter_map(|row| Some(row.split_once(": ")?.0))
            .collect();
        names.dedup();
        out.extend(names.iter().map(|foe| format!("{foe} did NOT hit {who}.")));
    }
    // A model takes a total that missed for a hit unless it is told so.
    if !target.is_empty() && !changed(target) {
        let nothing = rows(entry, "rolls").next();
        let nothing = nothing.map_or("", |_| " It did nothing to them.");
        out.push(format!("{target} is as before.{nothing}"));
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wounds_are_seen_and_not_counted() {
        let seen = |now| hurt(now, 10, 0);
        assert_eq!(
            [seen(10), seen(6), seen(5), seen(0)],
            ["not hurt", "a little hurt", "badly hurt", "down"]
        );
        assert_eq!(hurt(4, 0, 0), "");
    }

    #[test]
    fn only_what_is_equipped_is_on_show() {
        let document = json!({"journeys": {
            "slots": [{"id": "grip", "label": "In hand"}],
            "items": [{"id": "bar", "slot": "grip"}, {"id": "lamp", "slot": "grip"}, {"id": "note"}]}});
        let journey = json!({"items": [
            {"item": "bar", "label": "Crowbar", "worn": true},
            {"item": "lamp", "label": "Lamp", "worn": false},
            {"item": "note", "label": "A letter", "worn": false}]});
        assert_eq!(
            gear(&document, &journey),
            [("In hand".to_string(), vec!["Crowbar".to_string()])]
        );
        // Empty hands are told as empty.
        let bare = gear(&document, &json!({"items": []}));
        assert_eq!(bare, [("In hand".to_string(), Vec::new())]);
        assert_eq!(on_show(&bare[0].1), "nothing");
    }

    #[test]
    fn a_roll_that_came_to_too_little_is_told_as_a_failure() {
        let short = |total: i64| fell_short(&json!({"total": total, "against": 14}));
        let rolled = |total: i64| {
            happened(&json!({
                "who": "Vessa", "did": "Attack", "target": "Ashward", "at_foe": true,
                "rolls": [format!("Total {total}")],
                "own_rolls": [{"roll": format!("Total {total}"), "short": short(total)}],
                "changes": []}))
        };
        let missed = rolled(5);
        assert!(missed.contains(FAILED), "{missed}");
        assert!(missed.contains("Ashward did NOT strike back at Vessa."));
        assert!(
            missed.ends_with("Ashward is as before. It did nothing to them."),
            "{missed}"
        );
        assert!(!rolled(14).contains(FAILED));
        // A roll with nothing to beat neither fails nor succeeds.
        assert!(!fell_short(&json!({"total": 5})));
    }

    #[test]
    fn an_answer_to_named_seats_is_not_repeated_to_the_table() {
        let command = json!({"type": "answer", "actor": "bo", "choice": {"text": "42"}});
        let lately = |pause: Value| {
            let before = json!({"scenario": {}, "document": {"journeys": {}},
                "pending": {"session": {"pause": pause}}});
            let mut saved = before.clone();
            remember_press(&before, &mut saved, &command, &json!({}), (0, 0), false);
            saved["lately"].to_string()
        };
        let asked = json!({"chosen": true, "participants": ["bo", "cy"], "answers": {}});
        assert!(!lately(asked).contains("42"));
        // What a player says of their own action still is.
        assert!(lately(json!({"options": []})).contains("42"));
    }

    #[test]
    fn a_foe_that_falls_was_standing_before() {
        let foe = |now: &str| {
            [Standing {
                who: "Ashward".into(),
                label: "Foe".into(),
                now: now.into(),
            }]
        };
        assert_eq!(
            changes(&foe("Health 3"), &foe("down, out of the fight")),
            ["Ashward: was Health 3, now down, out of the fight"]
        );
    }

    #[test]
    fn a_foe_that_misses_is_told_apart_from_the_blow_it_answers() {
        let told = happened(&json!({
            "who": "Vessa", "did": "Attack", "target": "Ashward", "at_foe": true,
            "rolls": ["Total 15 · against 13", "Total 5 · against 12"],
            "own_rolls": [{"roll": "Total 15 · against 13", "short": false}],
            "their_rolls": [{"who": "Ashward", "roll": "Total 5 · against 12", "short": true}],
            "foes": ["Ashward: Strikes back"],
            "changes": ["Ashward: Health 8, was Health 14"]}));
        assert_eq!(
            told,
            "Vessa: Attack, at Ashward. Total 15 · against 13. Vessa HIT Ashward. Ashward: Strikes back. \
             Ashward rolls: Total 5 · against 12. That is too low, so Ashward FAILED. \
             Ashward: Health 8, was Health 14. Ashward did NOT hit Vessa."
        );
    }
}
