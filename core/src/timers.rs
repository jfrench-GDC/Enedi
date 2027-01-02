//! Questions that have to be answered in time.
//!
//! A `choice` step with a `time` field gives each seat it asks a clock. The
//! table's host says what time it is and stamps it on every command as `now`, in
//! milliseconds. The rules only compare those stamps, so a game that is played
//! again from its log ends the same way without looking at a clock.
//!
//! A clock stops while the GM holds it, and, unless the author says otherwise,
//! while its player has lost the connection. When it runs out, the answer the
//! author chose stands for that seat, or the seat sits the question out. An
//! answer that reaches the host at the very end of the time still counts.

use serde_json::{json, Map, Value};

/// The fields of `time`.
pub const TIME_KEYS: [&str; 7] = ["limit", "bank", "out", "away", "pause", "grace", "first"];
/// What a clock does while its player is away: it waits, or it runs on.
pub const AWAY: [&str; 2] = ["wait", "run"];
/// Who may hold the clocks.
pub const PAUSE: [&str; 3] = ["gm", "anyone", "nobody"];
/// The longest time a question can give, in seconds: thirty days.
pub const MOST_SECONDS: i64 = 30 * 24 * 60 * 60;
/// The most seconds a slow connection can be given beyond the limit.
pub const MOST_GRACE: i64 = 30;

pub const TIME_UP: &str = "Time is up";
pub const HELD: &str = "The clock is stopped";

/// Whether a step puts a question against the clock.
pub fn timed(step: &Value) -> bool {
    step["op"] == "choice" && step["time"].is_object()
}

/// Whether any rule in this document does.
pub fn used(document: &Value) -> bool {
    fn any(node: &Value) -> bool {
        match node {
            Value::Array(rows) => rows.iter().any(any),
            Value::Object(map) => {
                timed(node) || (!map.contains_key("lit") && map.values().any(any))
            }
            _ => false,
        }
    }
    any(&document["procedures"])
}

/// The name that holds how long each seat took to answer.
pub fn times_name(question: &str) -> String {
    format!("timed.{question}")
}

/// The clocks of a new question. `limits` is the time of each seat, in seconds.
pub fn opened(step: &Value, limits: &[(String, i64)], now: i64) -> Value {
    let time = &step["time"];
    let clocks: Map<String, Value> = limits
        .iter()
        .map(|(seat, seconds)| {
            let of = (*seconds).clamp(0, MOST_SECONDS) * 1000;
            (seat.clone(), json!({"of": of, "left": of, "since": now}))
        })
        .collect();
    let mut open = json!({
        "away": time["away"].as_str().unwrap_or(AWAY[0]),
        "pause": time["pause"].as_str().unwrap_or(PAUSE[0]),
        "grace": time["grace"].as_i64().unwrap_or(0).clamp(0, MOST_GRACE) * 1000,
        "clocks": clocks,
    });
    for key in ["out", "bank", "first"] {
        if !time[key].is_null() {
            open[key] = time[key].clone();
        }
    }
    open
}

fn clocks(time: &Value) -> impl Iterator<Item = (&str, &Value)> {
    let rows = time["clocks"].as_object().into_iter().flatten();
    rows.map(|(seat, clock)| (seat.as_str(), clock))
}

fn seats(time: &Value) -> Vec<String> {
    clocks(time).map(|(seat, _)| seat.to_string()).collect()
}

/// When a clock of this question last started.
pub fn began(time: &Value) -> i64 {
    let since = clocks(time).filter_map(|(_, clock)| clock["since"].as_i64());
    since.max().unwrap_or(0)
}

/// The moment at which every clock of this question has run out.
pub fn ends(time: &Value) -> i64 {
    let open = clocks(time).filter(|(_, clock)| open(clock));
    let last = open.map(|(_, clock)| {
        clock["since"].as_i64().unwrap_or(0) + clock["left"].as_i64().unwrap_or(0)
    });
    last.max().unwrap_or(0) + grace(time) + 1
}

/// Whether this seat still has to answer.
fn open(clock: &Value) -> bool {
    clock["left"].is_i64() && clock["used"].is_null()
}

/// What is left on a clock, in milliseconds. Below zero once it has run out.
fn left(clock: &Value, now: i64) -> i64 {
    let ran = clock["since"]
        .as_i64()
        .map_or(0, |since| (now - since).max(0));
    clock["left"].as_i64().unwrap_or(0) - ran
}

/// Whether all clocks wait for somebody who is away. Nobody wins a race
/// because another player lost the connection.
fn race_waits(time: &Value) -> bool {
    time["first"].is_i64() && clocks(time).any(|(_, clock)| open(clock) && clock["away"] == true)
}

