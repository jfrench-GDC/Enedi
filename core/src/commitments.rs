//! Private choices that several seats make before any of them is shown.
//!
//! A `choice` step with an `ask` and a `sealed` field is a sealed question. Each
//! seat gets its own answers, worked out when the question is put. It may pick
//! one or make an ordered list, and may change its mind until it locks in, if the
//! author lets it. Play goes on when every seat has locked in, in whatever order
//! they did so. A set that is kept stays sealed after the action ends, until an
//! `unseal` or an `each_answer` step opens it.
//!
//! What a seat picked lives in the question's `sealed` part, and then in the
//! table's `sealed` sets. [`hide`] takes both out of every other seat's view.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

/// The fields of `sealed`.
pub const SEALED_KEYS: [&str; 7] = [
    "tells", "change", "picks", "least", "repeat", "amount", "keep",
];
/// What the other seats learn before the reveal.
pub const TELLS: [&str; 2] = ["who", "nothing"];
/// Whose answers an `unseal` step opens.
pub const WHOSE: [&str; 2] = ["everyone", "self"];
/// The most answers one seat can put in order.
pub const MOST_PICKS: i64 = 12;
const ANSWERED: &str = "That seat already answered";
const UNKNOWN: &str = "Unknown option";

/// The name that holds what each seat picked, in the order they sit.
pub fn rows_name(question: &str) -> String {
    format!("sealed.{question}")
}

/// Whether an open question is one of these: sealed answers, an auction,
/// a trade or a chance to object.
pub fn joint(pause: &Value) -> bool {
    ["sealed", "auction", "trade", "window", "stakes"]
        .iter()
        .any(|part| pause[*part].is_object())
}

/// Whether a step seals its answers.
pub fn seals(step: &Value) -> bool {
    step["op"] == "choice" && step["sealed"].is_object()
}

/// Whether a step's answers stay sealed when its action ends.
pub fn keeps(step: &Value) -> bool {
    seals(step) && step["sealed"]["keep"] == true
}

/// How many answers a seat picks, and the fewest it may lock in.
pub fn picks(step: &Value) -> (i64, i64) {
    let most = step["sealed"]["picks"].as_i64().unwrap_or(1).max(1);
    let least = step["sealed"]["least"].as_i64().unwrap_or(most);
    (most, least.clamp(1, most))
}

/// The sealed part of a new question. `open` is what each seat may pick from.
pub fn opened(step: &Value, open: Map<String, Value>) -> Value {
    let (most, least) = picks(step);
    let sealed = &step["sealed"];
    json!({
        "tells": sealed["tells"].as_str().unwrap_or(TELLS[0]),
        "change": sealed["change"] == true,
        "repeat": sealed["repeat"] == true,
        "picks": most, "least": least,
        "open": open, "picked": {}, "moves": {},
    })
}

fn rows(node: &Value) -> impl Iterator<Item = &Value> {
    node.as_array().into_iter().flatten()
}

fn moves(sealed: &Value, seat: &str) -> i64 {
    sealed["moves"][seat].as_i64().unwrap_or(0)
}

/// How many times any seat has changed an open question. Two answers from one
/// seat are two requests, and this tells them apart.
pub fn stamp(pause: &Value) -> String {
    for part in ["auction", "trade", "window", "stakes"] {
        if let Some(moves) = pause[part]["moves"].as_i64() {
            return format!(":{moves}");
        }
    }
    let moves = pause["sealed"]["moves"].as_object();
    let all: i64 = moves
        .into_iter()
        .flat_map(Map::values)
        .filter_map(Value::as_i64)
        .sum();
    match pause["sealed"].is_object() {
        true => format!(":{all}"),
        false => String::new(),
    }
}

/// The fewest answers this seat has to pick. One that cannot pick an answer
/// twice may have fewer than the author asks for.
fn least(sealed: &Value, seat: &str) -> usize {
    let least = sealed["least"].as_u64().unwrap_or(1) as usize;
    match sealed["open"][seat]["options"].as_array() {
        Some(options) if sealed["repeat"] != true => least.min(options.len()),
        _ => least,
    }
}

fn most(sealed: &Value, seat: &str) -> usize {
    let most = sealed["picks"].as_u64().unwrap_or(1) as usize;
    match sealed["open"][seat]["options"].as_array() {
        Some(options) if sealed["repeat"] != true => most.min(options.len()),
        _ => most,
    }
}

/// What a seat picked, from what it was offered.
fn picked(open: &Value, choice: &Value) -> Result<Value, String> {
    if let Some(most) = open["write"].as_i64() {
        let words = choice["text"].as_str().unwrap_or("").trim();
        if words.is_empty() {
            return Err("Write something first".into());
        }
        if words.chars().count() as i64 > most {
            return Err(format!("Write at most {most} characters"));
        }
        return Ok(json!({"id": words, "label": words, "value": words}));
    }
    if let (Some(from), Some(to)) = (open["from"].as_i64(), open["to"].as_i64()) {
        let typed = choice["text"].as_str().map(str::trim);
        let number = match typed {
            Some(words) => words.parse::<i64>().ok(),
            None => choice["option"].as_i64().or(choice["value"].as_i64()),
        };
        return number
            .filter(|number| (from..=to).contains(number))
            .map(|number| json!({"id": number, "label": number.to_string(), "value": number}))
            .ok_or_else(|| format!("Choose a number from {from} to {to}"));
    }
    rows(&open["options"])
        .find(|row| !row["id"].is_null() && row["id"] == choice["option"])
        .cloned()
        .ok_or_else(|| UNKNOWN.into())
}

