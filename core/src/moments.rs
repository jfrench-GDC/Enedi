//! Going back to an earlier moment of the same game.
//!
//! A book with a `moments` page says when a moment is kept, how many are, and who
//! has to agree before the table goes back to one. A `moment` step keeps one
//! itself, or closes those before it, once something was shown that nobody can
//! forget. The play that is left behind is kept as a line of its own, and the
//! table can return to it.
//!
//! The campaign holds a short list under `rewind`. Each moment itself is a row of
//! its own beside the table's state (see `past_commands`), so an action does not
//! save them all again. What players learned since then stays known to them.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::past_commands::Row;
use crate::remembered::MEMORIES;
use crate::scenario_play::{self, Authority};
use crate::scoring::Faults;
use crate::turns;

/// Where a campaign keeps the list of its moments, and where the moments go.
pub const KEPT: &str = "rewind";
pub const ROWS: &str = "moments";

const KEYS: [&str; 5] = ["at", "keep", "agree", "dice", "secrets"];
/// When a moment is kept. `step` leaves it to the book's own steps.
pub const TIMES: [&str; 4] = ["turn", "round", "place", "step"];
/// Who has to agree.
pub const AGREES: [&str; 3] = ["everyone", "most", "host"];
/// Whether the dice fall anew, or as they fell before.
pub const DICE: [&str; 2] = ["new", "same"];
/// Whether what a player learned stays known, or closes the moments before it.
pub const SECRETS: [&str; 2] = ["known", "close"];
/// What a `moment` step can do.
pub const DOES: [&str; 2] = ["keep", "close"];
/// The most moments a table keeps.
pub const MOST: u64 = 10;

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

fn rows<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}

fn number(value: &Value, key: &str) -> u64 {
    value[key].as_u64().unwrap_or(0)
}

/// Whether a table of this book can go back.
pub fn used(document: &Value) -> bool {
    document["moments"].is_object()
}

/// What one setting of the page says, or what it means when nobody set it.
pub fn setting<'a>(document: &'a Value, key: &str) -> &'a str {
    let first = match key {
        "at" => TIMES[0],
        "agree" => AGREES[0],
        "dice" => DICE[0],
        _ => SECRETS[0],
    };
    document["moments"][key].as_str().unwrap_or(first)
}

/// How many moments a table keeps.
pub fn most(document: &Value) -> u64 {
    let set = document["moments"]["keep"].as_u64().unwrap_or(3);
    set.clamp(1, MOST)
}

/// What is wrong with the page, and where.
pub fn faults(document: &Value) -> Faults {
    let mut out = Faults::new();
    let page = &document["moments"];
    if page.is_null() {
        return out;
    }
    let Some(keys) = page.as_object() else {
        out.push(("moments".into(), "say when a moment is kept"));
        return out;
    };
    for key in keys.keys().filter(|key| !KEYS.contains(&key.as_str())) {
        out.push((format!("moments.{key}"), "this page has no such field"));
    }
    let kinds: [(&str, &[&str]); 4] = [
        ("at", &TIMES),
        ("agree", &AGREES),
        ("dice", &DICE),
        ("secrets", &SECRETS),
    ];
    for (key, allowed) in kinds {
        let said = &page[key];
        if !said.is_null() && !said.as_str().is_some_and(|said| allowed.contains(&said)) {
            out.push((format!("moments.{key}"), "choose one of the listed answers"));
        }
    }
    let keep = &page["keep"];
    if !keep.is_null() && !keep.as_u64().is_some_and(|keep| (1..=MOST).contains(&keep)) {
        out.push(("moments.keep".into(), "keep from 1 to 10 moments"));
    }
    let timed = matches!(setting(document, "at"), "turn" | "round");
    if timed && !turns::used(document) {
        let text = "the book has no turns yet. Set them under Turns, or choose another time";
        out.push(("moments.at".into(), text));
    }
    out
}

/// What is wrong with the `moment` steps, and where.
pub fn step_faults(document: &Value) -> Faults {
    fn walk(document: &Value, steps: &Value, path: &str, out: &mut Faults) {
        for (index, step) in steps.as_array().into_iter().flatten().enumerate() {
            let at = format!("{path}.{index}");
            if step["op"] == "moment" {
                for (field, text) in step_fault(document, step) {
                    out.push((format!("{at}.{field}"), text));
                }
            }
            for key in ["steps", "then", "else"] {
                walk(document, &step[key], &format!("{at}.{key}"), out);
            }
        }
    }
    let mut out = Faults::new();
    for row in rows(document, "procedures") {
        let path = format!("procedures.{}.steps", row["id"].as_str().unwrap_or("?"));
        walk(document, &row["steps"], &path, &mut out);
    }
    out
}