/// Start and stop the clocks as things stand now. `seen` is when a clock that
/// stops was last known to run fairly.
fn settle(time: &mut Value, now: i64, seen: i64) {
    let waits = time["held"] == true || race_waits(time);
    for clock in time["clocks"]
        .as_object_mut()
        .into_iter()
        .flat_map(Map::values_mut)
    {
        if !open(clock) {
            continue;
        }
        let runs = !waits && clock["away"] != true;
        match clock["since"].as_i64() {
            None if runs => clock["since"] = json!(now),
            Some(since) if !runs => {
                let until = seen.max(since);
                clock["left"] = json!(left(clock, until).max(0));
                clock["since"] = Value::Null;
            }
            _ => {}
        }
    }
}

/// Whether an answer from this seat comes in time.
pub fn check(pause: &Value, seat: &str, now: i64) -> Result<(), String> {
    let time = &pause["time"];
    let clock = &time["clocks"][seat];
    if !open(clock) {
        return Ok(());
    }
    if time["held"] == true {
        return Err(HELD.into());
    }
    if clock["away"] != true && race_waits(time) {
        return Err("Waiting for a player to come back".into());
    }
    if left(clock, now) + grace(time) < 0 {
        return Err(TIME_UP.into());
    }
    Ok(())
}

fn grace(time: &Value) -> i64 {
    time["grace"].as_i64().unwrap_or(0)
}

/// Stop a seat's clock for good. `late` says that the time ran out.
pub fn stop(time: &mut Value, seat: &str, now: i64, late: bool) {
    let clock = &mut time["clocks"][seat];
    if !open(clock) {
        return;
    }
    let of = clock["of"].as_i64().unwrap_or(0);
    let used = if late { of } else { of - left(clock, now) };
    clock["used"] = json!(used.clamp(0, of));
    clock["since"] = Value::Null;
    if late {
        clock["late"] = json!(true);
    }
}

/// Close a race once enough seats have answered: nobody else is waited for.
pub fn race_over(pause: &mut Value, now: i64) {
    let Some(first) = pause["time"]["first"].as_u64() else {
        return;
    };
    let given = pause["answers"].as_object().map_or(0, Map::len) as u64;
    if given < first.max(1) {
        return;
    }
    for seat in seats(&pause["time"]) {
        if pause["answers"][&seat].is_null() {
            stop(&mut pause["time"], &seat, now, false);
            leave(pause, &seat);
        }
    }
}

/// Go on without an answer from this seat.
pub fn leave(pause: &mut Value, seat: &str) {
    pause["time"]["clocks"][seat]["missed"] = json!(true);
    if let Some(rows) = pause["participants"].as_array_mut() {
        rows.retain(|name| name != seat);
    }
}

/// The seats whose time has run out.
pub fn run_out(time: &Value, now: i64) -> Vec<String> {
    let out = |(_, clock): &(&str, &Value)| {
        open(clock) && clock["since"].is_i64() && left(clock, now) + grace(time) < 0
    };
    let found = clocks(time).filter(out);
    found.map(|(seat, _)| seat.to_string()).collect()
}

/// How long each seat took, for the steps after the question.
pub fn taken(time: &Value) -> Value {
    let rows = clocks(time).map(|(seat, clock)| {
        let used = clock["used"].as_i64().unwrap_or(0);
        let row = json!({"ms": used, "seconds": seconds(used),
            "late": clock["late"] == true, "missed": clock["missed"] == true});
        (seat.to_string(), row)
    });
    Value::Object(rows.collect())
}

/// Whole seconds, where a part of one counts as one.
pub fn seconds(ms: i64) -> i64 {
    (ms + 999).div_euclid(1000)
}

/// Hold the clocks, or let them go on. Somebody at the table asked for it.
fn hold(time: &mut Value, does: &str, by: &str, now: i64) -> Result<(), String> {
    let gm = by == "gm";
    let anyone = time["pause"] == "anyone" && !by.is_empty();
    let held = time["held"] == true;
    let waits = clocks(time).any(|(_, clock)| open(clock) && clock["away"] == true);
    match does {
        "hold" if time["pause"] == "nobody" => return Err("Nobody can stop this clock".into()),
        "hold" if held => return Err(HELD.into()),
        "hold" if gm || anyone => time["held"] = json!(true),
        "go" if !held && !waits => return Err("The clock is running".into()),
        // Only the GM goes on without somebody who lost the connection.
        "go" if gm || (anyone && held) => {
            time["held"] = Value::Null;
            if gm && !held {
                time["away"] = json!("run");
                for seat in seats(time) {
                    time["clocks"][&seat]["away"] = Value::Null;
                }
            }
        }
        _ => return Err("Only the GM can do that".into()),
    }
    settle(time, now, now);
    Ok(())
}

