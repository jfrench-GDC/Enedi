//! What Stats asks of a built-in game: to play its log again from the start, and
//! to play whole games by itself.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::live::{self, Stop};
use super::log;
use super::table::{new_id, refuse, Play, Refusal, Table};
use super::value::*;
use crate::store::Store;

/// How long one batch goes on starting games.
const BATCH_TIME: Duration = Duration::from_secs(120);

/// A game of these rules as it stands when a table opens on it.
fn opened(document: &Value, rules: &Value, id: &str, seed: Option<i64>) -> Result<Table, Stop> {
    let mut campaign = super::start::campaign(document, rules, id, seed)?;
    // The dice are thrown from the seed, so it is there before the table is.
    campaign["seed"] = json!(seed);
    let mut table = Table::new(campaign, rules["profile"].clone());
    table.cast = json!({
        "template": rules["sheet_schema"]["template"], "premades": rules["premades"],
        "unfit": rules["unfit"],
    });
    super::start::open(&mut table);
    Ok(table)
}

/// Play one command to its end, dice and all. A refusal changes nothing.
fn play(table: &mut Table, spec: &Value) -> Play<Value> {
    let held = (table.campaign.clone(), table.dice.clone());
    table.results.clear();
    let done = super::perform(table, spec);
    match done {
        Ok(mut done) => {
            table.relate_speech();
            if let Some(done) = done.as_object_mut() {
                done.insert("ok".into(), json!(true));
            }
            Ok(done)
        }
        Err(refusal) => {
            (table.campaign, table.dice) = held;
            Err(refusal)
        }
    }
}

/// Play a saved game again from its first command, and say whether it comes out
/// the same after each of them.
pub fn replay(store: &Store, id: &str, document: &Value, actions: &[Value]) -> Result<Value, Stop> {
    let rules = live::rules(&live::ruleset_of(document))?;
    let saved = store.load_snapshot(id)?;
    live::playable(&saved, &rules)?;
    let mut table = opened(document, &rules, &new_id("replay"), saved["seed"].as_i64())?;
    if let Some(executor) = saved["procedure_state"].get("executor") {
        object_at(&mut table.campaign, "procedure_state")["executor"] = executor.clone();
    }
    let mut steps = Vec::new();
    for entry in actions {
        let expected = entry["ok"] != json!(false);
        let spec = answered_now(&table, &entry["spec"], expected);
        let receipt = &entry["receipt"];
        let waits = (receipt["status"] == "waiting_roll").then(|| raw_text(&receipt["kind"]));
        let before = (table.campaign.clone(), table.dice.clone());
        let recorded = &unnamed(entry["state"].clone());
        let mut done = once_told(&mut table, &spec, waits.as_deref(), recorded);
        let as_kept =
            |table: &Table| crate::replay::rolls_since(seated(table), recorded) == *recorded;
        if !as_kept(&table) {
            // The table may have been closed and opened again before this command.
            let first = (table.campaign.clone(), table.dice.clone());
            (table.campaign, table.dice) = before;
            opened_again(&mut table);
            let second = once_told(&mut table, &spec, waits.as_deref(), recorded);
            if as_kept(&table) {
                done = second;
            } else {
                (table.campaign, table.dice) = first;
            }
        }
        if let Some(missing) = done.as_ref().err().filter(|refusal| refusal.missing) {
            return Err(Stop::Elsewhere(missing.reason.clone()));
        }
        let error = done.as_ref().err().filter(|_| expected);
        steps.push(json!({
            "seq": entry["seq"], "spec": spec, "expect_ok": expected,
            "error": error.map(|refusal| &refusal.reason),
            "succeeded_unexpectedly": done.is_ok() && !expected,
            "seated": true, "actual": seated(&table), "recorded": recorded,
        }));
    }
    let mut kept = Table::new(saved, rules["profile"].clone());
    kept.rolled_before = 0;
    let told = untold(&table, &kept.campaign["entities"], &table.here());
    tell(&mut table, &told);
    let close = json!({
        "divergences": [], "final_location": table.here(), "expected_location": kept.here(),
        "status": table.campaign["status"], "seated": true,
        "actual": seated(&table), "recorded": seated(&kept),
    });
    let verdict = crate::replay::traverse(&Value::Array(steps).to_string(), &close.to_string())?;
    serde_json::from_str(&verdict).map_err(|err| Stop::Failed(err.to_string()))
}