fn step_fault(document: &Value, step: &Value) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    if !DOES.contains(&text(step, "do")) {
        out.push(("do", "choose whether to keep a moment or to close them"));
    }
    if !step["label"].is_null() && !step["label"].is_string() {
        out.push(("label", "write the name in words"));
    }
    if !used(document) {
        let text = "this book does not go back yet. Set that up under Play, Going back";
        out.push(("do", text));
    }
    out
}

/// What sets one moment apart from the next, and how the table calls it.
fn stands(campaign: &Value) -> (Value, String) {
    let document = &campaign["document"];
    let place = text(campaign, "current_location");
    if setting(document, "at") == "place" {
        let name = scenario_play::place_name(campaign, place);
        return (json!(place), format!("At {name}"));
    }
    let seats = scenario_play::seats(campaign);
    let now = turns::now(document, &campaign["session"]["seating"], &seats);
    let Some(now) = now else {
        return (Value::Null, String::new());
    };
    if setting(document, "at") == "round" {
        return (json!(now.round), format!("Round {}", now.round));
    }
    let whose: Vec<&str> = now.acting().into_iter().take(1).collect();
    // Where all act at once, one of them being done starts nothing new.
    let mut phases = rows(&document["turns"], "phases").iter();
    if phases.any(|row| row["id"] == now.id() && row["who"] == "everyone") {
        let label = format!("Round {}, {}", now.round, now.phase());
        return (json!([now.round, now.id()]), label);
    }
    let name = whose.first().map_or(String::new(), |seat| {
        turns::name_of(seat, &campaign["scenario"]["party"]).to_string()
    });
    let label = format!("Round {}, {name}'s turn", now.round);
    (json!([now.round, now.id(), whose]), label)
}

/// The campaign without what is kept beside it.
fn bare(campaign: &Value) -> Value {
    let mut bare = campaign.clone();
    if let Some(all) = bare.as_object_mut() {
        for key in [ROWS, KEPT, MEMORIES] {
            all.remove(key);
        }
    }
    if let Some(log) = bare.pointer_mut("/session/command_log") {
        *log = json!({});
    }
    bare
}

/// The seats that know each fact. A moment cannot make them forget it.
fn known(campaign: &Value) -> BTreeMap<(String, String), (&Value, Vec<&str>)> {
    let facts = rows(campaign, "facts").iter();
    facts
        .map(|row| {
            let who = rows(row, "known_by").iter().filter_map(Value::as_str);
            let key = (text(row, "id").to_string(), text(row, "text").to_string());
            (key, (row, who.collect()))
        })
        .collect()
}

fn learned(before: &Value, after: &Value) -> bool {
    let old = known(before);
    known(after).iter().any(|(key, (_, who))| {
        let knew = old.get(key).map_or(&[][..], |(_, who)| who.as_slice());
        who.iter().any(|seat| !knew.contains(seat))
    })
}

/// How many commands and memories there were: the numbers of the last of each.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ends {
    pub log: u64,
    pub memories: u64,
    /// Whether the last command was refused.
    pub refused: bool,
}

struct Shelf {
    index: Value,
    most: u64,
    rows: Vec<Row>,
}

impl Shelf {
    fn new(campaign: &Value) -> Self {
        let mut index = campaign[KEPT].clone();
        if !index.is_object() {
            index = json!({"count": 0, "line": 0, "list": []});
        }
        Self {
            index,
            most: most(&campaign["document"]),
            rows: Vec::new(),
        }
    }

    fn list(&mut self) -> &mut Vec<Value> {
        if !self.index["list"].is_array() {
            self.index["list"] = json!([]);
        }
        self.index["list"].as_array_mut().expect("a list")
    }

    /// Nobody can go back behind this.
    fn shut(&mut self) {
        for entry in self.list() {
            entry["shut"] = json!(true);
        }
        self.index["ask"] = Value::Null;
    }

    /// Put a row in its slot. What lay there can no longer be gone back to.
    fn place(&mut self, id: &str, mut entry: Value, slot: String, mut row: Value) {
        entry["id"] = json!(id);
        entry["slot"] = json!(slot);
        row["id"] = json!(id);
        let gone: Vec<Value> = self
            .list()
            .iter()
            .filter(|old| old["slot"] == *slot)
            .map(|old| old["id"].clone())
            .collect();
        self.list().retain(|old| old["slot"] != *slot);
        if gone.contains(&self.index["ask"]["moment"]) {
            self.index["ask"] = Value::Null;
        }
        self.list().push(entry);
        self.rows.push((String::new(), slot, row));
    }