/// Change the clocks as a command says, when it does not run one out.
pub fn change(time: &mut Value, command: &Value, now: i64) -> Result<(), String> {
    let does = command["do"].as_str().unwrap_or("");
    let seat = command["seat"].as_str().unwrap_or("");
    match does {
        "hold" | "go" => hold(time, does, command["by"].as_str().unwrap_or(""), now),
        "left" | "back" => {
            let away = does == "left";
            let clock = &mut time["clocks"][seat];
            if !open(clock) || (clock["away"] == true) == away {
                return Err("That clock does not change".into());
            }
            clock["away"] = if away { json!(true) } else { Value::Null };
            let seen = command["seen"].as_i64().unwrap_or(now).min(now);
            settle(time, now, seen);
            Ok(())
        }
        _ => Err("A clock has no such change".into()),
    }
}

/// What the host has to tell the rules before it goes on, if anything. `seen` is
/// when each seat last showed that it is there, and `quiet` how long a player can
/// say nothing before the table takes them for gone.
pub fn due(
    pause: &Value,
    now: i64,
    quiet: i64,
    seen: impl Fn(&str) -> Option<i64>,
) -> Option<Value> {
    let time = pause["time"].as_object().map(|_| &pause["time"])?;
    if time["away"] == AWAY[0] {
        for (seat, clock) in clocks(time).filter(|(_, clock)| open(clock)) {
            let last = seen(seat);
            let gone = last.is_none_or(|last| now - last > quiet);
            if gone != (clock["away"] == true) {
                let mut command = json!({"do": if gone { "left" } else { "back" }, "seat": seat});
                if gone {
                    // Nobody was seen since the clock began, or since the table
                    // was opened again. It can't tell how long it was closed or
                    // when the player was last there, so the player gets the
                    // time since then back.
                    command["seen"] = json!(last.unwrap_or(0));
                }
                return Some(command);
            }
        }
    }
    (!run_out(time, now).is_empty()).then(|| json!({"do": "out"}))
}

/// Take the clocks of others out of a view where the author lets nobody know who
/// has answered.
pub fn hide(value: &mut Value, seat: &str) {
    match value {
        Value::Object(map) => {
            for key in ["pause", "waiting"] {
                let pause = map.get_mut(key);
                if let Some(pause) = pause.filter(|pause| quiet_about(pause)) {
                    if let Some(rows) = pause["time"]["clocks"].as_object_mut() {
                        rows.retain(|name, _| name == seat);
                    }
                }
            }
            map.values_mut().for_each(|child| hide(child, seat));
        }
        Value::Array(rows) => rows.iter_mut().for_each(|row| hide(row, seat)),
        _ => {}
    }
}

fn quiet_about(pause: &Value) -> bool {
    pause["time"].is_object() && pause["sealed"]["tells"] == "nothing"
}

/// The clock a seat is shown: its own while it has to answer, or else the
/// longest one the table waits for.
pub fn shown(pause: &Value, seat: &str, gm: bool, now: i64) -> Option<Value> {
    let time = pause["time"].as_object().map(|_| &pause["time"])?;
    let own = Some(&time["clocks"][seat]).filter(|clock| open(clock));
    let others = clocks(time)
        .map(|(_, clock)| clock)
        .filter(|clock| open(clock) && (gm || !quiet_about(pause)))
        .max_by_key(|clock| left(clock, now));
    let clock = own.or(others)?;
    let (held, away) = (time["held"] == true, clock["since"].is_null());
    let anyone = time["pause"] == "anyone" && !seat.is_empty();
    let stopped = match (held, away) {
        (true, _) => json!("held"),
        (false, true) => json!("away"),
        _ => Value::Null,
    };
    Some(json!({
        "left": left(clock, now).max(0), "of": clock["of"], "own": own.is_some(),
        "stopped": stopped,
        "can_hold": !held && time["pause"] != "nobody" && (gm || anyone),
        "can_go": (gm && (held || away)) || (anyone && held),
    }))
}

