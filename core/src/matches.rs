//! Hands, matches and series: a game that is played in parts.
//!
//! An author lists the levels in `scoring.series`. The first one counts hands,
//! and each of the others counts what the one before it makes up: hands make a
//! match, and matches make a series. An ending of the book then ends a hand, and
//! only the last level ends the game.
//!
//! This counts and decides. The executor lays the next hand out, with everything
//! as it was at the start apart from what a level `keeps`.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::scoring::{self, Faults};

/// Where the scorebook keeps the hands that are over.
pub const KEPT: &str = "series";
pub const KEYS: [&str; 10] = [
    "label", "over", "goal", "by", "early", "level", "first", "leaves", "out", "keeps",
];
/// What ends a level: a number of hands, a score, or nobody left to play.
pub const OVERS: [&str; 3] = ["hands", "goal", "last"];
pub const BYS: [&str; 2] = ["points", "wins"];
/// What happens when the best are level.
pub const LEVELS: [&str; 3] = ["share", "again", "nobody"];
/// Who starts the next hand.
pub const FIRSTS: [&str; 4] = ["next", "winner", "loser", "same"];
pub const OUTS: [&str; 2] = ["back", "stay"];
/// More levels or hands than any table plays. They bound what a save keeps.
pub const DEEP: usize = 3;
const MOST: usize = 200;

fn rows<'a>(node: &'a Value, key: &str) -> &'a [Value] {
    node[key].as_array().map_or(&[], Vec::as_slice)
}

fn words<'a>(node: &'a Value, key: &str) -> &'a str {
    node[key].as_str().unwrap_or("")
}

fn names(node: &Value, key: &str) -> Vec<String> {
    let found = rows(node, key).iter().filter_map(Value::as_str);
    found.map(str::to_string).collect()
}

/// The levels a book plays, from a hand upwards.
pub fn levels(document: &Value) -> &[Value] {
    rows(&document["scoring"], "series")
}

/// What one part of a level is called.
pub fn label(level: &Value, at: usize) -> &str {
    match words(level, "label").trim() {
        "" if at == 0 => "Hand",
        "" if at == 1 => "Match",
        "" => "Series",
        label => label,
    }
}

fn wins(level: &Value) -> bool {
    level["by"] == "wins"
}

fn low(document: &Value, level: &Value) -> bool {
    !wins(level) && document["scoring"]["wins"] == "low"
}

/// How each seat stands in one level.
fn tally(level: &Value, results: &[Value], seats: &[String]) -> BTreeMap<String, i64> {
    let mut out: BTreeMap<String, i64> = seats.iter().map(|seat| (seat.clone(), 0)).collect();
    for result in results {
        if wins(level) {
            for seat in names(result, "winners") {
                *out.entry(seat).or_default() += 1;
            }
            continue;
        }
        for (seat, points) in result["points"].as_object().into_iter().flatten() {
            let held = out.entry(seat.clone()).or_default();
            *held = held.saturating_add(points.as_i64().unwrap_or(0));
        }
    }
    out
}

/// The seats that stand best, or worst, in the order they sit.
fn ahead(tally: &BTreeMap<String, i64>, seats: &[String], low: bool) -> Vec<String> {
    let number = |seat: &&String| tally.get(*seat).copied().unwrap_or(0);
    let all = seats.iter().map(|seat| number(&seat));
    let Some(top) = (if low { all.min() } else { all.max() }) else {
        return Vec::new();
    };
    seats
        .iter()
        .filter(|seat| number(seat) == top)
        .cloned()
        .collect()
}

/// Whether no result that is left can change who wins.
fn decided(level: &Value, tally: &BTreeMap<String, i64>, played: usize) -> bool {
    let left = goal(level).saturating_sub(played as i64);
    let mut held: Vec<i64> = tally.values().copied().collect();
    held.sort_unstable_by(|a, b| b.cmp(a));
    match held.as_slice() {
        [first, second, ..] => first - second > left,
        _ => false,
    }
}

fn goal(level: &Value) -> i64 {
    level["goal"].as_i64().unwrap_or(1).max(1)
}

