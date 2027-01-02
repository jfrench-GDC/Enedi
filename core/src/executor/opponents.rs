//! Playing the turns of opponents, one action after another, once whatever the
//! players did is over.
use super::*;
use crate::opponents::{self, KEPT};

/// What an opponent does next, and the words for it.
struct Chosen {
    /// The place of the rule in its list. `None` for what it does otherwise.
    at: Option<usize>,
    does: String,
    aim: String,
    says: String,
    /// All that was weighed, for whoever runs the table.
    why: Vec<String>,
}

/// What comes next at a table where opponents play by rules.
enum Next {
    Falls(String),
    Acts(String),
    Over(String, bool),
    /// The round that this player ended is over, now that they have all acted.
    Round(String),
    Nothing,
}

fn frame_of(actor: &str) -> Frame {
    let map = json!({"id": "", "actor": actor, "inputs": {}, "locals": {}, "captures": {}});
    Frame {
        map: map.as_object().cloned().unwrap_or_default(),
        parent: None,
    }
}

/// Put the opponents a game begins with at the table, once.
pub(super) fn arrive(mut session: Value) -> Result<Value, String> {
    if !opponents::used(&session["document"]) || session["seating"][KEPT]["rows"].is_array() {
        return Ok(session);
    }
    let document = session["document"].clone();
    if !session["seating"].is_object() {
        session["seating"] = json!({});
    }
    session["seating"][KEPT]["rows"] = json!([]);
    for kind in opponents::kinds(&document) {
        let mut runner = Runner::from_session(session.clone())?;
        let count = match &kind["count"] {
            Value::Null => 1,
            node => int_or_zero(&runner.seen_by("table", node)?),
        };
        let count = usize::try_from(count).unwrap_or(0);
        for _ in 0..count {
            if opponents::here(&runner.seating).len() >= opponents::MOST {
                return Err("There are too many opponents".into());
            }
            runner.join(kind, count == 1)?;
        }
        for (key, value) in [
            ("seating", runner.seating.take()),
            ("values", json!(runner.values)),
            ("zones", json!(runner.zones)),
        ] {
            session[key] = value;
        }
    }
    Ok(session)
}

/// Say who did what. The host gives whatever is left unsaid to the player who
/// pressed, and an opponent's doings are not theirs.
fn stamp(body: &mut Value, by: &str) {
    fn rows(holder: &mut Value, by: &str) {
        for key in ["mutations", "trace", "events"] {
            for row in holder[key].as_array_mut().into_iter().flatten() {
                let place = match key {
                    "events" => &mut row["payload"],
                    _ => row,
                };
                if place.is_object() && place["actor"].is_null() {
                    place["actor"] = json!(by);
                }
            }
        }
    }
    if by.is_empty() {
        return;
    }
    for part in ["mutations", "trace", "events"] {
        if !body[part].is_array() {
            return;
        }
    }
    rows(body, by);
    if body["session"]["mutations"].is_array() {
        rows(&mut body["session"], by);
    }
}

/// In a book without turns every opponent acts when a player ends the round, and
/// only then is it over. Whether there are any.
pub(super) fn all_due(session: &mut Value, by: &str) -> bool {
    let here = opponents::here(&session["seating"]);
    if here.is_empty() {
        return false;
    }
    session["seating"][KEPT]["due"] = json!(here);
    session["seating"][KEPT]["ends"] = json!(by);
    true
}

/// Whether the action that is open belongs to an opponent.
pub(super) fn in_hand(session: &Value) -> bool {
    let root = session["frames"][0]["actor"].as_str().unwrap_or("");
    opponents::is(&session["seating"], root)
}

fn next(table: &Value) -> Next {
    let seating = &table["seating"];
    let kept = &seating[KEPT];
    let has_fallen = |row: &&Value| {
        let falls = opponents::kind(&table["document"], row["kind"].as_str().unwrap_or(""))
            .map_or(&Value::Null, |kind| &kind["out_at"]);
        let resource = falls["resource"].as_str().unwrap_or("");
        let key = py_key(&[row["id"].clone(), json!(resource)]);
        let held = table["values"][&key].as_i64();
        row["out"] == true || held.is_some_and(|n| n <= falls["at"].as_i64().unwrap_or(0))
    };
    let named = |row: &Value| json_str(&row["id"]);
    if let Some(row) = opponents::roster(seating).iter().find(has_fallen) {
        return Next::Falls(named(row));
    }
    let now = turns_of(table);
    let acting = match &now {
        Some(now) => now.acting().first().map(|name| name.to_string()),
        None => kept["due"][0].as_str().map(str::to_string),
    };
    let Some(name) = acting.filter(|name| opponents::is(seating, name)) else {
        return match kept["ends"].as_str() {
            Some(by) => Next::Round(by.to_string()),
            None => Next::Nothing,
        };
    };
    if kept["now"]["id"] == name.as_str() && kept["now"]["over"] == true {
        let idle = int_or_zero(&kept["now"]["acts"]) == 0;
        return Next::Over(name, idle);
    }
    Next::Acts(name)
}