/// Take one press from a seat. Gives back the question as it then stands, or
/// says why the press is refused. `choice` picks an answer, or names what it
/// does: `lock` or `back`.
pub fn take(pause: &Value, seat: &str, choice: &Value) -> Result<Value, String> {
    let sealed = &pause["sealed"];
    if !rows(&pause["participants"]).any(|name| name == seat) {
        return Err("Wrong seat".into());
    }
    if pause["auction"].is_object() {
        let (auction, said) = crate::auctions::take(&pause["auction"], seat, choice)?;
        let mut next = pause.clone();
        let turn: Vec<&str> = crate::auctions::bidder(&auction).into_iter().collect();
        next["participants"] = json!(turn);
        next["said"] = json!([{"seat": seat, "picks": [{"label": said}]}]);
        next["auction"] = auction;
        return Ok(next);
    }
    if pause["stakes"].is_object() {
        let (stakes, said) = crate::pots::take(&pause["stakes"], seat, choice)?;
        let mut next = pause.clone();
        let front: Vec<&str> = crate::pots::speaker(&stakes).into_iter().collect();
        next["participants"] = json!(front);
        next["said"] = json!([{"seat": seat, "picks": [{"label": said}]}]);
        next["stakes"] = stakes;
        return Ok(next);
    }
    if pause["window"].is_object() {
        let (window, said) = crate::claims::take(&pause["window"], seat, choice)?;
        let mut next = pause.clone();
        next["participants"] = json!(crate::claims::waiting(&window));
        next["said"] = json!([{"seat": seat, "picks": [{"label": said}]}]);
        next["window"] = window;
        return Ok(next);
    }
    if pause["trade"].is_object() {
        let (trade, did) = crate::agreements::take(&pause["trade"], seat, choice)?;
        let mut next = pause.clone();
        let front: Vec<&str> = crate::agreements::speaker(&trade).into_iter().collect();
        next["participants"] = json!(front);
        let terms = match did == Some("send") && trade["private"] != true {
            true => trade["terms"].clone(),
            false => json!([]),
        };
        next["said"] = match did {
            Some(does) => json!({"does": does, "seat": seat, "terms": terms}),
            None => Value::Null,
        };
        next["trade"] = trade;
        return Ok(next);
    }
    if !pause["answers"][seat].is_null() {
        return Err(ANSWERED.into());
    }
    let at = moves(sealed, seat);
    if choice["at"].as_i64().is_some_and(|seen| seen != at) {
        return Err("That decision is no longer open".into());
    }
    let change = sealed["change"] == true;
    let mut mine: Vec<Value> = rows(&sealed["picked"][seat]).cloned().collect();
    let (most, least) = (most(sealed, seat), least(sealed, seat));
    let mut locks = false;
    // A saved test names what it does as it names any other answer.
    let free = |id: &str| !rows(&sealed["open"][seat]["options"]).any(|row| row["id"] == id);
    let named = choice["option"].as_str();
    let does = named.filter(|id| ["lock", "back"].contains(id) && free(id));
    match choice["do"].as_str().or(does) {
        Some("lock") if !mine.is_empty() && mine.len() >= least => locks = true,
        Some("lock") => return Err("Choose first".into()),
        Some("back") if change && !mine.is_empty() => {
            mine.pop();
        }
        Some(_) => return Err(UNKNOWN.into()),
        None => {
            let pick = picked(&sealed["open"][seat], choice)?;
            if most == 1 && change {
                mine.clear();
            }
            if mine.len() >= most {
                return Err("Take one back first".into());
            }
            if sealed["repeat"] != true && mine.iter().any(|row| row["id"] == pick["id"]) {
                return Err("You have already chosen that".into());
            }
            mine.push(pick);
            locks = !change && mine.len() >= most;
        }
    }
    let mut next = pause.clone();
    next["sealed"]["picked"][seat] = json!(mine);
    next["sealed"]["moves"][seat] = json!(at + 1);
    if locks {
        next["answers"][seat] = json!(true);
    }
    Ok(next)
}