    fn keep(&mut self, campaign: &Value, label: &str, ends: Ends) {
        let count = number(&self.index, "count") + 1;
        self.index["count"] = json!(count);
        let label = match label.trim() {
            "" => format!("Moment {count}"),
            label => label.to_string(),
        };
        let entry = json!({"at": count, "label": label, "log": ends.log,
            "memories": ends.memories});
        let slot = format!("m{}", count % self.most);
        let row = json!({"campaign": bare(campaign)});
        self.place(&format!("moment-{count}"), entry, slot, row);
    }
}

/// Keep the moments that an action came to, or close those behind it. `next` gets
/// its new list, and the rows to save beside it come back.
pub(crate) fn keep(
    state: &Value,
    next: &mut Value,
    id: &str,
    ends: (Ends, Ends),
    kind: &str,
) -> Vec<Row> {
    let (before, after) = (&state["campaigns"][id], &next["campaigns"][id]);
    if !used(&after["document"])
        || !before["scenario"].is_object()
        || before["scenario"]["id"] != after["scenario"]["id"]
    {
        return Vec::new();
    }
    let mut shelf = Shelf::new(after);
    let waits = |campaign: &Value| {
        let waiting = |at: &str| campaign.pointer(at).is_some_and(|row| !row.is_null());
        waiting("/pending") || waiting("/session/pause")
    };
    if number(&shelf.index, "count") == 0 && !waits(before) {
        shelf.keep(before, "The start", ends.0);
        shelf.index["mark"] = stands(before).0;
    }
    if !waits(after) {
        if setting(&after["document"], "secrets") == "close" && learned(before, after) {
            shelf.shut();
        }
        let (mark, label) = stands(after);
        let moved = setting(&after["document"], "at") != "step" && shelf.index["mark"] != mark;
        let mut due = moved.then_some(label);
        // What an action did stays in its session until the next one, and a
        // refusal is logged without one. and a
        // refusal is logged without one.
        let played = ends.1.log > ends.0.log && !ends.1.refused;
        let told = rows(&after["session"], "events").iter();
        for event in told.filter(|event| played && event["id"] == "moment") {
            match text(&event["payload"], "do") {
                "close" => {
                    shelf.shut();
                }
                _ => {
                    let label = text(&event["payload"], "label").to_string();
                    due = Some(label);
                }
            }
        }
        if let Some(label) = due {
            shelf.keep(after, &label, ends.1);
        }
        shelf.index["mark"] = mark;
    }
    let mut rows = std::mem::take(&mut shelf.rows);
    for row in &mut rows {
        row.0 = kind.to_string();
    }
    next["campaigns"][id][KEPT] = shelf.index;
    if !next["campaigns"][id][ROWS].is_object() {
        next["campaigns"][id][ROWS] = json!({});
    }
    rows
}

/// What came of a word about going back.
pub(crate) struct Said {
    pub campaign: Value,
    /// What the whole table reads.
    pub line: String,
}

fn entry<'a>(campaign: &'a Value, id: &str) -> Option<&'a Value> {
    let list = rows(&campaign[KEPT], "list");
    list.iter().find(|row| row["id"] == id)
}

const GM: &str = "gm";

/// Whoever still has to answer, and how many of them have to say yes.
fn needed(document: &Value, seats: &[String]) -> (Vec<String>, usize) {
    match (setting(document, "agree"), seats) {
        ("host", _) | (_, []) => (vec![GM.into()], 1),
        ("most", seats) => (seats.to_vec(), seats.len() / 2 + 1),
        (_, seats) => (seats.to_vec(), seats.len()),
    }
}

