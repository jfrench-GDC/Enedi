//! Teams, roles, who plays which character, and who is still in the game.
//!
//! An author writes the teams and roles in `table`, and says how each character
//! comes by one: round the table, by chance, or by a rule later on. A `seat`
//! step changes it in play. What holds now is kept with the seating, so a
//! character can change hands without changing whose it is.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

pub const TABLE_KEYS: [&str; 6] = ["teams", "team_by", "roles", "role_by", "each", "stand_in"];
/// How teams and roles are given out when a game starts.
pub const BY: [&str; 2] = ["order", "random"];
/// Who may play for a character whose own player is away.
pub const STAND_INS: [&str; 2] = ["team", "anyone"];
/// What a `seat` step can do.
pub const DOES: [&str; 8] = [
    "out", "back", "team", "role", "show", "give", "take", "return",
];
/// A pile of this owner is one for each team.
pub const TEAM: &str = "team";
/// Why a character that has left the game can do nothing.
pub const OUT: &str = "You are out of the game";
/// What is kept of this beside the order and the turn.
pub const KEPT: [&str; 6] = [
    "out",
    "team",
    "role",
    "shown",
    "control",
    crate::opponents::KEPT,
];

fn rows<'a>(node: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    node[key].as_array().into_iter().flatten()
}

fn id(row: &Value) -> &str {
    row["id"].as_str().unwrap_or("")
}

fn has(list: &Value, seat: &str) -> bool {
    list.as_array()
        .is_some_and(|list| list.iter().any(|name| name == seat))
}

/// Whether this book says anything about who sits here.
pub fn used(document: &Value) -> bool {
    document["table"].is_object()
}

/// Whether a character is still in the game.
pub fn plays_on(seating: &Value, seat: &str) -> bool {
    !has(&seating["out"], seat)
}

/// The characters that are out of the game, in the order they left it.
pub fn out(seating: &Value) -> Vec<String> {
    let rows = seating["out"].as_array().into_iter().flatten();
    rows.filter_map(Value::as_str).map(str::to_string).collect()
}

/// Whoever plays a character now: another one's player, or its own.
pub fn player<'a>(seating: &'a Value, seat: &'a str) -> &'a str {
    seating["control"][seat].as_str().unwrap_or(seat)
}

fn lot(seed: &str, what: &str, seat: &str) -> impl Ord {
    Sha256::digest(format!("{seed}\u{1f}{what}\u{1f}{seat}"))
}

/// Give out what nobody has been given yet. `pool` is what there is, in order.
fn give_out(held: &mut Value, pool: &[String], by: &str, seed: &str, what: &str, seats: &[String]) {
    if pool.is_empty() || !BY.contains(&by) || !held.is_null() {
        return;
    }
    let mut seats = seats.to_vec();
    if by == "random" {
        seats.sort_by_cached_key(|seat| lot(seed, what, seat));
    }
    *held = json!({});
    for (at, seat) in seats.iter().enumerate() {
        // Teams go round the table. Roles run out, and the last one is for the rest.
        let at = match what {
            "team" => at % pool.len(),
            _ => at.min(pool.len() - 1),
        };
        held[seat] = json!(pool[at]);
    }
}

/// The seating of a table with these characters: what is kept, and what the book
/// gives out at the start. Nothing is given twice.
pub fn start(document: &Value, seating: &mut Value, seed: &str, seats: &[String]) {
    let table = &document["table"];
    if !used(document) || seats.is_empty() {
        return;
    }
    let by = |key: &str| table[key].as_str().unwrap_or("");
    let teams: Vec<String> = rows(table, "teams").map(|row| id(row).into()).collect();
    give_out(
        &mut seating["team"],
        &teams,
        by("team_by"),
        seed,
        "team",
        seats,
    );
    let roles: Vec<String> = rows(table, "roles")
        .flat_map(|row| {
            let count = row["count"].as_u64().unwrap_or(1).min(20) as usize;
            std::iter::repeat_n(id(row).to_string(), count)
        })
        .collect();
    give_out(
        &mut seating["role"],
        &roles,
        by("role_by"),
        seed,
        "role",
        seats,
    );
    let each = table["each"].as_u64().unwrap_or(1).max(1) as usize;
    if each > 1 && seating["control"].is_null() {
        seating["control"] = json!({});
        for group in seats.chunks(each) {
            for seat in &group[1..] {
                seating["control"][seat] = json!(group[0]);
            }
        }
    }
    if let Some(seating) = seating.as_object_mut() {
        seating.retain(|_, held| !held.is_null());
    }
}