/// What every seat picked, once all of them have locked in.
pub fn complete(pause: &Value) -> Option<Value> {
    if pause["auction"].is_object() {
        let over = crate::auctions::bidder(&pause["auction"]).is_none();
        return over.then(|| {
            let bids = crate::auctions::bids(&pause["auction"]).into_iter();
            bids.map(|(seat, bid)| json!({"seat": seat, "picks": [{"value": bid}]}))
                .collect()
        });
    }
    if pause["stakes"].is_object() {
        let over = crate::pots::speaker(&pause["stakes"]).is_none();
        return over.then(|| pause["stakes"].clone());
    }
    if pause["window"].is_object() {
        let over = crate::claims::waiting(&pause["window"]).is_empty();
        return over.then(|| pause["window"].clone());
    }
    if pause["trade"].is_object() {
        return crate::agreements::result(&pause["trade"]);
    }
    let locked = |seat: &&Value| pause["answers"][seat.as_str().unwrap_or("")] == true;
    let seats: Vec<&Value> = rows(&pause["participants"]).collect();
    let all = seats.iter().all(locked);
    all.then(|| {
        let of = |seat: &&Value| {
            let picks = &pause["sealed"]["picked"][seat.as_str().unwrap_or("")];
            json!({"seat": seat, "picks": picks})
        };
        seats.iter().map(of).collect()
    })
}

/// Who answered what, by the id of the answer. A seat that may put several in
/// order gave a list.
pub fn ledger(rows: &Value, several: bool) -> Value {
    let given = self::rows(rows).filter_map(|row| {
        let ids: Vec<&Value> = self::rows(&row["picks"]).map(|pick| &pick["id"]).collect();
        let given = match several {
            true => json!(ids),
            false => json!(ids.first()?),
        };
        Some((row["seat"].as_str()?.to_string(), given))
    });
    Value::Object(given.collect())
}

/// What this seat may press while the question is open: a list of rows with an
/// `id`, a `label`, and `write` or `number` where the player types.
pub fn offers(
    pause: &Value,
    seat: &str,
    decision: &str,
    name: &dyn Fn(&str) -> String,
) -> Option<Vec<Value>> {
    if pause["stakes"].is_object() {
        return Some(crate::pots::offers(pause, seat, decision));
    }
    if pause["window"].is_object() {
        return Some(crate::claims::offers(pause, seat, decision));
    }
    if pause["trade"].is_object() {
        return Some(crate::agreements::offers(pause, seat, decision, name));
    }
    if pause["auction"].is_object() {
        return Some(crate::auctions::offers(pause, seat, decision));
    }
    let sealed = pause["sealed"].as_object().map(|_| &pause["sealed"])?;
    let asked = rows(&pause["participants"]).any(|name| name == seat);
    if !asked || !pause["answers"][seat].is_null() {
        return Some(vec![]);
    }
    let open = &sealed["open"][seat];
    let mine: Vec<&Value> = rows(&sealed["picked"][seat]).collect();
    let (most, least) = (most(sealed, seat), least(sealed, seat));
    let change = sealed["change"] == true;
    let id = |press: String| format!("answer-{decision}-s{}-{press}", moves(sealed, seat));
    let prompt = pause["prompt"].as_str().unwrap_or("");
    let mut found = vec![];
    let room = mine.len() < most || (most == 1 && change);
    if room {
        if let Some(most) = open["write"].as_i64() {
            let asks = if prompt.is_empty() {
                "Write your answer"
            } else {
                prompt
            };
            found.push(json!({"id": id("write".into()), "label": asks, "write": most}));
        } else if let (Some(from), Some(to)) = (open["from"].as_i64(), open["to"].as_i64()) {
            let asks = if prompt.is_empty() {
                "Your number"
            } else {
                prompt
            };
            let digits = from.to_string().len().max(to.to_string().len());
            found.push(
                json!({"id": id("write".into()), "label": format!("{asks} ({from} to {to})"),
                "write": digits, "number": {"from": from, "to": to}}),
            );
        }
        for (index, option) in rows(&open["options"]).enumerate() {
            let used = mine.iter().any(|row| row["id"] == option["id"]);
            if used && (sealed["repeat"] != true || most == 1) {
                continue;
            }
            found.push(json!({"id": id(index.to_string()), "label": option["label"]}));
        }
    }
    let said = |rows: &[&Value]| {
        let labels = rows.iter().filter_map(|row| row["label"].as_str());
        labels.collect::<Vec<_>>().join(", ")
    };
    if change && most > 1 {
        if let Some(last) = mine.last() {
            let label = format!("Take back {}", said(&[last]));
            found.push(json!({"id": id("back".into()), "label": label}));
        }
    }
    if !mine.is_empty() && mine.len() >= least {
        let label = format!("Lock in {}", said(&mine));
        found.push(json!({"id": id("lock".into()), "label": label}));
    }
    Some(found)
}

/// What a press on one of the [`offers`] stands for. `None` when the question is
/// not sealed or the press belongs to another one.
pub fn pressed(pause: &Value, decision: &str, pressed: &str, command: &Value) -> Option<Value> {
    let seat = command["actor"].as_str()?;
    let sealed = joint(pause).then(|| &pause["sealed"])?;
    let rest = pressed
        .strip_prefix("answer-")?
        .strip_prefix(decision)?
        .strip_prefix("-s")?;
    let (at, press) = rest.split_once('-')?;
    let at = at.parse::<i64>().ok()?;
    if pause["trade"].is_object() {
        let mut choice = crate::agreements::press(press, &command["text"])?;
        choice["at"] = json!(at);
        choice["actor"] = json!(seat);
        return Some(choice);
    }
    let mut choice = json!({"at": at, "actor": seat});
    match press {
        "write" => choice["text"] = command["text"].clone(),
        "lock" | "back" | "pass" | "take" | "yes" | "no" | "match" | "fold" => {
            choice["do"] = json!(press)
        }
        index => {
            let options = &sealed["open"][seat]["options"];
            choice["option"] = options.get(index.parse::<usize>().ok()?)?["id"].clone();
        }
    }
    Some(choice)
}