/// The winners of a level that is over, or nothing while it goes on.
fn won(
    document: &Value,
    level: &Value,
    results: &[Value],
    seats: &[String],
    playing: &[String],
) -> Option<Vec<String>> {
    let tally = tally(level, results, seats);
    let alone = playing.len() <= 1 && seats.len() > 1;
    let over = match words(level, "over") {
        "last" => false,
        "goal" => tally.values().any(|held| *held >= goal(level)),
        _ => {
            let played = results.len();
            played as i64 >= goal(level)
                || (level["early"] == true && wins(level) && decided(level, &tally, played))
        }
    };
    if level["over"] == "last" && alone {
        return Some(match playing {
            [] => results
                .last()
                .map_or(Vec::new(), |last| names(last, "winners")),
            left => left.to_vec(),
        });
    }
    let first = ahead(&tally, seats, low(document, level));
    // Nobody has won a game in which nobody won a hand.
    let none = wins(level) && tally.values().all(|held| *held == 0);
    let again = level["level"] == "again" && (first.len() > 1 || none);
    let full = results.len() >= MOST;
    if !(over || alone || full) || (again && !alone && !full) {
        return None;
    }
    Some(
        match none || (level["level"] == "nobody" && first.len() > 1) {
            true => Vec::new(),
            false => first,
        },
    )
}

/// What a hand that is over adds to its level.
fn result(settled: &Value) -> Value {
    let held = rows(settled, "rows");
    let points: Map<String, Value> = held
        .iter()
        .map(|row| (words(row, "seat").to_string(), row["total"].clone()))
        .collect();
    let worst = held.iter().filter_map(|row| row["place"].as_u64()).max();
    let last = held.iter().filter(|row| row["place"].as_u64() == worst);
    let last: Vec<&Value> = last.map(|row| &row["seat"]).collect();
    json!({"winners": settled["winners"], "points": points, "last": last})
}

/// What comes after a hand.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    /// Another hand of this level, and the seat that starts it.
    Hand(usize, String),
    /// The game is over, and this is how it was settled.
    Over(Value),
}

/// The seat after this one of those that still play.
fn after(seats: &[String], playing: &[String], seat: &str) -> String {
    let at = seats.iter().position(|name| name == seat).unwrap_or(0);
    let mut round = (1..=seats.len()).map(|step| &seats[(at + step) % seats.len()]);
    round
        .find(|name| playing.contains(name))
        .cloned()
        .unwrap_or_default()
}

fn starts(
    level: &Value,
    result: &Value,
    seats: &[String],
    playing: &[String],
    began: &str,
) -> String {
    let of = match words(level, "first") {
        "winner" => names(result, "winners"),
        "loser" => names(result, "last"),
        "same" => vec![began.to_string()],
        _ => Vec::new(),
    };
    let fits = |seat: &&String| of.contains(seat) && playing.contains(seat);
    // Of several, it is whoever started the last hand, or the next one round.
    let at = seats.iter().position(|seat| seat == began).unwrap_or(0);
    let mut round = (0..seats.len()).map(|step| &seats[(at + step) % seats.len()]);
    match round.find(fits) {
        Some(seat) => seat.clone(),
        None => after(seats, playing, began),
    }
}

/// A level that is over, told as a game would be.
fn sheet(
    document: &Value,
    level: &Value,
    results: &[Value],
    seats: &[String],
    won: &[String],
) -> Value {
    let standing = tally(level, results, seats);
    let low = low(document, level);
    let better = |a: i64, b: i64| if low { a < b } else { a > b };
    let mut held: Vec<Value> = seats
        .iter()
        .map(|seat| {
            let own = standing[seat];
            let parts = results.iter().map(|result| match wins(level) {
                true => i64::from(names(result, "winners").contains(seat)),
                false => result["points"][seat].as_i64().unwrap_or(0),
            });
            let place = 1 + match won.is_empty() || won.contains(seat) {
                // The winners come first, also where the last one left had fewer points.
                true => standing
                    .values()
                    .filter(|one| won.is_empty() && better(**one, own))
                    .count(),
                false => {
                    let over =
                        |(name, one): &(&String, &i64)| won.contains(name) || better(**one, own);
                    standing.iter().filter(over).count()
                }
            };
            json!({"seat": seat, "total": own, "parts": parts.collect::<Vec<_>>(), "place": place})
        })
        .collect();
    held.sort_by_key(|row| row["place"].as_u64());
    json!({"rows": held, "winners": won, "gives": "score"})
}