/// Write into each pile that belongs to a team which seat shares which one.
pub fn mark_piles(document: &mut Value, seating: &Value) {
    for zone in document["zones"].as_array_mut().into_iter().flatten() {
        if zone["owner"] == TEAM {
            zone["of"] = match &seating["team"] {
                Value::Null => json!({}),
                teams => teams.clone(),
            };
        }
    }
}

/// Whether the player of `own` may act as another character: it is in their
/// hands, or whoever plays it is away and the book lets them stand in, one
/// player at a time. `held` is the seats the host keeps, and `here` tells
/// whether a connection is at the table.
pub fn may_play(
    campaign: &Value,
    held: &Map<String, Value>,
    here: impl Fn(&str) -> bool,
    own: &str,
    name: &str,
) -> bool {
    let seating = crate::seat_view::seating(campaign);
    if seating.is_null() {
        return false;
    }
    let sits = has(&seating["order"], name) || has(&seating["out"], name);
    if sits && player(&seating, name) == own {
        return true;
    }
    let team = &seating["team"];
    let table = [&campaign["document"], &campaign["session"]["document"]]
        .into_iter()
        .find(|document| used(document))
        .map_or(&Value::Null, |document| &document["table"]);
    let lets = |by: &str| match table["stand_in"].as_str() {
        Some("anyone") => true,
        Some("team") => !team[by].is_null() && team[by] == team[name],
        _ => false,
    };
    let sitting = |row: &Value| row["connection_id"].as_str().is_some_and(&here);
    let away = !held.get(player(&seating, name)).is_some_and(sitting);
    let taken = held
        .iter()
        .any(|(by, row)| by != own && row["plays"] == name && sitting(row) && lets(by));
    sits && away && !taken && lets(own)
}

/// Why a character's own player cannot act as it, while somebody else plays it.
pub fn in_hand(seat: &str) -> impl Fn(&Value) -> Option<String> + '_ {
    move |campaign| {
        let seating = crate::seat_view::seating(campaign);
        let by = seating["control"][seat].as_str().filter(|by| *by != seat)?;
        let name = |id: &str| {
            let row = rows(&campaign["scenario"], "party").find(|row| row["id"] == id);
            let name = row.and_then(|row| row["name"].as_str());
            name.filter(|name| !name.is_empty())
                .unwrap_or(id)
                .to_string()
        };
        Some(format!("{}'s player plays {} now", name(by), name(seat)))
    }
}

/// Do what a `seat` step says to one character, and give back the seating.
pub fn change(
    document: &Value,
    seating: &Value,
    step: &Value,
    seat: &str,
    other: &str,
) -> Result<Value, String> {
    let mut next = seating.as_object().cloned().unwrap_or_else(Map::new);
    let sits = |name: &str| has(&seating["order"], name) || has(&seating["out"], name);
    if !sits(seat) {
        return Err("Only a player's character can do that".into());
    }
    let mut put = |part: &str, value: Option<&str>| {
        let held = next.entry(part).or_insert_with(|| json!({}));
        if let Some(held) = held.as_object_mut() {
            match value {
                Some(value) => drop(held.insert(seat.into(), json!(value))),
                None => drop(held.remove(seat)),
            }
        }
    };
    let chosen = |list: &str, key: &str| {
        let id = step[key].as_str().unwrap_or("");
        let known = rows(&document["table"], list).any(|row| row["id"] == id);
        known.then(|| id.to_string())
    };
    match step["do"].as_str().unwrap_or("") {
        "team" => put(
            "team",
            Some(&chosen("teams", "team").ok_or("No such team")?),
        ),
        "role" => {
            put(
                "role",
                Some(&chosen("roles", "role").ok_or("No such role")?),
            );
            // A new role is a new secret.
            if let Some(shown) = next.get_mut("shown").and_then(Value::as_array_mut) {
                shown.retain(|name| name != seat);
            }
        }
        "give" | "take" => {
            if !sits(other) {
                return Err("Choose another player first".into());
            }
            // It goes to a person, who may be playing that other character for somebody.
            let holder = player(seating, other).to_string();
            put(
                "control",
                Some(holder.as_str()).filter(|name| *name != seat),
            );
        }
        "return" => put("control", None),
        does @ ("out" | "back" | "show") => {
            let part = if does == "show" { "shown" } else { "out" };
            let held = next.entry(part).or_insert_with(|| json!([]));
            if let Some(held) = held.as_array_mut() {
                held.retain(|name| name != seat);
                if does != "back" {
                    held.push(json!(seat));
                }
            }
        }
        _ => return Err("Choose what happens to the character".into()),
    }
    Ok(Value::Object(next))
}