/// Ask to go back, agree, or refuse. `seats` are those that somebody sits at now.
pub(crate) fn act(
    campaign: &Value,
    command: &Value,
    by: Authority,
    seats: &[String],
) -> Result<Said, String> {
    let document = &campaign["document"];
    if !used(document) {
        return Err("This game does not go back.".into());
    }
    let who = match by {
        Authority::Gm => GM,
        Authority::Ai => return Err("Only people at the table decide about going back.".into()),
        Authority::Seat("") => return Err("Choose a seat first.".into()),
        Authority::Seat(seat) => seat,
    };
    let (voters, yes) = needed(document, seats);
    let party = &campaign["scenario"]["party"];
    let name = |seat: &str| match seat {
        GM => "The host".to_string(),
        seat => turns::name_of(seat, party).to_string(),
    };
    let mut next = campaign.clone();
    let mut ask = campaign[KEPT]["ask"].clone();
    let open = |id: &str| {
        let row = entry(campaign, id).ok_or("That moment is no longer kept.")?;
        if row["shut"] == true {
            return Err("Something was shown since then that nobody can forget.");
        }
        Ok(text(row, "label").to_string())
    };
    let does = text(command, "do");
    let mut line = String::new();
    match does {
        "ask" => {
            if ask.is_object() {
                return Err("The table is already asked about going back.".into());
            }
            let id = text(command, "moment");
            let label = open(id)?;
            ask = json!({"moment": id, "by": who, "yes": [], "no": []});
            line = format!("{} asks to go back to: {label}.", name(who));
        }
        "agree" | "refuse" if !ask.is_object() => {
            return Err("Nobody asks to go back now.".into());
        }
        "agree" | "refuse" => {
            // Whoever asked can take it back, and the host can always end it.
            let may = voters.iter().any(|voter| voter == who);
            let ends = does == "refuse" && (ask["by"] == who || who == GM);
            if !may && !ends {
                return Err("Others decide about this.".into());
            }
            if rows(&ask, "yes").iter().any(|seat| seat == who) && does == "agree" {
                return Err("You have already agreed.".into());
            }
            if ends {
                next[KEPT]["ask"] = Value::Null;
                let line = format!("{} ends it. The game goes on from here.", name(who));
                return Ok(Said {
                    campaign: next,
                    line,
                });
            }
        }
        _ => return Err("Ask to go back, agree, or refuse.".into()),
    }
    let (to, from) = if does == "refuse" {
        ("no", "yes")
    } else {
        ("yes", "no")
    };
    if voters.iter().any(|voter| voter == who) {
        for (list, here) in [(to, true), (from, false)] {
            let mut kept = rows(&ask, list).to_vec();
            kept.retain(|seat| seat != who);
            if here {
                kept.push(json!(who));
            }
            ask[list] = json!(kept);
        }
    }
    let count = |list: &str| {
        let said = rows(&ask, list).iter().filter_map(Value::as_str);
        said.filter(|seat| voters.iter().any(|voter| voter == seat))
            .count()
    };
    if count("yes") >= yes {
        let id = text(&ask, "moment").to_string();
        let label = open(&id)?;
        return Ok(Said {
            campaign: go(campaign, &id)?,
            line: format!("The table went back to: {label}."),
        });
    }
    if voters.len() - count("no") < yes {
        next[KEPT]["ask"] = Value::Null;
        line = format!("{} says no. The game goes on from here.", name(who));
    } else {
        next[KEPT]["ask"] = ask;
        if line.is_empty() {
            let word = if does == "refuse" {
                "says no"
            } else {
                "agrees"
            };
            line = format!("{} {word}.", name(who));
        }
    }
    Ok(Said {
        campaign: next,
        line,
    })
}

/// The rows of a log that were there when the last of them had this number.
fn up_to(log: &Value, last: u64) -> Value {
    let rows = log.as_object().into_iter().flatten();
    let kept = rows.filter(|(_, row)| number(row, "seq") <= last);
    Value::Object(kept.map(|(id, row)| (id.clone(), row.clone())).collect())
}