/// Add a hand that is over, and say what comes next. `seats` are all who began,
/// as they sit, and `playing` those who are still in. `first` started this hand.
pub fn add(
    document: &Value,
    kept: &Value,
    settled: &Value,
    seats: &[String],
    playing: &[String],
    first: &str,
) -> (Value, Next) {
    let levels = levels(document);
    let mut kept = match kept.is_object() {
        true => kept.clone(),
        false => json!({"first": first, "levels": vec![json!([]); levels.len()]}),
    };
    let began = words(&kept, "first").to_string();
    let hand = rows(settled, "rows")
        .iter()
        .map(|row| json!({"seat": row["seat"], "total": row["total"], "place": row["place"]}));
    let mut over = json!({"gives": settled["gives"], "winners": settled["winners"],
        "rows": hand.collect::<Vec<_>>()});
    for key in ["ending", "tie"] {
        if !settled[key].is_null() {
            over[key] = settled[key].clone();
        }
    }
    let mut told = Vec::new();
    for (at, level) in levels.iter().enumerate() {
        let one = result(&over);
        let mut results = kept["levels"][at].as_array().cloned().unwrap_or_default();
        results.push(one.clone());
        told.push(json!({"level": at, "number": results.len(), "result": over}));
        // In a new match everybody plays again, so only hands run out of players.
        let here = if at == 0 { playing } else { seats };
        let Some(won) = won(document, level, &results, seats, here) else {
            kept["levels"][at] = json!(results);
            kept["told"] = json!(told);
            let first = starts(level, &one, seats, here, &began);
            kept["first"] = json!(first);
            return (kept, Next::Hand(at, first));
        };
        over = sheet(document, level, &results, seats, &won);
        // Once the game is over its hands stay, so that its score can be read.
        if at + 1 < levels.len() {
            kept["levels"][at] = json!([]);
        } else {
            kept["levels"][at] = json!(results);
            over["level"] = json!(at);
        }
    }
    kept["told"] = json!(told);
    (kept, Next::Over(over))
}

/// How everybody stands when a rule ends the game between two hands.
pub fn standing(document: &Value, kept: &Value, seats: &[String]) -> Value {
    let levels = levels(document);
    let has = |at: &usize| {
        !rows(kept, "levels")[*at]
            .as_array()
            .is_none_or(Vec::is_empty)
    };
    let at = (0..levels.len()).rev().find(has).unwrap_or(0);
    let results = kept["levels"][at].as_array().cloned().unwrap_or_default();
    let tally = tally(&levels[at], &results, seats);
    let won = match wins(&levels[at]) && tally.values().all(|held| *held == 0) {
        true => Vec::new(),
        false => ahead(&tally, seats, low(document, &levels[at])),
    };
    let mut over = sheet(document, &levels[at], &results, seats, &won);
    over["level"] = json!(at);
    over
}

/// What stays between two hands of a level: what the level names, and whatever
/// lasts between scenarios too.
pub fn keeps(document: &Value, level: &Value) -> Value {
    let (own, lasting) = (&level["keeps"], &document["lasting"]);
    let mut out = json!({});
    for key in ["abilities", "kit"] {
        out[key] = json!(own[key] == true || lasting[key] == true);
    }
    for key in ["numbers", "conditions"] {
        let mut list = names(own, key);
        let more = names(lasting, key);
        list.extend(
            more.into_iter()
                .filter(|id| !rows(own, key).iter().any(|one| one == id)),
        );
        out[key] = json!(list);
    }
    let mut piles = rows(own, "piles").to_vec();
    let named = |piles: &[Value], row: &Value| piles.iter().any(|one| one["pile"] == row["pile"]);
    for row in rows(lasting, "piles") {
        if !named(&piles, row) {
            piles.push(row.clone());
        }
    }
    out["piles"] = json!(piles);
    out
}

