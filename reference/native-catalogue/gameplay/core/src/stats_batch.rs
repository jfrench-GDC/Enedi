//! Heuristic Stats playtests written into the campaign file.
//!
//! A seeded run is deterministic and replayable. A live-dice run is not.
//! The chooser reads the table; it does not invent a place or an item.

use crate::catalogues::{self, ProcedureFamily};
use crate::host_store::HostAction;
use crate::stats;
use crate::stats_replay::{PyRandom, World};
use crate::store::Store;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const DEFAULT_STEP_CAP: i64 = 80;
const DEFAULT_WALL_S: f64 = 120.0;

/// Counts and limits for one Stats batch.
pub struct BatchRequest {
    pub n_det: i64,
    pub n_live: i64,
    pub step_cap: i64,
    pub use_llm: bool,
}

struct RunMeta<'a> {
    campaign_id: &'a str,
    scenario_id: &'a str,
    ruleset: &'a str,
    revision: &'a str,
    seed: Option<i64>,
    deterministic: bool,
    created: &'a str,
}

/// Run the Studio Stats batch: seeded plays, then live-dice plays.
pub fn run_automated_playtests(
    store: &mut Store,
    document: &Value,
    profile: &Value,
    request: &BatchRequest,
) -> Result<Value, String> {
    let n_det = request.n_det;
    let n_live = request.n_live;
    let step_cap = request.step_cap;
    let started = Instant::now();
    let mut runs = Vec::new();
    let mut notes = Vec::new();
    // Studio has no provider on this path. The playtest host also records
    // heuristic_only when the provider is missing.
    notes.push(json!("heuristic_only"));
    let scenario_id = text(document.get("id"));
    let scenario_id = if scenario_id.is_empty() {
        "scenario".into()
    } else {
        scenario_id
    };
    let cap = if step_cap > 0 {
        step_cap
    } else {
        DEFAULT_STEP_CAP
    };
    let manifest = stats::feature_manifest(
        Some(document),
        document.get("ruleset").and_then(Value::as_str),
        Some(profile),
        &HashSet::new(),
    );
    for i in 0..n_det.max(0) {
        if started.elapsed().as_secs_f64() > DEFAULT_WALL_S {
            notes.push(json!("wall_clock_budget"));
            break;
        }
        runs.push(run_synthetic(
            store,
            document,
            profile,
            &manifest,
            Some(10_000 + i),
            true,
            cap,
        )?);
    }
    for _ in 0..n_live.max(0) {
        if started.elapsed().as_secs_f64() > DEFAULT_WALL_S {
            notes.push(json!("wall_clock_budget"));
            break;
        }
        runs.push(run_synthetic(
            store, document, profile, &manifest, None, false, cap,
        )?);
    }
    Ok(json!({
        "ok": true,
        "scenario_id": scenario_id,
        "count": runs.len(),
        "runs": runs,
        "notes": notes,
        "elapsed_s": (started.elapsed().as_secs_f64() * 1000.0).round() / 1000.0,
    }))
}