/// The campaign as it was then, with what people have learned since.
fn go(campaign: &Value, id: &str) -> Result<Value, String> {
    let gone = || "That moment is no longer kept.".to_string();
    let target = entry(campaign, id).ok_or_else(gone)?.clone();
    let row = &campaign[ROWS][text(&target, "slot")];
    if row["id"] != id || !row["campaign"].is_object() {
        return Err(gone());
    }
    let mut back = row["campaign"].clone();
    for part in ["document", "scenario"] {
        if back[part] != campaign[part] {
            return Err("The book or the scenario was changed since then.".into());
        }
    }
    let log = &campaign["session"]["command_log"];
    let log = match row["log"].is_object() {
        true => row["log"].clone(),
        false => up_to(log, number(&target, "log")),
    };
    let memories = match row[MEMORIES].is_object() {
        true => row[MEMORIES].clone(),
        false => up_to(&campaign[MEMORIES], number(&target, "memories")),
    };
    if back["session"].is_object() {
        back["session"]["command_log"] = log;
    }
    back[MEMORIES] = memories;

    // Nobody forgets what they were told.
    let (had, now) = (known(&row["campaign"]), known(campaign));
    let mut facts = rows(&back, "facts").to_vec();
    for (key, (fact, who)) in &now {
        let knew = had.get(key).map(|(_, who)| who.as_slice());
        if who.iter().all(|seat| knew.unwrap_or(&[]).contains(seat)) {
            continue;
        }
        let same = |row: &&mut Value| row["id"] == *key.0 && row["text"] == *key.1;
        match facts.iter_mut().find(same) {
            Some(row) => {
                let mut all = knew.unwrap_or(&[]).to_vec();
                all.extend(
                    who.iter()
                        .filter(|seat| !knew.unwrap_or(&[]).contains(seat)),
                );
                row["known_by"] = json!(all);
            }
            None => facts.push((*fact).clone()),
        }
    }
    if !facts.is_empty() {
        back["facts"] = json!(facts);
    }

    let mut shelf = Shelf::new(campaign);
    let line = number(&shelf.index, "line") + 1;
    let branch = target["branch"] == true;
    if setting(&campaign["document"], "dice") == "new" && !branch {
        throw_anew(&mut back, line);
    }
    // The play that is left behind stays as it is, on a line of its own.
    let at = number(&target, "at");
    shelf
        .list()
        .retain(|row| row["branch"] == true || number(row, "at") <= at);
    let left = json!({"at": at, "branch": true,
        "label": format!("The play before going back to: {}", text(&target, "label"))});
    let row = json!({"campaign": bare(campaign), MEMORIES: campaign[MEMORIES],
        "log": campaign["session"]["command_log"]});
    let slot = format!("b{}", line % shelf.most);
    shelf.place(&format!("line-{line}"), left, slot, row);
    shelf.index["line"] = json!(line);
    shelf.index["ask"] = Value::Null;
    shelf.index["mark"] = stands(&back).0;
    let mut kept = campaign[ROWS].as_object().cloned().unwrap_or_default();
    kept.extend(shelf.rows.drain(..).map(|(_, slot, row)| (slot, row)));
    back[KEPT] = shelf.index;
    back[ROWS] = Value::Object(kept);
    Ok(back)
}

/// Other dice from here on, and the same ones each time this is played again.
fn throw_anew(campaign: &mut Value, line: u64) {
    let turn = |state: i64, fair: bool| {
        let mixed = (state as u64 ^ line).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = mixed ^ (mixed >> 29);
        match fair {
            true => mixed as i64,
            false => ((mixed & 0x7fff_ffff) as i64).max(1),
        }
    };
    let dice = &mut campaign["session"]["seed_state"];
    if let Some(state) = dice["state"].as_i64() {
        let fair = dice["fair"] == true;
        dice["state"] = json!(turn(state, fair));
    } else if let Some(seed) = campaign["seed"].as_i64() {
        campaign["seed"] = json!(turn(seed, false));
    }
}

/// What one seat reads about going back, or whoever runs the table.
pub(crate) fn shown(campaign: &Value, seat: Option<&str>, seats: &[String]) -> Value {
    let document = &campaign["document"];
    if !used(document) {
        return Value::Null;
    }
    let index = &campaign[KEPT];
    let list = rows(index, "list").iter().map(|row| {
        let mut told = json!({"id": row["id"], "label": row["label"]});
        if row["shut"] == true {
            told["shut"] = json!(true);
        }
        told
    });
    let mut out = json!({"list": list.collect::<Vec<_>>()});
    let ask = &index["ask"];
    if let Some(row) = entry(campaign, text(ask, "moment")) {
        let (voters, _) = needed(document, seats);
        let said = |list: &str, who: &str| rows(ask, list).iter().any(|seat| seat == who);
        let waits = voters
            .iter()
            .filter(|who| !said("yes", who) && !said("no", who));
        let me = seat.unwrap_or(GM);
        let name = |who: &str| match who {
            GM => "the host".to_string(),
            who => turns::name_of(who, &campaign["scenario"]["party"]).to_string(),
        };
        let waits: Vec<&String> = waits.collect();
        out["ask"] = json!({
            "label": row["label"],
            "by": name(text(ask, "by")),
            "waits": waits.iter().map(|who| name(who)).collect::<Vec<_>>(),
            "mine": waits.iter().any(|who| *who == me),
            "ends": ask["by"] == me || seat.is_none(),
        });
    }
    out
}

/// Nobody is sent the moments themselves.
pub fn hide(campaign: &mut Map<String, Value>) {
    campaign.remove(KEPT);
    campaign.remove(ROWS);
}