/// What a stand-in presses next in a sealed question, when an author tries a rule
/// with nobody at the table. It gives the answer named, or the first one open.
pub fn stand_in(pause: &Value, seat: &str, option: Option<&str>) -> Option<Value> {
    if pause["auction"].is_object() {
        return Some(crate::auctions::stand_in(&pause["auction"], seat));
    }
    if pause["stakes"].is_object() {
        return Some(crate::pots::stand_in(seat));
    }
    if pause["window"].is_object() {
        return Some(crate::claims::stand_in(seat, option));
    }
    if pause["trade"].is_object() {
        return Some(crate::agreements::stand_in(&pause["trade"], seat));
    }
    let sealed = pause["sealed"].as_object().map(|_| &pause["sealed"])?;
    let (open, mine) = (&sealed["open"][seat], &sealed["picked"][seat]);
    let held = rows(mine).count();
    if held > 0 && held >= least(sealed, seat) {
        return Some(json!({"do": "lock", "actor": seat}));
    }
    if open["write"].is_i64() {
        let most = open["write"].as_i64().unwrap_or(1).max(1) as usize;
        let words: String = "Yes".chars().take(most).collect();
        return Some(json!({"text": words, "actor": seat}));
    }
    if let Some(most) = open["to"].as_i64() {
        return Some(json!({"option": most, "actor": seat}));
    }
    let free = |row: &&Value| {
        sealed["repeat"] == true || !rows(mine).any(|given| given["id"] == row["id"])
    };
    let choices: Vec<&Value> = rows(&open["options"]).filter(free).collect();
    let first = *choices.first()?;
    let named = choices
        .iter()
        .find(|row| option.is_some_and(|id| row["id"] == id));
    Some(json!({"option": named.map_or(&first["id"], |row| &row["id"]), "actor": seat}))
}

/// Take out of a view what other seats have picked and could pick, and who has
/// locked in where the author keeps that back too.
pub fn hide(value: &mut Value, seat: &str) {
    match value {
        Value::Object(map) => {
            for key in ["pause", "waiting"] {
                if let Some(pause) = map.get_mut(key).filter(|row| row["sealed"].is_object()) {
                    hide_question(pause, seat);
                }
                if let Some(pause) = map.get_mut(key) {
                    crate::auctions::hide(pause, seat);
                    crate::agreements::hide(pause, seat);
                    crate::pots::hide(pause, seat);
                }
            }
            if let Some(list) = map.get_mut("promises") {
                crate::agreements::hide_promises(list, seat);
            }
            if let Some(sets) = map.get_mut("sealed").and_then(Value::as_object_mut) {
                sets.retain(|_, set| set["run"].is_null());
                for set in sets.values_mut() {
                    if let Some(rows) = set.get_mut("rows").and_then(Value::as_array_mut) {
                        rows.retain(|row| row["seat"] == seat);
                    }
                }
            }
            map.values_mut().for_each(|child| hide(child, seat));
        }
        Value::Array(rows) => rows.iter_mut().for_each(|row| hide(row, seat)),
        _ => {}
    }
}

fn hide_question(pause: &mut Value, seat: &str) {
    for part in ["open", "picked", "moves"] {
        if let Some(part) = pause["sealed"][part].as_object_mut() {
            part.retain(|name, _| name == seat);
        }
    }
    if pause["sealed"]["tells"] == "nothing" {
        if let Some(answers) = pause["answers"].as_object_mut() {
            answers.retain(|name, _| name == seat);
        }
    }
}

/// The words the table hears when sealed answers are opened.
pub fn told(applied: &Value, said: usize, name: impl Fn(&str) -> String) -> Vec<String> {
    let new = rows(&applied["events"]).skip(said);
    new.filter_map(|event| {
        if event["id"] == "tallied" {
            return Some(crate::ballots::told(event));
        }
        if event["id"] == "bargained" {
            return crate::agreements::told(event, &name);
        }
        if event["id"] == "shared_out" {
            return crate::pots::told(event, &name);
        }
        if event["id"] != "revealed" {
            return None;
        }
        let said = rows(&event["payload"]["rows"]).filter_map(|row| {
            let labels = rows(&row["picks"]).filter_map(|pick| pick["label"].as_str());
            let labels: Vec<&str> = labels.collect();
            let who = name(row["seat"].as_str()?);
            (!labels.is_empty()).then(|| format!("{who}: {}.", labels.join(", ")))
        });
        let said: Vec<String> = said.collect();
        (!said.is_empty()).then(|| said.join(" "))
    })
    .collect()
}

