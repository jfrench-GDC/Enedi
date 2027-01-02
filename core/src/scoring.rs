//! What each player scored, when the game is over, and who won.
//!
//! A book says all of it in `scoring`. Each line counts a number that a player
//! has and makes points of it: so many for each one, or a prize for having the
//! most. A line can have needs, can share a group of which only the best counts,
//! and can stay hidden until the end or for good. `endings` say when the game is
//! over, whether the others still get a turn, and what comes of it. The first
//! ending in the list decides where several are met by the same action. Players
//! level on points are parted by `ties`, one after another.
//!
//! This works on numbers that the rules have already read for every seat. A book
//! with no `scoring` plays as it always has.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

pub const KEYS: [&str; 6] = ["lines", "wins", "ties", "level", "endings", "series"];
pub const LINE_KEYS: [&str; 10] = [
    "id", "label", "count", "worth", "needs", "most", "fewest", "level", "group", "shown",
];
pub const TIE_KEYS: [&str; 3] = ["label", "count", "low"];
pub const NEED_KEYS: [&str; 3] = ["count", "is", "than"];
pub const ENDING_KEYS: [&str; 7] = ["id", "label", "needs", "who", "round", "last", "gives"];

/// How a need compares its number.
pub const COMPARES: [&str; 3] = ["at_least", "at_most", "exactly"];
/// What players level for a prize get: all of it, an equal part, or nothing.
pub const PRIZES: [&str; 3] = ["each", "share", "none"];
/// When other players see a line: once the game is over, or never.
pub const SHOWN: [&str; 2] = ["end", "secret"];
/// Who has to meet an ending's needs.
pub const MEETS: [&str; 2] = ["anyone", "everyone"];
/// What is still played once an ending is met.
pub const LAST: [&str; 3] = ["round", "again", "turn"];
/// What an ending comes to.
pub const GIVES: [&str; 6] = ["score", "won", "lost", "nobody", "those", "others"];

/// Where a session keeps the rounds played, a last round and the final score.
pub const KEPT: &str = "scorebook";

fn rows<'a>(node: &'a Value, key: &str) -> &'a [Value] {
    node[key].as_array().map_or(&[], Vec::as_slice)
}

fn words<'a>(node: &'a Value, key: &str) -> &'a str {
    node[key].as_str().unwrap_or("")
}

fn named(row: &Value) -> &str {
    let label = words(row, "label").trim();
    if label.is_empty() {
        words(row, "id")
    } else {
        label
    }
}

pub fn lines(document: &Value) -> &[Value] {
    rows(&document["scoring"], "lines")
}

pub fn ties(document: &Value) -> &[Value] {
    rows(&document["scoring"], "ties")
}

pub fn endings(document: &Value) -> &[Value] {
    rows(&document["scoring"], "endings")
}

/// Whether this book keeps a score or says when the game is over.
pub fn used(document: &Value) -> bool {
    !lines(document).is_empty() || !endings(document).is_empty()
}

/// Whether a number meets a need.
pub fn meets(need: &Value, number: i64) -> bool {
    let than = need["than"].as_i64().unwrap_or(0);
    match words(need, "is") {
        "at_most" => number <= than,
        "exactly" => number == than,
        _ => number >= than,
    }
}

/// What the rules read for one seat: the number each line counts, where the seat
/// meets that line's needs, and the numbers that part equal players.
#[derive(Clone, Debug)]
pub struct Seat {
    pub id: String,
    pub counts: Vec<Option<i64>>,
    pub ties: Vec<i64>,
}

/// The points one line gives each seat. `None` stands for needs not met.
fn points(line: &Value, counts: &[Option<i64>]) -> Vec<i64> {
    let prizes: Vec<i64> = rows(line, "most")
        .iter()
        .filter_map(Value::as_i64)
        .collect();
    if prizes.is_empty() {
        let worth = line["worth"].as_i64().unwrap_or(1);
        let each = |count: &Option<i64>| count.map_or(0, |count| count.saturating_mul(worth));
        return counts.iter().map(each).collect();
    }
    let prize = |place: usize| prizes.get(place).copied().unwrap_or(0);
    let way = |count: i64| match line["fewest"] == true {
        true => count,
        false => count.saturating_neg(),
    };
    let ranked = counts.iter().map(|count| count.map(way));
    let ranked: Vec<Option<i64>> = ranked.collect();
    let of = |mine: &Option<i64>| {
        let Some(mine) = mine else {
            return 0;
        };
        let ahead = ranked.iter().flatten().filter(|other| *other < mine);
        let place = ahead.count();
        let level = ranked.iter().flatten().filter(|other| *other == mine);
        let level = level.count();
        match words(line, "level") {
            "none" if level > 1 => 0,
            "share" => (place..place + level).map(prize).sum::<i64>() / level as i64,
            _ => prize(place),
        }
    };
    ranked.iter().map(of).collect()
}

