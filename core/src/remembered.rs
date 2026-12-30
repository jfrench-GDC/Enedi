//! What each character saw and heard at a table: who was there for each thing
//! that was done or said.
//!
//! The campaign keeps only its latest deeds, and its transcript does not say who
//! was in earshot. Here every deed and every line is one row, with the ids of all
//! who stood in that place. The rows lie under the campaign's `memories`, and are
//! kept and saved beside the table's state ([`crate::past_commands`]).

use serde_json::{json, Map, Value};

use crate::scenario_play;
use crate::table_facts::newer;
use crate::table_facts::{self, seat_name};

pub(crate) const MEMORIES: &str = "memories";

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

/// Everyone who is in `place`: the people there, and the players when it is where
/// the party stands.
fn present(campaign: &Value, place: &str) -> Vec<String> {
    let people = scenario_play::people_at(campaign, place)
        .into_iter()
        .map(|row| text(row, "id").to_string());
    let seats = match text(campaign, "current_location") == place {
        true => scenario_play::seats(campaign),
        false => Vec::new(),
    };
    people.chain(seats).collect()
}

/// What a deed looks like to someone who stands by, without a die or a count.
fn witnessed(campaign: &Value, entry: &Value) -> String {
    let mut out = vec![table_facts::deed(entry)];
    let short = |key: &str| {
        let rolls = entry[key].as_array().into_iter().flatten();
        rolls.filter(|roll| roll["short"] == true)
    };
    if short("own_rolls").next().is_some() {
        out.push("It failed.".into());
    }
    let foes = entry["foes"].as_array().into_iter().flatten();
    out.extend(foes.filter_map(|row| Some(format!("{}.", row.as_str()?.trim_end_matches('.')))));
    out.extend(short("their_rolls").map(|roll| format!("{} failed.", text(roll, "who"))));
    let with = text(entry, "with");
    let person = scenario_play::people_at(campaign, text(entry, "place"))
        .into_iter()
        .find(|row| !with.is_empty() && text(row, "id") == with);
    if let Some(person) = person {
        out.extend(
            table_facts::said(entry).map(|words| format!("{}: {words}", text(person, "name"))),
        );
    }
    out.retain(|words| !words.is_empty());
    out.join(" ")
}

/// The words of one transcript line that were spoken aloud in `place`. What the
/// GM tells the table is for the players, except where a person speaks in it.
fn spoken(campaign: &Value, row: &Value, place: &str) -> String {
    match text(row, "role") {
        "gm" | "npc" => {
            let people = scenario_play::people_at(campaign, place);
            let says = |line: &&str| {
                people.iter().any(|person| {
                    let name = text(person, "name");
                    !name.is_empty()
                        && line
                            .trim_start()
                            .strip_prefix(name)
                            .is_some_and(|rest| rest.trim_start().starts_with(':'))
                })
            };
            let lines: Vec<&str> = text(row, "text").lines().filter(says).collect();
            lines.join(" ")
        }
        "" if !text(row, "seat").is_empty() => {
            let who = seat_name(campaign, text(row, "seat"));
            format!("{who}: {}", text(row, "text"))
        }
        _ => String::new(),
    }
}

/// Add to `next` what happened at campaign `id` since `state`, for those who were
/// there. A campaign that did not go on from `state` gets nothing.
pub(crate) fn keep(state: &Value, next: &mut Value, id: &str) {
    let (before, after) = (&state["campaigns"][id], &next["campaigns"][id]);
    if !before["scenario"].is_object() || !after["scenario"].is_object() {
        return;
    }
    let lines = |table: &Value| table["transcript"].as_array().cloned().unwrap_or_default();
    let (old, new) = (lines(state), lines(next));
    let last = table_facts::lately(before).next_back();
    let goes_on = before["scenario"]["id"] == after["scenario"]["id"]
        && new.starts_with(&old)
        && last.is_none_or(|last| table_facts::lately(after).any(|row| row == last));
    if !goes_on {
        return;
    }
    let (from, here) = (
        text(before, "current_location"),
        text(after, "current_location"),
    );
    let mut rows: Vec<(Vec<String>, &str, String)> = Vec::new();
    for entry in newer(after, 0, last) {
        let (place, mut who) = match entry["moved"] == true {
            // Those who are left behind see them go.
            true => (here, present(before, from)),
            false => (text(entry, "place"), present(before, text(entry, "place"))),
        };
        who.extend(present(after, place));
        rows.push((who, place, witnessed(before, entry)));
    }
    for line in &new[old.len()..] {
        rows.push((present(after, here), here, spoken(after, line, here)));
    }
    rows.retain(|(who, place, words)| !who.is_empty() && !place.is_empty() && !words.is_empty());
    if rows.is_empty() {
        return;
    }
    let mut kept: Map<String, Value> = after[MEMORIES].as_object().cloned().unwrap_or_default();
    let seq = |row: &Value| row["seq"].as_u64().unwrap_or(0);
    let mut at = kept.values().map(seq).max().unwrap_or(0);
    for (mut who, place, words) in rows {
        at += 1;
        who.sort();
        who.dedup();
        let row = json!({"seq": at, "place": place, "who": who, "words": words});
        kept.insert(format!("m{at}"), row);
    }
    next["campaigns"][id][MEMORIES] = Value::Object(kept);
}