/// Open the next answer of each seat named, or all of theirs. Gives back what was
/// opened. `set` keeps the rest.
pub fn open_next(set: &mut Value, only: Option<&str>, next: bool) -> Value {
    let mut opened = vec![];
    let Some(rows) = set["rows"].as_array_mut() else {
        return json!([]);
    };
    for row in rows.iter_mut() {
        if only.is_some_and(|seat| row["seat"] != seat) {
            continue;
        }
        let Some(picks) = row["picks"].as_array_mut().filter(|rows| !rows.is_empty()) else {
            continue;
        };
        let taken: Vec<Value> = match next {
            true => vec![picks.remove(0)],
            false => std::mem::take(picks),
        };
        opened.push(json!({"seat": row["seat"], "picks": taken}));
    }
    rows.retain(|row| row["picks"].as_array().is_some_and(|rows| !rows.is_empty()));
    json!(opened)
}

/// How much of a rule that still runs the table has heard already. What it did
/// before a question comes along again with the answer.
pub fn heard(session: &Value) -> usize {
    if session["pause"].is_object() {
        rows(&session["events"]).count()
    } else {
        0
    }
}

/// The order in which answers are acted on, one answer to a row. `numbers` is
/// what the author ranks the seats by. Rows that share a number share a place.
pub fn line_up(
    rows: &Value,
    by_answer: bool,
    numbers: &BTreeMap<String, i64>,
    low_first: bool,
    rounds: bool,
) -> Vec<Value> {
    let number = |seat: &str, pick: &Value| match by_answer {
        // Yes comes before no, as one is more than nothing.
        true => match &pick["value"] {
            Value::Bool(yes) => i64::from(*yes),
            value => value.as_i64().unwrap_or(0),
        },
        false => numbers.get(seat).copied().unwrap_or(0),
    };
    let ranked = by_answer || !numbers.is_empty();
    let seats: Vec<(&str, &Vec<Value>)> = self::rows(rows)
        .filter_map(|row| Some((row["seat"].as_str()?, row["picks"].as_array()?)))
        .collect();
    // Each batch is put in order on its own: one answer from everyone, or for a
    // seat that acts on its whole list at once, the first answer of each.
    let batches = match rounds {
        true => seats
            .iter()
            .map(|(_, picks)| picks.len())
            .max()
            .unwrap_or(0),
        false => 1,
    };
    let mut found = vec![];
    for round in 0..batches {
        let mut batch: Vec<(i64, &str, &[Value])> = seats
            .iter()
            .filter_map(|(seat, picks)| {
                let first = picks.get(round)?;
                let taken = match rounds {
                    true => &picks[round..=round],
                    false => &picks[..],
                };
                let number = number(seat, first);
                Some((if low_first { number } else { -number }, *seat, taken))
            })
            .collect();
        let keys: Vec<i64> = batch.iter().map(|row| row.0).collect();
        if ranked {
            batch.sort_by_key(|row| row.0);
        }
        for (at, (key, seat, picks)) in batch.into_iter().enumerate() {
            let better = keys.iter().filter(|other| **other < key).count();
            let same = keys.iter().filter(|other| **other == key).count();
            let (place, tied) = if ranked { (better, same) } else { (at, 1) };
            for pick in picks {
                found.push(json!({"seat": seat, "pick": pick, "place": place + 1, "tied": tied}));
            }
        }
    }
    found
}

/// Which seats still have something sealed, for each set the table keeps.
pub fn left(sets: &Value) -> Value {
    let sets = sets.as_object().into_iter().flatten();
    let left = sets
        .filter(|(_, set)| set["rows"].is_array())
        .map(|(name, set)| {
            let seats: Vec<&Value> = rows(&set["rows"]).map(|row| &row["seat"]).collect();
            (name.clone(), json!(seats))
        });
    Value::Object(left.collect())
}

/// Why an action that opens sealed answers cannot start: there are none.
pub fn blocked(left: &Value, procedure: &Value, seat: &str) -> Option<&'static str> {
    blocked_in(left, procedure, &procedure["steps"], seat)
}

/// A step under a branch may never run, so only what always runs is looked at.
fn blocked_in(left: &Value, procedure: &Value, steps: &Value, seat: &str) -> Option<&'static str> {
    for step in rows(steps) {
        // Another rule run from here may ask the question before it is read.
        if has_op(step, "call") {
            return None;
        }
        if step["op"] == "repeat" && step["over"].is_null() && step["stop_when"].is_null() {
            if let Some(reason) = blocked_in(left, procedure, &step["steps"], seat) {
                return Some(reason);
            }
        }
        let question = step["asked"].as_str().unwrap_or("");
        match step["op"].as_str() {
            Some("unseal") => {}
            // The answers come from this same action, so they will be there.
            Some("each_answer" | "tally") if !asks(&procedure["steps"], question) => {}
            _ => continue,
        }
        if asks(&procedure["steps"], question) {
            continue;
        }
        let seats = left[question].as_array().filter(|rows| !rows.is_empty());
        let Some(seats) = seats else {
            return Some(NOTHING);
        };
        if step["whose"] == "self" && !seats.iter().any(|name| name == seat) {
            return Some(NOTHING_OWN);
        }
    }
    None
}

/// The kinds of answer that can be put in order.
pub const RANKED: [&str; 3] = ["number", "boolean", "face"];
pub const NOTHING: &str = "Nothing is sealed yet";
pub const NOTHING_OWN: &str = "You have nothing sealed";