/// What an action can read about the hands of this game.
pub fn refs(document: &Value) -> Vec<(String, String)> {
    let Some(level) = levels(document).first() else {
        return Vec::new();
    };
    let one = label(level, 0).to_lowercase();
    let held = match wins(level) {
        true => format!("How many times this player has won a {one}"),
        false => format!("This player's points from every {one} so far"),
    };
    vec![
        ("hand.number".into(), format!("Which {one} it is")),
        ("hand.starts".into(), format!("Starts this {one} (1 or 0)")),
        ("hand.tally".into(), held),
    ]
}

/// Where the hands stand now, in numbers that everybody may read. `first` is who
/// starts the first hand of all.
pub fn now(document: &Value, kept: &Value, seats: &[String], first: &str, over: bool) -> Value {
    let Some(level) = levels(document).first() else {
        return Value::Null;
    };
    let results = rows(kept, "levels").first().and_then(Value::as_array);
    let results = results.map_or(&[][..], Vec::as_slice);
    let first = kept["first"].as_str().unwrap_or(first);
    let number = results.len() + usize::from(!over);
    json!({"number": number, "starts": first, "tally": tally(level, results, seats)})
}

/// Read one of [`refs`] out of [`now`] for a seat.
pub fn read(now: &Value, name: &str, seat: &str) -> Option<i64> {
    match name {
        _ if !now.is_object() => None,
        "hand.number" => now["number"].as_i64(),
        "hand.starts" => Some((now["starts"] == seat).into()),
        "hand.tally" => Some(now["tally"][seat].as_i64().unwrap_or(0)),
        _ => None,
    }
}

fn listed(standing: &BTreeMap<String, i64>, seats: &[&str], people: &Value) -> String {
    let one = |seat: &&str| {
        let held = standing.get(*seat).copied().unwrap_or(0);
        format!("{} {held}", scoring::name_of(seat, people))
    };
    seats.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// How a level that is over reads, such as "Ada wins 2 to 1."
fn says(settled: &Value, people: &Value) -> String {
    let held = rows(settled, "rows");
    let won = names(settled, "winners");
    let name = |seat: &String| scoring::name_of(seat, people).to_string();
    let won: Vec<String> = won.iter().map(name).collect();
    let won: Vec<&str> = won.iter().map(String::as_str).collect();
    match (won.as_slice(), held) {
        ([], _) => "Nobody wins.".into(),
        ([one], [first, second]) => {
            format!("{one} wins {} to {}.", first["total"], second["total"])
        }
        ([one], [first, ..]) => format!("{one} wins with {}.", first["total"]),
        (all, [first, ..]) => {
            format!(
                "{} share the win with {}.",
                scoring::listed(all),
                first["total"]
            )
        }
        (all, []) => format!("{} win.", scoring::listed(all)),
    }
}

/// What a table reads about its hands: where it is, how everybody stands, and how
/// the last one ended.
pub fn shown(document: &Value, kept: &Value, people: &Value, over: bool) -> Value {
    let levels = levels(document);
    if levels.is_empty() {
        return Value::Null;
    }
    let seats: Vec<&str> = people
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["id"].as_str())
        .collect();
    let all: Vec<String> = seats.iter().map(|seat| seat.to_string()).collect();
    let (mut at_now, mut stand) = (Vec::new(), Vec::new());
    for (at, level) in levels.iter().enumerate().rev() {
        let results = kept["levels"][at].as_array().map_or(&[][..], Vec::as_slice);
        let (one, number) = (label(level, at), results.len() + 1);
        let goal = goal(level);
        at_now.push(match (words(level, "over"), wins(level)) {
            ("last", _) => format!("{one} {number}. Play goes on until one player is left."),
            ("goal", true) => format!("{one} {number}. The first to win {goal} wins."),
            ("goal", false) => format!("{one} {number}. It ends when somebody has {goal} points."),
            _ if number as i64 > goal => format!("{one} {number}, to part those who are level."),
            _ => format!("{one} {number} of {goal}."),
        });
        if !results.is_empty() {
            let standing = tally(level, results, &all);
            let what = if wins(level) { "wins" } else { "points" };
            stand.push(format!(
                "{one} {what}: {}.",
                listed(&standing, &seats, people)
            ));
        }
    }
    let told = rows(kept, "told").iter().map(|row| {
        let at = row["level"].as_u64().unwrap_or(0) as usize;
        let level = levels.get(at).unwrap_or(&Value::Null);
        let settled = &row["result"];
        let how = match at {
            0 => scoring::result(document, settled, people, &label(level, 0).to_lowercase()),
            _ => says(settled, people),
        };
        format!("{} {}: {how}", label(level, at), row["number"])
    });
    let told: Vec<String> = told.collect();
    match over {
        true => json!({ "told": told }),
        false => json!({"now": at_now, "stand": stand, "told": told}),
    }
}