/// What a book reads about the table, by name. Each is a number: how many, or
/// one for yes and none for no.
pub fn names(document: &Value) -> Vec<(String, String)> {
    let table = &document["table"];
    if !used(document) {
        return Vec::new();
    }
    let mut out = vec![(
        "seats.in".to_string(),
        "Players still in the game".to_string(),
    )];
    let label = |row: &Value| row["label"].as_str().unwrap_or(id(row)).to_string();
    for row in rows(table, "teams") {
        let (id, label) = (id(row), label(row));
        out.push((
            format!("seats.team.{id}"),
            format!("Players still in {label}"),
        ));
        out.push((format!("seat.team.{id}"), format!("Is in {label} (1 or 0)")));
        out.push((
            format!("aim.seat.team.{id}"),
            format!("The target is in {label} (1 or 0)"),
        ));
    }
    if rows(table, "teams").next().is_some() {
        let same = "The target is in the same team (1 or 0)";
        out.push(("aim.seat.mine".into(), same.into()));
    }
    for row in rows(table, "roles") {
        let (id, label) = (id(row), label(row));
        out.push((
            format!("seat.role.{id}"),
            format!("Is the {label} (1 or 0)"),
        ));
        out.push((
            format!("aim.seat.role.{id}"),
            format!("The target is the {label} (1 or 0)"),
        ));
    }
    out
}

/// Read one of those names for a character. `None` for any other name.
pub fn read(seating: &Value, name: &str, actor: &str, aim: &str) -> Option<i64> {
    let (seat, name) = match name.strip_prefix("aim.") {
        Some(name) => (aim, name),
        None => (actor, name),
    };
    let mut parts = name.splitn(3, '.');
    let (of, what, id) = (parts.next()?, parts.next()?, parts.next());
    let order = rows(seating, "order").filter_map(Value::as_str);
    match (of, what, id) {
        ("seats", "in", None) => Some(order.count() as i64),
        ("seats", TEAM, Some(id)) => {
            let team = |seat: &&str| seating["team"][*seat] == id;
            Some(order.filter(team).count() as i64)
        }
        ("seat", "mine", None) => {
            let team = &seating["team"][actor];
            Some(i64::from(!team.is_null() && *team == seating["team"][seat]))
        }
        ("seat", part @ ("team" | "role"), Some(id)) => Some(i64::from(seating[part][seat] == id)),
        _ => None,
    }
}

/// The seating as one character may know it: a secret role stays with whoever
/// has it until it is shown.
pub fn seen(document: &Value, seating: &Value, seat: &str) -> Value {
    let mut seating = seating.clone();
    let secret: BTreeSet<&str> = rows(&document["table"], "roles")
        .filter(|row| row["secret"] == true)
        .map(id)
        .collect();
    let shown = seating["shown"].clone();
    if let Some(roles) = seating["role"].as_object_mut() {
        roles.retain(|name, role| {
            name == seat || has(&shown, name) || !secret.contains(role.as_str().unwrap_or(""))
        });
    }
    seating
}