/// The steps that put a question to other seats.
pub const ASKS: [&str; 5] = ["choice", "auction", "trade", "challenge", "stake"];

/// Whether any of these steps puts this question.
fn asks(node: &Value, question: &str) -> bool {
    match node {
        Value::Array(rows) => rows.iter().any(|row| asks(row, question)),
        Value::Object(map) => {
            (ASKS.contains(&node["op"].as_str().unwrap_or(""))
                && node["as"] == question
                && !question.is_empty())
                || (!map.contains_key("lit") && map.values().any(|row| asks(row, question)))
        }
        _ => false,
    }
}

/// Whether this step, or any inside it, is one of these.
fn has_op(node: &Value, op: &str) -> bool {
    match node {
        Value::Array(rows) => rows.iter().any(|row| has_op(row, op)),
        Value::Object(map) => node["op"] == op || map.values().any(|row| has_op(row, op)),
        _ => false,
    }
}

/// The step that puts a question, wherever it is in these rules.
pub fn asked_by<'a>(node: &'a Value, question: &str) -> Option<&'a Value> {
    match node {
        Value::Array(rows) => rows.iter().find_map(|row| asked_by(row, question)),
        Value::Object(map) => {
            let asks = ASKS.contains(&node["op"].as_str().unwrap_or(""));
            if asks && node["ask"].is_object() && node["as"] == question {
                return Some(node);
            }
            let open = !map.contains_key("lit");
            open.then(|| map.values().find_map(|row| asked_by(row, question)))?
        }
        _ => None,
    }
}

/// The kind of value a question's answers have.
pub fn kind(step: &Value) -> &str {
    if step["sealed"]["amount"].is_object() || step["op"] == "auction" {
        return "number";
    }
    if step["op"] == "stake" {
        return "number";
    }
    if step["op"] == "trade" || step["op"] == "challenge" {
        return "boolean";
    }
    step["type"].as_str().unwrap_or("boolean")
}

