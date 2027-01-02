//! Several tables that play the same deal, and how their results compare.
//!
//! A book says in `linked` how many tables there are, who is compared with whom
//! and when everybody may see it. Each table is a game of its own with its own
//! copy of everything. All they share is the chance that the deal goes by. One
//! record holds who sits where, each finished score, and what the GM corrected.
//!
//! Nothing here looks into a game. A table hands in its final score once. Until
//! all of them have, nobody is told more than which tables are still playing. The
//! ranking is worked out from the record each time, so a correction counts once
//! and no table's own history changes.

use serde_json::{json, Map, Value};

pub const KEYS: [&str; 7] = [
    "tables", "sides", "rotate", "score", "missing", "release", "correct",
];
/// Who is compared with whom.
pub const SIDES: [&str; 2] = ["seat", "team"];
/// What a result is worth beside the others from the same place.
pub const SCORES: [&str; 3] = ["margin", "places", "points"];
/// What a table that never finishes counts as.
pub const MISSING: [&str; 2] = ["out", "last"];
/// When everybody sees the comparison.
pub const RELEASE: [&str; 2] = ["all", "gm"];
pub const MOST_TABLES: i64 = 8;
const MOST_NAME: usize = 60;
const MOST_CHANGES: usize = 200;

/// The name of this part of the book, and of a table's own note about it.
pub const PART: &str = "linked";

const TOO_EARLY: &str = "The results stay closed until every table has finished";

fn rows<'a>(node: &'a Value, key: &str) -> &'a [Value] {
    node[key].as_array().map_or(&[], Vec::as_slice)
}

fn words<'a>(node: &'a Value, key: &str) -> &'a str {
    node[key].as_str().unwrap_or("")
}