/// Go on with everything that opponents do by themselves, until a player has to
/// act, answer or roll. `by` is whoever took the action that just ended.
pub(super) fn follow(mut body: Value, by: &str) -> Result<Value, String> {
    if !opponents::used(&body["session"]["document"]) {
        return Ok(body);
    }
    stamp(&mut body, by);
    let mut by = by.to_string();
    let mut steps = 0usize;
    let mut turns = 0usize;
    loop {
        steps += 1;
        // A turn that never ends is a loop, even when no turn has ended yet.
        if steps > opponents::MOST_PASSES {
            return Err("The opponents keep acting and no player gets a turn".into());
        }
        let status = body["status"].as_str().unwrap_or("");
        // An opponent whose action was called off still has its turn.
        let called_off = matches!(status, "cancelled" | "refused")
            && body["session"]["seating"][KEPT]["now"]["id"].is_string();
        if status != "completed" && !called_off {
            return Ok(body);
        }
        if called_off {
            body["status"] = json!("completed");
        }
        if body["session"]["seating"]["turn"]["over"].is_string() {
            body = end_with_action(body)?;
            set_now(&mut body["session"], Value::Null);
        }
        let over = !body["session"]["ended"].is_null();
        let mut table = rank_turn(body["session"].clone())?;
        let next = if over { Next::Nothing } else { next(&table) };
        let (name, done) = match next {
            Next::Nothing => return Ok(settle(body, table)),
            Next::Over(name, idle) => {
                turns += 1;
                // Turns that keep ending with no player to follow are a loop.
                if turns > opponents::IN_A_ROW {
                    return Err("The opponents keep acting and no player gets a turn".into());
                }
                end_turn(&mut table, &name, idle);
                body["session"] = table;
                continue;
            }
            Next::Round(seat) => {
                if let Some(kept) = table["seating"][KEPT].as_object_mut() {
                    kept.remove("ends");
                    kept.remove("due");
                }
                body = rounds_over(body, table, &seat, 1)?;
                continue;
            }
            Next::Falls(name) => {
                let done = fall(&mut table, &name, &by)?;
                (name, done)
            }
            Next::Acts(name) => {
                let done = act(&mut table, &name)?;
                by.clone_from(&name);
                (name, done)
            }
        };
        set_lead(&mut body, &mut table);
        let Some(mut done) = done else {
            body["session"] = table;
            continue;
        };
        stamp(&mut done, &name);
        let mut rolled = arr_owned_of(&body, "rolled");
        rolled.extend(arr_owned_of(&done, "rolled"));
        if !rolled.is_empty() {
            done["rolled"] = json!(rolled);
        }
        if !done["session"]["seating"][KEPT]["lead"].is_object() {
            done["session"]["seating"][KEPT]["lead"] = table["seating"][KEPT]["lead"].clone();
        }
        answerable(&done, &name)?;
        body = done;
        if body["status"] != "completed" && body["status"] != "waiting_roll" {
            body = with_lead(body);
        }
    }
}

fn arr_owned_of(body: &Value, key: &str) -> Vec<Value> {
    body[key].as_array().cloned().unwrap_or_default()
}

/// A question that waits for the opponent itself would wait for ever.
fn answerable(done: &Value, name: &str) -> Result<(), String> {
    let pause = &done["waiting"];
    let stuck = matches!(done["status"].as_str(), Some("waiting_choice"))
        && !crate::questions::put_to_seats(pause)
        && !crate::questions::together(pause)
        || pause["asked"] == name
        || pause["recipient"] == name;
    match stuck {
        true => {
            let name = opponents::called(&done["session"]["seating"], name);
            Err(format!("{name} has to choose something, and nobody plays it. Have its action ask a player instead."))
        }
        false => Ok(()),
    }
}

fn set_now(session: &mut Value, now: Value) {
    if let Some(kept) = session["seating"][KEPT].as_object_mut() {
        match now {
            Value::Null => drop(kept.remove("now")),
            now => drop(kept.insert("now".into(), now)),
        }
    }
}

/// What the player's own action came to, which the opponents' doings after it do
/// not change.
const LEAD: [&str; 6] = [
    "outputs",
    "captures",
    "originals",
    "settled",
    "reason",
    "spent",
];