fn run_synthetic(
    store: &mut Store,
    document: &Value,
    profile: &Value,
    manifest: &Value,
    seed: Option<i64>,
    deterministic: bool,
    step_cap: i64,
) -> Result<Value, String> {
    let scenario_id = {
        let named = text(document.get("id"));
        if named.is_empty() {
            "scenario".into()
        } else {
            named
        }
    };
    let ruleset = text(document.get("ruleset"));
    let revision = store.upsert_scenario_version(&scenario_id, document, "play", None)?;
    let campaign_id = new_campaign_id();
    let play_seed = if deterministic {
        seed.or(Some(live_seed()))
    } else {
        None
    };
    let open_seed = play_seed.unwrap_or_else(live_seed);
    let runtime = json!({});
    let meta = json!({ "ruleset": ruleset });
    let mut world = World::open(document, open_seed, &runtime, &meta, profile)?;
    let created = stamp();
    let meta = RunMeta {
        campaign_id: &campaign_id,
        scenario_id: &scenario_id,
        ruleset: &ruleset,
        revision: &revision,
        seed: play_seed,
        deterministic,
        created: &created,
    };
    save_world(store, &world, &meta, &[])?;
    let mut steps = 0;
    let mut heuristic = 0;
    let mut skip = HashSet::new();
    let mut stop_reason = "step_cap";
    let mut events = Vec::new();
    while steps < step_cap {
        steps += 1;
        if world.status == "won" || world.status == "lost" {
            stop_reason = if world.status == "won" { "won" } else { "lost" };
            break;
        }
        let Some(actor) = world.pc_id() else {
            stop_reason = "needs_choice";
            break;
        };
        if !world.pc_alive(&actor) {
            world.status = "lost".into();
            stop_reason = "dead";
            break;
        }
        let Some(spec) = heuristic_choose(&world, manifest, &skip, &ruleset) else {
            stop_reason = "needs_choice";
            events.push(event_row(
                &campaign_id,
                events.len() as i64,
                "blocked",
                json!({
                    "kind": "needs_choice",
                    "place": world.location,
                    "reason": "heuristic and LLM abstained",
                    "actor": actor,
                }),
            ));
            break;
        };
        let before = world.location.clone();
        match world.apply(&spec) {
            Ok(()) => {
                heuristic += 1;
                record_success(&mut events, &campaign_id, &spec, &before, &world);
                persist_step(store, &world, &meta, &events, &spec, true, None)?;
            }
            Err(reason) => {
                heuristic += 1;
                skip.insert(spec_key(&spec));
                persist_step(
                    store,
                    &world,
                    &meta,
                    &events,
                    &spec,
                    false,
                    Some(reason.as_str()),
                )?;
            }
        }
    }
    save_world(store, &world, &meta, &events)?;
    Ok(json!({
        "campaign_id": campaign_id,
        "status": world.status,
        "location": world.location,
        "steps": steps,
        "stop_reason": stop_reason,
        "seed": play_seed,
        "deterministic": deterministic,
        "scenario_revision": revision,
        "play_source": "scripted",
        "chooser": { "heuristic": heuristic, "llm": 0 },
        "replayable": deterministic && play_seed.is_some(),
    }))
}

fn heuristic_choose(
    world: &World,
    manifest: &Value,
    skip: &HashSet<String>,
    ruleset: &str,
) -> Option<Value> {
    let actor = world.pc_id()?;
    let panels: HashSet<String> = manifest
        .get("panels")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| text(Some(row)))
        .collect();
    let family = catalogues::procedure_family(&json!({ "family": ruleset }));
    if world.pending_attack(&actor)
        && (panels.contains("reactions") || family == ProcedureFamily::Dice)
    {
        for reaction in world.reaction_ids(&actor) {
            let spec = json!({"type": "react", "actor": actor, "reaction": reaction});
            if let Some(picked) = emit(spec, skip) {
                return Some(picked);
            }
        }
        let spec = json!({"type": "resolve", "actor": actor});
        if let Some(picked) = emit(spec, skip) {
            return Some(picked);
        }
    }
    let features = string_list(&world.scene_value(&actor, "features"));
    let objects = string_list(&world.scene_value(&actor, "objects"));
    if features.is_empty() && objects.is_empty() {
        for kind in ["glance", "look"] {
            let spec = json!({"type": kind, "actor": actor});
            if let Some(picked) = emit(spec, skip) {
                return Some(picked);
            }
        }
    }
    let examined: HashSet<String> = string_list(&world.scene_value(&actor, "examined"))
        .into_iter()
        .collect();
    for feature in &features {
        if !feature.is_empty() && !examined.contains(feature) {
            let spec = json!({"type": "examine", "actor": actor, "feature": feature});
            if let Some(picked) = emit(spec, skip) {
                return Some(picked);
            }
        }
    }
    let held: HashSet<String> = world.held_ids(&actor).into_iter().collect();
    let seen: HashSet<String> = features.iter().cloned().collect();
    for item in world.objects_here() {
        if held.contains(&item.id) {
            continue;
        }
        if !text(item.data.get("carrier")).is_empty() || !text(item.data.get("held_by")).is_empty()
        {
            continue;
        }
        let feature = text(item.data.get("feature"));
        if !feature.is_empty() && !seen.contains(&feature) {
            continue;
        }
        let spec = json!({"type": "take", "actor": actor, "item": item.id});
        if let Some(picked) = emit(spec, skip) {
            return Some(picked);
        }
    }
    if world.foes_block(&actor) {
        return None;
    }
    let visited: HashSet<String> = world.known_places(&actor).into_iter().collect();
    let mut ranked: Vec<(i32, String)> = world
        .location_exits()
        .into_iter()
        .filter(|dest| !world.exit_blocked(dest, Some(&actor)))
        .map(|dest| {
            let unexplored = if visited.contains(&dest) { 1 } else { 0 };
            (unexplored, dest)
        })
        .collect();
    ranked.sort();
    for (_, dest) in ranked {
        let spec = json!({"type": "move", "actor": actor, "location": dest});
        if let Some(picked) = emit(spec, skip) {
            return Some(picked);
        }
    }
    None
}