fn setting<'a>(plan: &'a Value, key: &str, all: &[&'a str]) -> &'a str {
    plan[key].as_str().unwrap_or(all[0])
}

/// Whether this book is played at several tables.
pub fn used(document: &Value) -> bool {
    document[PART].is_object()
}

/// What is wrong with this part of a book, and where.
pub fn faults(document: &Value) -> Vec<(String, &'static str)> {
    let plan = &document[PART];
    if plan.is_null() {
        return Vec::new();
    }
    let Some(held) = plan.as_object() else {
        return vec![(PART.into(), "say how the tables are compared")];
    };
    let mut out = Vec::new();
    for key in held.keys().filter(|key| !KEYS.contains(&key.as_str())) {
        out.push((format!("{PART}.{key}"), "linked tables have no such field"));
    }
    if !plan["tables"]
        .as_i64()
        .is_some_and(|count| (2..=MOST_TABLES).contains(&count))
    {
        out.push((format!("{PART}.tables"), "play at two to eight tables"));
    }
    for (key, all) in [
        ("sides", &SIDES[..]),
        ("score", &SCORES[..]),
        ("missing", &MISSING[..]),
        ("release", &RELEASE[..]),
    ] {
        if !plan[key].is_null() && !plan[key].as_str().is_some_and(|held| all.contains(&held)) {
            out.push((format!("{PART}.{key}"), "choose one of the listed settings"));
        }
    }
    for key in ["rotate", "correct"] {
        if !plan[key].is_null() && !plan[key].is_boolean() {
            out.push((format!("{PART}.{key}"), "answer yes or no"));
        }
    }
    if crate::scoring::lines(document).is_empty() {
        out.push((
            PART.into(),
            "say what scores first, so there is something to compare",
        ));
    }
    if crate::scoring::endings(document).is_empty() {
        out.push((
            PART.into(),
            "say when the game is over, so a table can hand in its score",
        ));
    }
    if plan["sides"] == "team" && rows(&document["table"], "teams").is_empty() {
        out.push((format!("{PART}.sides"), "this book has no teams to compare"));
    }
    out
}

/// A record before anything is dealt. `seats` are the characters of the game, each
/// with its `id` and `name`. Names that were given before stay where they fit.
pub fn start(document: &Value, home: &str, seats: &[Value], before: &Value) -> Value {
    let plan = &document[PART];
    let count = plan["tables"].as_i64().unwrap_or(2).clamp(2, MOST_TABLES);
    let tables: Vec<Value> = (1..=count)
        .map(|n| json!({"id": n.to_string(), "label": format!("Table {n}")}))
        .collect();
    let mut people = Map::new();
    for table in &tables {
        let id = words(table, "id");
        let mut at = Map::new();
        for seat in seats.iter().map(|seat| words(seat, "id")) {
            if let Some(name) = before["people"][id][seat].as_str() {
                at.insert(seat.into(), json!(name));
            }
        }
        people.insert(id.into(), json!(at));
    }
    json!({
        "home": home, "stage": "setting", "plan": plan,
        "low": document["scoring"]["wins"] == "low",
        "teams": document["table"]["teams"], "seats": seats, "tables": tables,
        "people": people, "results": {}, "missing": [], "changes": [], "open": false,
        "done": {},
    })
}

fn label_of(all: &[Value], id: &str) -> String {
    let row = all.iter().find(|row| row["id"] == id);
    let named = |key: &str| {
        row.and_then(|row| row[key].as_str())
            .filter(|name| !name.trim().is_empty())
    };
    let name = named("label").or_else(|| named("name")).unwrap_or(id);
    name.to_string()
}

fn table_label(record: &Value, table: &str) -> String {
    label_of(rows(record, "tables"), table)
}

/// What has to be put right before the cards are dealt: nobody sits twice.
pub fn clashes(record: &Value) -> Vec<Value> {
    let mut seen: Vec<(String, String, String)> = Vec::new();
    let mut out = Vec::new();
    for table in rows(record, "tables") {
        let id = words(table, "id");
        for seat in rows(record, "seats").iter().map(|seat| words(seat, "id")) {
            let name = words(&record["people"][id], seat).trim();
            if name.is_empty() {
                continue;
            }
            let here = format!(
                "{} at {}",
                label_of(rows(record, "seats"), seat),
                table_label(record, id)
            );
            let same = name.to_lowercase();
            match seen.iter().find(|(other, ..)| *other == same) {
                Some((_, _, there)) => out.push(json!({"table": id, "seat": seat, "text":
                    format!("{name} sits twice: as {there} and as {here}.")})),
                None => seen.push((same, name.to_string(), here)),
            }
        }
    }
    out
}

/// Which tables have neither a score nor a note that none will come.
fn playing(record: &Value) -> Vec<String> {
    let ids = rows(record, "tables")
        .iter()
        .map(|table| words(table, "id"));
    ids.filter(|id| record["results"][id].is_null() && !left_out(record, id))
        .map(str::to_string)
        .collect()
}

fn left_out(record: &Value, table: &str) -> bool {
    rows(record, "missing").iter().any(|id| id == table)
}

/// Whether nobody waits for a table any more.
pub fn over(record: &Value) -> bool {
    record["stage"] == "playing" && playing(record).is_empty()
}

/// Whether everybody may see how the tables compare.
pub fn open(record: &Value) -> bool {
    over(record) && (record["plan"]["release"] != "gm" || record["open"] == true)
}

/// A table's final score. The first one counts. The same one again, and any that
/// comes after the results are open, changes nothing.
pub fn hand_in(record: &mut Value, table: &str, scores: &Value) -> bool {
    let known = rows(record, "tables").iter().any(|row| row["id"] == table);
    if record["stage"] != "playing" || !known || !record["results"][table].is_null() || open(record)
    {
        return false;
    }
    record["results"][table] = scores.clone();
    if let Some(missing) = record["missing"].as_array_mut() {
        missing.retain(|id| id != table);
    }
    true
}

/// What a finished game hands in: each character's points and side.
pub fn scores(plan: &Value, settled: &Value, teams: &Value) -> Value {
    let by_team = plan["sides"] == "team";
    let rows = rows(settled, "rows").iter().map(|row| {
        let seat = words(row, "seat");
        let side = match by_team {
            true => teams[seat].as_str().unwrap_or(""),
            false => seat,
        };
        json!({"seat": seat, "side": side, "points": row["total"]})
    });
    json!(rows.collect::<Vec<_>>())
}

/// Something the GM does with the record. The same `id` a second time gives the
/// same answer and changes nothing.
pub fn act(record: &mut Value, id: &str, body: &Value) -> Result<String, String> {
    if let Some(said) = record["done"][id].as_str().filter(|_| !id.is_empty()) {
        return Ok(said.to_string());
    }
    let table = words(body, "table").to_string();
    let known = rows(record, "tables").iter().any(|row| row["id"] == *table);
    let label = table_label(record, &table);
    let stage = words(record, "stage").to_string();
    let said = match words(body, "do") {
        "name" => {
            if stage != "setting" {
                return Err("The cards are dealt, so the places stay as they are".into());
            }
            let seat = words(body, "seat").to_string();
            if !known || !rows(record, "seats").iter().any(|row| row["id"] == *seat) {
                return Err("There is no such place".into());
            }
            let name: String = words(body, "name").trim().chars().take(MOST_NAME).collect();
            record["people"][&table][&seat] = json!(name);
            String::new()
        }
        "missing" => {
            if stage != "playing" || !known {
                return Err("Nothing waits for that table".into());
            }
            if !record["results"][&table].is_null() {
                return Err(format!("{label} has handed in its score"));
            }
            if open(record) {
                return Err("The results are open already".into());
            }
            if !left_out(record, &table) {
                if playing(record).len() == 1
                    && record["results"].as_object().is_none_or(Map::is_empty)
                {
                    return Err("At least one table has to finish".into());
                }
                if let Some(missing) = record["missing"].as_array_mut() {
                    missing.push(json!(table));
                }
            }
            format!("Nobody waits for {label} any more")
        }
        "release" => {
            if !over(record) {
                return Err(too_early(record));
            }
            record["open"] = json!(true);
            "Everybody sees the results now".into()
        }
        "correct" => correct(record, &table, body)?,
        _ => return Err("There is no such thing to do".into()),
    };
    if !id.is_empty() && stage == "playing" {
        record["done"][id] = json!(said);
    }
    Ok(said)
}

/// Put one side's points at one table right. The game itself stays as it was.
fn correct(record: &mut Value, table: &str, body: &Value) -> Result<String, String> {
    if record["plan"]["correct"] != true {
        return Err("These rules do not let a result be corrected".into());
    }
    if !over(record) {
        return Err(too_early(record));
    }
    let side = words(body, "side").to_string();
    let Some(was) = points(record, table, &side) else {
        return Err("There is no such result".into());
    };
    let Some(now) = body["points"].as_i64().filter(|now| now.abs() <= 1_000_000) else {
        return Err("Say how many points it should be".into());
    };
    let why: String = words(body, "why").trim().chars().take(200).collect();
    if why.is_empty() {
        return Err("Say why, so that everybody can read it".into());
    }
    let changes = record["changes"].as_array_mut().ok_or("no record")?;
    if changes.len() >= MOST_CHANGES {
        return Err("There are too many corrections already".into());
    }
    changes.push(json!({"table": table, "side": side, "was": was, "points": now, "why": why}));
    Ok(format!(
        "{} at {} now has {now} instead of {was}",
        side_label(record, &side),
        table_label(record, table)
    ))
}

fn too_early(record: &Value) -> String {
    let left: Vec<String> = playing(record)
        .iter()
        .map(|id| table_label(record, id))
        .collect();
    match left.as_slice() {
        [] => format!("{TOO_EARLY}."),
        left => format!("{TOO_EARLY}. Still playing: {}.", left.join(", ")),
    }
}

/// The sides in order: the book's teams, or its characters.
fn sides(record: &Value) -> Vec<String> {
    let all = match record["plan"]["sides"] == "team" {
        true => rows(record, "teams"),
        false => rows(record, "seats"),
    };
    all.iter().map(|row| words(row, "id").to_string()).collect()
}

fn side_label(record: &Value, side: &str) -> String {
    match record["plan"]["sides"] == "team" {
        true => label_of(rows(record, "teams"), side),
        false => label_of(rows(record, "seats"), side),
    }
}

/// What one side has at one table, with the last correction.
fn points(record: &Value, table: &str, side: &str) -> Option<i64> {
    let mine = |row: &&Value| row["table"] == table && row["side"] == side;
    if let Some(row) = rows(record, "changes").iter().rev().find(mine) {
        return row["points"].as_i64();
    }
    let all = record["results"][table].as_array()?;
    let here: Vec<i64> = all
        .iter()
        .filter(|row| row["side"] == side)
        .filter_map(|row| row["points"].as_i64())
        .collect();
    (!here.is_empty()).then(|| here.iter().fold(0i64, |sum, one| sum.saturating_add(*one)))
}

/// What each result from the same place is worth beside the others.
fn worth(how: &str, low: bool, all: &[Option<i64>]) -> Vec<Option<i64>> {
    let way = |points: i64| match low {
        true => points.saturating_neg(),
        false => points,
    };
    let one = |(at, mine): (usize, &Option<i64>)| {
        let mine = (*mine)?;
        let others = all.iter().enumerate().filter(|(other, _)| *other != at);
        let others = others.filter_map(|(_, other)| *other);
        Some(match how {
            "points" => mine,
            "places" => others
                .map(|other| match way(mine).cmp(&way(other)) {
                    std::cmp::Ordering::Greater => 2,
                    std::cmp::Ordering::Equal => 1,
                    std::cmp::Ordering::Less => 0,
                })
                .sum(),
            _ => others.fold(0i64, |sum, other| {
                sum.saturating_add(way(mine).saturating_sub(way(other)))
            }),
        })
    };
    all.iter().enumerate().map(one).collect()
}

/// Everything about how the tables compare: each place with its result at every
/// table, and the ranking. It is worked out from the record every time.
pub fn compared(record: &Value) -> Value {
    let plan = &record["plan"];
    let low = record["low"] == true;
    let how = setting(plan, "score", &SCORES);
    let tables: Vec<String> = (rows(record, "tables").iter())
        .map(|table| words(table, "id").to_string())
        .collect();
    let sides = sides(record);
    let rotate = plan["rotate"] == true;
    // Who plays which side where: the same people move on by one side a table.
    let entrants = match rotate {
        true => sides.len(),
        false => sides.len() * tables.len(),
    };
    let entrant = |table: usize, side: usize| match rotate {
        true => (side + table) % sides.len(),
        false => table * sides.len() + side,
    };
    let mut total = vec![0i64; entrants];
    let mut places: Vec<Vec<(usize, Value)>> = vec![Vec::new(); entrants];
    let mut counted = vec![false; entrants];
    let mut shown = Vec::new();
    for (at, side) in sides.iter().enumerate() {
        let mut all: Vec<Option<i64>> = (tables.iter())
            .map(|table| points(record, table, side))
            .collect();
        let real: Vec<bool> = all.iter().map(Option::is_some).collect();
        if plan["missing"] == "last" {
            let known = all.iter().flatten().copied();
            let worst = if low { known.max() } else { known.min() };
            all.iter_mut().for_each(|one| *one = one.or(worst));
        }
        let worth = worth(how, low, &all);
        let mut here = Vec::new();
        for (n, table) in tables.iter().enumerate() {
            let who = entrant(n, at);
            let changed = (rows(record, "changes").iter())
                .find(|row| row["table"] == **table && row["side"] == **side);
            let mut row = json!({"table": table_label(record, table), "points": all[n],
                "worth": worth[n], "who": who});
            if !real[n] {
                row["missing"] = json!(true);
            }
            if let Some(first) = changed {
                row["was"] = first["was"].clone();
            }
            here.push(row);
            if let Some(worth) = worth[n] {
                total[who] = total[who].saturating_add(worth);
                counted[who] = true;
            }
            let people = people(record, table, side);
            places[who].push((
                n,
                json!({"table": table_label(record, table),
                "side": side_label(record, side), "people": people}),
            ));
        }
        shown.push(json!({"id": side, "label": side_label(record, side), "rows": here}));
    }
    // What a competitor plays is told table by table.
    let places: Vec<Vec<Value>> = (places.into_iter())
        .map(|mut all| {
            all.sort_by_key(|(table, _)| *table);
            all.into_iter().map(|(_, place)| place).collect()
        })
        .collect();
    // Plain points keep the book's own way round. The others always count up.
    let way = |points: i64| match low && how == "points" {
        true => points,
        false => points.saturating_neg(),
    };
    let mut ranking: Vec<Value> = (0..entrants)
        .map(|who| {
            let ahead = (0..entrants).filter(|other| counted[*other] && counted[who]);
            let ahead = ahead.filter(|other| way(total[*other]) < way(total[who]));
            let place = ahead.count() + 1;
            let level = (0..entrants)
                .filter(|other| counted[*other] && total[*other] == total[who])
                .count();
            json!({"who": who, "name": name_of(&places[who]), "total": total[who],
                "place": counted[who].then_some(place), "level": counted[who] && level > 1,
                "plays": places[who]})
        })
        .collect();
    ranking.sort_by_key(|row| row["place"].as_u64().unwrap_or(u64::MAX));
    for row in shown
        .iter_mut()
        .flat_map(|side| side["rows"].as_array_mut().into_iter().flatten())
    {
        let who = row["who"].as_u64().unwrap_or(0) as usize;
        row["who"] = json!(name_of(&places[who]));
    }
    json!({"sides": shown, "ranking": ranking, "score": how,
        "changes": rows(record, "changes").iter().map(|row| json!({
            "table": table_label(record, words(row, "table")),
            "side": side_label(record, words(row, "side")),
            "was": row["was"], "points": row["points"], "why": row["why"],
        })).collect::<Vec<_>>()})
}

/// The names at one table on one side. A team's seats are known once it has played.
fn people(record: &Value, table: &str, side: &str) -> Vec<String> {
    let of_side = |seat: &str| match record["plan"]["sides"] == "team" {
        true => rows(&record["results"], table)
            .iter()
            .any(|row| row["seat"] == seat && row["side"] == side),
        false => seat == side,
    };
    rows(record, "seats")
        .iter()
        .map(|seat| words(seat, "id"))
        .filter(|seat| of_side(seat))
        .map(|seat| words(&record["people"][table], seat).trim().to_string())
        .filter(|name| !name.is_empty())
        .collect()
}

/// What a competitor is called: its people, or where it sat.
fn name_of(places: &[Value]) -> String {
    let names: Vec<&str> = places
        .iter()
        .flat_map(|place| rows(place, "people"))
        .filter_map(Value::as_str)
        .collect();
    if !names.is_empty() {
        return names.join(", ");
    }
    let sat = places
        .iter()
        .map(|place| format!("{} at {}", words(place, "side"), words(place, "table")));
    sat.collect::<Vec<_>>().join(", ")
}

/// What a desk at `table` shows of this. Only the GM sees who sits elsewhere before
/// the results are open, and nobody sees a score before then.
pub fn shown(record: &Value, table: &str, gm: bool) -> Value {
    let stage = words(record, "stage");
    let waits = playing(record);
    let tables = rows(record, "tables").iter().map(|row| {
        let id = words(row, "id");
        let state = match (
            stage,
            left_out(record, id),
            waits.iter().any(|one| one == id),
        ) {
            ("playing", true, _) => "missing",
            ("playing", _, false) => "done",
            _ => "playing",
        };
        json!({"id": id, "label": row["label"], "state": state})
    });
    let is_open = open(record);
    let mut out = json!({"stage": stage, "table": table, "label": table_label(record, table),
        "tables": tables.collect::<Vec<_>>(), "open": is_open});
    out["says"] = json!(match stage {
        "setting" => "Every table gets the same deal once the GM has seated everybody.".into(),
        _ if is_open => "Every table has finished.".into(),
        _ if waits.is_empty() => "Every table has finished. The GM opens the results.".into(),
        _ => too_early(record),
    });
    if is_open {
        out["compared"] = compared(record);
    }
    if gm {
        out["seats"] = record["seats"].clone();
        out["people"] = record["people"].clone();
        out["clashes"] = json!(clashes(record));
        out["may_open"] = json!(stage == "playing" && waits.is_empty() && !is_open);
        out["may_correct"] = json!(is_open && record["plan"]["correct"] == true);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(plan: Value) -> Value {
        json!({"scoring": {"lines": [{"id": "gold", "count": "gold"}],
            "endings": [{"id": "over"}]}, "linked": plan})
    }

    fn match_of(plan: Value) -> Value {
        let seats = [
            json!({"id": "ada", "name": "Ada"}),
            json!({"id": "bo", "name": "Bo"}),
        ];
        let mut record = start(&book(plan), "home", &seats, &Value::Null);
        record["stage"] = json!("playing");
        record
    }

    fn end(record: &mut Value, table: &str, ada: i64, bo: i64) -> bool {
        let settled = json!({"rows": [{"seat": "ada", "total": ada}, {"seat": "bo", "total": bo}]});
        let scores = scores(&record["plan"], &settled, &Value::Null);
        hand_in(record, table, &scores)
    }

    fn places(record: &Value) -> Vec<(String, i64, u64)> {
        rows(&compared(record), "ranking")
            .iter()
            .map(|row| {
                (
                    words(row, "name").to_string(),
                    row["total"].as_i64().unwrap(),
                    row["place"].as_u64().unwrap_or(0),
                )
            })
            .collect()
    }

    #[test]
    fn the_same_place_is_compared_and_people_who_move_on_add_up() {
        let mut record = match_of(json!({"tables": 2, "rotate": true}));
        assert!(end(&mut record, "1", 10, 4));
        let early = act(&mut record, "r", &json!({"do": "release"})).unwrap_err();
        assert!(early.contains("Table 2"), "{early}");
        assert!(shown(&record, "1", true)["compared"].is_null());
        assert!(!shown(&record, "1", true).to_string().contains("10"));
        assert!(!end(&mut record, "1", 99, 0), "the first score stays");
        assert!(end(&mut record, "2", 7, 5));
        // As Ada: 10 against 7. As Bo: 4 against 5. Whoever was Ada at table 1 was
        // Bo at table 2, so they are 3 and 1 up.
        let all = places(&record);
        assert_eq!(all[0], ("Ada at Table 1, Bo at Table 2".into(), 4, 1));
        assert_eq!(all[1].1, -4);
        assert!(shown(&record, "1", false)["people"].is_null());
    }

    #[test]
    fn a_correction_counts_once_and_level_results_share_a_place() {
        let mut record = match_of(json!({"tables": 3, "score": "places", "correct": true}));
        let fix =
            json!({"do": "correct", "table": "2", "side": "ada", "points": 9, "why": "Recount"});
        assert!(end(&mut record, "1", 9, 1));
        assert!(
            act(&mut record, "c", &fix).is_err(),
            "not before all are in"
        );
        assert!(end(&mut record, "2", 5, 1) && end(&mut record, "3", 7, 2));
        let before = record["results"].clone();
        act(&mut record, "c", &fix).unwrap();
        act(&mut record, "c", &fix).unwrap();
        assert_eq!(record["changes"].as_array().unwrap().len(), 1);
        assert_eq!(record["results"], before);
        let compared = compared(&record);
        let ada = &compared["sides"][0]["rows"];
        assert_eq!((&ada[0]["worth"], &ada[1]["worth"]), (&json!(3), &json!(3)));
        assert_eq!((&ada[2]["worth"], &ada[1]["was"]), (&json!(0), &json!(5)));
        let first = &compared["ranking"][0];
        assert_eq!((&first["place"], &first["total"]), (&json!(1), &json!(4)));
    }

    #[test]
    fn a_table_that_never_finishes_counts_as_the_book_says() {
        for (missing, worth) in [("out", json!(null)), ("last", json!(-3))] {
            let mut record = match_of(json!({"tables": 3, "missing": missing}));
            let gone = json!({"do": "missing", "table": "3"});
            assert!(end(&mut record, "1", 8, 2) && end(&mut record, "2", 5, 2));
            assert!(!open(&record));
            act(&mut record, "m", &gone).unwrap();
            assert!(open(&record));
            assert!(!end(&mut record, "3", 99, 99), "too late");
            let row = compared(&record)["sides"][0]["rows"][2].clone();
            assert_eq!((&row["worth"], &row["missing"]), (&worth, &json!(true)));
        }
    }

    #[test]
    fn nobody_sits_twice_and_a_repair_clears_it() {
        let seats = [
            json!({"id": "ada", "name": "Ada"}),
            json!({"id": "bo", "name": "Bo"}),
        ];
        let mut record = start(&book(json!({"tables": 2})), "home", &seats, &Value::Null);
        let name = |table: &str, seat: &str, name: &str| json!({"do": "name", "table": table, "seat": seat, "name": name});
        act(&mut record, "", &name("1", "ada", "Kim")).unwrap();
        act(&mut record, "", &name("2", "bo", " kim")).unwrap();
        assert_eq!(clashes(&record).len(), 1);
        act(&mut record, "", &name("2", "bo", "Lee")).unwrap();
        assert!(clashes(&record).is_empty());
        assert!(act(&mut record, "", &name("9", "bo", "Lee")).is_err());
    }

    #[test]
    fn a_low_score_can_win_and_a_book_needs_something_to_compare() {
        let mut record = match_of(json!({"tables": 2, "score": "points"}));
        record["low"] = json!(true);
        assert!(end(&mut record, "1", 3, 5) && end(&mut record, "2", 4, 3));
        let all = places(&record);
        assert_eq!((all[0].1, all[0].2, all[1].2, all[3].1), (3, 1, 1, 5));
        assert!(faults(&book(json!({"tables": 2}))).is_empty());
        assert_eq!(faults(&json!({"linked": {"tables": 1, "x": 1}})).len(), 4);
        assert_eq!(
            faults(&book(json!({"tables": 2, "sides": "team"}))).len(),
            1
        );
    }
}