type Env = BTreeMap<String, String>;
type Faults = Vec<(String, &'static str)>;

/// What later steps can read once a question has been put. Kept answers are read
/// only after a step has opened them.
pub fn declare(step: &Value, env: &mut Env) {
    let Some(name) = step["as"].as_str().filter(|_| step["ask"].is_object()) else {
        return;
    };
    let ledger = crate::questions::ledger(name);
    if keeps(step) {
        for name in [name.to_string(), ledger, rows_name(name)] {
            env.remove(&name);
        }
        return;
    }
    env.insert(rows_name(name), kind(step).into());
    if seals(step) {
        env.insert(name.to_string(), crate::questions::ANSWERS.into());
        env.insert(ledger, crate::questions::ANSWERS.into());
    }
}

/// What is wrong with the `sealed` part of a question, and where.
pub fn faults(step: &Value) -> Faults {
    let sealed = &step["sealed"];
    let mut out = Faults::new();
    let mut fault = |field: &str, text: &'static str| out.push((format!("sealed{field}"), text));
    let Some(map) = sealed.as_object() else {
        fault("", "say how these answers are sealed");
        return out;
    };
    for key in map
        .keys()
        .filter(|key| !SEALED_KEYS.contains(&key.as_str()))
    {
        fault(&format!(".{key}"), "a sealed question has no such field");
    }
    if !step["ask"].is_object() {
        fault("", "choose which seats answer in secret");
    }
    if sealed["tells"]
        .as_str()
        .is_some_and(|tells| !TELLS.contains(&tells))
        || (!sealed["tells"].is_null() && !sealed["tells"].is_string())
    {
        fault(".tells", "choose what the others learn before the reveal");
    }
    for key in ["change", "repeat", "keep"] {
        if !sealed[key].is_null() && !sealed[key].is_boolean() {
            fault(&format!(".{key}"), "this is on or off");
        }
    }
    let count = |key: &str| match &sealed[key] {
        Value::Null => Some(1),
        given => given.as_i64().filter(|n| (1..=MOST_PICKS).contains(n)),
    };
    let (most, least) = (count("picks"), count("least"));
    if most.is_none() {
        fault(".picks", "a seat picks from 1 to 12 answers");
    }
    if least.is_none() || least > most.or(Some(MOST_PICKS)) {
        fault(
            ".least",
            "the fewest answers is from 1 to the number a seat picks",
        );
    }
    let amount = !sealed["amount"].is_null();
    if amount && !step["options"].as_array().is_none_or(Vec::is_empty) {
        fault(
            ".amount",
            "a seat picks a number or one of the answers, not both",
        );
    }
    if amount && !sealed["amount"].is_object() {
        fault(".amount", "give the lowest and the highest number");
    }
    if (amount || !step["write"].is_null()) && most.is_some_and(|most| most > 1) {
        fault(".picks", "a number or a written answer is one answer");
    }
    if !step["name_as"].is_null() {
        out.push((
            "name_as".into(),
            "every seat has its own answer, so no one answer has a name to keep",
        ));
    }
    out
}

/// What is wrong with a step that opens or goes through answers. `kept` is
/// whether some rule keeps this question's answers sealed.
pub fn reader_faults(step: &Value, env: &Env, kept: bool, kind: &str) -> Faults {
    let mut out = Faults::new();
    let mut fault = |field: &str, text: &'static str| out.push((field.to_string(), text));
    let question = step["asked"].as_str().unwrap_or("");
    let open = env.contains_key(&rows_name(question));
    if step["op"] == "unseal" {
        if !kept {
            fault("asked", "choose a question whose answers are kept sealed");
        }
        let whose = step["whose"].as_str();
        if !step["whose"].is_null() && whose.is_none_or(|whose| !WHOSE.contains(&whose)) {
            fault("whose", "choose whose answers are opened");
        }
        if !step["next"].is_null() && !step["next"].is_boolean() {
            fault("next", "this is on or off");
        }
        if !step["as"].is_null() && !(whose == Some("self") && step["next"] == true) {
            fault("as", "only the acting player's next answer has one value");
        }
        return out;
    }
    if !open && !kept {
        fault("asked", "choose a question that other seats answer");
    }
    if step["as"].as_str().is_none_or(str::is_empty) {
        fault("as", "name the answer so these steps can read it");
    }
    if step["steps"].as_array().is_none_or(Vec::is_empty) {
        fault("steps", "add what happens for each answer");
    }
    let order = &step["order"];
    if !order.is_null() && order != "answer" && !order["by"].is_object() {
        fault("order", "choose whose answer comes first");
    }
    if order == "answer" && !RANKED.contains(&kind) {
        fault("order", "only numbers and yes or no have a highest answer");
    }
    for key in ["rounds", "low_first"] {
        if !step[key].is_null() && !step[key].is_boolean() {
            fault(key, "this is on or off");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(sealed: Value) -> Value {
        let step = json!({"op": "choice", "as": "plan", "sealed": sealed});
        let options = json!({"options": [{"id": "n", "label": "North", "value": "n"},
            {"id": "s", "label": "South", "value": "s"}]});
        let mut open = Map::new();
        open.insert("ada".into(), options.clone());
        open.insert("bo".into(), options);
        json!({"participants": ["ada", "bo"], "chosen": true, "answers": {}, "options": [],
            "sealed": opened(&step, open)})
    }

    fn pick(id: &str) -> Value {
        json!({ "option": id })
    }

    fn labels(pause: &Value, seat: &str) -> Vec<String> {
        let rows = offers(pause, seat, "d", &str::to_string).unwrap();
        let label = |row: &Value| row["label"].as_str().unwrap().to_string();
        rows.iter().map(label).collect()
    }

    #[test]
    fn an_answer_that_may_not_change_locks_at_once() {
        let open = asked(json!({}));
        let one = take(&open, "ada", &pick("n")).unwrap();
        assert_eq!(one["answers"], json!({"ada": true}));
        assert!(labels(&one, "ada").is_empty());
        assert_eq!(take(&one, "ada", &pick("s")).unwrap_err(), ANSWERED);
        assert!(complete(&one).is_none());
        let both = take(&one, "bo", &pick("s")).unwrap();
        let rows = complete(&both).unwrap();
        assert_eq!(ledger(&rows, false), json!({"ada": "n", "bo": "s"}));
    }

    #[test]
    fn a_seat_can_change_its_mind_until_it_locks_in() {
        let open = asked(json!({"change": true}));
        assert_eq!(labels(&open, "ada"), ["North", "South"]);
        assert!(take(&open, "ada", &json!({"do": "lock"})).is_err());
        let one = take(&open, "ada", &pick("n")).unwrap();
        assert_eq!(labels(&one, "ada"), ["South", "Lock in North"]);
        let two = take(&one, "ada", &pick("s")).unwrap();
        let done = take(&two, "ada", &json!({"do": "lock"})).unwrap();
        assert_eq!(done["sealed"]["picked"]["ada"][0]["id"], "s");
        assert_eq!(done["answers"], json!({"ada": true}));
    }

    #[test]
    fn a_list_is_put_in_order_and_taken_back_from_the_end() {
        let open = asked(json!({"change": true, "picks": 3, "least": 2, "repeat": true}));
        let one = take(&open, "bo", &pick("n")).unwrap();
        assert_eq!(labels(&one, "bo"), ["North", "South", "Take back North"]);
        let two = take(&one, "bo", &pick("n")).unwrap();
        let back = take(&two, "bo", &json!({"do": "back"})).unwrap();
        assert_eq!(back["sealed"]["picked"]["bo"].as_array().unwrap().len(), 1);
        let full = take(&take(&two, "bo", &pick("s")).unwrap(), "bo", &pick("s"));
        assert_eq!(full.unwrap_err(), "Take one back first");
        // Each answer once: two answers cannot fill three places.
        let once = asked(json!({"picks": 3}));
        let one = take(&once, "ada", &pick("n")).unwrap();
        assert!(take(&one, "ada", &pick("n")).is_err());
        let two = take(&one, "ada", &pick("s")).unwrap();
        assert_eq!(two["answers"]["ada"], true);
    }

    #[test]
    fn a_press_from_an_older_screen_is_refused() {
        let open = asked(json!({"change": true}));
        let row = offers(&open, "ada", "d.1", &str::to_string).unwrap()[1].clone();
        let id = row["id"].as_str().unwrap();
        let command = json!({"actor": "ada"});
        let choice = pressed(&open, "d.1", id, &command).unwrap();
        assert_eq!(choice["option"], "s");
        assert!(pressed(&open, "d.2", id, &command).is_none());
        let moved = take(&open, "ada", &choice).unwrap();
        let late = take(&moved, "ada", &choice).unwrap_err();
        assert_eq!(late, "That decision is no longer open");
        // Another seat's answer leaves this seat's screen as it was.
        let other = take(&open, "bo", &pick("n")).unwrap();
        assert!(take(&other, "ada", &choice).is_ok());
    }

    #[test]
    fn no_seat_sees_what_another_picked_or_could_pick() {
        for (tells, who) in [("who", json!({"ada": true})), ("nothing", json!({}))] {
            let open = asked(json!({"tells": tells}));
            let one = take(&open, "ada", &pick("n")).unwrap();
            let mut view = json!({"session": {"pause": one, "sealed": {
                "plan": {"rows": [{"seat": "ada", "picks": ["x"]}, {"seat": "bo", "picks": ["y"]}]},
                "plan#1": {"run": [{"seat": "ada"}]}}}});
            hide(&mut view, "bo");
            let pause = &view["session"]["pause"];
            assert_eq!(pause["answers"], who);
            assert_eq!(pause["sealed"]["picked"], json!({}));
            assert!(pause["sealed"]["open"]["ada"].is_null());
            assert!(pause["sealed"]["open"]["bo"].is_object());
            let kept = json!({"plan": {"rows": [{"seat": "bo", "picks": ["y"]}]}});
            assert_eq!(view["session"]["sealed"], kept);
        }
    }

    #[test]
    fn answers_are_acted_on_in_the_order_the_author_chose() {
        let pick = |n: i64| json!({"id": n, "value": n});
        let rows = json!([{"seat": "ada", "picks": [pick(5), pick(1)]},
            {"seat": "bo", "picks": [pick(7), pick(1)]}, {"seat": "cy", "picks": [pick(7)]}]);
        let said = |found: Vec<Value>| -> Vec<String> {
            let words = |row: &Value| {
                let seat = row["seat"].as_str().unwrap();
                format!(
                    "{seat}{}:{}/{}",
                    row["pick"]["id"], row["place"], row["tied"]
                )
            };
            found.iter().map(words).collect()
        };
        let none = BTreeMap::new();
        let whole = said(line_up(&rows, false, &none, false, false));
        assert_eq!(
            whole,
            ["ada5:1/1", "ada1:1/1", "bo7:2/1", "bo1:2/1", "cy7:3/1"]
        );
        let high = said(line_up(&rows, true, &none, false, true));
        assert_eq!(
            high,
            ["bo7:1/2", "cy7:1/2", "ada5:3/1", "ada1:1/2", "bo1:1/2"]
        );
        let ranks = BTreeMap::from([("ada".into(), 2), ("bo".into(), 3), ("cy".into(), 1)]);
        let low = said(line_up(&rows, false, &ranks, true, true));
        assert_eq!(
            low,
            ["cy7:1/1", "ada5:2/1", "bo7:3/1", "ada1:1/1", "bo1:2/1"]
        );
    }

    #[test]
    fn a_sealed_question_that_cannot_work_says_why() {
        let at = |sealed: Value| -> Vec<String> {
            let step = json!({"ask": {"who": "others"}, "options": [{"id": "n"}],
                "sealed": sealed});
            faults(&step).into_iter().map(|(at, _)| at).collect()
        };
        assert!(at(json!({"tells": "nothing", "picks": 3, "least": 2})).is_empty());
        assert_eq!(at(json!({"tells": "all"})), ["sealed.tells"]);
        assert_eq!(at(json!({"picks": 2, "least": 3})), ["sealed.least"]);
        assert_eq!(at(json!({"picks": 99})), ["sealed.picks"]);
        assert_eq!(at(json!({"amount": {}})), ["sealed.amount"]);
        assert_eq!(at(json!({"extra": 1})), ["sealed.extra"]);
    }

    #[test]
    fn an_action_is_held_back_only_when_nothing_can_be_sealed_by_then() {
        let open = json!({"op": "unseal", "asked": "bid"});
        let held = |steps: Value| blocked(&json!({}), &json!({ "steps": steps }), "a");
        assert_eq!(held(json!([open])), Some(NOTHING));
        assert_eq!(
            held(json!([{"op": "repeat", "max": 1, "steps": [open]}])),
            Some(NOTHING)
        );
        assert_eq!(
            held(json!([{"op": "call", "procedure": "ask"}, open])),
            None
        );
        let inside = json!([{"op": "call", "procedure": "ask"}, open]);
        assert_eq!(
            held(json!([{"op": "repeat", "max": 1, "steps": inside}])),
            None
        );
        assert_eq!(held(json!([{"op": "branch", "then": [open]}])), None);
    }
}