/// The final score of a game that was played in hands, as everybody reads it.
pub fn final_score(document: &Value, settled: &Value, people: &Value) -> Option<Value> {
    let at = settled["level"].as_u64()? as usize;
    let level = levels(document).get(at)?;
    let won = names(settled, "winners");
    let held = rows(settled, "rows").iter().map(|row| {
        let seat = words(row, "seat");
        let parts = rows(row, "parts").iter().enumerate();
        let parts = parts.map(|(slot, points)| {
            json!({"label": format!("{} {}", label(level, at), slot + 1), "points": points})
        });
        json!({"id": seat, "name": scoring::name_of(seat, people), "total": row["total"],
            "parts": parts.collect::<Vec<_>>(), "place": row["place"],
            "won": won.iter().any(|one| one == seat)})
    });
    let says = match words(settled, "gives") {
        "won" => "The game is won.".into(),
        "lost" => "The game is lost.".into(),
        _ => says(settled, people),
    };
    Some(json!({"over": true, "scored": true, "says": says, "rows": held.collect::<Vec<_>>()}))
}

/// What is wrong with the levels an author wrote, and where.
pub fn faults(document: &Value) -> Faults {
    let mut out = Faults::new();
    let held = &document["scoring"]["series"];
    if held.is_null() {
        return out;
    }
    let levels = levels(document);
    if levels.is_empty() || levels.len() > DEEP {
        out.push(("scoring.series".into(), "play one to three levels"));
        return out;
    }
    if scoring::endings(document).is_empty() {
        out.push((
            "scoring.series".into(),
            "say when a hand is over first, under the endings",
        ));
    }
    for (at, level) in levels.iter().enumerate() {
        let path = format!("scoring.series.{at}");
        scoring::extra_keys(level, &KEYS, &path, &mut out);
        for (key, list) in [
            ("over", &OVERS[..]),
            ("by", &BYS),
            ("level", &LEVELS),
            ("first", &FIRSTS),
            ("out", &OUTS),
        ] {
            scoring::one_of(level, key, list, &path, &mut out);
        }
        scoring::needs_faults(level, "leaves", &path, &mut out);
        let goal = level["goal"].as_i64();
        let hands = matches!(words(level, "over"), "" | "hands");
        let most = if hands { 100 } else { 1_000_000 };
        if level["over"] != "last" && !goal.is_some_and(|goal| (1..=most).contains(&goal)) {
            out.push((format!("{path}.goal"), "say how many it takes, 1 or more"));
        }
        if at > 0 && level["over"] == "last" {
            out.push((
                format!("{path}.over"),
                "only hands can go on until one player is left",
            ));
        }
        if level["over"] == "last" && rows(level, "leaves").is_empty() && level["out"] != "stay" {
            out.push((
                format!("{path}.leaves"),
                "say when a player is out, or play never ends",
            ));
        }
        if at > 0 && !rows(level, "leaves").is_empty() {
            out.push((format!("{path}.leaves"), "say this with the first level"));
        }
        if !wins(level) && scoring::lines(document).is_empty() && level["over"] != "last" {
            out.push((
                format!("{path}.by"),
                "add something that scores, or count wins",
            ));
        }
        if level["early"] == true && !(hands && wins(level)) {
            out.push((
                format!("{path}.early"),
                "only a number of hands that counts wins ends early",
            ));
        }
        let kept = json!({"lasting": level["keeps"], "resources": document["resources"],
            "tracks": document["tracks"], "conditions": document["conditions"],
            "zones": document["zones"], "presents": document["presents"]});
        for (place, text) in crate::campaign_path::faults(&kept) {
            let place = place.replacen("lasting", &format!("{path}.keeps"), 1);
            out.push((place, text));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seats(list: &[&str]) -> Vec<String> {
        list.iter().map(|seat| seat.to_string()).collect()
    }

    fn book(series: Value) -> Value {
        json!({"scoring": {"lines": [{"id": "a", "label": "Tricks", "count": 1}],
            "endings": [{"id": "done", "round": 1}], "series": series}})
    }

    /// A hand with these points, where the most wins.
    fn hand(points: &[(&str, i64)]) -> Value {
        let mut held = points.to_vec();
        held.sort_by_key(|(_, points)| -points);
        let top = held[0].1;
        let place = |own: i64| 1 + held.iter().filter(|(_, one)| *one > own).count();
        json!({"gives": "score", "ending": "done",
            "winners": held.iter().filter(|(_, own)| *own == top).map(|(seat, _)| seat).collect::<Vec<_>>(),
            "rows": held.iter().map(|(seat, own)| json!({"seat": seat, "total": own, "place": place(*own)})).collect::<Vec<_>>()})
    }

    fn play(book: &Value, hands: &[&[(&str, i64)]]) -> (Value, Vec<Next>) {
        let all = seats(&["ada", "bo"]);
        let mut kept = Value::Null;
        let mut out = Vec::new();
        for points in hands {
            let (held, next) = add(book, &kept, &hand(points), &all, &all, "ada");
            kept = held;
            out.push(next);
        }
        (kept, out)
    }

    const ADA: &[(&str, i64)] = &[("ada", 5), ("bo", 2)];
    const BO: &[(&str, i64)] = &[("ada", 1), ("bo", 4)];
    const EVEN: &[(&str, i64)] = &[("ada", 3), ("bo", 3)];

    fn winners(next: &Next) -> Option<Vec<String>> {
        match next {
            Next::Over(settled) => Some(names(settled, "winners")),
            Next::Hand(..) => None,
        }
    }

    #[test]
    fn a_series_ends_when_no_hand_that_is_left_can_change_the_winner() {
        let early = book(json!([{"goal": 3, "by": "wins", "early": true}]));
        assert!(faults(&early).is_empty(), "{:?}", faults(&early));
        let (_, next) = play(&early, &[ADA, ADA]);
        assert_eq!(next[0], Next::Hand(0, "bo".into()));
        assert_eq!(winners(&next[1]), Some(seats(&["ada"])));
        // One each, so the last hand decides it. A hand both win changes nothing.
        let (_, next) = play(&early, &[ADA, BO, EVEN]);
        assert_eq!(winners(&next[1]), None);
        assert_eq!(winners(&next[2]), Some(seats(&["ada", "bo"])));
        let whole = book(json!([{"goal": 3, "by": "wins"}]));
        assert_eq!(winners(&play(&whole, &[ADA, ADA]).1[1]), None);
    }

    #[test]
    fn level_players_share_play_on_or_get_nothing() {
        let play = |level: &str| {
            let book = book(json!([{"goal": 2, "by": "wins", "level": level}]));
            play(&book, &[ADA, BO, ADA])
                .1
                .iter()
                .map(winners)
                .collect::<Vec<_>>()
        };
        assert_eq!(play("share")[1], Some(seats(&["ada", "bo"])));
        assert_eq!(play("nobody")[1], Some(Vec::new()));
        assert_eq!(play("again")[1], None);
        assert_eq!(play("again")[2], Some(seats(&["ada"])));
    }

    #[test]
    fn points_add_up_and_the_fewest_can_win() {
        let mut book = book(json!([{"over": "goal", "goal": 6, "first": "loser"}]));
        let (kept, next) = play(&book, &[ADA, BO]);
        assert_eq!(next[0], Next::Hand(0, "bo".into()));
        // Six each.
        assert_eq!(winners(&next[1]), Some(seats(&["ada", "bo"])));
        assert_eq!(rows(&kept, "told").len(), 1);
        book["scoring"]["wins"] = json!("low");
        let (_, next) = play(&book, &[ADA, ADA]);
        let Next::Over(settled) = &next[1] else {
            panic!("somebody has ten");
        };
        assert_eq!(names(settled, "winners"), ["bo"]);
        assert_eq!(
            settled["rows"][0],
            json!({"seat": "bo", "total": 4, "parts": [2, 2], "place": 1})
        );
    }

    #[test]
    fn hands_make_matches_and_matches_make_a_series() {
        let book = book(json!([
            {"over": "goal", "goal": 2, "by": "wins"},
            {"over": "goal", "goal": 2, "by": "wins", "first": "loser"}]));
        let (kept, next) = play(&book, &[ADA, ADA, BO, BO, ADA]);
        assert_eq!(next[1], Next::Hand(1, "bo".into()));
        assert_eq!(next[3], Next::Hand(1, "ada".into()));
        assert_eq!(kept["levels"][0].as_array().unwrap().len(), 1);
        assert_eq!(kept["levels"][1].as_array().unwrap().len(), 2);
        let people = json!([{"id": "ada", "name": "Ada"}, {"id": "bo", "name": "Bo"}]);
        let shown = shown(&book, &kept, &people, false);
        assert_eq!(
            shown["now"],
            json!([
                "Match 3. The first to win 2 wins.",
                "Hand 2. The first to win 2 wins."
            ])
        );
        assert_eq!(
            shown["stand"],
            json!(["Match wins: Ada 1, Bo 1.", "Hand wins: Ada 1, Bo 0."])
        );
        assert_eq!(
            read(
                &now(&book, &kept, &seats(&["ada", "bo"]), "", false),
                "hand.tally",
                "ada"
            ),
            Some(1)
        );
    }

    #[test]
    fn whoever_has_nothing_left_is_out_and_the_start_passes_them_by() {
        let book =
            book(json!([{"over": "last", "leaves": [{"count": 1, "is": "at_most", "than": 0}]}]));
        let all = seats(&["ada", "bo", "cy"]);
        let played = hand(&[("ada", 1), ("bo", 0), ("cy", 0)]);
        let (kept, next) = add(
            &book,
            &Value::Null,
            &played,
            &all,
            &seats(&["ada", "cy"]),
            "ada",
        );
        assert_eq!(next, Next::Hand(0, "cy".into()));
        let (_, next) = add(&book, &kept, &played, &all, &seats(&["cy"]), "ada");
        assert_eq!(winners(&next), Some(seats(&["cy"])));
        let Next::Over(settled) = next else { panic!() };
        assert_eq!(settled["rows"][0]["seat"], "cy");
        assert!(faults(&book).is_empty(), "{:?}", faults(&book));
    }

    #[test]
    fn a_level_that_cannot_be_played_says_why() {
        let mut book = book(json!([
            {"over": "last", "first": "tallest", "keeps": {"numbers": ["gold"]}},
            {"over": "goal", "early": true}]));
        let at: Vec<String> = faults(&book).into_iter().map(|(at, _)| at).collect();
        let want = [
            "0.first",
            "0.leaves",
            "0.keeps.numbers.0",
            "1.goal",
            "1.early",
        ];
        assert_eq!(at, want.map(|at| format!("scoring.series.{at}")));
        book["scoring"]["series"] = json!([]);
        assert_eq!(faults(&book).len(), 1);
    }
}