/// What the table hears when a clock runs out or stops.
pub fn told(applied: &Value, heard: usize, name: impl Fn(&str) -> String) -> Vec<String> {
    let rows = applied["events"].as_array().into_iter().flatten();
    rows.skip(heard)
        .filter(|event| event["id"] == "clock" && event["for"] == "table")
        .filter_map(|event| {
            let said = &event["payload"];
            let who = said["seat"].as_str().map(&name);
            Some(match (said["what"].as_str()?, who) {
                ("out", Some(who)) => format!("Time is up for {who}."),
                ("out", None) => "Time is up.".into(),
                ("left", Some(who)) => format!("{who} is away. The clock waits."),
                ("left", None) => "A player is away. The clock waits.".into(),
                ("back", Some(who)) => format!("{who} is back. The clock runs on."),
                ("back", None) => "The clock runs on.".into(),
                ("hold", _) => "The clock is stopped.".into(),
                ("go", _) => "The clock runs on.".into(),
                _ => return None,
            })
        })
        .collect()
}

/// The event that says what a clock did. It names nobody where the author keeps
/// back who has answered.
pub fn event(pause: &Value, what: &str, seat: Option<&str>) -> Value {
    let seat = seat.filter(|_| !quiet_about(pause));
    json!({"id": "clock", "for": "table", "payload": {"what": what, "seat": seat}})
}