/// Take out the secret roles of others, wherever a seating stands.
pub fn hide(value: &mut Value, campaign: &Value, seat: &str) {
    let document = [&campaign["document"], &campaign["session"]["document"]];
    let Some(document) = document.into_iter().find(|document| used(document)) else {
        return;
    };
    fn walk(value: &mut Value, document: &Value, seat: &str) {
        match value {
            Value::Object(map) => {
                for (key, child) in map {
                    if key == "seating" {
                        *child = seen(document, child, seat);
                    } else {
                        walk(child, document, seat);
                    }
                }
            }
            Value::Array(rows) => rows.iter_mut().for_each(|row| walk(row, document, seat)),
            _ => {}
        }
    }
    walk(value, document, seat);
}

/// What the table shows about each character: its team, the role that is known,
/// whoever plays it, and whether it is out.
pub fn shown(document: &Value, seating: &Value, seat: &str) -> Vec<Value> {
    if !used(document) {
        return Vec::new();
    }
    let seen = seen(document, seating, seat);
    let label = |list: &str, id: &Value| {
        let row = rows(&document["table"], list).find(|row| row["id"] == *id);
        row.map_or(Value::Null, |row| match &row["label"] {
            Value::Null => row["id"].clone(),
            label => label.clone(),
        })
    };
    let all = rows(&seen, "order").chain(rows(&seen, "out"));
    all.filter_map(Value::as_str)
        .map(|name| {
            json!({
                "id": name,
                "team": label("teams", &seen["team"][name]),
                "role": label("roles", &seen["role"][name]),
                "player": player(&seen, name),
                "out": !plays_on(&seen, name),
            })
        })
        .collect()
}

/// What is wrong with the table an author wrote, and where.
pub fn faults(document: &Value) -> Vec<(String, &'static str)> {
    let mut out = Vec::new();
    let table = &document["table"];
    if !table.is_null() && !table.is_object() {
        out.push(("table".into(), "say which teams and roles there are"));
    }
    for (key, value) in table.as_object().into_iter().flatten() {
        let (at, known) = (format!("table.{key}"), value.as_str().unwrap_or(""));
        let fault = match key.as_str() {
            "teams" | "roles" => {
                let mut ids = BTreeSet::new();
                for (index, row) in rows(table, key).enumerate() {
                    if id(row).trim().is_empty() || id(row).contains('.') || !ids.insert(id(row)) {
                        out.push((format!("{at}.{index}.id"), "give each one an id of its own"));
                    }
                    let count = &row["count"];
                    if !count.is_null() && !(1..=20).contains(&count.as_u64().unwrap_or(0)) {
                        out.push((format!("{at}.{index}.count"), "choose 1 to 20"));
                    }
                }
                None
            }
            "team_by" | "role_by" if BY.contains(&known) => None,
            "stand_in" if STAND_INS.contains(&known) => None,
            "each" if (1..=8).contains(&value.as_u64().unwrap_or(0)) => None,
            "each" => Some("choose 1 to 8 characters for a player"),
            _ if TABLE_KEYS.contains(&key.as_str()) => Some("choose one of the ways listed"),
            _ => Some("the table has no such field"),
        };
        out.extend(fault.map(|text| (at, text)));
    }
    for (index, zone) in rows(document, "zones").enumerate() {
        if zone["owner"] == TEAM && rows(table, "teams").next().is_none() {
            out.push((format!("zones.{index}.owner"), "name the teams first"));
        }
    }
    out
}