/// The rows a campaign holds, oldest first.
pub(crate) fn of(campaign: &Value) -> Vec<&Value> {
    let mut rows: Vec<&Value> = campaign[MEMORIES]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(_, row)| row)
        .collect();
    rows.sort_by_key(|row| row["seq"].as_u64());
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(place: &str) -> Value {
        json!({"transcript": [], "campaigns": {"t": {
            "current_location": place, "seats": ["ada"],
            "scenario": {"id": "s", "party": [{"id": "ada", "name": "Ada"}],
                "locations": [{"id": "square", "name": "The Square"}, {"id": "mill", "name": "The Mill"}],
                "npcs": [
                    {"id": "mara", "name": "Mara", "location": "square"},
                    {"id": "miller", "name": "The Miller", "location": "mill"}]}}}})
    }

    fn words<'a>(state: &'a Value, who: &str) -> Vec<&'a str> {
        of(&state["campaigns"]["t"])
            .into_iter()
            .filter(|row| row["who"].as_array().unwrap().contains(&json!(who)))
            .map(|row| text(row, "words"))
            .collect()
    }

    #[test]
    fn only_those_who_were_there_remember_it() {
        let state = table("square");
        let mut next = state.clone();
        next["transcript"] = json!([
            {"connection_id": "c", "seat": "ada", "text": "I hid the key."},
            {"connection_id": "c", "role": "gm", "text": "Rain falls.\nMara: \"I saw you.\""},
            {"connection_id": "c", "role": "system", "text": "Nobody moved."}]);
        keep(&state, &mut next, "t");
        let heard = ["Ada: I hid the key.", "Mara: \"I saw you.\""];
        assert_eq!(words(&next, "mara"), heard);
        assert_eq!(words(&next, "ada"), heard);
        assert!(words(&next, "miller").is_empty());

        // They leave. Both places see it, and what is said after stays in the mill.
        let mut moved = next.clone();
        let campaign = &mut moved["campaigns"]["t"];
        campaign["current_location"] = json!("mill");
        campaign["lately"] = json!([{"at": 3, "place": "mill", "moved": true,
            "from": "The Square", "to": "The Mill"}]);
        keep(&next, &mut moved, "t");
        let left = "The party goes to The Mill.";
        assert_eq!(words(&moved, "mara"), [heard[0], heard[1], left]);
        assert_eq!(words(&moved, "miller"), [left]);
        assert_eq!(of(&moved["campaigns"]["t"]).len(), 3);
    }

    #[test]
    fn a_try_that_fell_short_is_remembered_as_one() {
        let state = table("square");
        let mut next = state.clone();
        next["campaigns"]["t"]["lately"] = json!([{"at": 1, "place": "square", "who": "Ada",
            "label": "Climb", "own_rolls": [{"roll": "Total 5", "short": true}],
            "their_rolls": [{"who": "Rook", "roll": "Total 4", "short": true}]}]);
        keep(&state, &mut next, "t");
        let seen = words(&next, "mara");
        assert_eq!(seen.len(), 1);
        assert!(seen[0].ends_with("It failed. Rook failed."), "{seen:?}");
        assert!(!seen[0].contains("Total"), "{seen:?}");
    }

    #[test]
    fn another_campaign_on_the_table_brings_no_memory() {
        let mut state = table("square");
        state["transcript"] = json!([{"seat": "ada", "text": "Old words."}]);
        let mut next = table("mill");
        next["transcript"] = json!([{"seat": "ada", "text": "New words."}]);
        keep(&state, &mut next, "t");
        assert!(of(&next["campaigns"]["t"]).is_empty());
    }
}