/// What is wrong with the `time` of a question, and where.
pub fn faults(step: &Value) -> Vec<(String, &'static str)> {
    let time = &step["time"];
    let mut out = vec![];
    let mut fault = |field: &str, text: &'static str| out.push((format!("time{field}"), text));
    let Some(map) = time.as_object() else {
        fault("", "say how long this question stays open");
        return out;
    };
    for key in map.keys().filter(|key| !TIME_KEYS.contains(&key.as_str())) {
        fault(&format!(".{key}"), "a clock has no such field");
    }
    if step["participant"] == "gm" || !step["external"].is_null() {
        fault("", "a question to the GM has no clock");
    }
    if !step["participants"].is_null() {
        fault("", "choose which seats are asked to give them a clock");
    }
    if step["as"].as_str().is_none_or(str::is_empty) {
        fault("", "name this question so later steps can read its answers");
    }
    if time["limit"].is_null() == time["bank"].is_null() {
        fault(
            ".limit",
            "give a number of seconds, or the balance that holds them",
        );
    }
    for (key, known) in [("away", &AWAY[..]), ("pause", &PAUSE[..])] {
        let named = time[key].as_str();
        if !time[key].is_null() && !named.is_some_and(|name| known.contains(&name)) {
            fault(
                &format!(".{key}"),
                "choose one of the ways a clock can do this",
            );
        }
    }
    let between = |value: &Value, most: i64| {
        value.is_null() || value.as_i64().is_some_and(|n| (0..=most).contains(&n))
    };
    if !between(&time["grace"], MOST_GRACE) {
        fault(".grace", "allow between 0 and 30 seconds more");
    }
    let several = crate::seats::several(step["ask"]["who"].as_str().unwrap_or(""));
    if !time["first"].is_null() && (!several || time["first"].as_i64().is_none_or(|n| n < 1)) {
        fault(
            ".first",
            "a race asks several seats and ends after one or more answers",
        );
    }
    let stands = &time["out"];
    if stands.is_null() {
        if !several {
            fault(".out", "choose the answer that stands when time runs out");
        }
    } else if let Some(most) = step["write"].as_i64() {
        let words = stands.as_str().unwrap_or("").trim();
        if words.is_empty() || words.chars().count() as i64 > most {
            fault(".out", "write the words that stand when time runs out");
        }
    } else if step["sealed"]["amount"].is_object() {
        if !stands.is_i64() {
            fault(".out", "give the number that stands when time runs out");
        }
    } else {
        let rows = step["options"].as_array().into_iter().flatten();
        let row = rows.into_iter().find(|row| row["id"] == *stands);
        // Another answer might not be there for this player just then.
        let always = row.is_some_and(|row| row["when"].is_null() && row["each"].is_null());
        if !always {
            fault(
                ".out",
                "choose an answer that is always offered, for when time runs out",
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn race(first: Value) -> Value {
        let step = json!({"time": {"limit": {"lit": 10}, "first": first}});
        let limits = [("ada".to_string(), 10), ("bo".to_string(), 10)];
        json!({"participants": ["ada", "bo"], "answers": {},
            "time": opened(&step, &limits, 1_000)})
    }

    #[test]
    fn an_answer_counts_up_to_the_very_end() {
        let pause = race(Value::Null);
        assert!(check(&pause, "ada", 10_999).is_ok());
        assert!(check(&pause, "ada", 11_000).is_ok());
        assert_eq!(check(&pause, "ada", 11_001), Err(TIME_UP.into()));
        assert!(run_out(&pause["time"], 11_000).is_empty());
        assert_eq!(run_out(&pause["time"], 11_001), ["ada", "bo"]);
    }

    #[test]
    fn grace_is_added_and_not_counted_as_time_used() {
        let step = json!({"time": {"limit": {"lit": 2}, "grace": 1}});
        let mut pause = json!({"time": opened(&step, &[("ada".into(), 2)], 0)});
        assert!(check(&pause, "ada", 3_000).is_ok());
        assert!(check(&pause, "ada", 3_001).is_err());
        stop(&mut pause["time"], "ada", 2_500, false);
        assert_eq!(taken(&pause["time"])["ada"]["ms"], 2_000);
    }

    #[test]
    fn a_lost_connection_gives_back_the_time_since_it_was_last_seen() {
        let mut pause = race(Value::Null);
        let seen = |seat: &str| (seat == "ada").then_some(9_000);
        let told = due(&pause, 9_000, 3_000, seen).unwrap();
        assert_eq!(told, json!({"do": "left", "seat": "bo", "seen": 0}));
        change(&mut pause["time"], &told, 9_000).unwrap();
        // Ada's own clock is not touched, and Bo has all of the time again.
        assert_eq!(left(&pause["time"]["clocks"]["ada"], 9_000), 2_000);
        assert_eq!(left(&pause["time"]["clocks"]["bo"], 99_000), 10_000);
        let back = due(&pause, 9_500, 3_000, |_| Some(9_400)).unwrap();
        assert_eq!(back, json!({"do": "back", "seat": "bo"}));
        change(&mut pause["time"], &back, 9_500).unwrap();
        assert_eq!(run_out(&pause["time"], 19_501), ["ada", "bo"]);
    }

    #[test]
    fn a_race_waits_for_everyone_and_ends_with_the_first() {
        let mut pause = race(json!(1));
        let gone = json!({"do": "left", "seat": "bo", "seen": 4_000});
        change(&mut pause["time"], &gone, 6_000).unwrap();
        assert!(check(&pause, "ada", 6_000).is_err());
        assert_eq!(left(&pause["time"]["clocks"]["ada"], 60_000), 7_000);
        let back = json!({"do": "back", "seat": "bo"});
        change(&mut pause["time"], &back, 60_000).unwrap();
        pause["answers"]["bo"] = json!("yes");
        stop(&mut pause["time"], "bo", 61_000, false);
        race_over(&mut pause, 61_000);
        assert_eq!(pause["participants"], json!(["bo"]));
        let took = taken(&pause["time"]);
        assert_eq!(took["bo"]["ms"], 4_000);
        assert_eq!(took["ada"]["missed"], true);
    }

    #[test]
    fn only_who_may_holds_the_clock() {
        let mut time = race(Value::Null)["time"].take();
        let press = |does: &str, by: &str| json!({"do": does, "by": by});
        assert!(change(&mut time, &press("hold", "ada"), 2_000).is_err());
        assert!(change(&mut time, &press("go", "gm"), 2_000).is_err());
        change(&mut time, &press("hold", "gm"), 2_000).unwrap();
        assert!(change(&mut time, &press("go", "ada"), 3_000).is_err());
        change(&mut time, &press("go", "gm"), 50_000).unwrap();
        assert_eq!(left(&time["clocks"]["ada"], 51_000), 8_000);
        // The GM can also go on without a player who does not come back.
        let gone = json!({"do": "left", "seat": "bo"});
        change(&mut time, &gone, 51_000).unwrap();
        change(&mut time, &press("go", "gm"), 52_000).unwrap();
        assert_eq!(time["away"], "run");
        assert_eq!(left(&time["clocks"]["bo"], 53_000), 7_000);
    }

    #[test]
    fn a_clock_that_cannot_work_says_why() {
        let good = json!({"op": "choice", "as": "act", "options": [{"id": "wait"},
            {"id": "run", "when": {"lit": true}}], "time": {"limit": {"lit": 5}, "out": "wait"}});
        assert!(faults(&good).is_empty());
        let at = |field: &str, value: Value| -> Vec<String> {
            let mut step = good.clone();
            step["time"][field] = value;
            let found = faults(&step);
            found.into_iter().map(|(at, _)| at).collect()
        };
        assert_eq!(at("out", json!("run")), ["time.out"]);
        assert_eq!(at("out", Value::Null), ["time.out"]);
        assert_eq!(at("bank", json!("clock")), ["time.limit"]);
        assert_eq!(at("first", json!(1)), ["time.first"]);
        assert_eq!(at("grace", json!(90)), ["time.grace"]);
        assert_eq!(at("away", json!("forfeit")), ["time.away"]);
        assert_eq!(at("colour", json!(1)), ["time.colour"]);
    }
}