fn seated(table: &Table) -> Value {
    unnamed(log::seated(table))
}

/// A table's state without the names and hours that it made up for what happened.
/// A game played again makes up others. Lines said aloud are left out, because
/// people say them between the commands.
fn unnamed(mut state: Value) -> Value {
    let made_up = |id: &str| log::ticket(id.rsplit(':').next().unwrap_or(id)).is_some();
    if let Some(carried) = state["inventories"].as_object_mut() {
        carried.retain(|id, _| !made_up(id));
    }
    let mut happened = Vec::new();
    if let Some(entities) = state["entities"].as_object_mut() {
        entities.retain(|id, row| {
            if !made_up(id) {
                return true;
            }
            if let Some(data) = row["data"].as_object_mut() {
                data.shift_remove("ts");
            }
            if row["kind"] != "utterance" {
                happened.push(row.to_string());
            }
            false
        });
    }
    if !happened.is_empty() {
        happened.sort();
        state["happened"] = json!(happened);
    }
    state
}

/// Play one command, after telling the players whatever it does not explain.
fn once_told(
    table: &mut Table,
    spec: &Value,
    waits: Option<&str>,
    recorded: &Value,
) -> Play<Value> {
    let before = (table.campaign.clone(), table.dice.clone());
    let here = table.here();
    let done = again(table, spec, waits);
    let told = untold(table, &recorded["entities"], &here);
    if told.is_empty() {
        return done;
    }
    (table.campaign, table.dice) = before;
    tell(table, &told);
    again(table, spec, waits)
}

/// What opening a saved table does to it: a save lists everything by its id.
fn opened_again(table: &mut Table) {
    if let Some(entities) = table.campaign["entities"].as_object_mut() {
        entities.sort_keys();
    }
    super::start::open(table);
}

/// What the players had been told at the table that this game has not told them.
/// Words said there name places and things without a command, so the log alone
/// cannot bring them back.
fn untold(table: &Table, recorded: &Value, here: &str) -> Vec<Told> {
    let mut found = Vec::new();
    for who in table.ids_of("pc") {
        let theirs = &recorded[who.as_str()]["data"];
        let ours = table.data(&who);
        let missing = |theirs: &Value, ours: &Value| {
            let ours = ids(ours);
            let mut more = ids(theirs);
            more.retain(|id| !ours.contains(id));
            more
        };
        let places = missing(&theirs["known_places"], &ours["known_places"]);
        let (theirs, ours) = (
            &theirs["scenes"][here]["noted"],
            &ours["scenes"][here]["noted"],
        );
        let noted = (theirs.is_array() && theirs != ours).then(|| missing(theirs, ours));
        if !places.is_empty() || noted.is_some() {
            found.push(Told { who, places, noted });
        }
    }
    found
}

struct Told {
    who: String,
    places: Vec<String>,
    noted: Option<Vec<String>>,
}

fn tell(table: &mut Table, told: &[Told]) {
    for Told { who, places, noted } in told {
        table.learn_places(who, places);
        if let Some(noted) = noted {
            table.remember(who, noted);
        }
    }
}

/// One command of the log, stopped at its dice when the table had stopped there.
fn again(table: &mut Table, spec: &Value, waits: Option<&str>) -> Play<Value> {
    let pending = &table.campaign["procedure_state"]["pending"];
    if pending["kind"] == "waiting_roll" {
        if !log::same_command(spec, &pending["spec"]) {
            return refuse("Waiting for the roll");
        }
        if let Some(state) = table.campaign["procedure_state"].as_object_mut() {
            state.remove("pending");
        }
        return play(table, spec);
    }
    let Some(route) = waits else {
        return play(table, spec);
    };
    Ok(super::desk::parked(&mut table.campaign, route, spec))
}

/// An answer to the decision that is open now. The one in the log named a ticket
/// that this game never gave.
fn answered_now(table: &Table, spec: &Value, expected: bool) -> Value {
    let mut spec = spec.clone();
    let decision = raw_text(&table.campaign["procedure_state"]["pending"]["decision"]);
    let action = raw_text(&spec["action"]);
    let index = action.rsplit('-').next().unwrap_or_default();
    if expected
        && spec["type"] == "kernel_action"
        && action.starts_with("answer-")
        && !decision.is_empty()
        && index.parse::<u32>().is_ok()
    {
        spec["action"] = json!(format!("answer-{decision}-{index}"));
    }
    spec
}