/// Of the lines in one group only the best one counts. These are the others, among
/// the lines that are looked at.
fn spares(lines: &[Value], low: bool, own: &[i64], looked: impl Fn(usize) -> bool) -> Vec<usize> {
    let mut best: BTreeMap<&str, usize> = BTreeMap::new();
    let grouped = |slot: &usize| looked(*slot) && !words(&lines[*slot], "group").is_empty();
    for slot in (0..lines.len()).filter(grouped) {
        let held = best.entry(words(&lines[slot], "group")).or_insert(slot);
        let (new, old) = (own[slot], own[*held]);
        if if low { new < old } else { new > old } {
            *held = slot;
        }
    }
    let spare = |slot: &usize| best[words(&lines[*slot], "group")] != *slot;
    (0..lines.len()).filter(grouped).filter(spare).collect()
}

/// Every seat's points by line, its total and its place. Seats in the same place
/// could not be parted. `tie` names the last rule that parted first from second.
pub fn sheet(document: &Value, seats: &[Seat]) -> Value {
    let lines = lines(document);
    let mut given: Vec<Vec<i64>> = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let counts: Vec<Option<i64>> = seats
            .iter()
            .map(|seat| seat.counts.get(at).copied().flatten())
            .collect();
        given.push(points(line, &counts));
    }
    let low = document["scoring"]["wins"] == "low";
    let mut found = Vec::new();
    for (at, seat) in seats.iter().enumerate() {
        let own: Vec<i64> = given.iter().map(|line| line[at]).collect();
        let spares = spares(lines, low, &own, |_| true);
        let counted = (0..lines.len()).filter(|slot| !spares.contains(slot));
        let total = counted.fold(0i64, |sum, slot| sum.saturating_add(own[slot]));
        let mut row = json!({"seat": seat.id, "parts": own, "total": total});
        if !spares.is_empty() {
            row["spare"] = json!(spares);
        }
        // A smaller key stands ahead of a greater one.
        let mut key = vec![if low { total } else { total.saturating_neg() }];
        for (slot, tie) in ties(document).iter().enumerate() {
            let number = seat.ties.get(slot).copied().unwrap_or(0);
            key.push(match tie["low"] == true {
                true => number,
                false => number.saturating_neg(),
            });
        }
        found.push((key, row));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let keys: Vec<Vec<i64>> = found.iter().map(|(key, _)| key.clone()).collect();
    let mut out = Vec::new();
    for (key, mut row) in found {
        let ahead = keys.iter().filter(|other| **other < key).count();
        row["place"] = json!(ahead + 1);
        out.push(row);
    }
    let mut sheet = json!({ "rows": out });
    if let [first, second, ..] = keys.as_slice() {
        let parted = first.iter().zip(second).position(|(a, b)| a != b);
        if let Some(tie) = parted.and_then(|at| at.checked_sub(1)) {
            sheet["tie"] = json!(tie);
        }
    }
    sheet
}

/// What happened since the score was last looked at.
#[derive(Clone, Debug, Default)]
pub struct Since {
    /// Whoever acted, or ended their turn.
    pub seat: String,
    /// A turn is over, and with it this many rounds.
    pub turn: Option<u64>,
    /// Who acts next, where the book says whose turn it is.
    pub next: Vec<String>,
    /// The seats that will miss a turn, once for each turn they miss.
    pub skips: Vec<String>,
    /// The result of a rule that ended the game itself.
    pub ended: Option<String>,
}

/// The seats that meet each ending now, in the order of the list.
pub type Met = Vec<Vec<String>>;

/// The seats an ending's needs were met by, once enough of them have.
fn reached(ending: &Value, met: &[String], seats: usize, rounds: u64) -> Option<Vec<String>> {
    if let Some(round) = ending["round"].as_u64() {
        if rounds < round {
            return None;
        }
    }
    let enough = match ending["who"] == "everyone" {
        true => !met.is_empty() && met.len() == seats,
        false => !met.is_empty(),
    };
    enough.then(|| met.to_vec())
}

