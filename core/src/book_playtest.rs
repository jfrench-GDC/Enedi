//! Playtests of a game that plays by its rulebook.
//!
//! A plain rule of thumb sits at every seat of a real table. It reads what a
//! player there is shown and presses what a player may press, so a playtest goes
//! through the same rules, refusals and hidden things as a game does.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::book_history::{self, Told};
use crate::native_desk::{authored_panel, fresh_id};
use crate::own_creation;
use crate::past_commands::Past;
use crate::scenario_play;
use crate::scenario_seed::campaign_from_scenario;
use crate::session_host::{project_campaign, session_host_value};
use crate::store::Store;

/// How long one batch goes on starting games.
const BATCH_TIME: Duration = Duration::from_secs(120);
/// Some rules read the table's name, so a game played again needs the same one.
const TABLE: &str = "playtest";

/// One thing a playtest tried.
pub(crate) struct Step {
    pub id: String,
    pub told: Told,
    pub error: Option<String>,
    /// The table after it, short enough to keep and to compare.
    pub state: Value,
}

/// How many games to play, and how long.
pub(crate) struct Batch {
    pub seeded: i64,
    pub live: i64,
    pub most_steps: i64,
}

struct Table {
    state: Value,
    seats: Vec<String>,
}

fn word<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

fn rows(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

impl Table {
    fn open(start: &Value) -> Result<Self, String> {
        let mut table = Self {
            state: json!({}),
            seats: scenario_play::seats(start),
        };
        table.ask(json!({"op": "save", "campaign": start}))?;
        for seat in table.seats.clone() {
            table.ask(json!({"op": "join", "connection_id": seat, "claim_id": seat}))?;
            table.ask(
                json!({"op": "claim", "connection_id": seat, "claim_id": seat,
                "seat": seat}),
            )?;
        }
        Ok(table)
    }

    /// Ask the table, and go on from what it says.
    fn ask(&mut self, mut request: Value) -> Result<Value, String> {
        request["state"] = self.state.take();
        request["campaign_id"] = json!(TABLE);
        let mut reply = session_host_value(request)?;
        self.state = reply["state"].take();
        self.state["previous"] = Value::Null;
        match reply["ok"].as_bool() {
            Some(true) => Ok(reply),
            _ => Err(word(&reply, "message").to_string()),
        }
    }

    fn campaign(&self) -> &Value {
        &self.state["campaigns"][TABLE]
    }

    fn over(&self) -> bool {
        scenario_play::over(self.campaign())
    }

    /// Give one command, and say what came of it.
    fn play(&mut self, command: &Value) -> Step {
        let seat = word(command, "actor").to_string();
        let story = scenario_play::is_scenario_command(word(command, "type"));
        let op = if story { "scenario" } else { "submit" };
        let done = self.ask(json!({"op": op, "connection_id": seat, "command": command}));
        let id = word(command, "id").to_string();
        let receipt = self.state["receipts"][&id].take();
        // As at a live table, the next command is shown only the last of the log.
        Past::split(&mut self.state)
            .about(None)
            .join(&mut self.state);
        let told = match &done {
            Ok(_) => book_history::told(&receipt),
            Err(_) => Told {
                spec: command.clone(),
                events: Vec::new(),
                rolls: Vec::new(),
            },
        };
        Step {
            id,
            told,
            error: done.err(),
            state: json!({"table": self.digest()}),
        }
    }

    /// A short name for how the table stands. What nothing at a table changes is left out.
    fn digest(&self) -> String {
        const FIXED: [&str; 3] = ["document", "scenario", "making"];
        let parts = |row: &Value| {
            let parts = row.as_object().into_iter().flatten();
            let parts = parts.filter(|(name, _)| !FIXED.contains(&name.as_str()));
            parts
                .filter(|(name, _)| *name != "session")
                .map(|(name, part)| format!("{name}:{part}\n"))
                .collect::<String>()
        };
        let campaign = self.campaign();
        let digest = Sha256::digest(parts(campaign) + &parts(&campaign["session"]));
        format!("{digest:x}")
    }

    /// What this seat is shown, and what it may press.
    fn seen(&self, seat: &str) -> (Value, Value) {
        let mut shown = project_campaign(self.campaign(), seat, "player");
        let panel = authored_panel(self.campaign(), &shown, seat, "player");
        (shown["play"].take(), panel)
    }
}

/// The rule of thumb: look at everything new, press what was pressed least, and
/// end the turn once nothing new is left in it.
#[derive(Default)]
struct Bot {
    pressed: BTreeMap<String, i64>,
    this_turn: BTreeMap<String, i64>,
}

impl Bot {
    fn next(&self, table: &Table) -> Option<Value> {
        let campaign = table.campaign();
        for seat in &table.seats {
            if own_creation::choice(campaign, seat).is_object() {
                return Some(json!({"type": "choose_character", "mode": "written", "actor": seat}));
            }
        }
        let best = table
            .seats
            .iter()
            .flat_map(|seat| self.choices(table, seat))
            .min_by_key(|(rank, _)| *rank);
        best.map(|(_, command)| command)
    }

    /// Everything this seat could do, with how little it is wanted.
    fn choices(&self, table: &Table, seat: &str) -> Vec<((i64, i64), Value)> {
        let (play, panel) = table.seen(seat);
        let mut found = Vec::new();
        let mut add = |mut rank: i64, mut command: Value| {
            command["actor"] = json!(seat);
            let name = key(&command);
            let count = |of: &BTreeMap<String, i64>| of.get(&name).copied().unwrap_or(0);
            if (LOOK..END).contains(&rank) && count(&self.this_turn) > 0 {
                return;
            }
            if rank == ACT && command["target"].is_null() && count(&self.pressed) > 0 {
                rank = AGAIN;
            }
            found.push(((rank, count(&self.pressed)), command));
        };
        for row in rows(&panel["actions"]).filter(|row| word(row, "blocked").is_empty()) {
            let id = word(row, "id");
            let mut command = json!({"type": "play", "schema": 1, "procedure": id, "inputs": {}});
            if row["write"].is_number() || row["write"] == json!(true) {
                command["text"] = json!("I look around.");
            }
            let answers = id.starts_with("answer-") || matches!(id, "pass" | "play");
            if answers {
                // The words say which answer it is. The id is new with every question.
                command["said"] = row["label"].clone();
            }
            if row["target"] == "other" {
                let Some(aim) = rows(&row["targets"]).next() else {
                    continue;
                };
                command["target"] = aim["id"].clone();
            }
            let mut asked = |rank| add(rank, command.clone());
            match id {
                "end-turn" => add(END, json!({"type": "end_turn", "schema": 1})),
                "pass-turn" => add(
                    END + 1,
                    json!({"type": "end_turn", "schema": 1, "pass": true}),
                ),
                "cancel" => asked(END + 1),
                _ if answers => asked(ANSWER),
                _ => asked(ACT),
            }
        }
        let here = &play["location"];
        for row in rows(&here["features"]).filter(|row| row["found"] != json!(true)) {
            add(LOOK, json!({"type": "examine", "feature": row["id"]}));
        }
        for row in rows(&play["items"]) {
            add(LOOK, json!({"type": "take", "item": row["id"]}));
        }
        for row in rows(&play["present"]) {
            add(LOOK, json!({"type": "talk", "npc": row["id"]}));
        }
        for row in rows(&here["exits"]).filter(|row| row["locked"] != json!(true)) {
            let rank = if row["known"] == json!(true) {
                LEAVE
            } else {
                GO
            };
            add(rank, json!({"type": "move", "location": row["id"]}));
        }
        found
    }

    fn tried(&mut self, command: &Value, refused: bool) {
        let name = key(command);
        *self.pressed.entry(name.clone()).or_insert(0) += if refused { 5 } else { 1 };
        if command["type"] == "end_turn" && !refused {
            self.this_turn.clear();
        } else {
            *self.this_turn.entry(name).or_insert(0) += 1;
        }
    }
}

const ANSWER: i64 = 0;
const LOOK: i64 = 1;
const ACT: i64 = 2;
const GO: i64 = 3;
const AGAIN: i64 = 4;
const LEAVE: i64 = 5;
const END: i64 = 6;

/// What a try is remembered by. Seats try a rule for each other, and look and
/// talk for themselves.
fn key(command: &Value) -> String {
    if let Some(said) = command["said"].as_str() {
        return format!("answer:{said}");
    }
    let kind = word(command, "type");
    let who = if kind == "play" {
        ""
    } else {
        word(command, "actor")
    };
    let named = ["procedure", "location", "feature", "item", "npc"];
    let named = named.map(|part| word(command, part));
    format!("{who}:{kind}:{}", named.join(":"))
}

/// Play games by the rule of thumb, and keep them for Stats.
pub(crate) fn batch(
    store: &mut Store,
    path: &Path,
    scenario: &Value,
    batch: &Batch,
) -> Result<Value, String> {
    let started = Instant::now();
    let scenario_id = word(scenario, "id");
    let revision = store.upsert_scenario_version(scenario_id, scenario, "play", None)?;
    let start = campaign_from_scenario(path, TABLE)?;
    let seeds: Vec<Option<i64>> = (0..batch.seeded)
        .map(|run| Some(10_000 + run))
        .chain((0..batch.live).map(|_| None))
        .collect();
    let begun: Vec<Value> = seeds
        .iter()
        .map(|seed| {
            let mut start = start.clone();
            start["seed"] = json!(seed);
            start
        })
        .collect();
    // The games know nothing of each other, so they are played side by side.
    let next = AtomicUsize::new(0);
    let hands = std::thread::available_parallelism().map_or(2, usize::from);
    let mut played: Vec<(usize, Run)> = Vec::new();
    std::thread::scope(|scope| -> Result<(), String> {
        let play = || {
            let mut done = Vec::new();
            while started.elapsed() < BATCH_TIME {
                let at = next.fetch_add(1, Ordering::Relaxed);
                let Some(start) = begun.get(at) else {
                    break;
                };
                done.push((at, run(start, batch.most_steps)?));
            }
            Ok::<_, String>(done)
        };
        let hands: Vec<_> = (0..hands.min(begun.len()))
            .map(|_| scope.spawn(play))
            .collect();
        for hand in hands {
            let done = hand.join().map_err(|_| "a playtest stopped short")?;
            played.extend(done?);
        }
        Ok(())
    })?;
    played.sort_by_key(|(at, _)| *at);
    let mut notes = vec!["heuristic_only"];
    if played.len() < begun.len() {
        notes.push("wall_clock_budget");
    }
    let mut runs = Vec::new();
    for (at, run) in &played {
        let (start, seed) = (&begun[*at], seeds[*at]);
        let end = run.table.campaign();
        let id = fresh_id("camp");
        let (status, place) = (&end["status"], &end["current_location"]);
        store.save_playtest(
            &json!({
                "id": id, "scenario_id": scenario_id, "ruleset": word(start, "ruleset"),
                "status": status, "current_location": place,
                "objectives": book_history::aims(end), "play_source": "scripted",
                "scenario_revision": revision, "seed": seed, "deterministic": seed.is_some(),
                "runtime": {"kind": "table", "start": start.to_string()},
            }),
            &run.steps,
        )?;
        runs.push(json!({
            "campaign_id": id, "status": status, "location": place,
            "steps": run.steps.len(), "stop_reason": run.stopped, "seed": seed,
            "deterministic": seed.is_some(), "scenario_revision": revision,
            "play_source": "scripted", "replayable": seed.is_some(),
            "chooser": {"heuristic": run.steps.len(), "llm": 0},
        }));
    }
    Ok(json!({
        "ok": true, "scenario_id": scenario_id, "count": runs.len(), "runs": runs,
        "notes": notes, "elapsed_s": (started.elapsed().as_secs_f64() * 1000.0).round() / 1000.0,
    }))
}

struct Run {
    table: Table,
    steps: Vec<Step>,
    stopped: String,
}

fn run(start: &Value, most: i64) -> Result<Run, String> {
    let mut table = Table::open(start)?;
    let mut bot = Bot::default();
    let mut steps: Vec<Step> = Vec::new();
    let mut stopped = "step_cap".to_string();
    while (steps.len() as i64) < most {
        if table.over() {
            break;
        }
        let Some(mut command) = bot.next(&table) else {
            stopped = "needs_choice".into();
            if let Some(last) = steps.last_mut() {
                last.told.events.push(json!({"type": "blocked", "payload": {
                    "kind": "needs_choice", "place": table.campaign()["current_location"],
                    "reason": "Nobody at the table had anything to press",
                }}));
            }
            break;
        };
        command["id"] = json!(format!("step-{}", steps.len() + 1));
        let mut pressed = command.clone();
        pressed.as_object_mut().unwrap().remove("said");
        let step = table.play(&pressed);
        bot.tried(&command, step.error.is_some());
        steps.push(step);
    }
    if table.over() {
        stopped = word(table.campaign(), "status").to_string();
    }
    Ok(Run {
        table,
        steps,
        stopped,
    })
}

/// How a playtest that [`batch`] kept began.
pub(crate) fn kept(runtime: Option<&Value>) -> Option<Value> {
    let runtime = runtime.filter(|runtime| runtime["kind"] == "table")?;
    // It is kept as text, so that it opens with everything in the order it had.
    serde_json::from_str(runtime["start"].as_str()?).ok()
}

/// Play a kept playtest again, and say whether every step came out the same.
pub(crate) fn replay(
    start: &Value,
    actions: &[Value],
    status: &str,
    place: &Value,
) -> Result<Value, String> {
    let mut table = Table::open(start)?;
    let mut steps = Vec::new();
    for entry in actions {
        let step = table.play(&entry["spec"]);
        let expected = entry["ok"] != json!(false);
        steps.push(json!({
            "seq": entry["seq"], "spec": entry["spec"], "expect_ok": expected,
            "error": step.error, "succeeded_unexpectedly": step.error.is_none() && !expected,
            "seated": true, "actual": step.state, "recorded": entry["state"],
        }));
    }
    let end = table.campaign();
    let close = json!({
        "divergences": [], "final_location": end["current_location"], "expected_location": place,
        "status": end["status"], "seated": true,
        "actual": end["status"], "recorded": status,
    });
    let verdict = crate::replay::traverse(&Value::Array(steps).to_string(), &close.to_string())?;
    serde_json::from_str(&verdict).map_err(|err| err.to_string())
}