fn emit(spec: Value, skip: &HashSet<String>) -> Option<Value> {
    if skip.contains(&spec_key(&spec)) {
        None
    } else {
        Some(spec)
    }
}

fn spec_key(spec: &Value) -> String {
    let kind = text(spec.get("type"));
    match kind.as_str() {
        "move" => format!("move:{}", text(spec.get("location"))),
        "take" => format!("take:{}", text(spec.get("item"))),
        "examine" => format!("examine:{}", text(spec.get("feature"))),
        "react" => format!("react:{}", text(spec.get("reaction"))),
        other => other.to_string(),
    }
}

fn record_success(
    events: &mut Vec<Value>,
    campaign_id: &str,
    spec: &Value,
    before: &str,
    world: &World,
) {
    let kind = text(spec.get("type"));
    let payload = match kind.as_str() {
        "move" => json!({
            "actor": spec.get("actor").cloned().unwrap_or(json!("pc")),
            "from": before,
            "to": world.location,
            "location": world.location,
        }),
        "examine" => json!({
            "actor": spec.get("actor").cloned().unwrap_or(json!("pc")),
            "feature": spec.get("feature").cloned().unwrap_or(Value::Null),
        }),
        "take" => json!({
            "actor": spec.get("actor").cloned().unwrap_or(json!("pc")),
            "item": spec.get("item").cloned().unwrap_or(Value::Null),
        }),
        "glance" | "look" | "react" | "resolve" => json!({
            "actor": spec.get("actor").cloned().unwrap_or(json!("pc")),
        }),
        _ => json!({}),
    };
    events.push(event_row(campaign_id, events.len() as i64, &kind, payload));
}

fn persist_step(
    store: &mut Store,
    world: &World,
    meta: &RunMeta<'_>,
    events: &[Value],
    spec: &Value,
    ok: bool,
    error: Option<&str>,
) -> Result<(), String> {
    save_world(store, world, meta, events)?;
    store.append_host_action(HostAction {
        campaign_id: meta.campaign_id,
        spec,
        ok,
        error,
        chooser: Some("heuristic"),
        state: None,
        receipt: None,
    })?;
    Ok(())
}

fn save_world(
    store: &mut Store,
    world: &World,
    meta: &RunMeta<'_>,
    events: &[Value],
) -> Result<(), String> {
    store.save_snapshot(&json!({
        "id": meta.campaign_id,
        "scenario_id": meta.scenario_id,
        "ruleset": meta.ruleset,
        "status": world.status,
        "created_at": meta.created,
        "current_location": world.location,
        "objectives": {},
        "entities": world.campaign_entities(),
        "edges": [],
        "facts": [],
        "roll_log": [],
        "event_log": events,
        "runtime": Value::Null,
        "play_source": "scripted",
        "scenario_revision": meta.revision,
        "seed": meta.seed,
        "deterministic": meta.deterministic,
        "procedure_state": {},
    }))?;
    Ok(())
}