/// Look at the endings after an action or a turn. Returns what the table keeps,
/// and the ending that settles the game now, with the seats that met it.
pub fn look(
    document: &Value,
    kept: &Value,
    seats: &[String],
    met: &Met,
    since: &Since,
) -> (Value, Option<(Value, Vec<String>)>) {
    let mut kept = match kept.is_object() {
        true => kept.clone(),
        false => json!({"rounds": 0}),
    };
    let over = since.turn.unwrap_or(0);
    let rounds = kept["rounds"].as_u64().unwrap_or(0) + over;
    kept["rounds"] = json!(rounds);
    if let Some(outcome) = &since.ended {
        let gives = match outcome_kind(outcome) {
            "won" => "won",
            "lost" => "lost",
            _ => "score",
        };
        return (kept, Some((json!({ "gives": gives }), Vec::new())));
    }
    let found: Vec<(usize, Vec<String>)> = endings(document)
        .iter()
        .enumerate()
        .filter_map(|(at, ending)| {
            let met = met.get(at).map_or(&[][..], Vec::as_slice);
            Some((at, reached(ending, met, seats.len(), rounds)?))
        })
        .collect();
    let rows = endings(document);
    // The first in the list decides, so only one above it cuts a last round short.
    let begun = kept["last"]["ending"].clone();
    let begun = rows
        .iter()
        .position(|row| !begun.is_null() && row["id"] == begun);
    let above = found.iter().filter(|(at, _)| match begun {
        Some(begun) => *at < begun && rows[*at]["last"].is_null(),
        None => kept["last"].is_null(),
    });
    let first = above.map(|(at, met)| (&rows[*at], met)).next();
    if let Some((ending, met)) = first.filter(|(ending, _)| ending["last"].is_null()) {
        return (kept, Some((ending.clone(), met.clone())));
    }
    if kept["last"].is_null() {
        let Some((at, met)) = found.first() else {
            return (kept, None);
        };
        kept["last"] = begin(&rows[*at], met, seats, rounds, since);
    } else if since.turn.is_some() {
        // A turn that was taken from somebody was their last one.
        let owed = kept["last"]["skips"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let count = |seat: &Value| owed.iter().filter(|one| *one == seat).count();
        let left = |seat: &Value| {
            since
                .skips
                .iter()
                .filter(|one| *seat == one.as_str())
                .count()
        };
        let waits = kept["last"]["waits"].as_array_mut();
        if let Some(waits) = waits {
            waits.retain(|seat| *seat != since.seat.as_str() && left(seat) >= count(seat));
        }
    }
    if kept["last"]["waits"].is_array() {
        kept["last"]["skips"] = json!(since.skips);
    }
    if !played(&kept["last"], seats, rounds) {
        return (kept, None);
    }
    let last = kept["last"].take();
    let ending = rows.iter().find(|row| row["id"] == last["ending"]);
    let ending = ending.cloned().unwrap_or(json!({"gives": "score"}));
    // Whoever meets it at the very end counts, and failing them whoever set it off.
    let at = rows.iter().position(|row| row["id"] == last["ending"]);
    let now = at.and_then(|at| met.get(at)).filter(|met| !met.is_empty());
    let first = last["met"].as_array().into_iter().flatten();
    let first = first.filter_map(Value::as_str).map(str::to_string);
    let met = now.cloned().unwrap_or_else(|| first.collect());
    if let Some(kept) = kept.as_object_mut() {
        kept.remove("last");
    }
    (kept, Some((ending, met)))
}

/// An ending is met, and the others still have something to play.
fn begin(ending: &Value, met: &[String], seats: &[String], rounds: u64, since: &Since) -> Value {
    // A round that ends with this very turn has been played already.
    let whole = since.turn.is_some_and(|over| over > 0);
    let mut last = json!({"ending": ending["id"], "met": met});
    if ending["last"] == "turn" {
        // Whoever acted set it off, also when it is somebody else who meets it.
        let by = match seats.contains(&since.seat) {
            true => &since.seat,
            false => met.first().unwrap_or(&since.seat),
        };
        last["by"] = json!(by);
        // Whoever set it off in the middle of their turn still finishes it.
        let plays =
            |seat: &&String| *seat != by || (since.turn.is_none() && since.next.contains(by));
        last["waits"] = json!(seats.iter().filter(plays).collect::<Vec<_>>());
        last["until"] = json!(rounds + 2);
    } else {
        let more = u64::from(!whole) + u64::from(ending["last"] == "again");
        last["until"] = json!(rounds + more);
    }
    last
}

/// Whether everything that was still to be played has been.
fn played(last: &Value, seats: &[String], rounds: u64) -> bool {
    if last["until"].as_u64().is_none_or(|until| rounds >= until) {
        return true;
    }
    let Some(waits) = last["waits"].as_array() else {
        return false;
    };
    // Somebody who left the table is not waited for.
    let sits = |seat: &Value| seats.iter().any(|name| *seat == name.as_str());
    !waits.iter().any(sits)
}

/// A result in an author's own words, as the table understands it.
pub fn outcome_kind(outcome: &str) -> &'static str {
    match outcome.to_lowercase().as_str() {
        "won" | "win" | "victory" | "success" | "passed" | "complete" => "won",
        "lost" | "lose" | "loss" | "defeat" | "failure" | "failed" | "dead" | "death" => "lost",
        _ => "ended",
    }
}

