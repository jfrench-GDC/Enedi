//! What a table needs before the first turn: how many players, which variant,
//! who starts, and enough cards for every hand.
//!
//! An author writes this in `setup`. The opening deals themselves stay with the
//! card play, and each can say how many players or which variant it is for. A
//! table that the rules cannot serve is refused before anything is dealt.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::journeys::Journeys;

pub const SETUP_KEYS: [&str; 5] = ["players", "variants", "first", "groups", "modules"];
/// Who starts: whoever sits first, or anyone.
pub const FIRSTS: [&str; 2] = ["seat", "random"];
/// More players than any table seats. It bounds what a check has to try.
const MOST: u64 = 20;

fn rows<'a>(node: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    node[key].as_array().into_iter().flatten()
}

fn named(row: &Value) -> &str {
    let id = row["id"].as_str().unwrap_or("");
    row["label"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or(id)
}

/// The fewest and the most players, where the author says.
fn players(document: &Value) -> Option<(u64, u64)> {
    let held = &document["setup"]["players"];
    let least = held["min"].as_u64().unwrap_or(1).max(1);
    held.is_object()
        .then(|| (least, held["max"].as_u64().unwrap_or(MOST).max(least)))
}

/// The pile that cannot give what the opening takes from it, if there is one. This
/// deals with numbers alone, in the order that `journeys::state` deals the cards.
fn short(document: &Value, count: u64, variant: &str, modules: &[String]) -> Option<String> {
    let book: Journeys = serde_json::from_value(document["journeys"].clone()).ok()?;
    let is = |zone: &str, kind: fn(&Value) -> bool| {
        crate::piles::zone_meta(document, zone).is_some_and(kind)
    };
    let (personal, team) = (crate::piles::personal, crate::piles::of_team);
    let cards = book.cards.unwrap_or_default();
    let teams = rows(&document["table"], "teams").count() as u64;
    // A pile of one's own goes by the player, and a team's by the team.
    let holder = |zone: &str, seat: u64| match zone {
        zone if is(zone, personal) => seat,
        zone if is(zone, team) => seat % teams.max(1),
        _ => 0,
    };
    let mut piles: BTreeMap<(&str, u64), i64> = BTreeMap::new();
    for zone in rows(document, "zones") {
        let held = zone["initial"].as_array().map_or(0, Vec::len) as i64;
        let id = zone["id"].as_str().unwrap_or("");
        for seat in 0..count.max(1) {
            piles.insert((id, holder(id, seat)), held);
        }
    }
    for (from, into) in crate::modules::brings(document, modules) {
        let cards = piles.insert((from, 0), 0).unwrap_or(0);
        *piles.entry((into, 0)).or_default() += cards;
    }
    let mut deal = |seat: u64, whole: bool, teams: bool| -> Option<String> {
        for row in &cards.deals {
            let skips = teams != (is(&row.from, team) || is(&row.to, team))
                || whole == is(&row.to, personal)
                || (whole && is(&row.from, personal));
            if skips || !row.applies(count as usize, variant, modules) {
                continue;
            }
            let wants = row.count.max(0);
            let from = piles
                .entry((&row.from, holder(&row.from, seat)))
                .or_default();
            let takes = wants.min(*from);
            // What a player has in hand differs from one to the next, so only a
            // pile on the table can be found short.
            if takes < wants && !is(&row.from, personal) {
                return Some(row.from.clone());
            }
            *from -= takes;
            *piles.entry((&row.to, holder(&row.to, seat))).or_default() += takes;
        }
        None
    };
    let mut found = deal(0, true, false);
    for seat in 0..count {
        found = found.or_else(|| deal(seat, false, false));
        if teams > 0 && seat < teams {
            found = found.or_else(|| deal(seat, true, true));
        }
        if teams > 0 {
            found = found.or_else(|| deal(seat, false, true));
        }
    }
    found.map(|pile| {
        format!(
            "{} has {} cards at the start, and the opening deal runs out of them with {count} {}",
            crate::journeys::label(document, "zones", &pile),
            crate::piles::zone_meta(document, &pile)
                .and_then(|zone| zone["initial"].as_array())
                .map_or(0, Vec::len),
            if count == 1 { "player" } else { "players" },
        )
    })
}

/// Why this many players cannot deal this variant, trying each choice of modules.
fn short_for(document: &Value, count: u64, variant: &str) -> Option<String> {
    let names: Vec<String> = crate::modules::names(document)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    if names.is_empty() {
        return short(document, count, variant, &[]);
    }
    // Matches the bound `modules::faults` uses while an author writes.
    if names.len() > 10 {
        return None;
    }
    let mut why = None;
    let works = (0..1usize << names.len()).any(|picks| {
        let held: Vec<String> = names
            .iter()
            .enumerate()
            .filter(|(at, _)| picks >> at & 1 == 1)
            .map(|(_, id)| id.clone())
            .collect();
        if crate::modules::refuses(document, count, &held).is_some() {
            return false;
        }
        match short(document, count, variant, &held) {
            None => true,
            Some(text) => {
                why.get_or_insert(text);
                false
            }
        }
    });
    match works {
        true => None,
        false => why,
    }
}

/// Why this table cannot start, if it cannot.
pub fn refuses(
    document: &Value,
    count: usize,
    variant: &str,
    modules: &[String],
) -> Option<String> {
    let count = count as u64;
    if let Some((least, most)) = players(document).filter(|(a, b)| !(*a..=*b).contains(&count)) {
        let range = match least == most {
            true => format!("{least}"),
            false => format!("{least} to {most}"),
        };
        return Some(format!(
            "This game is for {range} players, and this table has {count}."
        ));
    }
    let known = rows(&document["setup"], "variants").any(|row| row["id"] == variant);
    if !variant.is_empty() && !known {
        return Some("The rules have no such variant. Choose another one.".into());
    }
    // A book from before this had a setup deals what it has, as it always did.
    if document["setup"].is_null() {
        return None;
    }
    let why = crate::modules::refuses(document, count, modules);
    why.or_else(|| short(document, count, variant, modules).map(|why| format!("{why}.")))
}

/// The seats in the order they play, where the rules let chance choose who
/// starts. It comes out the same each time, and stays when somebody leaves.
pub fn seated(document: &Value, seed: &str, seats: &[String]) -> Vec<String> {
    let mut seats = seats.to_vec();
    if document["setup"]["first"] == "random" {
        let lot = |seat: &String| Sha256::digest(format!("{seed}\u{1f}first\u{1f}{seat}"));
        if let Some(first) = (0..seats.len()).min_by_key(|at| lot(&seats[*at])) {
            seats.rotate_left(first);
        }
    }
    seats
}

/// What is wrong with the setup an author wrote, and where.
pub fn faults(document: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut fault = |at: String, text: &str| out.push((at, text.to_string()));
    let setup = &document["setup"];
    let mut variants = BTreeSet::from([""]);
    if !setup.is_null() && !setup.is_object() {
        fault("setup".into(), "say who can play and who starts");
    }
    for key in setup.as_object().into_iter().flatten().map(|(key, _)| key) {
        if !SETUP_KEYS.contains(&key.as_str()) {
            fault(format!("setup.{key}"), "the setup has no such field");
        }
    }
    for (index, row) in rows(setup, "variants").enumerate() {
        let id = row["id"].as_str().unwrap_or("").trim();
        if id.is_empty() || !variants.insert(id) {
            fault(
                format!("setup.variants.{index}.id"),
                "each variant needs an id of its own",
            );
        }
    }
    let first = &setup["first"];
    if !first.is_null() && !first.as_str().is_some_and(|first| FIRSTS.contains(&first)) {
        fault("setup.first".into(), "choose who starts");
    }
    let held = &setup["players"];
    let number = |key: &str| {
        held[key].is_null() || held[key].as_u64().is_some_and(|n| (1..=MOST).contains(&n))
    };
    let (min, max) = (held["min"].as_u64(), held["max"].as_u64());
    if !(held.is_null() || held.is_object())
        || !number("min")
        || !number("max")
        || min.zip(max).is_some_and(|(min, max)| min > max)
    {
        fault(
            "setup.players".into(),
            "choose the fewest and the most players, 1 to 20",
        );
        return out;
    }
    let deals = &document["journeys"]["cards"]["deals"];
    for (index, deal) in deals.as_array().into_iter().flatten().enumerate() {
        let at = format!("journeys.cards.deals.{index}");
        if !variants.contains(deal["variant"].as_str().unwrap_or("")) {
            fault(format!("{at}.variant"), "choose a variant this game has");
        }
        let (least, most) = (deal["least"].as_i64(), deal["most"].as_i64());
        if least.zip(most).is_some_and(|(least, most)| least > most) {
            fault(format!("{at}.most"), "no number of players fits this deal");
        }
    }
    let held = players(document);
    for (index, deal) in deals.as_array().into_iter().flatten().enumerate() {
        let id = deal["module"].as_str().unwrap_or("");
        if !id.is_empty()
            && !crate::modules::names(document)
                .iter()
                .any(|row| row.0 == id)
        {
            let at = format!("journeys.cards.deals.{index}.module");
            out.push((at, "choose a module this game has".into()));
        }
    }
    let (least, most) = held.unwrap_or((1, MOST));
    out.extend(crate::modules::faults(
        document,
        least..=most,
        held.is_none(),
        |count, modules| short(document, count, "", modules),
    ));
    if held.is_none() {
        return out;
    }
    let with_modules = rows(setup, "modules").next().is_some();
    for variant in variants {
        // The plain game with modules is already counted, choice by choice, above.
        if with_modules && variant.is_empty() {
            continue;
        }
        // The most players need the most cards, unless a deal is for fewer.
        let why = (least..=most).rev().find_map(|count| {
            if with_modules {
                short_for(document, count, variant)
            } else {
                short(document, count, variant, &[])
            }
        });
        if let Some(why) = why {
            out.push(("journeys.cards.deals".into(), why));
            break;
        }
    }
    out
}

/// What a page shows of the variants: each id with its name.
pub fn variants(document: &Value) -> Vec<(String, String)> {
    let rows = rows(&document["setup"], "variants");
    rows.filter_map(|row| Some((row["id"].as_str()?.to_string(), named(row).to_string())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn book() -> Value {
        json!({
            "presents": {"studio_piles": {"deck": "Deck"}},
            "zones": [{"id": "deck", "initial": ["a", "b", "c", "d", "e", "f", "g", "h"]},
                {"id": "hand", "owner": "personal"}, {"id": "box"}],
            "setup": {"players": {"min": 2, "max": 4}, "first": "random",
                "variants": [{"id": "quick", "label": "Quick"}]},
            "journeys": {"version": crate::journeys::VERSION, "cards": {"deals": [
                {"from": "deck", "to": "hand", "count": 3, "most": 2},
                {"from": "deck", "to": "hand", "count": 2, "least": 3},
                {"from": "deck", "to": "box", "count": 1, "variant": "quick", "most": 2}]}}
        })
    }

    #[test]
    fn a_table_the_rules_cannot_serve_is_refused() {
        let book = book();
        assert_eq!(refuses(&book, 2, "", &[]), None);
        assert_eq!(refuses(&book, 4, "", &[]), None);
        assert_eq!(refuses(&book, 2, "quick", &[]), None);
        let why = refuses(&book, 1, "", &[]).unwrap();
        assert_eq!(
            why,
            "This game is for 2 to 4 players, and this table has 1."
        );
        assert!(refuses(&book, 2, "slow", &[])
            .unwrap()
            .contains("no such variant"));
        assert!(faults(&book).is_empty(), "{:?}", faults(&book));
    }

    #[test]
    fn a_deal_that_runs_out_is_found_before_anybody_plays() {
        let mut book = book();
        book["journeys"]["cards"]["deals"][1]["count"] = json!(3);
        let why = refuses(&book, 4, "", &[]).unwrap();
        assert!(why.starts_with("Deck has 8 cards"), "{why}");
        assert_eq!(faults(&book).len(), 1);
        // A table of two is not touched by what four would need.
        assert_eq!(refuses(&book, 2, "", &[]), None);
        book["setup"]["players"] = json!({"min": 5, "max": 2});
        book["setup"]["first"] = json!("tallest");
        let at: Vec<String> = faults(&book).into_iter().map(|(at, _)| at).collect();
        assert_eq!(at, ["setup.first", "setup.players"]);
    }

    #[test]
    fn a_team_s_pile_is_dealt_once_for_each_team() {
        let mut book = book();
        book["table"] = json!({"teams": [{"id": "red"}, {"id": "blue"}], "team_by": "order"});
        book["zones"][2]["owner"] = json!("team");
        let deals = |list: Value| {
            let mut book = book.clone();
            book["journeys"]["cards"]["deals"] = list;
            [2, 3, 4].map(|count| refuses(&book, count, "", &[]).is_none())
        };
        let to_box = |count: i64| json!({"from": "deck", "to": "box", "count": count});
        let out = |to: &str, count: i64| json!({"from": "box", "to": to, "count": count});
        // Two teams take four each, whatever the number of players.
        assert_eq!(deals(json!([to_box(4)])), [true; 3]);
        assert_eq!(deals(json!([to_box(5)])), [false; 3]);
        // A hand out of it is for one player, and the red team has two from three on.
        assert_eq!(
            deals(json!([to_box(4), out("hand", 4)])),
            [true, false, false]
        );
        // Given back to the middle, it is given once by each team.
        assert_eq!(deals(json!([to_box(4), out("deck", 4)])), [true; 3]);
        assert_eq!(deals(json!([to_box(4), out("deck", 5)])), [false; 3]);
        // What the first team gives back is there for the next one.
        assert_eq!(deals(json!([to_box(5), out("deck", 5)])), [true; 3]);
    }

    #[test]
    fn chance_chooses_who_starts_once() {
        let seats = ["ada", "bo", "cy"].map(str::to_string).to_vec();
        let book = book();
        let mut firsts = BTreeSet::new();
        for seed in 0..40 {
            let order = seated(&book, &seed.to_string(), &seats);
            assert_eq!(order, seated(&book, &seed.to_string(), &seats));
            firsts.insert(order[0].clone());
        }
        assert_eq!(firsts.len(), 3);
        assert_eq!(seated(&json!({}), "1", &seats), seats);
    }
}