/// How many games to play, and how far.
pub struct Batch {
    /// Games whose dice can be thrown again.
    pub seeded: i64,
    pub live: i64,
    pub most_steps: i64,
}

/// Play games by a plain rule of thumb, and keep them for Stats.
pub fn batch(store: &mut Store, document: &Value, batch: &Batch) -> Result<Value, Stop> {
    let rules = live::rules(&live::ruleset_of(document))?;
    let started = Instant::now();
    let revision =
        store.upsert_scenario_version(&raw_text(&document["id"]), document, "play", None)?;
    let panels = crate::stats::feature_manifest(document, &[]);
    let reacts = document["ruleset"] == "dicebound"
        || rows(&panels["panels"])
            .iter()
            .any(|panel| panel == "reactions");
    let mut runs = Vec::new();
    let mut notes = vec!["heuristic_only"];
    let seeds = (0..batch.seeded)
        .map(|run| Some(10_000 + run))
        .chain((0..batch.live).map(|_| None));
    for seed in seeds {
        if started.elapsed() > BATCH_TIME {
            notes.push("wall_clock_budget");
            break;
        }
        let game = Game {
            document,
            rules: &rules,
            revision: &revision,
            reacts,
        };
        runs.push(game.run(store, seed, batch.most_steps)?);
    }
    Ok(json!({
        "ok": true, "scenario_id": document["id"], "count": runs.len(), "runs": runs,
        "notes": notes, "elapsed_s": (started.elapsed().as_secs_f64() * 1000.0).round() / 1000.0,
    }))
}

struct Game<'a> {
    document: &'a Value,
    rules: &'a Value,
    revision: &'a str,
    /// Whether this game answers a blow before it lands.
    reacts: bool,
}