/// What is wrong with the `seat` steps, and where.
pub fn step_faults(document: &Value) -> Vec<(String, &'static str)> {
    fn walk(document: &Value, steps: &Value, path: &str, out: &mut Vec<(String, &'static str)>) {
        for (index, step) in steps.as_array().into_iter().flatten().enumerate() {
            let at = format!("{path}.{index}");
            if step["op"] == "seat" {
                out.extend(step_fault(document, step).map(|text| (format!("{at}.do"), text)));
            }
            for key in ["steps", "then", "else"] {
                walk(document, &step[key], &format!("{at}.{key}"), out);
            }
        }
    }
    let mut out = Vec::new();
    for row in rows(document, "procedures") {
        let path = format!("procedures.{}.steps", id(row));
        walk(document, &row["steps"], &path, &mut out);
    }
    out
}

fn step_fault(document: &Value, step: &Value) -> Option<&'static str> {
    let table = &document["table"];
    let known = |list: &str, key: &str| rows(table, list).any(|row| row["id"] == step[key]);
    match step["do"].as_str().unwrap_or("") {
        "team" if !known("teams", "team") => Some("choose a team this game has"),
        "role" if !known("roles", "role") => Some("choose a role this game has"),
        does if !DOES.contains(&does) => Some("choose what happens to the character"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> Value {
        json!({"table": {
            "teams": [{"id": "red", "label": "Red"}, {"id": "blue", "label": "Blue"}], "team_by": "order",
            "roles": [{"id": "spy", "label": "Spy", "secret": true}, {"id": "guard", "label": "Guard", "count": 2}],
            "role_by": "random", "stand_in": "team"}})
    }

    fn sat(book: &Value, seed: &str) -> (Value, Vec<String>) {
        let seats = ["a", "b", "c", "d"].map(String::from).to_vec();
        let mut seating = json!({"order": seats});
        start(book, &mut seating, seed, &seats);
        (seating, seats)
    }

    #[test]
    fn teams_go_round_and_every_game_has_one_spy() {
        let book = book();
        assert!(faults(&book).is_empty(), "{:?}", faults(&book));
        let mut spies = BTreeSet::new();
        for seed in 0..40 {
            let (seating, seats) = sat(&book, &seed.to_string());
            assert_eq!(
                seating["team"],
                json!({"a": "red", "b": "blue", "c": "red", "d": "blue"})
            );
            let spy: Vec<&String> = seats
                .iter()
                .filter(|seat| read(&seating, "seat.role.spy", seat, "") == Some(1))
                .collect();
            assert_eq!(spy.len(), 1);
            spies.insert(spy[0].clone());
            let mut again = seating.clone();
            start(&book, &mut again, "other", &seats);
            assert_eq!(again, seating, "nothing is given twice");
        }
        assert_eq!(spies.len(), 4);
    }

    #[test]
    fn a_secret_role_is_known_to_its_own_player_until_it_is_shown() {
        let book = book();
        let (mut seating, _) = sat(&book, "1");
        seating["role"] = json!({"a": "spy", "b": "guard", "c": "guard", "d": "guard"});
        assert_eq!(seen(&book, &seating, "a")["role"]["a"], "spy");
        for seat in ["b", "c", "d"] {
            assert!(!seen(&book, &seating, seat).to_string().contains("spy"));
            assert!(!json!(shown(&book, &seating, seat))
                .to_string()
                .contains("Spy"));
        }
        // Leaving the game does not give it away.
        let gone = change(&book, &seating, &json!({"do": "out"}), "a", "").unwrap();
        assert!(!seen(&book, &gone, "b").to_string().contains("spy"));
        let show = json!({"op": "seat", "do": "show"});
        let after = change(&book, &seating, &show, "a", "").unwrap();
        assert_eq!(shown(&book, &after, "b")[0]["role"], "Spy");
    }

    #[test]
    fn nobody_stands_in_for_a_character_a_rule_gave_to_somebody() {
        let book = book();
        let (mut seating, _) = sat(&book, "1");
        let people = ["a", "b", "c", "d"].map(|seat| json!({"id": seat, "hp": 1}));
        let table = |seating: &Value| json!({"document": book, "seats": people, "session": {"seating": seating.clone()}});
        // Everyone sits at the table under their own name.
        let held = |stands: Option<&str>| {
            let row = |seat: &str| {
                let plays = (stands == Some(seat)).then_some("c");
                (
                    seat.to_string(),
                    json!({"connection_id": seat, "plays": plays}),
                )
            };
            ["a", "b", "c", "d"]
                .map(row)
                .into_iter()
                .collect::<Map<_, _>>()
        };
        let may = |seating: &Value, own, gone: &str| {
            may_play(&table(seating), &held(None), |who| who != gone, own, "c")
        };
        assert!(may(&seating, "a", "c"));
        assert!(!may(&seating, "b", "c"), "another team");

        // One player at a time, for as long as that one is there and may.
        let mut open = book.clone();
        open["table"]["stand_in"] = json!("anyone");
        let open =
            json!({"document": open, "seats": people, "session": {"seating": seating.clone()}});
        let beside = |campaign: &Value, own, by, gone: &[&str]| {
            let here = |who: &str| who != "c" && !gone.contains(&who);
            may_play(campaign, &held(Some(by)), here, own, "c")
        };
        assert!(beside(&open, "a", "a", &[]));
        assert!(!beside(&open, "a", "b", &[]), "b stands in already");
        assert!(beside(&open, "a", "b", &["b"]), "b has left");
        assert!(
            beside(&table(&seating), "a", "b", &[]),
            "b is on another team"
        );
        seating = change(&book, &seating, &json!({"do": "give"}), "c", "b").unwrap();
        assert!(may(&seating, "b", "c"));
        assert!(!may(&seating, "a", "c"), "it is in another player's hands");
        assert!(may(&seating, "a", "b"), "who is away as well");
    }

    #[test]
    fn a_team_s_pile_is_for_that_team_and_nobody_shares_one_without_a_team() {
        let mut book = json!({
            "zones": [{"id": "deck", "initial": ["a", "b", "c", "d", "e", "f"]},
                {"id": "stash", "owner": "team", "visibility": "owner"}],
            "table": {"teams": [{"id": "red", "label": "Red"}, {"id": "blue", "label": "Blue"}], "team_by": "order"},
            "journeys": {"version": crate::journeys::VERSION, "cards": {"deals": [
                {"from": "deck", "to": "stash", "count": 2}]}}
        });
        let people = ["a", "b", "c"].map(|seat| crate::journeys::desk::Person {
            id: seat.into(),
            kind: "pc".into(),
            ..Default::default()
        });
        let desk = crate::journeys::desk::Desk::new(&book, people.to_vec(), "1").unwrap();
        let dealt = desk.dealt().unwrap();
        let starts = &dealt["zones"][1]["starts"];
        assert_eq!(starts["a"].as_array().unwrap().len(), 2, "{dealt}");
        assert_eq!(starts["a"], starts["c"]);
        assert_ne!(starts["a"], starts["b"]);
        assert!(dealt["zones"][1]["initial"].is_null());

        mark_piles(
            &mut book,
            &json!({"team": {"a": "red", "b": "blue", "c": "red"}}),
        );
        let key = |seat| crate::piles::pile_key(&book, "stash", seat);
        assert_eq!(key("a"), key("c"));
        assert_eq!([key("x"), key("y")], ["x/stash", "y/stash"]);
        let held = json!({"team:red/stash": ["a"], "team:blue/stash": ["b"]});
        let seen = |seat| crate::piles::project_zones(&book, &held, seat, false).to_string();
        assert!(seen("a").contains("\"a\"") && !seen("a").contains("\"b\""));
        for nobody in ["", "x"] {
            let seen = seen(nobody);
            assert!(!seen.contains("\"a\"") && !seen.contains("\"b\""), "{seen}");
        }
    }

    #[test]
    fn one_player_can_have_several_characters() {
        let book = json!({"table": {"each": 2}});
        let (seating, seats) = sat(&book, "1");
        let players: Vec<&str> = seats.iter().map(|seat| player(&seating, seat)).collect();
        assert_eq!(players, ["a", "a", "c", "c"]);
        assert_eq!(read(&seating, "seats.in", "a", ""), Some(4));
    }

    #[test]
    fn a_character_changes_hands_and_leaves() {
        let book = book();
        let (seating, _) = sat(&book, "1");
        let does =
            |does: &str, seating: &Value| change(&book, seating, &json!({"do": does}), "b", "a");
        let given = does("give", &seating).unwrap();
        assert_eq!(player(&given, "b"), "a");
        assert_eq!(given["team"]["b"], "blue", "it stays in its own team");
        assert!(change(&book, &given, &json!({"do": "take"}), "b", "ghost").is_err());
        let back = does("return", &given).unwrap();
        assert_eq!(player(&back, "b"), "b");
        let out = does("out", &seating).unwrap();
        assert!(!plays_on(&out, "b"));
        assert!(plays_on(&does("back", &out).unwrap(), "b"));
        assert!(change(
            &book,
            &seating,
            &json!({"do": "team", "team": "green"}),
            "b",
            ""
        )
        .is_err());
    }
}