/// The final score: the sheet, the ending, and who won.
pub fn settle(document: &Value, sheet: Value, ending: &Value, met: &[String]) -> Value {
    let all: Vec<String> = rows(&sheet, "rows")
        .iter()
        .map(|row| words(row, "seat").to_string())
        .collect();
    let gives = words(ending, "gives");
    let winners: Vec<String> = match gives {
        "won" => all,
        "lost" | "nobody" => Vec::new(),
        "those" => all.into_iter().filter(|seat| met.contains(seat)).collect(),
        "others" => all.into_iter().filter(|seat| !met.contains(seat)).collect(),
        _ => {
            let first = rows(&sheet, "rows").iter().filter(|row| row["place"] == 1);
            let first: Vec<String> = first.map(|row| words(row, "seat").to_string()).collect();
            let level = document["scoring"]["level"] == "nobody" && first.len() > 1;
            // With nothing to count, an ending has no winner to name.
            match level || lines(document).is_empty() {
                true => Vec::new(),
                false => first,
            }
        }
    };
    let mut settled = sheet;
    settled["gives"] = json!(if gives.is_empty() { "score" } else { gives });
    settled["winners"] = json!(winners);
    if !ending["id"].is_null() {
        settled["ending"] = ending["id"].clone();
    }
    settled
}

/// The word the table keeps for a game that is over.
pub fn outcome(settled: &Value) -> &'static str {
    match words(settled, "gives") {
        "won" => "won",
        "lost" => "lost",
        _ => "ended",
    }
}

pub(crate) fn name_of<'a>(seat: &'a str, names: &'a Value) -> &'a str {
    let mut rows = names.as_array().into_iter().flatten();
    rows.find(|row| row["id"] == seat)
        .and_then(|row| row["name"].as_str())
        .unwrap_or(seat)
}

pub(crate) fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// What one seat reads of the score, or whoever runs the table, who sees every
/// line, when there is no seat. `sheet` is the score now, or the final one.
/// A line that others keep hidden is left out of their total while play goes on.
/// Once the game is over every total is whole, and a line kept secret shows only
/// as the difference it makes, which can be less where it took the place of a line.
pub fn shown(
    document: &Value,
    kept: &Value,
    sheet: &Value,
    names: &Value,
    seat: Option<&str>,
) -> Value {
    let settled = &kept["settled"];
    let over = !settled.is_null();
    let hands = crate::matches::shown(document, &kept[crate::matches::KEPT], names, over);
    if let Some(mut body) = crate::matches::final_score(document, settled, names) {
        body[crate::matches::KEPT] = hands;
        return body;
    }
    let sheet = if over { settled } else { sheet };
    let lines = lines(document);
    let closed = |line: &Value| match words(line, "shown") {
        "end" => !over,
        "secret" => true,
        _ => false,
    };
    let winners: Vec<&str> = rows(settled, "winners")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let low = document["scoring"]["wins"] == "low";
    let mut out = Vec::new();
    for row in rows(sheet, "rows") {
        let id = words(row, "seat");
        let own: Vec<i64> = (0..lines.len())
            .map(|at| row["parts"][at].as_i64().unwrap_or(0))
            .collect();
        let others = seat.is_some_and(|seat| seat != id);
        let kept_back = |at: usize| others && closed(&lines[at]);
        // A better line that is kept back is not given away by the one it beats.
        let spares = spares(lines, low, &own, |at| !kept_back(at));
        let (mut parts, mut total) = (Vec::new(), 0i64);
        for (at, line) in lines.iter().enumerate() {
            if kept_back(at) {
                continue;
            }
            let mut part = json!({"label": named(line), "points": own[at]});
            if spares.contains(&at) {
                part["spare"] = json!(true);
            } else {
                total = total.saturating_add(own[at]);
            }
            if closed(line) {
                part["hidden"] = json!(true);
            }
            parts.push(part);
        }
        if over && (0..lines.len()).any(kept_back) {
            let whole = row["total"].as_i64().unwrap_or(0);
            let points = whole.saturating_sub(total);
            total = whole;
            parts.push(json!({"label": "Difference made by secrets", "points": points}));
        }
        let mut told =
            json!({"id": id, "name": name_of(id, names), "total": total, "parts": parts});
        if over {
            told["place"] = row["place"].clone();
            told["won"] = json!(winners.contains(&id));
        }
        out.push(told);
    }
    if !over {
        // The order of play gives nothing away that a hidden line decides.
        let order = names.as_array().into_iter().flatten();
        let order: Vec<&str> = order.filter_map(|row| row["id"].as_str()).collect();
        out.sort_by_key(|row| order.iter().position(|id| row["id"] == *id));
    }
    let mut body = json!({"over": over, "rows": out, "scored": !lines.is_empty()});
    if over {
        body["says"] = json!(result(document, settled, names, "game"));
    } else if let Some(says) = last_words(document, &kept["last"], names) {
        body["says"] = json!(says);
    }
    if !hands.is_null() {
        body[crate::matches::KEPT] = hands;
    }
    body
}