fn event_row(campaign_id: &str, index: i64, kind: &str, payload: Value) -> Value {
    json!({
        "id": format!("ev_{campaign_id}_{index}"),
        "campaign_id": campaign_id,
        "ts": stamp(),
        "type": kind,
        "payload": payload,
    })
}

fn new_campaign_id() -> String {
    format!("camp_{:012x}", mix_id())
}

fn live_seed() -> i64 {
    (mix_id() % 2_147_483_647).max(1) as i64
}

fn mix_id() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos() as u64)
        .unwrap_or(1);
    let mut rng = PyRandom::seed((nanos % 2_147_483_647) as i64);
    ((rng.randint(1, 1_000_000_000) as u64) << 16) ^ nanos
}

fn stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

fn string_list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| text(Some(row)))
        .filter(|row| !row.is_empty())
        .collect()
}

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(other) if !other.is_null() => other.to_string().trim_matches('"').to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats_replay::replay_playthrough;
    use std::path::PathBuf;

    fn nightmare() -> Value {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../engine/scenarios/nightmare_dicebound.yaml");
        crate::board::load_scenario_document(&path, &Value::Null).expect("nightmare")
    }

    #[test]
    fn a_seeded_batch_writes_replayable_runs() {
        let document = nightmare();
        let mut store = Store::open(":memory:").unwrap();
        let batch = run_automated_playtests(
            &mut store,
            &document,
            &Value::Null,
            &BatchRequest {
                n_det: 2,
                n_live: 1,
                step_cap: 25,
                use_llm: false,
            },
        )
        .expect("batch");
        assert_eq!(batch["count"], json!(3), "{batch}");
        assert_eq!(batch["ok"], json!(true));
        let runs = batch["runs"].as_array().expect("runs");
        assert_eq!(runs.len(), 3);
        let det = runs
            .iter()
            .find(|row| row["deterministic"] == json!(true))
            .expect("seeded run");
        assert_eq!(det["replayable"], json!(true));
        assert_eq!(det["seed"], json!(10_000));
        let live = runs
            .iter()
            .find(|row| row["deterministic"] == json!(false))
            .expect("live run");
        assert_eq!(live["replayable"], json!(false));
        let dash = store
            .stats_dashboard(
                "minster-requiem",
                Some(&document),
                None,
                None,
                None,
                None,
                None,
                None,
                false,
            )
            .expect("dashboard");
        assert_eq!(dash["kpi"]["runs"], json!(3), "{dash}");
        let campaign = det["campaign_id"].as_str().expect("campaign");
        let verdict =
            replay_playthrough(&store, campaign, &Value::Null, &Value::Null).expect("replay");
        assert_eq!(verdict["ok"], json!(true), "{verdict}");
        let refused = replay_playthrough(
            &store,
            live["campaign_id"].as_str().expect("live"),
            &Value::Null,
            &Value::Null,
        )
        .expect("live replay");
        assert_eq!(refused["reason"], json!("non_deterministic"));
    }

    #[test]
    fn a_zero_batch_writes_nothing() {
        let document = nightmare();
        let mut store = Store::open(":memory:").unwrap();
        let batch = run_automated_playtests(
            &mut store,
            &document,
            &Value::Null,
            &BatchRequest {
                n_det: 0,
                n_live: 0,
                step_cap: 10,
                use_llm: false,
            },
        )
        .unwrap();
        assert_eq!(batch["count"], json!(0));
        let dash = store
            .stats_dashboard(
                "minster-requiem",
                Some(&document),
                None,
                None,
                None,
                None,
                None,
                None,
                false,
            )
            .unwrap();
        assert_eq!(dash["kpi"]["runs"], json!(0));
    }
}