impl Game<'_> {
    /// Play one game and save it whole.
    fn run(&self, store: &mut Store, seed: Option<i64>, most: i64) -> Result<Value, Stop> {
        let id = new_id("camp");
        let mut table = opened(self.document, self.rules, &id, seed)?;
        for (key, value) in [
            ("play_source", json!("scripted")),
            ("scenario_revision", json!(self.revision)),
            ("seed", json!(seed)),
            ("deterministic", json!(seed.is_some())),
        ] {
            table.campaign[key] = value;
        }
        let who = table.ids_of("pc").into_iter().next();
        let (mut steps, mut chosen, mut log) = (0, 0, Vec::new());
        let mut skip = BTreeSet::new();
        let mut stopped = "step_cap".to_string();
        while steps < most {
            steps += 1;
            let status = raw_text(&table.campaign["status"]);
            if status == "won" || status == "lost" {
                stopped = status;
                break;
            }
            let dead = |who: &String| !Table::alive(&table.campaign["entities"][who.as_str()]);
            if who.as_ref().is_some_and(dead) {
                table.campaign["status"] = json!("lost");
                stopped = "dead".into();
                break;
            }
            let next = who
                .as_ref()
                .and_then(|who| self.next(&mut table, who, &skip));
            let Some(spec) = next else {
                stopped = "needs_choice".into();
                let place = table.campaign["current_location"].clone();
                table.event(
                    "blocked",
                    json!({
                        "kind": "needs_choice", "place": place,
                        "reason": "heuristic and LLM abstained",
                        "actor": who.clone().unwrap_or_else(|| "pc".into()),
                    }),
                );
                break;
            };
            table.rolled_before = rows(&table.campaign["roll_log"]).len();
            let mut step = match play(&mut table, &spec) {
                Ok(done) => log::step(&table, &spec, &done, true),
                Err(Refusal {
                    missing: true,
                    reason,
                    ..
                }) => return Err(Stop::Elsewhere(reason)),
                Err(refusal) => {
                    skip.insert(key(&spec));
                    log::refused(&table, &spec, &refusal.reason)
                }
            };
            step["chooser"] = json!("heuristic");
            log.push(step);
            chosen += 1;
        }
        table.campaign["roller_state"] = table.dice.saved();
        store.begin_immediate()?;
        let kept = store
            .save_snapshot(&table.campaign)
            .and_then(|_| live::write_steps(store, &id, &log))
            .and_then(|()| store.commit_hold());
        if let Err(why) = kept {
            let _ = store.rollback_hold();
            return Err(why.into());
        }
        Ok(json!({
            "campaign_id": id, "status": table.campaign["status"], "location": table.here(),
            "steps": steps, "stop_reason": stopped, "seed": seed, "deterministic": seed.is_some(),
            "scenario_revision": self.revision, "play_source": "scripted",
            "chooser": {"heuristic": chosen, "llm": 0}, "replayable": seed.is_some(),
        }))
    }

    /// What to try next, or nothing when only a person could say.
    fn next(&self, table: &mut Table, who: &str, skip: &BTreeSet<String>) -> Option<Value> {
        let open = |spec: Value| (!skip.contains(&key(&spec))).then_some(spec);
        let data = table.data(who).clone();
        if self.reacts && truthy(&data["pending_attack"]) {
            // Once the round's reaction is spent, only taking the blow is left.
            let allowed =
                table.reaction_limit().is_none() || truthy(&table.reaction_state(who)["allowed"]);
            let own: Vec<String> = rows(&data["reactions"])
                .iter()
                .map(|row| raw_text(if row.is_string() { row } else { &row["id"] }))
                .collect();
            let names = match own.is_empty() {
                true => ["block", "dodge", "cover"].map(String::from).to_vec(),
                false => own,
            };
            let answer = names
                .into_iter()
                .filter(|name| allowed && !name.is_empty())
                .find_map(|name| open(json!({"type": "react", "actor": who, "reaction": name})))
                .or_else(|| open(json!({"type": "resolve", "actor": who})));
            if answer.is_some() {
                return answer;
            }
        }
        let place = table.here();
        let scene = &data["scenes"][place.as_str()];
        let seen = ids(&scene["features"]);
        if seen.is_empty() && !truthy(&scene["objects"]) {
            let look = ["glance", "look"]
                .into_iter()
                .find_map(|kind| open(json!({"type": kind, "actor": who})));
            if look.is_some() {
                return look;
            }
        }
        let examined = ids(&scene["examined"]);
        let unseen = seen
            .iter()
            .filter(|feature| !feature.is_empty() && !examined.contains(feature))
            .find_map(|feature| open(json!({"type": "examine", "actor": who, "feature": feature})));
        if unseen.is_some() {
            return unseen;
        }
        let mut held: Vec<String> = rows(&data["inventory"])
            .iter()
            .map(|card| raw_text(if card.is_string() { card } else { &card["id"] }))
            .collect();
        held.extend(ids(&data["hands"]));
        let loose = table
            .of_kind("object")
            .filter(|thing| {
                let about = &thing["data"];
                let at = either(raw_text(&about["at"]), raw_text(&about["location"]));
                let on = raw_text(&about["feature"]);
                !held.contains(&raw_text(&thing["id"]))
                    && (at.is_empty() || at == place)
                    && !truthy(&about["carrier"])
                    && !truthy(&about["held_by"])
                    && (on.is_empty() || seen.contains(&on))
            })
            .find_map(|thing| open(json!({"type": "take", "actor": who, "item": thing["id"]})));
        if loose.is_some() {
            return loose;
        }
        if place.is_empty() || table.foes_block_exit(who) {
            return None;
        }
        let known = ids(&data["known_places"]);
        let mut ways: Vec<(bool, String)> = ids(&table.data(&place)["exits"])
            .into_iter()
            .filter(|to| table.by_id(to).is_some() && table.lock_refusal(&place, to, who).is_none())
            .map(|to| (known.contains(&to), to))
            .collect();
        ways.sort();
        ways.into_iter()
            .find_map(|(_, to)| open(json!({"type": "move", "actor": who, "location": to})))
    }
}

/// What a refused try is remembered by, so that it is not made again.
fn key(spec: &Value) -> String {
    let kind = raw_text(&spec["type"]);
    let field = match kind.as_str() {
        "move" => "location",
        "take" => "item",
        "examine" => "feature",
        "react" => "reaction",
        _ => return kind,
    };
    format!("{kind}:{}", raw_text(&spec[field]))
}