/// What the table reads while the last turns are played.
fn last_words(document: &Value, last: &Value, names: &Value) -> Option<String> {
    let ending = endings(document)
        .iter()
        .find(|row| !last["ending"].is_null() && row["id"] == last["ending"])?;
    let why = named(ending);
    Some(match last["waits"].as_array() {
        Some(waits) => {
            let waits = waits.iter().filter(|seat| **seat != last["by"]);
            let waits = waits.filter_map(Value::as_str);
            let waits: Vec<&str> = waits.map(|seat| name_of(seat, names)).collect();
            match waits.is_empty() {
                true => format!("{why}. The game ends with this turn."),
                false => format!("{why}. One last turn for {}.", listed(&waits)),
            }
        }
        None if ending["last"] == "again" => format!("{why}. The game ends after the next round."),
        None => format!("{why}. The game ends with this round."),
    })
}

pub(crate) fn result(document: &Value, settled: &Value, names: &Value, what: &str) -> String {
    let winners = rows(settled, "winners").iter().filter_map(Value::as_str);
    let ending = endings(document)
        .iter()
        .find(|row| !settled["ending"].is_null() && row["id"] == settled["ending"]);
    let why = ending.map_or(String::new(), |row| format!("{}. ", named(row)));
    let scored = !lines(document).is_empty();
    let people = rows(settled, "rows").len();
    let won: Vec<&str> = winners.map(|seat| name_of(seat, names)).collect();
    let gives = words(settled, "gives");
    let first = &rows(settled, "rows")
        .first()
        .map_or(Value::Null, |row| row["total"].clone());
    let what = match (gives, won.as_slice()) {
        ("lost", _) => format!("The {what} is lost."),
        ("won", _) => format!("The {what} is won."),
        ("score", _) if !scored => format!("The {what} is over."),
        ("score", _) if people == 1 => format!("The final score is {first}."),
        ("score", []) => format!("Nobody wins. The best scores are level at {first}."),
        ("score", [one]) => match settled["tie"].as_u64() {
            Some(tie) => {
                let by = ties(document)
                    .get(tie as usize)
                    .map_or("", |row| named(row));
                let by = if by.is_empty() { "the tie-break" } else { by };
                format!("{one} wins with {first}, level on points and ahead on {by}.")
            }
            None => format!("{one} wins with {first}."),
        },
        ("score", all) => format!("{} share the win with {first}.", listed(all)),
        (_, []) => "Nobody wins.".into(),
        (_, [one]) => format!("{one} wins."),
        (_, all) => format!("{} win.", listed(all)),
    };
    format!("{why}{what}")
}

/// Take the table's own notes out of what a player is sent. They hold points that
/// nobody is shown, and who set off a last round.
pub fn hide(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if map.get(KEPT).is_some_and(|kept| kept["rounds"].is_u64()) {
                map.remove(KEPT);
            }
            map.values_mut().for_each(hide);
        }
        Value::Array(rows) => rows.iter_mut().for_each(hide),
        _ => {}
    }
}