fn set_lead(body: &mut Value, table: &mut Value) {
    if table["seating"][KEPT]["lead"].is_object() {
        return;
    }
    let mut lead = Obj::new();
    for key in LEAD {
        if !body[key].is_null() {
            lead.insert(key.into(), body[key].clone());
        }
    }
    table["seating"][KEPT]["lead"] = Value::Object(lead);
}

fn with_lead(mut body: Value) -> Value {
    let lead = body["session"]["seating"][KEPT]["lead"].clone();
    if let (Some(lead), Some(all)) = (lead.as_object(), body.as_object_mut()) {
        for key in LEAD {
            match lead.get(key) {
                Some(value) => drop(all.insert(key.into(), value.clone())),
                None => drop(all.remove(key)),
            }
        }
    }
    forget_lead(&mut body["session"]);
    body
}

/// An answer begins something new, whatever the command before it came to.
pub(super) fn forget_lead(session: &mut Value) {
    if let Some(kept) = session["seating"][KEPT].as_object_mut() {
        kept.remove("lead");
    }
}

fn settle(body: Value, table: Value) -> Value {
    let mut body = with_lead(body);
    body["session"] = table;
    forget_lead(&mut body["session"]);
    set_now(&mut body["session"], Value::Null);
    body
}

/// An opponent's turn ends as a player's does, or it is no longer due.
fn end_turn(table: &mut Value, name: &str, idle: bool) {
    let done = turns_of(table).map(|now| {
        let folds = idle && now.passes();
        now.give(&json!({"do": "done"}), name, 0)
            .map(|turn| (turn, folds))
    });
    match done {
        Some(Ok((turn, folds))) => {
            table["seating"]["turn"] = turn;
            if folds {
                table["seating"]["turn"]["folds"] = json!(true);
            }
        }
        Some(Err(_)) => {}
        None => {
            if let Some(due) = table["seating"][KEPT]["due"].as_array_mut() {
                due.remove(0);
            }
            set_now(table, Value::Null);
        }
    }
}

/// Mark what was changed before, so that an action called off later takes back
/// only its own.
fn close(table: &mut Value) {
    for row in table["mutations"].as_array_mut().into_iter().flatten() {
        row["closed"] = json!(true);
    }
}

fn say(runner: &mut Runner, name: &str, text: &str, why: &[String]) {
    let mut payload = json!({"text": text, "actor": name});
    if !why.is_empty() {
        payload["gm_secret"] = json!(why);
    }
    runner
        .events
        .push(json!({"id": "say", "for": "narrative", "payload": payload}));
}