pub(crate) type Faults = Vec<(String, &'static str)>;

pub(crate) fn extra_keys(row: &Value, allowed: &[&str], at: &str, out: &mut Faults) {
    for key in row.as_object().into_iter().flatten().map(|(key, _)| key) {
        if !allowed.contains(&key.as_str()) {
            out.push((format!("{at}.{key}"), "scoring has no such field"));
        }
    }
}

pub(crate) fn one_of(row: &Value, key: &str, allowed: &[&str], at: &str, out: &mut Faults) {
    let held = &row[key];
    if !held.is_null() && !held.as_str().is_some_and(|held| allowed.contains(&held)) {
        out.push((format!("{at}.{key}"), "choose one of the listed settings"));
    }
}

/// The numbers that `scoring` counts, with where each is and whether players
/// see the line it belongs to while they play.
pub fn counted(document: &Value) -> Vec<(String, &Value, bool)> {
    let mut out = Vec::new();
    for (slot, line) in lines(document).iter().enumerate() {
        let at = format!("scoring.lines.{slot}");
        let open = line["shown"].is_null();
        if !line["count"].is_null() {
            out.push((format!("{at}.count"), &line["count"], open));
        }
        for need in 0..rows(line, "needs").len() {
            let held = &line["needs"][need]["count"];
            out.push((format!("{at}.needs.{need}.count"), held, open));
        }
    }
    for (slot, tie) in ties(document).iter().enumerate() {
        out.push((format!("scoring.ties.{slot}.count"), &tie["count"], false));
    }
    for (slot, ending) in endings(document).iter().enumerate() {
        let at = format!("scoring.endings.{slot}");
        for need in 0..rows(ending, "needs").len() {
            let held = &ending["needs"][need]["count"];
            out.push((format!("{at}.needs.{need}.count"), held, false));
        }
    }
    out
}

/// What is wrong with a list of conditions.
pub(crate) fn needs_faults(row: &Value, key: &str, at: &str, out: &mut Faults) {
    for (slot, need) in rows(row, key).iter().enumerate() {
        let at = format!("{at}.{key}.{slot}");
        extra_keys(need, &NEED_KEYS, &at, out);
        one_of(need, "is", &COMPARES, &at, out);
        if !need["than"].is_i64() {
            out.push((format!("{at}.than"), "give the number it is compared with"));
        }
    }
}

/// What is wrong with the scoring an author wrote, and where.
pub fn faults(document: &Value) -> Faults {
    let mut out = Faults::new();
    let scoring = &document["scoring"];
    if scoring.is_null() {
        return out;
    }
    if !scoring.is_object() {
        out.push(("scoring".into(), "say what scores and when the game ends"));
        return out;
    }
    extra_keys(scoring, &KEYS, "scoring", &mut out);
    one_of(scoring, "wins", &["high", "low"], "scoring", &mut out);
    one_of(scoring, "level", &["share", "nobody"], "scoring", &mut out);
    let needs = |row: &Value, at: &str, out: &mut Faults| needs_faults(row, "needs", at, out);
    for list in ["lines", "endings"] {
        let mut seen = BTreeSet::new();
        for (slot, row) in rows(scoring, list).iter().enumerate() {
            let id = words(row, "id").trim();
            if id.is_empty() || !seen.insert(id) {
                let at = format!("scoring.{list}.{slot}.id");
                out.push((at, "each row needs an id of its own"));
            }
        }
    }
    for (slot, line) in lines(document).iter().enumerate() {
        let at = format!("scoring.lines.{slot}");
        extra_keys(line, &LINE_KEYS, &at, &mut out);
        one_of(line, "level", &PRIZES, &at, &mut out);
        one_of(line, "shown", &SHOWN, &at, &mut out);
        needs(line, &at, &mut out);
        let prizes = rows(line, "most");
        if prizes.iter().any(|prize| !prize.is_i64()) {
            out.push((format!("{at}.most"), "a prize is a number of points"));
        }
        if line["count"].is_null() && (!prizes.is_empty() || rows(line, "needs").is_empty()) {
            out.push((format!("{at}.count"), "choose the number that scores"));
        }
        if !line["worth"].is_null() && !line["worth"].is_i64() {
            out.push((format!("{at}.worth"), "points are a whole number"));
        }
    }
    for (slot, tie) in ties(document).iter().enumerate() {
        let at = format!("scoring.ties.{slot}");
        extra_keys(tie, &TIE_KEYS, &at, &mut out);
        if tie["count"].is_null() {
            out.push((format!("{at}.count"), "choose the number that breaks a tie"));
        }
    }
    for (slot, ending) in endings(document).iter().enumerate() {
        let at = format!("scoring.endings.{slot}");
        extra_keys(ending, &ENDING_KEYS, &at, &mut out);
        one_of(ending, "who", &MEETS, &at, &mut out);
        one_of(ending, "last", &LAST, &at, &mut out);
        one_of(ending, "gives", &GIVES, &at, &mut out);
        needs(ending, &at, &mut out);
        let round = &ending["round"];
        if !round.is_null() && round.as_u64().is_none_or(|round| round == 0) {
            out.push((format!("{at}.round"), "rounds are counted from 1"));
        }
        if round.is_null() && rows(ending, "needs").is_empty() {
            out.push((at.clone(), "say when the game ends"));
        }
        if ending["last"] == "turn" && !crate::turns::used(document) {
            let text = "add a phase on the Turns page first, so that players have turns";
            out.push((format!("{at}.last"), text));
        }
        let scores = ending["gives"].is_null() || ending["gives"] == "score";
        if scores && lines(document).is_empty() {
            let text = "add something that scores, or choose who wins";
            out.push((format!("{at}.gives"), text));
        }
    }
    out.extend(crate::matches::faults(document));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(line: Value, counts: &[Option<i64>]) -> Vec<i64> {
        points(&line, counts)
    }

    #[test]
    fn a_prize_goes_to_the_most_and_level_players_get_what_is_written() {
        let counts = [Some(4), Some(4), Some(2), None];
        let line = |level: &str| json!({"most": [5, 3, 1], "level": level});
        assert_eq!(given(json!({"most": [5, 3, 1]}), &counts), [5, 5, 1, 0]);
        assert_eq!(given(line("share"), &counts), [4, 4, 1, 0]);
        assert_eq!(given(line("none"), &counts), [0, 0, 1, 0]);
        let fewest = json!({"most": [5], "fewest": true});
        assert_eq!(given(fewest, &counts), [0, 0, 5, 0]);
        assert_eq!(given(json!({"worth": -2}), &counts), [-8, -8, -4, 0]);
    }

    fn seat(id: &str, count: i64, tie: i64) -> Seat {
        Seat {
            id: id.into(),
            counts: vec![Some(count)],
            ties: vec![tie],
        }
    }

    #[test]
    fn places_go_by_points_and_then_by_each_tie_break() {
        let mut book = json!({"scoring": {"lines": [{"id": "a"}], "ties": [{"label": "tools"}]}});
        let seats = [seat("ada", 3, 1), seat("bo", 3, 2), seat("cy", 1, 9)];
        let order = |book: &Value| -> Vec<String> {
            let found = sheet(book, &seats);
            let rows = rows(&found, "rows").iter();
            rows.map(|row| format!("{}{}", row["place"], row["seat"].as_str().unwrap()))
                .collect()
        };
        assert_eq!(order(&book), ["1bo", "2ada", "3cy"]);
        assert_eq!(sheet(&book, &seats)["tie"], 0);
        book["scoring"]["wins"] = json!("low");
        assert_eq!(order(&book), ["1cy", "2bo", "3ada"]);
        assert!(sheet(&book, &seats)["tie"].is_null());
        book["scoring"]["ties"] = json!([]);
        assert_eq!(order(&book), ["1cy", "2ada", "2bo"]);
    }

    #[test]
    fn a_last_turn_does_not_wait_for_a_seat_that_left() {
        let book = json!({"scoring": {"endings": [{"id": "e", "last": "turn", "gives": "those"}]}});
        let all = ["ada", "bo", "cy"].map(str::to_string);
        let met = vec![vec!["bo".to_string()]];
        let acted = |seat: &str, turn: Option<u64>, next: &str| Since {
            seat: seat.into(),
            turn,
            next: vec![next.into()],
            skips: Vec::new(),
            ended: None,
        };
        let (kept, over) = look(&book, &Value::Null, &all, &met, &acted("bo", None, "bo"));
        assert!(over.is_none());
        assert_eq!(kept["last"]["waits"], json!(["ada", "bo", "cy"]));
        let (kept, over) = look(&book, &kept, &all, &met, &acted("bo", Some(0), "cy"));
        assert!(over.is_none(), "whoever set it off ends their own turn");
        let (kept, over) = look(&book, &kept, &all[..2], &met, &acted("bo", Some(0), "ada"));
        assert!(over.is_none(), "Ada still has a turn");
        let (_, over) = look(&book, &kept, &all[..2], &met, &acted("ada", Some(1), "bo"));
        assert_eq!(over.unwrap().1, ["bo"]);
        // Cy is to miss a turn, and has missed it once Ada has finished hers.
        let mut owes = acted("bo", Some(0), "ada");
        owes.skips = vec!["cy".into()];
        let (kept, over) = look(&book, &kept, &all, &met, &owes);
        assert!(over.is_none());
        let (_, over) = look(&book, &kept, &all, &met, &acted("ada", Some(1), "bo"));
        assert!(over.is_some());
    }

    #[test]
    fn a_last_turn_is_kept_when_the_order_changes_or_all_act_at_once() {
        let book = json!({"scoring": {"endings": [{"id": "e", "last": "turn", "gives": "those"}]}});
        let all = ["ada", "bo"].map(str::to_string);
        let met = vec![vec!["bo".to_string()]];
        let since = |seat: &str, turn: Option<u64>, next: &[&str]| Since {
            seat: seat.into(),
            turn,
            next: next.iter().map(|seat| seat.to_string()).collect(),
            ..Since::default()
        };
        // Bo closes one round and opens the next, and Ada still has a turn.
        let (kept, over) = look(
            &book,
            &Value::Null,
            &all,
            &met,
            &since("bo", Some(1), &["bo"]),
        );
        assert!(over.is_none());
        let (kept, over) = look(&book, &kept, &all, &met, &since("bo", Some(0), &["ada"]));
        assert!(over.is_none());
        let (_, over) = look(&book, &kept, &all, &met, &since("ada", Some(1), &["ada"]));
        assert!(over.is_some());
        // Both act at once, and Bo has not finished when Ada has.
        let both = since("bo", None, &["ada", "bo"]);
        let (kept, _) = look(&book, &Value::Null, &all, &met, &both);
        let (kept, over) = look(&book, &kept, &all, &met, &since("ada", Some(0), &["bo"]));
        assert!(over.is_none());
        let (_, over) = look(
            &book,
            &kept,
            &all,
            &met,
            &since("bo", Some(1), &["ada", "bo"]),
        );
        assert!(over.is_some());
    }

    #[test]
    fn whoever_acted_set_off_the_last_turns_also_when_another_seat_meets_it() {
        let book = json!({"scoring": {"endings": [{"id": "e", "last": "turn", "gives": "those"}]}});
        let all = ["ada", "bo"].map(str::to_string);
        let met = vec![vec!["bo".to_string()]];
        let since = |seat: &str, turn: Option<u64>, next: &str| Since {
            seat: seat.into(),
            turn,
            next: vec![next.into()],
            ..Since::default()
        };
        // Ada's move empties Bo's purse, and it is Bo who has a turn left.
        let (kept, _) = look(&book, &Value::Null, &all, &met, &since("ada", None, "ada"));
        assert_eq!(kept["last"]["by"], "ada");
        let (kept, over) = look(&book, &kept, &all, &met, &since("ada", Some(0), "bo"));
        assert!(over.is_none());
        let (_, over) = look(&book, &kept, &all, &met, &since("bo", Some(1), "ada"));
        assert_eq!(over.unwrap().1, ["bo"]);
    }

    #[test]
    fn a_line_kept_back_does_not_show_through_the_one_it_beats() {
        for (when, secret) in [("end", false), ("secret", true)] {
            let book = json!({"scoring": {"lines": [
                {"id": "open", "label": "Open", "group": "g"},
                {"id": "shut", "label": "Shut", "group": "g", "shown": when}
            ]}});
            let seats = ["ada", "bo"].map(|id| Seat {
                id: id.into(),
                counts: vec![Some(2), Some(5)],
                ties: Vec::new(),
            });
            let now = sheet(&book, &seats);
            let bo = |kept: &Value, seat| {
                let told = shown(&book, kept, &now, &Value::Null, seat);
                let mut rows = told["rows"].as_array().unwrap().iter();
                rows.find(|row| row["id"] == "bo").unwrap().clone()
            };
            let open = json!([{"label": "Open", "points": 2}]);
            let told = bo(&Value::Null, Some("ada"));
            assert_eq!((&told["parts"], &told["total"]), (&open, &json!(2)));
            let own = bo(&Value::Null, Some("bo"));
            assert_eq!(own["parts"][0]["spare"], true);
            assert_eq!(own["total"], 5);
            let kept = json!({"settled": settle(&book, now.clone(), &Value::Null, &[])});
            let told = bo(&kept, Some("ada"));
            assert_eq!(told["total"], 5);
            let names = told["parts"][1]["label"].clone();
            assert_eq!(
                names,
                if secret {
                    "Difference made by secrets"
                } else {
                    "Shut"
                }
            );
            assert_eq!(told["parts"][0]["spare"] == true, !secret);
        }
    }

    #[test]
    fn the_first_ending_in_the_list_decides_also_when_it_waits_for_a_last_round() {
        let slow = json!({"id": "slow", "last": "round", "gives": "those"});
        let quick = json!({"id": "quick", "gives": "those"});
        let all = ["ada".to_string()];
        let met = vec![vec!["ada".to_string()]; 2];
        let act = |turn| Since {
            seat: "ada".into(),
            turn,
            ..Since::default()
        };
        let book = json!({"scoring": {"endings": [slow, quick]}});
        let (kept, over) = look(&book, &Value::Null, &all, &met, &act(None));
        assert!(over.is_none());
        let (kept, over) = look(&book, &kept, &all, &met, &act(None));
        assert!(over.is_none());
        let (_, over) = look(&book, &kept, &all, &met, &act(Some(1)));
        assert_eq!(over.unwrap().0["id"], "slow");
        let book = json!({"scoring": {"endings": [quick, slow]}});
        let (_, over) = look(&book, &Value::Null, &all, &met, &act(None));
        assert_eq!(over.unwrap().0["id"], "quick");
    }

    #[test]
    fn the_tables_own_notes_are_taken_out_of_what_is_sent() {
        let mut sent = json!({"session": {"scorebook": {"rounds": 2}, "ended": null},
            "values": {"scorebook": 4}});
        hide(&mut sent);
        assert_eq!(
            sent,
            json!({"session": {"ended": null}, "values": {"scorebook": 4}})
        );
    }
}