/// An opponent has nothing left: it is out, and what the author wrote for that runs.
fn fall(table: &mut Value, name: &str, by: &str) -> Result<Option<Value>, String> {
    let gone = |row: &&Value| row["id"] == name && row["out"] == true;
    if opponents::roster(&table["seating"])
        .iter()
        .any(|row| gone(&row))
    {
        let mut runner = Runner::from_session(table.clone())?;
        runner.forget_opponent(name);
        *table = runner.to_session();
        return Ok(None);
    }
    for row in table["seating"][KEPT]["rows"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .filter(|row| row["id"] == name)
    {
        row["out"] = json!(true);
    }
    let kind = opponents::kind_of(&table["document"], &table["seating"], name);
    let does = kind
        .map(|kind| json_str(&kind["falls"]))
        .unwrap_or_default();
    close(table);
    let aim = if by == name { "" } else { by };
    table["aim"] = json!(aim);
    let mut runner = Runner::from_session(table.clone())?;
    let called = opponents::called(&runner.seating, name);
    say(&mut runner, name, &format!("{called} is out."), &[]);
    if does.is_empty() {
        *table = runner.to_session();
        return Ok(None);
    }
    runner.begin(&does, &json!({}), name).map(Some)
}

/// One thing an opponent does in its turn. `None` when its turn is over instead.
fn act(table: &mut Value, name: &str) -> Result<Option<Value>, String> {
    close(table);
    let kind = opponents::kind_of(&table["document"], &table["seating"], name)
        .cloned()
        .ok_or("This opponent is no longer in the book")?;
    let mut now = table["seating"][KEPT]["now"].clone();
    if now["id"] != name {
        now = json!({"id": name, "acts": 0, "used": {}, "at": 0});
    }
    let mut passed_over: Vec<usize> = Vec::new();
    loop {
        let mut runner = Runner::from_session(table.clone())?;
        runner.aim = String::new();
        let chosen = runner.choose(&kind, name, &now, &passed_over)?;
        // A tie settled by chance uses up that chance, also where nothing comes of it.
        table["seed_state"] = runner.rng.to_value();
        let Some(chosen) = chosen else {
            now["over"] = json!(true);
            set_now(table, now.clone());
            if int_or_zero(&now["acts"]) == 0 {
                let called = opponents::called(&runner.seating, name);
                say(&mut runner, name, &format!("{called} does nothing."), &[]);
            }
            set_now_of(&mut runner, now);
            *table = runner.to_session();
            return Ok(None);
        };
        let mut after = now.clone();
        after["acts"] = json!(int_or_zero(&now["acts"]) + 1);
        match chosen.at {
            Some(at) => {
                let id = json_str(&kind["rules"][at]["id"]);
                after["used"][&id] = json!(int_or_zero(&now["used"][&id]) + 1);
                after["at"] = json!(at + 1);
            }
            None => after["over"] = json!(true),
        }
        set_now_of(&mut runner, after);
        runner.aim.clone_from(&chosen.aim);
        say(&mut runner, name, &chosen.says, &chosen.why);
        let done = runner.begin(&chosen.does, &json!({}), name)?;
        if done["status"] != "refused" {
            return Ok(Some(done));
        }
        // It cannot do this now, so it goes on to its next rule.
        match chosen.at {
            Some(at) => passed_over.push(at),
            None => {
                now["over"] = json!(true);
                set_now(table, now);
                return Ok(None);
            }
        }
    }
}

fn set_now_of(runner: &mut Runner, now: Value) {
    runner.seating[KEPT]["now"] = now;
}

impl Runner {
    /// Work something out as somebody would read it, outside any action.
    fn seen_by(&mut self, actor: &str, node: &Value) -> Result<Value, String> {
        self.stack.push(frame_of(actor));
        let value = self.eval(node);
        self.stack.pop();
        value
    }

    /// Put one more opponent in play, with the numbers its kind begins with.
    fn join(&mut self, kind: &Value, alone: bool) -> Result<String, String> {
        let name = opponents::join(&mut self.seating, kind, alone);
        self.ensure_actor(&name);
        for (resource, number) in kind["starts"].as_object().into_iter().flatten() {
            let meta = self.balance(resource).cloned().unwrap_or(Value::Null);
            let number = int_or_zero(&self.seen_by(&name, number)?);
            let least = as_i64(meta.get("min")).unwrap_or(0);
            let number = clamp(number, least, meta.get("max").and_then(i64_of));
            let slot = self.slot(resource, &name);
            self.values.insert(slot, json!(number));
        }
        Ok(name)
    }

    /// Nothing is left of an opponent that is gone but what it did.
    fn forget_opponent(&mut self, name: &str) {
        opponents::forget(&mut self.seating, name);
        self.values.retain(|key, _| {
            let parts: Vec<Value> = serde_json::from_str(key).unwrap_or_default();
            !parts.iter().any(|part| part == name)
        });
        self.conditions.retain(|row| row["owner"] != name);
        self.effects.retain(|row| row["owner"] != name);
        for held in [
            &mut self.dice,
            &mut self.pool,
            &mut self.blows,
            &mut self.wounds,
        ] {
            held.remove(name);
        }
    }

    fn choose(
        &mut self,
        kind: &Value,
        name: &str,
        now: &Value,
        passed_over: &[usize],
    ) -> Result<Option<Chosen>, String> {
        self.ensure_actor(name);
        self.stack.push(frame_of(name));
        let chosen = self.choice_of(kind, name, now, passed_over);
        self.stack.pop();
        chosen
    }

    /// The first rule that fits now, read from the top of the list.
    fn choice_of(
        &mut self,
        kind: &Value,
        name: &str,
        now: &Value,
        passed_over: &[usize],
    ) -> Result<Option<Chosen>, String> {
        let called = opponents::called(&self.seating, name);
        let each = kind["plays"] == "all";
        let acts = int_or_zero(&now["acts"]);
        let most = match &kind["acts"] {
            Value::Null => 1,
            node => int_or_zero(&self.eval(node)?),
        };
        if now["over"] == true || (!each && acts >= most) {
            return Ok(None);
        }
        let from = if each {
            int_or_zero(&now["at"]) as usize
        } else {
            0
        };
        let mut why = Vec::new();
        for (at, rule) in arr(kind, "rules").into_iter().enumerate().skip(from) {
            let title = opponents::label(rule);
            let used = int_or_zero(&now["used"][json_str(&rule["id"])]);
            if rule["most"].as_i64().is_some_and(|most| used >= most) {
                why.push(format!("{title}: already done this turn."));
                continue;
            }
            if passed_over.contains(&at) {
                why.push(format!("{title}: it cannot do this now."));
                continue;
            }
            if !rule["when"].is_null() && !self.truth_at(&rule["when"])? {
                why.push(format!("{title}: its condition does not hold."));
                continue;
            }
            let mut says = format!("{called}: {title}");
            let mut aim = String::new();
            if rule["aims"].is_object() {
                let Some((id, open, full)) = self.aimed_by(&rule["aims"])? else {
                    why.push(format!("{title}: nobody to aim at."));
                    continue;
                };
                says.push_str(&format!(", at {}", opponents::called(&self.seating, &id)));
                if !open.is_empty() {
                    says.push_str(&format!(" ({})", open.join(", ")));
                }
                why.extend(full);
                aim = id;
            }
            says.push('.');
            return Ok(Some(Chosen {
                at: Some(at),
                does: json_str(&rule["does"]),
                aim,
                says,
                why,
            }));
        }
        if acts > 0 || kind["otherwise"].is_null() {
            return Ok(None);
        }
        let does = json_str(&kind["otherwise"]);
        let rules = arr(&self.doc, "procedures");
        let title = rules.into_iter().find(|row| row["id"] == does.as_str());
        let says = format!(
            "{called}: {}.",
            title.map_or("", |row| opponents::label(row))
        );
        Ok(Some(Chosen {
            at: None,
            does,
            aim: String::new(),
            says,
            why,
        }))
    }

    /// Whom a rule is aimed at, why as everyone may read it, and why in full.
    #[allow(clippy::type_complexity)]
    fn aimed_by(
        &mut self,
        aims: &Value,
    ) -> Result<Option<(String, Vec<String>, Vec<String>)>, String> {
        let from = aims["from"].as_str().unwrap_or("everyone");
        let mut rows = Vec::new();
        for row in self.collection(from)? {
            let fits = match &aims["where"] {
                Value::Null => true,
                rule => self.about(&row, |run| run.looking_at(&row, |run| run.truth_at(rule)))?,
            };
            if fits {
                rows.push(row);
            }
        }
        let hidden = opponents::private(&self.doc);
        let (mut open, mut full) = (Vec::new(), Vec::new());
        for by in arr(aims, "by").into_iter().cloned().collect::<Vec<_>>() {
            if rows.len() < 2 {
                break;
            }
            let mut weighed = Vec::new();
            for row in rows {
                let number =
                    self.about(&row, |run| run.looking_at(&row, |run| run.eval(&by["of"])))?;
                weighed.push((int_or_zero(&number), row));
            }
            let lowest = by["order"] == "lowest";
            let numbers = weighed.iter().map(|(number, _)| *number);
            let best = match lowest {
                true => numbers.min(),
                false => numbers.max(),
            }
            .unwrap_or(0);
            let parts = weighed.iter().any(|(number, _)| *number != best);
            let named = self.number_named(&by);
            let said = format!(
                "{} {named} {best}",
                if lowest { "lowest" } else { "highest" }
            );
            full.push(format!("{said}{}", if parts { "" } else { ", a tie" }));
            // A number that settled nothing is no reason, and a hidden one is no business
            // of the players.
            if parts && opponents::reads(&by["of"], &hidden, true).is_empty() {
                open.push(said);
            }
            rows = (weighed.into_iter())
                .filter(|(number, _)| *number == best)
                .map(|(_, row)| row)
                .collect();
        }
        let mut at = 0;
        if rows.len() > 1 && aims["ties"] == "chance" {
            at = self.rng.index(rows.len() as i64) as usize;
            open.push("by chance".into());
            full.push("by chance".into());
        }
        Ok(rows
            .get(at)
            .map(|row| (json_str(&row["value"]), open, full)))
    }

    /// Look at somebody as though the action were aimed at them already.
    fn looking_at<T>(
        &mut self,
        row: &Value,
        work: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        let before = std::mem::replace(&mut self.aim, json_str(&row["value"]));
        let done = work(self);
        self.aim = before;
        done
    }

    /// What an author calls a number, or what the book does.
    fn number_named(&self, by: &Value) -> String {
        if let Some(label) = by["label"].as_str().filter(|text| !text.trim().is_empty()) {
            return label.trim().to_string();
        }
        let name = by["of"]["item"].as_str().or(by["of"]["ref"].as_str());
        let (sort, id) = name
            .map(|name| name.trim_start_matches("aim."))
            .and_then(|name| name.split_once('.'))
            .unwrap_or(("", ""));
        let list = match sort {
            "resource" => "resources",
            "track" => "tracks",
            "derived" => "derived",
            _ => return "number".into(),
        };
        crate::journeys::label(&self.doc, list, id)
    }
}
