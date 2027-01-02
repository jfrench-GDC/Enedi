//! Version-1 procedure executor. A campaign keeps its start/resume
//! session. A family call that this version does not know is refused, so a campaign
//! cannot follow a guessed rule.

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::rc::Rc;

mod ahead;
mod boards;
mod cards;
mod commitments;
mod contests;
mod history;
mod journey;
mod payments;
mod props;
mod questions;
mod responses;
mod scores;
mod selection;
mod sketches;
mod skill_tests;
mod spinners;
mod table_talk;
mod timers;
mod watch;

mod body;
mod bonds;
mod careers;
mod crafts;
mod powers;
mod scenes;
mod telling;

pub(crate) use ahead::can_finish;
pub(crate) use journey::FOE_WAITS;
pub use scores::score_now;
pub(crate) use selection::fresh_question;

type Obj = Map<String, Value>;

struct Rng {
    state: i64,
    /// A live table's dice. The recorded games were made with the first
    /// generator, whose low digits run in short circles: four d4 rolled round
    /// after round show the same four faces.
    fair: bool,
}

/// Dice set out for whichever roll comes next, in the order they are thrown.
const ANY_ROLL: &str = "*";

/// The dice a live table starts with.
pub(crate) fn fair_dice(seed: i64) -> Value {
    json!({"state": seed, "fair": true})
}

impl Rng {
    fn from_seed(seed: i64) -> Self {
        Self {
            state: (seed & 0x7fff_ffff).max_or_one(),
            fair: false,
        }
    }
    fn from_value(value: &Value) -> Self {
        let state = value.get("state").and_then(i64_of).unwrap_or(1);
        Self {
            state: if state == 0 { 1 } else { state },
            fair: value["fair"] == true,
        }
    }
    fn face(&mut self, sides: i64) -> i64 {
        if self.fair {
            // SplitMix64. The high half of the product picks the face, so every
            // digit of the draw counts.
            self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15u64 as i64);
            let mut drawn = self.state as u64;
            drawn = (drawn ^ (drawn >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            drawn = (drawn ^ (drawn >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            drawn ^= drawn >> 31;
            return ((u128::from(drawn) * sides.max(1) as u128) >> 64) as i64 + 1;
        }
        self.state = (1_103_515_245i64
            .wrapping_mul(self.state)
            .wrapping_add(12_345))
            & 0x7fff_ffff;
        (self.state % sides.max(1)) + 1
    }
    fn index(&mut self, count: i64) -> i64 {
        if count <= 1 {
            0
        } else {
            self.face(count) - 1
        }
    }
    fn to_value(&self) -> Value {
        if self.fair {
            return fair_dice(self.state);
        }
        json!({"state": self.state})
    }
}

#[cfg(test)]
#[test]
fn a_live_table_rolls_different_faces_each_round() {
    let mut dice = Rng::from_value(&fair_dice(7));
    let mut seen = BTreeSet::new();
    let mut shown = [0; 4];
    for _ in 0..1000 {
        let round: Vec<i64> = (0..4).map(|_| dice.face(4)).collect();
        for face in &round {
            shown[*face as usize - 1] += 1;
        }
        seen.insert(round);
        dice = Rng::from_value(&dice.to_value());
    }
    assert!(seen.len() > 200, "{} of 256 rounds came up", seen.len());
    assert!(shown.iter().all(|n| (900..=1100).contains(n)), "{shown:?}");
}

#[cfg(test)]
#[test]
fn a_session_that_was_never_played_starts_with_what_the_rulebook_deals() {
    let document = json!({"version": 1, "revision": "1",
        "resources": [{"id": "span", "owner": "shared", "min": 0, "max": 9, "initial": 2}],
        "zones": [{"id": "river", "initial": ["rumour"]}],
        "cards": [{"id": "rumour"}],
        "procedures": [{"id": "look", "actor": "self", "inputs": [], "outputs": [],
            "steps": [{"op": "commit"}]}]});
    let look = |session: Value| -> Value {
        let said = start(&session.to_string(), "look", "{}", "ada", "[]", false).unwrap();
        serde_json::from_str(&said).unwrap()
    };
    let first = look(json!({"document": document}));
    assert_eq!(first["zones"]["river"], json!(["rumour"]));
    assert_eq!(first["values"][r#"["shared", "span"]"#], json!(2));
    let later = look(json!({"document": document, "zones": {"river": []}}));
    assert_eq!(later["zones"]["river"], json!([]));
}

#[cfg(test)]
#[test]
fn an_extra_die_is_kept_on_the_tape_that_the_table_shows() {
    let session = json!({"force": {"pool": [6, 2, 5]},
        "document": {"version": 1, "revision": "1", "procedures": [{"id": "throw",
            "actor": "self", "inputs": [], "outputs": [], "steps": [
                {"op": "roll", "as": "pool", "count": {"lit": 3}, "sides": 6, "again": 6},
                {"op": "commit"}]}]}});
    let said = start(&session.to_string(), "throw", "{}", "ada", "[]", false).unwrap();
    let said: Value = serde_json::from_str(&said).unwrap();
    let names: Vec<&str> = said["session"]["tape"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["name"].as_str())
        .collect();
    assert_eq!(names[..2], ["pool", "pool.explode"]);
}

#[cfg(test)]
#[test]
fn an_older_book_reads_a_number_from_the_resource_that_shares_its_name() {
    let document = json!({"version": 1, "revision": "1",
        "resources": [{"id": "force", "owner": "personal", "min": 0, "max": 9, "initial": 4},
            {"id": "store", "owner": "shared", "min": 0, "max": 99, "initial": 0}],
        "procedures": [{"id": "push", "label": "Push", "actor": "self", "player_action": true,
            "inputs": [{"name": "force", "type": "number"}], "outputs": [],
            "steps": [{"op": "adjust", "resource": "store", "amount": {"ref": "input.force"}}]}]});
    let campaign = json!({"id": "t", "seed": 7, "seats": ["ada"], "current_location": "hall",
        "document": document, "scenario": {"party": [{"id": "ada", "hp": 9}]}});
    let view = crate::seat_view::view(&campaign, "ada", "pc", &Value::Null).unwrap();
    // A number the player's screen sends is not taken.
    let command = json!({"type": "play", "schema": 1, "id": "one", "procedure": "push",
        "actor": "ada", "inputs": {"actor": "ada", "force": 9}, "view": view});
    let said = play_body(&json!({"document": document}).to_string(), &command).unwrap();
    assert_eq!(
        said["session"]["values"][r#"["shared", "store"]"#],
        json!(4),
        "{said}"
    );
}

trait OrOne {
    fn max_or_one(self) -> i64;
}
impl OrOne for i64 {
    fn max_or_one(self) -> i64 {
        if self == 0 {
            1
        } else {
            self
        }
    }
}

struct Frame {
    map: Obj,
    parent: Option<usize>,
}

struct Runner {
    doc: Value,
    /// Set while trying out whether an action can be finished.
    ahead: Option<ahead::Ahead>,
    rng: Rng,
    force: Obj,
    queue: Vec<Value>,
    stepping: bool,
    external_roller: bool,
    listeners: Vec<Value>,
    break_after_pay: bool,
    settled: Option<Value>,
    originals: Obj,
    stack: Vec<Frame>,
    values: Obj,
    facts: Vec<Value>,
    zones: Obj,
    cards: Vec<Value>,
    dice: Obj,
    pool: Obj,
    blows: Obj,
    wounds: Obj,
    aim: String,
    /// What a rule is looking at while it goes through a collection.
    item: Vec<Value>,
    /// Numbers a sheet should give and does not, by character. Reading one is refused.
    unread: Obj,
    #[allow(dead_code)]
    tokens: Vec<Value>,
    effects: Vec<Value>,
    conditions: Vec<Value>,
    mutations: Vec<Value>,
    events: Vec<Value>,
    fired: Vec<Value>,
    trace: Vec<Value>,
    explanation: Vec<Value>,
    done_procs: Vec<Value>,
    unlocked: Obj,
    ended: Value,
    spent: i64,
    applied: Obj,
    snapshots: Vec<Value>,
    projection: Vec<Value>,
    tape: Vec<Value>,
    /// The dice this command threw, for the players to look at. Not saved.
    rolled: Vec<Value>,
    /// How many sides the last dice drawn had.
    width: i64,
    prompt_epoch: i64,
    pause: Value,
    revealed: bool,
    resources: Obj,
    seats: Vec<String>,
    /// Who sits where, when a rule names a seat by its place.
    seating: Value,
    /// What this table keeps of each board.
    boards: Value,
    /// Rounds played, a last round and the final score, for a book that scores.
    scorebook: Value,
    /// Answers that seats have locked in and no rule has opened yet.
    sealed: Obj,
    /// What somebody at the table wrote down, by the name of the result and by
    /// whose action it was.
    observed: Obj,
    /// The pieces that lie on each board of the book.
    pushed: Obj,
    /// The marks on each drawing of the book.
    drawings: Obj,
    /// How the things on people's own tables stand.
    physical: Obj,
    /// The messages that seats sent each other.
    signals: Vec<Value>,
    /// What time the host says it is, in milliseconds.
    now: i64,
    profile: Obj,
    tracks: Obj,
    procedures: Obj,
    in_listen: bool,
    revision: Value,
    /// Authored journeys and what this table remembers of them.
    book: Option<Rc<crate::journeys::Journeys>>,
    journey: Obj,
    /// Pile, card and seat for each card that moved since the last settle.
    entered: Vec<(String, String, String)>,
    settling: bool,
    /// Notes on each step, for a session that is being tested.
    watch: Option<Vec<Value>>,
}

/// The most cards a table keeps, with the ones made in play.
const CARDS: usize = 512;

pub fn start(
    session: &str,
    procedure: &str,
    inputs: &str,
    actor: &str,
    listeners: &str,
    break_after_pay: bool,
) -> Result<String, String> {
    let session: Value = serde_json::from_str(session).map_err(|e| e.to_string())?;
    let inputs: Value = serde_json::from_str(inputs).map_err(|e| e.to_string())?;
    let listeners: Value = serde_json::from_str(listeners).map_err(|e| e.to_string())?;
    let mut runner = Runner::from_session(session)?;
    runner.listeners = listeners.as_array().cloned().unwrap_or_default();
    runner.break_after_pay = break_after_pay;
    runner
        .begin(procedure, &inputs, actor)
        .map(|v| v.to_string())
}

pub fn resume(session: &str, choice: &str, break_after_pay: bool) -> Result<String, String> {
    let session: Value = serde_json::from_str(session).map_err(|e| e.to_string())?;
    let choice: Value = serde_json::from_str(choice).map_err(|e| e.to_string())?;
    resume_value(session, &choice, break_after_pay).map(|v| v.to_string())
}

pub fn tick(session: &str) -> Result<String, String> {
    let session: Value = serde_json::from_str(session).map_err(|e| e.to_string())?;
    completed_tick(session).map(|body| body.to_string())
}

/// The guard and the cost, and nothing else. This does not run the procedure,
/// project offers, or write a command log.
pub fn evaluate(session: &str, procedure: &str, actor: &str) -> Result<String, String> {
    let session: Value = serde_json::from_str(session).map_err(|e| e.to_string())?;
    let mut runner = Runner::from_session(session)?;
    let frame = runner.open(procedure, &json!({}), actor, None)?;
    let refused = frame.map.get("status").and_then(Value::as_str) == Some("refused");
    let reason = frame
        .map
        .get("reason")
        .cloned()
        .filter(|reason| !reason.as_str().is_some_and(str::is_empty))
        .unwrap_or(Value::Null);
    Ok(json!({
        "ok": !refused,
        "reason": if refused { reason } else { Value::Null },
    })
    .to_string())
}

/// Re-run the commands the executor stored, in the sequence the log recorded.
///
/// The caller passes the session from before those commands and the log
/// `apply_command` wrote. A complete log has consecutive integer sequence
/// numbers starting at one, regardless of JSON object key order.
/// Each command runs against the session the previous command produced.
/// Replay compares the stored id, digest, command, status, events, effects,
/// conditions, and receipt. It does not take a separately assembled state.
pub fn replay_logged(session: &str, log: &str) -> Result<String, String> {
    let entries: Value = serde_json::from_str(log).map_err(|e| e.to_string())?;
    let entries = entries
        .as_object()
        .ok_or_else(|| "command log is missing".to_string())?;
    let mut ordered: Vec<(&String, &Value)> = entries.iter().collect();
    ordered.sort_by_key(|(id, row)| {
        let seq = row.get("seq").and_then(Value::as_u64);
        (seq.is_none(), seq, *id)
    });
    let mut current = session.to_string();
    let mut divergences = Vec::new();
    for (index, (id, prior)) in ordered.into_iter().enumerate() {
        // Even a refused command occupies a slot, despite leaving state unchanged.
        let expected = index as u64 + 1;
        if prior.get("seq").and_then(Value::as_u64) != Some(expected) {
            divergences.push(json!({
                "id": id,
                "note": "sequence diverged",
            }));
        }
        let Some(request) = prior.get("request").filter(|request| request.is_object()) else {
            divergences.push(json!({
                "id": id,
                "note": "request diverged",
            }));
            continue;
        };
        if command_identity(request).as_deref() != Some(id.as_str()) {
            divergences.push(json!({
                "id": id,
                "note": "id diverged",
            }));
        }
        let digest = prior.get("digest").and_then(Value::as_str).unwrap_or("");
        if digest.is_empty() || digest != command_digest(request) {
            divergences.push(json!({
                "id": id,
                "note": "digest diverged",
            }));
        }
        // A table that refused a command kept why, and the rules changed nothing.
        let refused = prior["status"] == "refused" && prior["reason"].is_string();
        let replayed = match apply_command(&current, &request.to_string()) {
            Ok(body) => serde_json::from_str::<Value>(&body).map_err(|e| e.to_string())?,
            Err(_) if refused => continue,
            Err(_) => {
                divergences.push(json!({
                    "id": id,
                    "note": "status diverged",
                }));
                continue;
            }
        };
        if refused && replayed["status"] == "refused" {
            continue;
        }
        for (field, note) in [
            ("command", "command diverged"),
            ("status", "status diverged"),
            ("events", "events diverged"),
            ("effects", "effects diverged"),
            ("conditions", "conditions diverged"),
            ("receipt", "receipt diverged"),
        ] {
            if outcome_field(&replayed, field) != outcome_field(prior, field) {
                divergences.push(json!({
                    "id": id,
                    "note": note,
                }));
            }
        }
        if let Some(next) = replayed.get("session").filter(|row| row.is_object()) {
            current = next.to_string();
        }
    }
    Ok(json!({
        "ok": divergences.is_empty(),
        "divergences": divergences,
    })
    .to_string())
}

fn next_sequence(log: &serde_json::Map<String, Value>) -> i64 {
    log.values()
        .filter_map(|row| row.get("seq").and_then(i64_of))
        .max()
        .unwrap_or(0)
        + 1
}

fn outcome_field(body: &Value, field: &str) -> Value {
    match field {
        "events" | "effects" | "conditions" => body.get(field).cloned().unwrap_or(json!([])),
        "receipt" => body.get(field).cloned().unwrap_or(json!({})),
        _ => body.get(field).cloned().unwrap_or(Value::Null),
    }
}

/// The session as the next action finds it.
///
/// What the last action did stays in its session until another one starts, and
/// in its receipt after that. Carrying it on would report it again, teach its
/// facts to whoever acts next, and grow the save with every action.
pub fn between_actions(mut session: Value) -> Value {
    if session.get("pause").is_some_and(Value::is_object) {
        return session;
    }
    if let Some(session) = session.as_object_mut() {
        for told in [
            "events",
            "trace",
            "mutations",
            "explanation",
            "projection",
            "snapshots",
            "tape",
            "spent",
        ] {
            session.remove(told);
        }
        if let Some(done) = session.get_mut("done_procs").and_then(Value::as_array_mut) {
            let mut seen = std::collections::HashSet::new();
            done.retain(|id| seen.insert(id.to_string()));
        }
    }
    session
}

/// Campaign commands and their receipts. The host sends this, and every receipt carries it.
pub const COMMAND_SCHEMA: i64 = 1;

/// One campaign command. The live table submits play, answer, cancel, and end_turn.
pub fn apply_command(session: &str, command: &str) -> Result<String, String> {
    let command: Value = serde_json::from_str(command).map_err(|e| e.to_string())?;
    let session_value: Value = serde_json::from_str(session).map_err(|e| e.to_string())?;
    require_schema(&command)?;
    if command["type"] == "frame_move" {
        // The catalogue host settles this result with its existing seated
        // command identity and replay transaction, not a procedure session.
        return crate::frame::apply(&session_value, &command).map(|body| body.to_string());
    }
    if let Some(prior) = matching_command(&session_value, &command)? {
        return Ok(duplicate_body(&session_value, prior).to_string());
    }
    let kind = command
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| "a command type is required".to_string())?;
    let session_value = rank_turn(between_actions(session_value))?;
    let mut timed = session_value.clone();
    if command["now"].is_i64() {
        timed["now"] = command["now"].clone();
    }
    let session = &timed.to_string();
    let body = match kind {
        "end_turn" => end_turn_body(session, &command)?,
        "play" => play_body(session, &command)?,
        "answer" => resume_body(session, &command, "answer")?,
        "cancel" => resume_body(session, &command, "cancel")?,
        "clock" => clock_body(session, &command)?,
        other => return Err(format!("unknown command {other}")),
    };
    let body = end_with_action(body)?;
    require_known_facts(&body, &command)?;
    Ok(finish_command(body, &session_value, &command).to_string())
}

/// Stamp the receipt on a finished body, after the host has supplied any faces.
pub fn complete_command(body: &str, command: &str) -> Result<String, String> {
    let body: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let command: Value = serde_json::from_str(command).map_err(|e| e.to_string())?;
    require_schema(&command)?;
    // An action that stopped for a roll is complete only now.
    let body = end_with_action(body)?;
    require_known_facts(&body, &command)?;
    let mut finished = with_receipt(body, &command);
    if let Some(rolls) = command.get("rolls") {
        if let Some(receipt) = finished.get_mut("receipt") {
            receipt["rolls"] = rolls.clone();
        }
    }
    let session = log_session(&finished);
    if let Some(id) = command_identity(&command) {
        if let Some(prior) = session.get("command_log").and_then(|log| log.get(&id)) {
            let stored = prior.get("digest").and_then(Value::as_str).unwrap_or("");
            if stored != command_digest(&command) {
                return Err("command payload conflict".into());
            }
        }
    }
    if terminal(&finished) {
        finished = remember_command(finished, &session, &command);
    } else {
        finished = carry_log(finished, &session);
    }
    Ok(finished.to_string())
}

/// The nested session plus any command log already stamped on the finished body.
///
/// A host may hand back either one alone, and dropping the other would forget
/// every earlier id.
fn log_session(finished: &Value) -> Value {
    let mut session = finished.get("session").cloned().unwrap_or(json!({}));
    let mut log = session
        .get("command_log")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(body_log) = finished.get("command_log").and_then(Value::as_object) {
        for (id, row) in body_log {
            log.insert(id.clone(), row.clone());
        }
    }
    if !log.is_empty() {
        session["command_log"] = Value::Object(log);
    }
    session
}

fn require_schema(command: &Value) -> Result<(), String> {
    match command.get("schema").and_then(i64_of) {
        Some(COMMAND_SCHEMA) => Ok(()),
        Some(other) => Err(format!("unsupported command schema {other}")),
        None => Err("command schema 1 is required".into()),
    }
}

fn command_identity(command: &Value) -> Option<String> {
    for key in ["id", "command_id"] {
        if let Some(id) = command
            .get(key)
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        {
            return Some(id.to_string());
        }
    }
    None
}

fn matching_command<'a>(session: &'a Value, command: &Value) -> Result<Option<&'a Value>, String> {
    let Some(id) = command_identity(command) else {
        return Ok(None);
    };
    let Some(prior) = session.get("command_log").and_then(|log| log.get(&id)) else {
        return Ok(None);
    };
    let stored = prior.get("digest").and_then(Value::as_str).unwrap_or("");
    if stored != command_digest(command) {
        return Err("command payload conflict".into());
    }
    Ok(Some(prior))
}

fn duplicate_body(session: &Value, prior: &Value) -> Value {
    json!({
        "duplicate": true,
        "ok": true,
        "command": prior.get("command").cloned().unwrap_or(Value::Null),
        "status": prior.get("status").cloned().unwrap_or(Value::Null),
        "receipt": prior.get("receipt").cloned().unwrap_or(json!({})),
        "conditions": prior.get("conditions").cloned().unwrap_or(json!([])),
        "effects": prior.get("effects").cloned().unwrap_or(json!([])),
        "events": prior.get("events").cloned().unwrap_or(json!([])),
        "command_log": session.get("command_log").cloned().unwrap_or(json!({})),
    })
}

fn finish_command(body: Value, session: &Value, command: &Value) -> Value {
    let finished = with_receipt(body, command);
    if terminal(&finished) {
        remember_command(finished, session, command)
    } else {
        carry_log(finished, session)
    }
}

fn terminal(body: &Value) -> bool {
    !matches!(
        body.get("status").and_then(Value::as_str),
        Some("waiting_roll")
    )
}

fn carry_log(mut finished: Value, session: &Value) -> Value {
    if let Some(log) = session.get("command_log") {
        finished["command_log"] = log.clone();
    }
    finished
}

fn remember_command(mut finished: Value, session: &Value, command: &Value) -> Value {
    let Some(id) = command_identity(command) else {
        return carry_log(finished, session);
    };
    let mut log = session
        .get("command_log")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let seq = log
        .get(&id)
        .and_then(|row| row.get("seq"))
        .and_then(i64_of)
        .unwrap_or_else(|| next_sequence(&log));
    log.insert(
        id,
        json!({
            "seq": seq,
            "digest": command_digest(command),
            "request": command.clone(),
            "command": finished.get("command").cloned().unwrap_or(Value::Null),
            "status": finished.get("status").cloned().unwrap_or(Value::Null),
            "receipt": finished.get("receipt").cloned().unwrap_or(json!({})),
            "conditions": finished.get("conditions").cloned().unwrap_or(json!([])),
            "effects": finished.get("effects").cloned().unwrap_or(json!([])),
            "events": finished.get("events").cloned().unwrap_or(json!([])),
        }),
    );
    finished["command_log"] = Value::Object(log);
    finished
}

/// The session with a refused command in its log. The rules changed nothing, but
/// the same request sent again gets this answer, whatever has happened since.
pub(crate) fn remember_refusal(session: &Value, command: &Value, reason: &str) -> Value {
    let refused = with_receipt(json!({"status": "refused"}), command);
    let mut kept = session.clone();
    let mut log = remember_command(refused, session, command)["command_log"].take();
    if let Some(row) = command_identity(command).and_then(|id| log.get_mut(&id)) {
        row["reason"] = json!(reason);
        kept["command_log"] = log;
    }
    kept
}

/// Lookup keys, then fields the host rebuilds when it submits a seated command.
///
/// The digest is the player's request: the command kind and the payload they
/// chose. An offer view, a timestamp, supplied faces, and the other host
/// context may differ on a retry without becoming a different request.
const EXECUTION_CONTEXT: &[&str] = &[
    "id",
    "command_id",
    "digest",
    "rolls",
    "view",
    "listeners",
    "break_after_pay",
    "facts",
    "ts",
    "timestamp",
    "updated_at",
    "created_at",
    "captured_at",
    "now",
];

/// Input names the host refills from the seat snapshot.
///
/// The offer view names resources, profile values, and tracks. It is not part
/// of the digest. The values the host copies into `inputs` from those names
/// are not either: a retry sends the balance this command just changed.
/// A player-supplied input that is not one of those names stays in the digest.
fn state_derived_inputs(command: &Value) -> Vec<String> {
    let Some(view) = command.get("view").filter(|view| view.is_object()) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for key in ["resources", "profile", "tracks"] {
        if let Some(map) = view.get(key).and_then(Value::as_object) {
            names.extend(map.keys().cloned());
        }
    }
    names
}

fn command_digest(command: &Value) -> String {
    let derived = state_derived_inputs(command);
    let mut payload = command.as_object().cloned().unwrap_or_default();
    for key in EXECUTION_CONTEXT {
        payload.remove(*key);
    }
    if let Some(inputs) = payload.get_mut("inputs").and_then(Value::as_object_mut) {
        for name in &derived {
            inputs.remove(name);
        }
    }
    digest(&Value::Object(payload))
}

pub(crate) const MAX_EXTRA_FACES: usize = 80;

fn refuse_illegal_dice(count: i64, sides: i64, supply: bool) -> Result<(), String> {
    if !(1..=100).contains(&count) || (!supply && !(2..=1000).contains(&sides)) {
        return Err("Invalid action dice".into());
    }
    Ok(())
}

fn end_turn_body(session: &str, command: &Value) -> Result<Value, String> {
    let mut session: Value = serde_json::from_str(session).map_err(|e| e.to_string())?;
    if session.get("pause").is_some_and(Value::is_object) {
        return Err("Resolve the open choice before the turn ends".into());
    }
    let actor = command["actor"].as_str().unwrap_or("");
    if !crate::teams::plays_on(&session["seating"], actor) {
        return Err(crate::teams::OUT.into());
    }
    let mut whose = actor.to_string();
    let over = match turns_of(&session) {
        Some(now) => {
            if let Some(reason) = now.waits(actor, &command["view"]["seats"]) {
                return Err(reason);
            }
            let pass = command["pass"] == true;
            if pass && !now.passes() {
                return Err("Nobody passes in this phase".into());
            }
            if !now.order().contains(&whose) {
                whose = now.acting().first().copied().unwrap_or("").to_string();
            }
            if let Some(owed) = crate::offers::owed(&command["view"], actor, &now, pass) {
                return Err(owed);
            }
            let (turn, over) = now.end(actor, pass);
            session["seating"]["turn"] = turn;
            over
        }
        None => 1,
    };
    // What lasts for rounds counts down when the round is over, not before.
    let mut runner = Runner::from_session(session)?;
    runner.turn_over();
    for _ in 0..over {
        runner.journey_turn()?;
        runner.tick();
    }
    runner.judge(&whose, Some(over));
    Ok(settled(&mut runner))
}

/// End the turn being played where a rule said it is over with this action.
fn end_with_action(mut body: Value) -> Result<Value, String> {
    if body["status"] != "completed" || !body["session"]["seating"]["turn"]["over"].is_string() {
        return Ok(body);
    }
    let mut table = body["session"].clone();
    let Some(now) = turns_of(&table) else {
        return Ok(body);
    };
    let seat = now.over().unwrap_or("").to_string();
    let (turn, over) = now.end(&seat, false);
    body["session"]["seating"]["turn"] = turn.clone();
    if over == 0 && !crate::scoring::used(&table["document"]) {
        return Ok(body);
    }
    table["seating"]["turn"] = turn;
    let mut runner = Runner::from_session(table)?;
    for _ in 0..over {
        runner.journey_turn()?;
        runner.tick();
    }
    runner.judge(&seat, Some(over));
    let mut ended = settled(&mut runner);
    for key in [
        "trace",
        "explanation",
        "events",
        "mutations",
        "ended",
        "conditions",
        "zones",
        "session",
        "values",
    ] {
        body[key] = ended[key].take();
    }
    Ok(body)
}

/// Work out the order of a phase that goes by a number, once, as it begins.
pub fn rank_turn(mut session: Value) -> Result<Value, String> {
    let Some(now) = turns_of(&session).filter(|now| now.unranked().is_some()) else {
        return Ok(session);
    };
    let by = now.unranked().cloned().unwrap_or(Value::Null);
    let mut runner = Runner::from_session(session.clone())?;
    let mut numbers = Vec::new();
    for seat in now.order() {
        runner.ensure_actor(seat);
        let frame = Frame {
            map: json!({"actor": seat, "locals": {}})
                .as_object()
                .cloned()
                .unwrap_or_default(),
            parent: None,
        };
        runner.stack.push(frame);
        let number = runner.eval(&by);
        runner.stack.pop();
        numbers.push(as_i64(Some(&number?)).unwrap_or(0));
    }
    let turn = now.rank(numbers);
    session["seating"]["turn"] = turn;
    Ok(session)
}

/// Where this table stands in its round, for a book that says whose turn it is.
fn turns_of(session: &Value) -> Option<crate::turns::Now<'_>> {
    let seats: Vec<String> = session["seats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row.as_str().or_else(|| row["id"].as_str()))
        .map(str::to_string)
        .collect();
    crate::turns::now(&session["document"], &session["seating"], &seats)
}

/// A numeric input that is neither a resource nor an integer in the profile.
/// Refusing it here is before `start`, so the procedure cannot pay or apply a condition.
fn unbound_numeric_input(session: &str, command: &Value) -> Result<(), String> {
    let session: Value = serde_json::from_str(session).map_err(|err| err.to_string())?;
    let procedure = command
        .get("procedure")
        .and_then(Value::as_str)
        .unwrap_or("");
    let Some(row) = procedure_definition(&session, command, procedure) else {
        return Ok(());
    };
    let Some(slots) = row.get("inputs").and_then(Value::as_array) else {
        return Ok(());
    };
    for slot in slots {
        let name = slot.get("name").and_then(Value::as_str).unwrap_or("");
        if name.is_empty() || name == "actor" {
            continue;
        }
        if slot.get("type").and_then(Value::as_str) != Some("number") {
            continue;
        }
        if slot.get("source").is_some() {
            continue;
        }
        // With binding version 2 a shared name binds nothing.
        let named = !crate::input_sources::explicit(&session["document"])
            && (known_resource(&session, command, name)
                || known_profile_int(&session, command, name));
        if named || supplied_number(command, name) {
            continue;
        }
        return Err(format!("Bind the input {name} in Studio"));
    }
    Ok(())
}

fn procedure_definition<'a>(session: &'a Value, command: &'a Value, id: &str) -> Option<&'a Value> {
    let from_document = session
        .get("document")
        .and_then(|doc| doc.get("procedures"))
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
        });
    from_document.or_else(|| {
        command
            .get("view")
            .and_then(|view| view.get("procedures"))
            .and_then(Value::as_array)
            .and_then(|rows| {
                rows.iter()
                    .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
            })
    })
}

fn known_resource(session: &Value, command: &Value, name: &str) -> bool {
    let in_document = session
        .get("document")
        .and_then(|doc| doc.get("resources"))
        .and_then(Value::as_array)
        .is_some_and(|rows| {
            rows.iter()
                .any(|row| row.get("id").and_then(Value::as_str) == Some(name))
        });
    let in_view = command
        .get("view")
        .and_then(|view| view.get("resources"))
        .and_then(|rows| rows.get(name))
        .is_some();
    in_document || in_view
}

fn known_profile_int(session: &Value, command: &Value, name: &str) -> bool {
    let in_document = session
        .get("document")
        .and_then(|doc| doc.get("values"))
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(name))
        })
        .and_then(|row| row.get("initial"))
        .is_some_and(profile_integer);
    let in_view = command
        .get("view")
        .and_then(|view| view.get("profile"))
        .and_then(|profile| profile.get(name))
        .is_some_and(profile_integer);
    in_document || in_view
}

fn profile_integer(value: &Value) -> bool {
    !value.is_boolean() && as_i64(Some(value)).is_some()
}

/// A number the command already carries. A missing numeric input is still unbound.
fn supplied_number(command: &Value, name: &str) -> bool {
    command
        .get("inputs")
        .and_then(|inputs| inputs.get(name))
        .is_some_and(profile_integer)
}

/// In a rulebook older than chosen sources, a number is read from the resource
/// or the value that shares its name, never from what the player's screen sent.
fn bind_shared_names(
    session: &str,
    command: &Value,
    procedure: &str,
    inputs: &mut Value,
) -> Result<(), String> {
    let session: Value = serde_json::from_str(session).map_err(|err| err.to_string())?;
    let view = &command["view"];
    let actor = [&inputs["actor"], &command["actor"]]
        .into_iter()
        .find_map(|name| name.as_str().filter(|name| !name.is_empty()));
    let (Some(actor), true, false) = (
        actor.map(str::to_string),
        view.is_object() && inputs.is_object(),
        crate::input_sources::explicit(&session["document"]),
    ) else {
        return Ok(());
    };
    let row = procedure_definition(&session, command, procedure);
    let slots = row.as_ref().and_then(|row| row["inputs"].as_array());
    for slot in slots.into_iter().flatten() {
        let name = slot["name"].as_str().unwrap_or("");
        if slot["type"] != "number" || !slot["source"].is_null() {
            continue;
        }
        if !view["resources"][name].is_null() {
            inputs[name] = json!(crate::offers::amount(view, name, &actor));
        } else if profile_integer(&view["profile"][name]) {
            inputs[name] = view["profile"][name].clone();
        }
    }
    Ok(())
}

fn play_body(session: &str, command: &Value) -> Result<Value, String> {
    let procedure = command
        .get("procedure")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| "a play command needs a procedure".to_string())?;
    unbound_numeric_input(session, command)?;
    if let Some(view) = command.get("view").filter(|view| view.is_object()) {
        let reason = crate::offers::action_blocked(view, procedure)?;
        if !reason.is_empty() {
            return Err(reason);
        }
    }
    let mut inputs = command.get("inputs").cloned().unwrap_or_else(|| json!({}));
    bind_shared_names(session, command, procedure, &mut inputs)?;
    let actor = command
        .get("actor")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .unwrap_or("table");
    let mut session_owned: Value = serde_json::from_str(session).map_err(|e| e.to_string())?;
    if session_owned["document"].get("journeys").is_some() {
        session_owned["document"] = crate::journeys::expand(&session_owned["document"])?;
    }
    if session_owned.get("pause").is_some_and(Value::is_object) {
        return Err("Resolve the open choice before another action".into());
    }
    if let Some(seats) = command
        .get("view")
        .and_then(|view| view.get("seats"))
        .cloned()
    {
        session_owned["seats"] = seats;
    }
    if !crate::teams::plays_on(&session_owned["seating"], actor) {
        return Err(crate::teams::OUT.into());
    }
    let turn = turns_of(&session_owned);
    let names = &command["view"]["seats"];
    if let Some(reason) = turn.and_then(|now| now.refuses(actor, procedure, names)) {
        return Err(reason);
    }
    // Whoever the last action was aimed at or said to is not part of this one.
    if let Some(session) = session_owned.as_object_mut() {
        session.remove("aim");
    }
    let submitted = session_owned
        .pointer("/document/procedures")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(procedure))
        });
    let target_use = submitted
        .map(|row| crate::offers::target_use(&session_owned["document"], row))
        .unwrap_or_default();
    let person = submitted
        .and_then(crate::offers::spoken_to)
        .map(str::to_string);
    if target_use.another {
        let aim = command.get("target").and_then(Value::as_str).unwrap_or("");
        if aim.is_empty() {
            return Err("no target".into());
        }
        if aim == actor {
            return Err("Choose another actor".into());
        }
        let view = command.get("view").ok_or("No available target")?;
        crate::offers::require_target(view, actor, aim, target_use.audience)?;
        require_aim(view, &session_owned, procedure, aim)?;
        session_owned["aim"] = json!(aim);
    } else if let Some(target) = command.get("target") {
        if !target.is_null() {
            let same = target
                .as_str()
                .is_some_and(|name| name.is_empty() || name == actor);
            if !same {
                return Err("This action targets yourself".into());
            }
        }
    }
    if let Some(person) = person {
        session_owned["aim"] = json!(person);
    }
    let listeners = command
        .get("listeners")
        .cloned()
        .unwrap_or_else(|| json!([]));
    let break_after_pay = command
        .get("break_after_pay")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let started = start(
        &session_owned.to_string(),
        procedure,
        &inputs.to_string(),
        actor,
        &listeners.to_string(),
        break_after_pay,
    )?;
    let started = serde_json::from_str(&started).map_err(|e| e.to_string())?;
    Ok(count_action(started, &session_owned, procedure, actor, 1))
}

/// Count an action against its kind, or take it back from there. One that was
/// refused or called off was never taken.
fn count_action(mut body: Value, before: &Value, action: &str, actor: &str, by: i64) -> Value {
    let off = matches!(body["status"].as_str(), Some("refused" | "cancelled"));
    if off != (by < 0) {
        return body;
    }
    let mut table = body["session"].clone();
    table["document"] = before["document"].clone();
    table["seats"] = before["seats"].clone();
    let turn = turns_of(&table).and_then(|now| now.take(actor, action, by));
    if let Some(turn) = turn {
        body["session"]["seating"]["turn"] = turn;
    }
    body
}

/// Run effects a GM chose on somebody, as one step of this table's rules.
pub(crate) fn by_hand(
    session: &Value,
    actor: &str,
    target: &str,
    effects: Value,
    rises: bool,
) -> Result<Value, String> {
    const HAND: &str = "gm-hand";
    let mut session = between_actions(session.clone());
    if session["pause"].is_object() {
        return Err("A question is still open at the table. Answer it first.".into());
    }
    let written = session["document"].clone();
    let mut document = written.clone();
    if document["journeys"].is_null() {
        document["journeys"] = json!({"version": crate::journeys::VERSION});
    }
    document = crate::journeys::expand(&document)?;
    if !document["procedures"].is_array() {
        document["procedures"] = json!([]);
    }
    if let Some(rows) = document["procedures"].as_array_mut() {
        rows.push(
            json!({"id": HAND, "label": "", "actor": "self", "inputs": [], "outputs": [],
            "steps": [{"op": "journey", "do": "hand", "effects": effects, "rises": rises}]}),
        );
    }
    session["document"] = document;
    session["aim"] = json!(target);
    let done = start(&session.to_string(), HAND, "{}", actor, "[]", false)?;
    let mut done: Value = serde_json::from_str(&done).map_err(|e| e.to_string())?;
    if let Some(kept) = done["session"].as_object_mut() {
        kept.insert("document".into(), written);
        kept.remove("aim");
        if let Some(log) = session.get("command_log") {
            kept.insert("command_log".into(), log.clone());
        }
        if let Some(rows) = kept.get_mut("done_procs").and_then(Value::as_array_mut) {
            rows.retain(|id| id != HAND);
        }
    }
    Ok(done)
}

fn require_aim(view: &Value, session: &Value, procedure: &str, aim: &str) -> Result<(), String> {
    let row = session["document"]["procedures"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row["id"] == procedure)
        .unwrap_or(&Value::Null);
    let view = crate::journeys::offer::seat(view)?;
    if crate::journeys::offer::may_aim(&view, row, aim) {
        Ok(())
    } else {
        Err("No available target".into())
    }
}

fn resume_body(session: &str, command: &Value, kind: &str) -> Result<Value, String> {
    let session_value: Value = serde_json::from_str(session).map_err(|e| e.to_string())?;
    let mut choice = if kind == "cancel" {
        let mut choice = json!({"option": "cancel"});
        if let Some(actor) = command
            .get("actor")
            .or_else(|| command.get("seat"))
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
        {
            choice["actor"] = json!(actor);
        }
        choice
    } else {
        command.get("choice").cloned().unwrap_or(Value::Null)
    };
    check_live_pause(&session_value["pause"], command, &choice, kind)?;
    if kind == "answer" {
        // An answer to an event looks at another character. Whom the action was aimed
        // at is what has to be there still.
        let frames = session_value["frames"].as_array().into_iter().flatten();
        let mut aims = frames.map(|frame| &frame["responding"]["aim"]);
        let aimed = aims.find(|aim| aim.is_string());
        if let Some(aim) = aimed
            .or_else(|| session_value.get("aim"))
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        {
            let procedure = session_value
                .pointer("/frames/0/id")
                .and_then(Value::as_str);
            let row = session_value["document"]["procedures"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|row| row.get("id").and_then(Value::as_str) == procedure);
            // A topic names its own person, so the player's choice is not checked again.
            // Nor is whoever a bond is with, who may be elsewhere or a faction.
            let named = row.is_some_and(crate::bonds::names_its_own);
            if !named && row.and_then(crate::offers::spoken_to).is_none() {
                let actor = session_value
                    .pointer("/frames/0/actor")
                    .and_then(Value::as_str)
                    .ok_or("Actor unavailable")?;
                let view = command.get("view").ok_or("No available target")?;
                let audience = row
                    .map(|row| crate::offers::target_use(&session_value["document"], row).audience)
                    .unwrap_or_default();
                crate::offers::require_target(view, actor, aim, audience)?;
                require_aim(view, &session_value, procedure.unwrap_or(""), aim)?;
            }
        }
        choice = accept_answer(&session_value, choice)?;
        // What was picked from a collection is checked against what is there now.
        if session_value["pause"]["pick"].is_null() {
            crate::questions::require_answer(&session_value["pause"], &choice)?;
        }
        crate::whole::require_open(&session_value, &choice)?;
    }
    let break_after_pay = command
        .get("break_after_pay")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let resumed = resume(session, &choice.to_string(), break_after_pay)?;
    let resumed = serde_json::from_str(&resumed).map_err(|e| e.to_string())?;
    let first = &session_value["frames"][0];
    let (action, actor) = (first["id"].as_str(), first["actor"].as_str());
    let (action, actor) = (action.unwrap_or(""), actor.unwrap_or(""));
    Ok(count_action(resumed, &session_value, action, actor, -1))
}

/// Move the clocks of the open question on, or settle it where one ran out.
fn clock_body(session: &str, command: &Value) -> Result<Value, String> {
    let before: Value = serde_json::from_str(session).map_err(|e| e.to_string())?;
    let body = Runner::from_session(before.clone())?.clock(command)?;
    let first = &before["frames"][0];
    let (action, actor) = (first["id"].as_str(), first["actor"].as_str());
    let (action, actor) = (action.unwrap_or(""), actor.unwrap_or(""));
    Ok(count_action(body, &before, action, actor, -1))
}

fn check_live_pause(
    pause: &Value,
    command: &Value,
    choice: &Value,
    kind: &str,
) -> Result<(), String> {
    for field in ["decision_id", "prompt_epoch"] {
        if command
            .get(field)
            .is_some_and(|asked| pause.get(field) != Some(asked))
        {
            return Err("That decision is no longer open".into());
        }
    }
    if pause["kind"] == "waiting_roll" {
        return Err("Waiting for the roll".into());
    }
    if kind == "cancel" && crate::questions::put_to_seats(pause) {
        return Err("This question needs an answer".into());
    }
    if crate::questions::together(pause) {
        return check_simultaneous_pause(pause, command, choice, kind);
    }
    crate::questions::require_seat(pause, command, choice)?;
    if pause["kind"] != "waiting_reaction" {
        return Ok(());
    }
    let recipient = pause["recipient"].as_str().unwrap_or("");
    for supplied in [command, choice] {
        for field in ["actor", "seat"] {
            if supplied[field]
                .as_str()
                .is_some_and(|seat| !seat.is_empty() && !recipient.is_empty() && seat != recipient)
            {
                return Err("Wrong seat".into());
            }
        }
    }
    if kind == "answer" {
        let name = reaction_name(choice);
        let allowed = if is_timing_window(pause["window"].as_str()) {
            matches!(name.as_str(), "play" | "pass")
        } else if name == "pass" {
            pause["optional"] == true
        } else {
            !name.is_empty() && pause["procedure"].as_str() == Some(name.as_str())
        };
        if !allowed {
            return Err("Unknown option".into());
        }
    }
    Ok(())
}

/// A rust-pinned answer is accepted or refused here. A player option is already
/// a choice id. A GM word or a GM number is still the raw desk value.
fn accept_answer(session: &Value, choice: Value) -> Result<Value, String> {
    let pause = session.get("pause").cloned().unwrap_or(Value::Null);
    if !pause.is_object() || is_option_choice(&choice) {
        return Ok(choice);
    }
    if pause.get("automation").and_then(Value::as_str).is_some() {
        if pause.get("participant").and_then(Value::as_str) != Some("gm") {
            return Err("The acting player resolves this".into());
        }
        let word = answer_word(&choice);
        if matches!(word.as_str(), "proceed" | "approve" | "continue") {
            return Ok(json!({"option": "proceed"}));
        }
        return Err("Approve the action to continue".into());
    }
    let gm = pause.get("participant").and_then(Value::as_str) == Some("gm");
    if gm
        && pause.get("external").and_then(Value::as_object).is_some()
        && !answer_in_domain(&pause, &choice)
    {
        return Err("Choose an integer within the requested range".into());
    }
    Ok(choice)
}

fn is_option_choice(choice: &Value) -> bool {
    choice.get("option").is_some() && choice.get("value").is_none()
}

fn answer_word(choice: &Value) -> String {
    let raw = choice
        .as_object()
        .and_then(|object| {
            object
                .get("value")
                .or_else(|| object.get("option"))
                .or_else(|| object.get("reaction"))
        })
        .unwrap_or(choice);
    json_str(raw).trim().to_lowercase()
}

fn choice_payload(choice: &Value) -> Value {
    if let Some(object) = choice.as_object() {
        if object.contains_key("value") {
            return object["value"].clone();
        }
        if object.contains_key("option") {
            return object["option"].clone();
        }
        if let Some(reaction) = object.get("reaction") {
            return reaction.clone();
        }
    }
    choice.clone()
}

fn answer_in_domain(pause: &Value, choice: &Value) -> bool {
    let raw = choice_payload(choice);
    let external = pause.get("external").and_then(Value::as_object);
    if let Some(allowed) = external
        .and_then(|spec| spec.get("allowed"))
        .and_then(Value::as_array)
    {
        if !allowed.is_empty() && match_allowed(allowed, &raw).is_none() {
            return false;
        }
    }
    let domain = external.and_then(|spec| spec.get("domain"));
    let kind = pause
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("number");
    let integer = kind == "number"
        || domain.and_then(Value::as_str) == Some("integer")
        || domain
            .and_then(|row| row.get("type"))
            .and_then(Value::as_str)
            == Some("integer");
    if integer {
        let Some(number) = raw.as_i64() else {
            return false;
        };
        if let Some(bounds) = domain.and_then(Value::as_object) {
            if let Some(min) = bounds.get("min").and_then(i64_of) {
                if number < min {
                    return false;
                }
            }
            if let Some(max) = bounds.get("max").and_then(i64_of) {
                if number > max {
                    return false;
                }
            }
        }
        return true;
    }
    if kind == "boolean" {
        return raw.is_boolean();
    }
    !raw.is_null()
}

fn learn_facts(body: &Value) -> Vec<String> {
    let mut grants = std::collections::BTreeSet::new();
    for event in body
        .get("events")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if event.get("id").and_then(Value::as_str) != Some("learn") {
            continue;
        }
        if event.get("for").and_then(Value::as_str) != Some("scenario") {
            continue;
        }
        if let Some(fact) = event
            .get("payload")
            .and_then(|payload| payload.get("fact"))
            .and_then(Value::as_str)
            .filter(|fact| !fact.is_empty())
        {
            grants.insert(fact.to_string());
        }
    }
    grants.into_iter().collect()
}

fn require_known_facts(body: &Value, command: &Value) -> Result<(), String> {
    let Some(rows) = command.get("facts").and_then(Value::as_array) else {
        return Ok(());
    };
    let known: std::collections::BTreeSet<&str> = rows.iter().filter_map(Value::as_str).collect();
    for fact in learn_facts(body) {
        if !known.contains(fact.as_str()) {
            return Err("Missing scenario fact".into());
        }
    }
    Ok(())
}

fn resolution_of(body: &Value) -> Value {
    let status = body.get("status").and_then(Value::as_str).unwrap_or("");
    match status {
        "waiting_choice" | "waiting_participant" | "waiting_reaction" => json!({
            "id": "waiting",
            "label": waiting_label(body),
        }),
        "cancelled" => json!({"id": "cancelled", "label": "Cancelled"}),
        "completed" => match body
            .get("outputs")
            .and_then(|outputs| outputs.get("success"))
        {
            Some(Value::Bool(true)) => json!({"id": "success", "label": "Success", "hit": true}),
            Some(Value::Bool(false)) => json!({"id": "failure", "label": "Failure", "hit": false}),
            _ => json!({"id": "resolved", "label": "Resolved"}),
        },
        _ => json!({"id": "unresolved"}),
    }
}

fn waiting_label(body: &Value) -> String {
    let pause = body.get("waiting").cloned().unwrap_or(Value::Null);
    if pause.get("participant").and_then(Value::as_str) == Some("gm") {
        return "Waiting for the GM".into();
    }
    pause
        .get("prompt")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .unwrap_or("Choose how to continue")
        .to_string()
}

fn state_patch(body: &Value) -> Value {
    let session = body.get("session");
    let take = |key: &str| {
        session
            .and_then(|row| row.get(key))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let done = session
        .and_then(|row| row.get("done_procs"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut seen = std::collections::BTreeSet::new();
    let done_procs: Vec<Value> = done
        .into_iter()
        .filter(|value| seen.insert(value.to_string()))
        .collect();
    let mut patch = json!({
        "values": take("values"),
        "fired": take("fired"),
        "unlocked": take("unlocked"),
        "ended": take("ended"),
        "zones": take("zones"),
        "conditions": take("conditions"),
        "effects": take("effects"),
        "revealed": take("revealed"),
        "done_procs": done_procs,
    });
    if let Some(dice) = session
        .and_then(|row| row.get("dice"))
        .filter(|dice| dice.as_object().is_some_and(|map| !map.is_empty()))
    {
        patch["dice"] = dice.clone();
    }
    if let Some(pool) = session
        .and_then(|row| row.get("pool"))
        .filter(|pool| pool.as_object().is_some_and(|map| !map.is_empty()))
    {
        patch["pool"] = pool.clone();
    }
    if let Some(blows) = session
        .and_then(|row| row.get("blows"))
        .filter(|blows| blows.as_object().is_some_and(|map| !map.is_empty()))
    {
        patch["blows"] = blows.clone();
    }
    if let Some(wounds) = session
        .and_then(|row| row.get("wounds"))
        .filter(|wounds| wounds.as_object().is_some_and(|map| !map.is_empty()))
    {
        patch["wounds"] = wounds.clone();
    }
    if let Some(cards) = session
        .and_then(|row| row.get("cards"))
        .filter(|cards| cards.as_array().is_some())
    {
        patch["cards"] = cards.clone();
    }
    if let Some(journey) = session
        .and_then(|row| row.get("journey"))
        .filter(|journey| journey.is_object())
    {
        let mut kept = journey.clone();
        // The host supplies who is present for every command.
        if let Some(map) = kept.as_object_mut() {
            map.remove("cast");
        }
        patch["journey"] = kept;
    }
    let seating = &body["session"]["seating"];
    for part in ["turn"].iter().chain(&crate::teams::KEPT) {
        if !seating[part].is_null() {
            patch["seating"][part] = seating[part].clone();
        }
    }
    let boards = &body["session"]["boards"];
    if !boards.is_null() {
        patch["boards"] = boards.clone();
    }
    let score = take(crate::scoring::KEPT);
    if !score.is_null() {
        patch[crate::scoring::KEPT] = score;
    }
    patch
}

fn with_receipt(mut body: Value, command: &Value) -> Value {
    let kind = command.get("type").and_then(Value::as_str).unwrap_or("");
    let expired: Vec<Value> = body
        .get("events")
        .and_then(Value::as_array)
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event.get("expired").cloned())
                .collect()
        })
        .unwrap_or_default();
    let mut receipt = json!({
        "schema": COMMAND_SCHEMA,
        "command": kind,
        "digest": command_digest(command),
        "status": body.get("status").cloned().unwrap_or(Value::Null),
        "grants": learn_facts(&body),
        "resolution": resolution_of(&body),
        "state": state_patch(&body),
    });
    if let Some(total) = body
        .pointer("/session/tape/0/exploded_total")
        .and_then(Value::as_i64)
    {
        receipt["exploded_total"] = json!(total);
    }
    if let Some(id) = command_identity(command) {
        receipt["id"] = json!(id);
    }
    if kind == "end_turn" {
        receipt["expired"] = json!(expired);
    }
    if let Some(map) = body.as_object_mut() {
        map.insert("command".into(), json!(kind));
        map.insert("ok".into(), json!(true));
        map.insert("receipt".into(), receipt);
    }
    body
}

fn completed_tick(session: Value) -> Result<Value, String> {
    let mut runner = Runner::from_session(session)?;
    runner.journey_turn()?;
    runner.tick();
    Ok(settled(&mut runner))
}

/// What a command that ran no steps leaves behind.
fn settled(runner: &mut Runner) -> Value {
    let frame = Frame {
        map: json!({"status": "completed", "outputs": {}, "id": ""})
            .as_object()
            .cloned()
            .unwrap_or_default(),
        parent: None,
    };
    runner.result(&frame)
}

pub fn resume_value(
    session: Value,
    choice: &Value,
    break_after_pay: bool,
) -> Result<Value, String> {
    let data = if session.get("document").is_none() && session.get("session").is_some() {
        session["session"].clone()
    } else {
        session
    };
    let pause = data.get("pause").cloned().unwrap_or(Value::Null);
    let mut token = format!(
        "{}:{}:{}",
        json_str(data.get("revision").unwrap_or(&Value::Null)),
        json_str(pause.get("key").unwrap_or(&Value::Null)),
        data.get("mutations")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0)
    );
    if crate::questions::together(&pause) {
        let answered = pause
            .get("answers")
            .and_then(Value::as_object)
            .map(|rows| rows.len())
            .unwrap_or(0);
        let seat = choice
            .get("actor")
            .or_else(|| choice.get("seat"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let changed = crate::commitments::stamp(&pause);
        token = format!("{token}:{answered}:{seat}{changed}");
    }
    if let Some(prior) = data
        .get("applied")
        .and_then(Value::as_object)
        .and_then(|m| m.get(&token))
    {
        return Ok(prior.clone());
    }
    let mut runner = Runner::from_session(data)?;
    runner.break_after_pay = break_after_pay;
    // Cancelling a reaction or a before/after window drops the play.
    // The pause is the committed state: later steps have not been applied.
    if reaction_name(choice) == "cancel"
        && runner.pause.get("kind").and_then(Value::as_str) == Some("waiting_reaction")
    {
        return runner.cancel_window(choice);
    }
    if !runner.stack.is_empty() && !choice.is_null() {
        runner.in_time(choice)?;
        if runner.pause["sealed"].is_object() {
            return runner.resume_sealed(choice);
        }
        if crate::questions::together(&runner.pause) {
            return runner.resume_simultaneous(choice.clone());
        }
        // A before or after window accepts play or pass from its one seat.
        // Anything else is refused before the choice is stored.
        accept_timing_answer(&runner.pause, choice)?;
        let time = runner.pause["time"].take();
        runner.give(choice);
        runner.spend_time(&time)?;
    }
    runner.drive()
}

pub fn replay_start(
    mut session: Value,
    procedure: &str,
    inputs: &Value,
    actor: &str,
    listeners: &[Value],
    break_after_pay: bool,
) -> Result<Value, String> {
    let mut runner = Runner::from_session(session.split_off_document())?;
    let _ = &mut session;
    runner.listeners = listeners.to_vec();
    runner.break_after_pay = break_after_pay;
    runner.begin(procedure, inputs, actor)
}

trait SplitDoc {
    fn split_off_document(&mut self) -> Value;
}
impl SplitDoc for Value {
    fn split_off_document(&mut self) -> Value {
        self.clone()
    }
}

impl Runner {
    fn from_session(data: Value) -> Result<Self, String> {
        let doc = data
            .get("document")
            .cloned()
            .ok_or("missing reference document")?;
        let mut runner = Self::new(doc, 1)?;
        runner.rng = Rng::from_value(data.get("seed_state").unwrap_or(&json!({"state": 1})));
        runner.force = data
            .get("force")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        runner.queue = data
            .get("queue")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        runner.stepping = data
            .get("stepping")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        runner.external_roller = data
            .get("external_roller")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        // A campaign that nobody has played yet starts from what the rulebook gives.
        if let Some(values) = data.get("values").and_then(Value::as_object) {
            runner.values = values.clone();
        }
        runner.facts = match data.get("facts").and_then(Value::as_array) {
            Some(rows) => fact_ids(rows.iter().cloned()),
            None => fact_ids(arr(&runner.doc, "facts").into_iter().cloned()),
        };
        if let Some(zones) = data.get("zones").and_then(Value::as_object) {
            runner.zones = zones.clone();
        }
        if let Some(cards) = data.get("cards").and_then(Value::as_array) {
            runner.cards = cards.clone();
        }
        runner.dice = data
            .get("dice")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        runner.pool = data
            .get("pool")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        runner.blows = data
            .get("blows")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        runner.wounds = data
            .get("wounds")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        runner.aim = data
            .get("aim")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        runner.unread = data
            .get("unread")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        runner.seats = data
            .get("seats")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| {
                        row.as_str()
                            .or_else(|| row.get("id").and_then(Value::as_str))
                            .filter(|id| !id.is_empty())
                            .map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();
        runner.seating = data["seating"].clone();
        runner.boards = data["boards"].clone();
        runner.scorebook = data[crate::scoring::KEPT].clone();
        runner.sealed = data["sealed"].as_object().cloned().unwrap_or_default();
        runner.observed = data["observed"].as_object().cloned().unwrap_or_default();
        runner.pushed = data["pushed"].as_object().cloned().unwrap_or_default();
        runner.drawings = data["drawings"].as_object().cloned().unwrap_or_default();
        runner.physical = data["physical"].as_object().cloned().unwrap_or_default();
        runner.signals = data["signals"].as_array().cloned().unwrap_or_default();
        runner.now = data["now"].as_i64().unwrap_or(0);
        runner.effects = data
            .get("effects")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        runner.conditions = data
            .get("conditions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        runner.mutations = data
            .get("mutations")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        runner.events = data
            .get("events")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        runner.fired = data
            .get("fired")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        runner.trace = data
            .get("trace")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        runner.explanation = data
            .get("explanation")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        runner.done_procs = data
            .get("done_procs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        runner.unlocked = data
            .get("unlocked")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        runner.ended = data.get("ended").cloned().unwrap_or(Value::Null);
        runner.spent = data.get("spent").and_then(i64_of).unwrap_or(0);
        runner.applied = data
            .get("applied")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        runner.pause = data.get("pause").cloned().unwrap_or(Value::Null);
        runner.revealed = data
            .get("revealed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        runner.snapshots = data
            .get("snapshots")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        runner.projection = data
            .get("projection")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        runner.tape = data
            .get("tape")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        runner.prompt_epoch = data.get("prompt_epoch").and_then(i64_of).unwrap_or(0);
        runner.revision = data.get("revision").cloned().unwrap_or(Value::Null);
        runner.watch = data.get("watch").and_then(Value::as_array).cloned();
        runner.restore_journey(&data);
        let frames = data
            .get("frames")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for (index, item) in frames.iter().enumerate() {
            let id = item.get("procedure").and_then(Value::as_str).unwrap_or("");
            let proc = runner
                .procedures
                .get(id)
                .cloned()
                .ok_or_else(|| format!("missing reference {id}"))?;
            let mut map = item.as_object().cloned().unwrap_or_default();
            map.insert("procedure".into(), proc);
            map.insert("id".into(), json!(id));
            let parent = if index > 0 && truthy(item.get("parent")) {
                Some(index - 1)
            } else {
                None
            };
            runner.stack.push(Frame { map, parent });
        }
        runner.forget_waits();
        Ok(runner)
    }

    fn new(doc: Value, seed: i64) -> Result<Self, String> {
        let book = crate::journeys::Journeys::shared(&doc)?;
        let doc = if book.is_some() {
            crate::journeys::expand(&doc)?
        } else {
            doc
        };
        let mut resources = Obj::new();
        for row in arr(&doc, "resources") {
            if let Some(id) = row.get("id").and_then(Value::as_str) {
                resources.insert(id.into(), row.clone());
            }
        }
        let mut tracks = Obj::new();
        for row in arr(&doc, "tracks") {
            if let Some(id) = row.get("id").and_then(Value::as_str) {
                tracks.insert(id.into(), row.clone());
            }
        }
        let mut procedures = Obj::new();
        for row in arr(&doc, "procedures") {
            if let Some(id) = row.get("id").and_then(Value::as_str) {
                procedures.insert(id.into(), row.clone());
            }
        }
        let mut profile = Obj::new();
        for row in arr(&doc, "values") {
            if let Some(id) = row.get("id").and_then(Value::as_str) {
                profile.insert(
                    id.into(),
                    row.get("initial").cloned().unwrap_or(Value::Null),
                );
            }
        }
        let zones = crate::staged::shared_piles(&doc);
        let cards = crate::piles::seed_cards(&doc)
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut runner = Self {
            doc,
            ahead: None,
            rng: Rng::from_seed(seed),
            force: Obj::new(),
            queue: vec![],
            stepping: false,
            external_roller: false,
            listeners: vec![],
            break_after_pay: false,
            settled: None,
            originals: Obj::new(),
            stack: vec![],
            values: Obj::new(),
            facts: arr_owned(&Value::Null, "facts"),
            zones,
            cards,
            dice: Obj::new(),
            pool: Obj::new(),
            blows: Obj::new(),
            wounds: Obj::new(),
            aim: String::new(),
            item: vec![],
            unread: Obj::new(),
            tokens: vec![],
            effects: vec![],
            conditions: vec![],
            mutations: vec![],
            events: vec![],
            fired: vec![],
            trace: vec![],
            explanation: vec![],
            done_procs: vec![],
            unlocked: Obj::new(),
            ended: Value::Null,
            spent: 0,
            applied: Obj::new(),
            snapshots: vec![],
            projection: vec![],
            tape: vec![],
            rolled: vec![],
            width: 0,
            prompt_epoch: 0,
            pause: Value::Null,
            revealed: false,
            resources,
            seats: vec![],
            seating: Value::Null,
            boards: Value::Null,
            scorebook: Value::Null,
            sealed: Obj::new(),
            observed: Obj::new(),
            pushed: Obj::new(),
            drawings: Obj::new(),
            physical: Obj::new(),
            signals: vec![],
            now: 0,
            profile,
            tracks,
            procedures,
            in_listen: false,
            revision: Value::Null,
            book,
            journey: Obj::new(),
            entered: vec![],
            settling: false,
            watch: None,
        };
        runner.facts = fact_ids(arr(&runner.doc, "facts").into_iter().cloned());
        runner.revision = runner.doc.get("revision").cloned().unwrap_or(Value::Null);
        runner.seed_shared();
        Ok(runner)
    }

    fn seed_shared(&mut self) {
        let resources = self.resources.clone();
        for (rid, meta) in resources {
            let owner = meta
                .get("owner")
                .and_then(Value::as_str)
                .unwrap_or("personal");
            if owner != "personal" {
                let key = py_key(&[json!(owner), json!(rid)]);
                self.values
                    .insert(key, json!(as_i64(meta.get("initial")).unwrap_or(0)));
            }
        }
        let tracks = self.tracks.clone();
        for (tid, meta) in tracks {
            if meta.get("owner").and_then(Value::as_str) == Some("personal") {
                continue;
            }
            let key = py_key(&[json!("track"), json!(tid)]);
            self.values
                .insert(key, json!(as_i64(meta.get("initial")).unwrap_or(0)));
        }
    }

    fn begin(&mut self, procedure_id: &str, inputs: &Value, actor: &str) -> Result<Value, String> {
        self.snapshots.push(self.snapshot());
        let frame = self.open(procedure_id, inputs, actor, None)?;
        if frame.map.get("status").and_then(Value::as_str) == Some("refused") {
            return Ok(self.result(&frame));
        }
        self.stack.push(frame);
        self.drive()
    }

    fn open(
        &mut self,
        procedure_id: &str,
        inputs: &Value,
        actor: &str,
        parent: Option<usize>,
    ) -> Result<Frame, String> {
        let proc = self
            .procedures
            .get(procedure_id)
            .cloned()
            .ok_or_else(|| format!("missing reference {procedure_id}"))?;
        let input_actor = inputs.get("actor").map(json_str).unwrap_or_default();
        let proc_actor = proc.get("actor").map(json_str).unwrap_or_default();
        let mut who = if !input_actor.is_empty() {
            input_actor
        } else if !proc_actor.is_empty() {
            proc_actor
        } else if !actor.is_empty() {
            actor.to_string()
        } else {
            "table".into()
        };
        if who == "self" {
            who = actor.to_string();
        }
        self.ensure_actor(&who);
        self.seed_scene_actors();
        let mut map = Obj::new();
        map.insert("procedure".into(), proc.clone());
        map.insert("id".into(), json!(procedure_id));
        let mut inputs = inputs.clone();
        for (name, source) in crate::input_sources::at_start(&proc) {
            inputs[name] = match source.strip_prefix("resource.") {
                Some(resource) => json!(self.amount(resource, &who)?),
                None => self
                    .profile
                    .get(source.trim_start_matches("value."))
                    .cloned()
                    .unwrap_or(Value::Null),
            };
        }
        map.insert("inputs".into(), inputs);
        map.insert("actor".into(), json!(who));
        map.insert("locals".into(), json!({}));
        map.insert("locals_meta".into(), json!({}));
        map.insert("captures".into(), json!({}));
        map.insert("outputs".into(), json!({}));
        map.insert("status".into(), json!("running"));
        map.insert("reason".into(), json!(""));
        map.insert("seq".into(), json!([{"steps": proc.get("steps").cloned().unwrap_or(json!([])), "ip": 0, "kind": "proc"}]));
        map.insert("mem".into(), json!({}));
        map.insert("waiting_key".into(), Value::Null);
        map.insert("waiting_call".into(), Value::Null);
        let mut frame = Frame { map, parent };
        let level = proc
            .get("automation_level")
            .and_then(Value::as_str)
            .unwrap_or("automated");
        if level != "automated" {
            frame.map.insert("hold_for".into(), json!(level));
            return Ok(frame);
        }
        self.admit(&mut frame)?;
        Ok(frame)
    }

    fn admit(&mut self, frame: &mut Frame) -> Result<(), String> {
        let proc = frame.map.get("procedure").cloned().unwrap_or(json!({}));
        if let Some(available) = proc.get("available") {
            if !self.truth(frame, available)? {
                frame.map.insert("status".into(), json!("refused"));
                frame.map.insert("reason".into(), json!("unavailable"));
                self.line(frame, "refused", "unavailable");
                return Ok(());
            }
        }
        let actor_name = frame.map["actor"].as_str().unwrap_or("table").to_string();
        if let Some(steps) = proc.get("steps").and_then(Value::as_array) {
            for step in steps {
                if step["op"] == "face" && step["die"].is_string() {
                    if let Err(reason) = self.face_room(&actor_name, step) {
                        frame.map.insert("status".into(), json!("refused"));
                        frame.map.insert("reason".into(), json!(reason));
                        self.line(frame, "refused", "face");
                        return Ok(());
                    }
                }
            }
        }
        let mut due: Vec<Value> = Vec::new();
        for cost in proc
            .get("cost")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            // A cost with a condition is owed only while the condition holds.
            match cost.get("when") {
                Some(when) if !self.truth(frame, when)? => {}
                _ => due.push(cost.clone()),
            }
        }
        let mut totals: Obj = Obj::new();
        for cost in &due {
            let rid = cost
                .get("resource")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let need = as_i64(cost.get("amount")).unwrap_or(1);
            let sofar = as_i64(totals.get(&rid)).unwrap_or(0);
            totals.insert(rid, json!(sofar + need));
        }
        for (rid, need) in &totals {
            let need = as_i64(Some(need)).unwrap_or(0);
            let have = self.amount(rid, frame.map["actor"].as_str().unwrap_or("table"))?;
            let min = as_i64(self.resources.get(rid).and_then(|m| m.get("min"))).unwrap_or(0);
            if !crate::resolution::can_afford(have, need, min) {
                frame.map.insert("status".into(), json!("refused"));
                frame.map.insert("reason".into(), json!("illegal"));
                self.line(frame, "refused", &format!("cannot pay {need} {rid}"));
                return Ok(());
            }
        }
        let mut paid = 0;
        let actor_name = frame.map["actor"].as_str().unwrap_or("table").to_string();
        for cost in due {
            let need = as_i64(cost.get("amount")).unwrap_or(1);
            let rid = cost.get("resource").and_then(Value::as_str).unwrap_or("");
            self.adjust(frame, rid, &actor_name, -need, "cost", true, None)?;
            self.spent += need;
            paid += need;
        }
        frame.map.insert("paid".into(), json!(paid));
        Ok(())
    }

    fn clear_hold(&mut self) -> Result<Option<&'static str>, String> {
        if self.stack.is_empty() {
            return Ok(None);
        }
        let holding = {
            let frame = self.top();
            frame.map.get("hold_for").and_then(Value::as_str).is_some()
                && frame.map.get("released").and_then(Value::as_bool) != Some(true)
        };
        if !holding {
            return Ok(None);
        }
        let ready = self
            .top()
            .map
            .get("mem")
            .and_then(|mem| mem.get("automation"))
            .and_then(|slot| slot.get("value"))
            .is_some();
        if !ready {
            let queued = self
                .queue
                .first()
                .and_then(|item| item.get("automation"))
                .and_then(Value::as_str)
                == Some("proceed");
            if queued {
                let item = self.queue.remove(0);
                self.store_automation(item);
            } else {
                self.pause_automation();
                return Ok(Some("wait"));
            }
        }
        let option = {
            let value = &self.top().map["mem"]["automation"]["value"];
            value
                .get("option")
                .map(json_str)
                .unwrap_or_else(|| json_str(value))
        };
        if option != "proceed" && option != "continue" {
            self.top_mut()
                .map
                .insert("status".into(), json!("cancelled"));
            self.top_mut()
                .map
                .insert("reason".into(), json!("declined"));
            self.line_top("cancelled", "declined");
            return Ok(Some("stop"));
        }
        self.top_mut().map.insert("released".into(), json!(true));
        if let Some(slot) = self
            .top_mut()
            .map
            .get_mut("mem")
            .and_then(|mem| mem.get_mut("automation"))
        {
            slot["phase"] = json!("done");
        }
        let mut frame = self.stack.pop().unwrap();
        let admitted = self.admit(&mut frame);
        let refused = frame.map.get("status").and_then(Value::as_str) == Some("refused");
        self.stack.push(frame);
        admitted?;
        if refused {
            return Ok(Some("stop"));
        }
        Ok(None)
    }

    fn store_automation(&mut self, value: Value) {
        let mem = self.top_mut().map.entry("mem").or_insert_with(|| json!({}));
        let slot = mem
            .as_object_mut()
            .unwrap()
            .entry("automation")
            .or_insert_with(|| json!({"phase": "ready"}));
        slot["value"] = value;
    }

    fn pause_automation(&mut self) {
        let level = self
            .top()
            .map
            .get("hold_for")
            .map(json_str)
            .unwrap_or_default();
        let participant = if level == "adjudicated" {
            Some("gm")
        } else {
            None
        };
        let prompt = match level.as_str() {
            "assisted" => "Confirm this action before it runs.",
            "manual" => "This action waits for you before it runs.",
            "adjudicated" => "Approve this action before it runs.",
            _ => "Wait for a person.",
        };
        let options = json!([{"id": "proceed", "label": "Continue"}]);
        let step = json!({"options": options, "participant": participant});
        let kind = if participant.is_some() {
            "waiting_participant"
        } else {
            "waiting_choice"
        };
        let id = self.top().map.get("id").cloned().unwrap_or(json!(""));
        let pause = json!({
            "kind": kind,
            "options": options,
            "prompt": prompt,
            "procedure": id,
            "participant": participant,
            "key": "automation",
            "automation": level,
        });
        self.pause = self.offer(&step, pause);
        self.top_mut()
            .map
            .insert("waiting_key".into(), json!("automation"));
    }

    /// Keep an answer for the step that waits for one.
    fn give(&mut self, choice: &Value) {
        let frame = self.top_mut();
        let key = frame.map.get("waiting_key").cloned();
        if let Some(key) = key.as_ref().and_then(Value::as_str) {
            let mem = frame.map.entry("mem").or_insert_with(|| json!({}));
            let slot = mem
                .as_object_mut()
                .unwrap()
                .entry(key)
                .or_insert_with(|| json!({"phase": "ready"}));
            slot["value"] = choice.clone();
        }
        if choice.get("step").and_then(Value::as_str) == Some("finish") {
            self.stepping = false;
        }
        self.pause = Value::Null;
    }

    fn drive(&mut self) -> Result<Value, String> {
        let mut guard = 0;
        let mut last: Option<Frame> = None;
        while !self.stack.is_empty() && guard < 10000 {
            guard += 1;
            let status = self
                .stack
                .last()
                .unwrap()
                .map
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("");
            if matches!(status, "completed" | "refused" | "cancelled") {
                last = Some(self.close_top());
                continue;
            }
            let signal = self.advance()?;
            if signal == "wait" || signal == "paid" {
                self.narrow()?;
                self.snapshots.push(self.snapshot());
                let frame = if signal == "paid" && self.stack.len() > 1 {
                    let index = self.stack.len() - 2;
                    self.stack[index].clone_frame()
                } else {
                    self.stack.last().unwrap().clone_frame()
                };
                return Ok(self.result(&frame));
            }
            if signal == "stop" {
                last = Some(self.close_top());
            }
        }
        if guard >= 10000 {
            let id = self
                .stack
                .last()
                .map(|f| json_str(f.map.get("id").unwrap_or(&json!("?"))))
                .unwrap_or_else(|| "?".into());
            self.trace.push(
                json!({"procedure": id, "kind": "halt", "text": "bounded repetition", "step": ""}),
            );
            if let Some(frame) = self.stack.last_mut() {
                frame.map.insert("status".into(), json!("cancelled"));
                frame.map.insert("reason".into(), json!("bounded"));
            }
        }
        while !self.stack.is_empty() {
            if self
                .stack
                .last()
                .unwrap()
                .map
                .get("status")
                .and_then(Value::as_str)
                == Some("running")
            {
                self.stack
                    .last_mut()
                    .unwrap()
                    .map
                    .insert("status".into(), json!("cancelled"));
            }
            last = Some(self.close_top());
        }
        let done = last.as_ref().map(|frame| &frame.map);
        if let Some(done) = done.filter(|done| done["status"] == "completed") {
            self.judge(&json_str(&done["actor"]), None);
        }
        Ok(self.result(&last.unwrap_or_else(|| {
            let mut map = Obj::new();
            map.insert("status".into(), json!("completed"));
            map.insert("outputs".into(), json!({}));
            map.insert("id".into(), json!(""));
            Frame { map, parent: None }
        })))
    }

    fn advance(&mut self) -> Result<&'static str, String> {
        loop {
            if self.stack.is_empty() {
                return Ok("stop");
            }
            if let Some(signal) = self.clear_hold()? {
                return Ok(signal);
            }
            let seq_empty = self
                .top()
                .map
                .get("seq")
                .and_then(Value::as_array)
                .map(|s| s.is_empty())
                .unwrap_or(true);
            if seq_empty {
                self.finish_frame()?;
                return Ok("stop");
            }
            let (ip, len, kind) = {
                let seq = self.top().map.get("seq").and_then(Value::as_array).unwrap();
                let last = seq.last().unwrap();
                let ip = as_i64(last.get("ip")).unwrap_or(0) as usize;
                let len = last
                    .get("steps")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0);
                let kind = last
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                (ip, len, kind)
            };
            if ip >= len {
                self.pop_seq();
                if kind == "repeat-body" {
                    continue;
                }
                self.bump_ip();
                continue;
            }
            let step =
                self.top().map["seq"].as_array().unwrap().last().unwrap()["steps"][ip].clone();
            let signal = self.exec(step)?;
            if signal == "wait" {
                return Ok("wait");
            }
            if signal == "call" {
                let child_paid = as_i64(self.top().map.get("paid")).unwrap_or(0);
                let child_status = self
                    .top()
                    .map
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let past = self
                    .top()
                    .map
                    .get("past_pay_boundary")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if self.break_after_pay && child_status == "running" && child_paid > 0 && !past {
                    let id = json_str(self.top().map.get("id").unwrap_or(&Value::Null));
                    let depth = self.stack.len();
                    self.top_mut()
                        .map
                        .insert("past_pay_boundary".into(), json!(true));
                    self.pause = json!({"kind": "waiting_return", "procedure": id, "key": format!("after-pay:{id}:{depth}")});
                    return Ok("paid");
                }
                return Ok("call");
            }
            if signal == "stop" {
                return Ok("stop");
            }
            if signal == "push" {
                continue;
            }
            self.bump_ip();
            if self.stepping {
                let id = json_str(self.top().map.get("id").unwrap_or(&Value::Null));
                let key = self.key_of(self.stack.len() - 1);
                self.pause = json!({"kind": "waiting_step", "procedure": id, "key": key});
                let key = self.pause["key"].clone();
                self.top_mut().map.insert("waiting_key".into(), key);
                return Ok("wait");
            }
        }
    }

    fn finish_frame(&mut self) -> Result<(), String> {
        self.measure()?;
        self.bind_outputs();
        let id = self.top().map["id"].clone();
        self.done_procs.push(id);
        self.remember_done();
        self.top_mut()
            .map
            .insert("status".into(), json!("completed"));
        self.check_events();
        self.settle_journey()
    }

    fn exec(&mut self, step: Value) -> Result<&'static str, String> {
        let op = step
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let text = step
            .get("as")
            .filter(|v| truthy(Some(v)))
            .or_else(|| step.get("name").filter(|v| truthy(Some(v))));
        let label = text.map(json_str).unwrap_or_else(|| op.clone());
        if self.stops_before(&op) {
            return Ok("wait");
        }
        self.line_top(&op, &label);
        let thrown = self.tape.len();
        let done = self.watched(&op, &step)?;
        if done == "next" && matches!(op.as_str(), "roll" | "reroll" | "pool") {
            self.show_roll(&op, &step, thrown);
        }
        Ok(done)
    }

    /// Keep what was thrown as people see it: each die, what it came to, and whose it was.
    fn show_roll(&mut self, op: &str, step: &Value, thrown: usize) {
        let name = match op {
            "pool" => String::new(),
            "reroll" => step.get("roll").map(json_str).unwrap_or_default(),
            _ => step
                .get("as")
                .map(json_str)
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "roll".into()),
        };
        let mut faces: Vec<Value> = self
            .tape
            .iter()
            .skip(thrown)
            .flat_map(|draw| arr(draw, "faces"))
            .cloned()
            .collect();
        let frame = &self.top().map;
        let cap = &frame["captures"][&name];
        if faces.is_empty() {
            // The dice were thrown before the table stopped to ask something.
            faces = arr(cap, "faces").into_iter().cloned().collect();
        }
        let owner = frame["actor"].as_str().unwrap_or("").to_string();
        let dice: Vec<Value> = if op == "pool" {
            let held = self.dice.get(&owner).and_then(Value::as_array);
            held.into_iter()
                .flatten()
                .zip(&faces)
                .map(|(die, face)| {
                    let at = face.as_u64().unwrap_or(0) as usize;
                    let shows = &die["faces"][at.wrapping_sub(1)];
                    json!({"sides": crate::symbol_dice::saved_die_width(die), "face": face,
                        "shows": crate::symbol_dice::saved_pips(shows)})
                })
                .collect()
        } else {
            let sides = self.width;
            // A die that the step does not keep is shown, and shown as put aside.
            let mut kept = arr(cap, "faces");
            let all = matches!(op, "reroll") || truthy(step.get("zero"));
            faces
                .iter()
                .map(|face| {
                    let at = kept.iter().position(|one| *one == face);
                    let aside = at.map(|at| kept.remove(at)).is_none() && !all;
                    let mut die = json!({"sides": sides, "face": face});
                    if aside {
                        die["aside"] = json!(true);
                    }
                    die
                })
                .collect()
        };
        if dice.is_empty() {
            return;
        }
        let frame = &self.top().map;
        let cap = &frame["captures"][&name];
        let named = |frame: &Frame| {
            let label = frame.map["procedure"]["label"].as_str().unwrap_or("");
            Some(label.to_string()).filter(|label| !label.is_empty())
        };
        // A rule that another one calls goes by the name of what the player pressed.
        let label = self.stack.first().and_then(named);
        let label = label.or_else(|| self.stack.last().and_then(named));
        let mut row = json!({
            "procedure": frame["id"], "label": label, "name": name, "owner": owner, "dice": dice,
            "visibility": step.get("visibility").cloned().unwrap_or(json!("public")),
        });
        if op != "pool" {
            row["total"] = cap["value"].clone();
            row["counts"] = json!(step["mode"] == "successes");
            for key in ["bonus", "against", "level"] {
                if truthy(cap.get(key)) {
                    row[key] = cap[key].clone();
                }
            }
        }
        self.rolled.push(row);
    }

    fn perform(&mut self, op: &str, step: &Value) -> Result<&'static str, String> {
        match op {
            "adjust" | "advance" | "condition" | "turn" | "seat"
                if step["target"]["asked"].is_string() =>
            {
                self.for_each_answer(op, step)
            }
            "adjust" | "advance" | "condition" | "turn" | "seat"
                if step["target"]["picked"].is_string() =>
            {
                self.for_each_picked(op, step)
            }
            "adjust" | "advance" | "condition" | "turn" if step["target"]["event"].is_string() => {
                self.for_event(op, step)
            }
            "roll" => self.op_roll(step),
            "read" => self.op_read(step),
            "compare" => self.op_compare(step),
            "set" => self.op_set(step),
            "adjust" => self.op_adjust(step),
            "condition" => self.op_condition(step),
            "choice" if step["sealed"].is_object() => self.op_sealed(step),
            "choice" if step["ask"].is_object() => self.op_ask(step),
            "unseal" => self.op_unseal(step),
            "each_answer" => self.op_each_answer(step),
            "observe" => self.op_observe(step),
            "launch" => self.op_launch(step),
            "sketch" => self.op_sketch(step),
            "physical" => self.op_physical(step),
            "choice" => self.op_choice(step),
            "wait" => self.op_wait(step),
            "call" => self.op_call(step),
            "repeat" => self.op_repeat(step),
            "branch" => self.op_branch(step),
            "commit" => self.op_commit(),
            "cancel" => self.op_cancel(step),
            "draw" => self.op_draw(step),
            "shuffle" => self.op_shuffle(step),
            "move" => self.op_move(step),
            "place" => self.op_place(step),
            "amend" => self.op_amend(step),
            "face" => self.op_face(step),
            "pool" => self.op_pool(step),
            "react" => self.op_react(step),
            "strike" => self.op_strike(step),
            "reveal" => self.op_reveal(step),
            "search" => self.op_search(step),
            "exchange" => self.op_exchange(step),
            "exhaust" => self.op_mark(step, true),
            "ready" => self.op_mark(step, false),
            "token_draw" => self.op_token_draw(step),
            "token_transfer" => self.op_token_transfer(step),
            "token_face" => self.op_token_face(step),
            "token_return" => self.op_token_return(step),
            "effect" => self.op_effect(step),
            "emit" => self.op_emit(step),
            "end" => self.op_end(step),
            "advance" => self.op_advance(step),
            "unlock" => self.op_unlock(step),
            "target" => self.op_target(step),
            "turn" => self.op_turn(step),
            "board" => self.op_board(step),
            "seat" => self.op_seat(step),
            "trick" => self.op_trick(step),
            "send" => self.op_send(step),
            "climb" => self.op_climb(step),
            "lay" => self.op_lay(step),
            "gather" => self.op_gather(step),
            "select" => self.op_select(step),
            "recheck" => self.op_recheck(step),
            "contest" => self.op_contest(step),
            "grade" => self.op_grade(step),
            "spin" => self.op_spin(step),
            "pay" => self.op_pay(step),
            "pot" => self.op_pot(step),
            "respond" => self.op_respond(step),
            "affect" => self.op_affect(step),
            "reroll" => self.op_reroll(step),
            "journey" => self.op_journey(step),
            _ => Err(format!("unknown operation {op}")),
        }
    }

    // Each extra face is a separate host draw. Keep the unresolved index across
    // waiting_roll so resuming never consumes the base roll a second time.
    fn expansion_draw(
        &mut self,
        name: &str,
        count: i64,
        sides: i64,
        die: Option<&Value>,
    ) -> Result<Option<Vec<i64>>, String> {
        let Some(die) = die else {
            return self.draw_faces(name, count, sides);
        };
        let Some(faces) = self.draw_instrument(name, count, sides, die)? else {
            return Ok(None);
        };
        let numbers = faces
            .iter()
            .map(|face| face.as_i64().ok_or("Expected a numeric face"))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some(numbers))
    }

    fn live_explosion(
        &mut self,
        name: &str,
        count: i64,
        sides: i64,
        threshold: i64,
        zero: Option<i64>,
        die: Option<&Value>,
    ) -> Result<Option<Vec<i64>>, String> {
        if die.is_none() && !(2..=sides).contains(&threshold) {
            return Err("Check the explosion threshold".into());
        }
        let key = self.key_of(self.stack.len() - 1);
        let (mut faces, mut index): (Vec<i64>, usize) = if let Some(saved) =
            self.mem_get(&key, "explosion")
        {
            serde_json::from_value(saved.clone()).map_err(|_| "Invalid explosion continuation")?
        } else {
            let Some(mut initial) = self.expansion_draw(name, count, sides, die)? else {
                return Ok(None);
            };
            for face in &mut initial {
                if Some(*face) == zero {
                    *face = 0;
                }
            }
            (initial, 0)
        };
        while index < faces.len() {
            if faces[index] >= threshold {
                if faces.len() >= count.max(0) as usize + MAX_EXTRA_FACES {
                    return Err("Explosion limit exceeded".into());
                }
                let Some(extra) = self.expansion_draw(&format!("{name}.explode"), 1, sides, die)?
                else {
                    self.mem_set(&key, "explosion", json!([faces, index]));
                    return Ok(None);
                };
                faces.push(if Some(extra[0]) == zero { 0 } else { extra[0] });
            }
            index += 1;
        }
        // Preserve individual physical draws for replay. Annotate just the
        // opening draw with the combined value for the public roll summary.
        let draws = 1 + faces.len().saturating_sub(count.max(0) as usize);
        if let Some(first) = self
            .tape
            .len()
            .checked_sub(draws)
            .and_then(|i| self.tape.get_mut(i))
        {
            first["exploded_total"] = json!(faces
                .iter()
                .try_fold(0i64, |n, face| n.checked_add(*face))
                .ok_or("Roll total overflow")?);
        }
        self.mem_remove(&key, "explosion");
        Ok(Some(faces))
    }

    fn op_roll(&mut self, step: &Value) -> Result<&'static str, String> {
        let name = step
            .get("as")
            .map(json_str)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "roll".into());
        let count = int_or_zero(&self.eval(step.get("count").unwrap_or(&json!({"lit": 1})))?);
        let sides = match step.get("sides") {
            Some(node @ Value::Object(_)) => int_or_zero(&self.eval(node)?),
            other => as_i64(other).filter(|n| *n != 0).unwrap_or(10),
        };
        if self.external_roller {
            if let Some(id) = step.get("instrument") {
                let name = id.as_str().ok_or("Invalid roll instrument")?;
                if !matches!(name, "family" | "storyteller") {
                    live_instrument(&self.doc, name, step)?;
                }
            }
        }
        if let Some(die) = self.instrument_die(step) {
            return self.instrument_roll(step, &name, count, sides, &die);
        }
        let again = step.get("again").cloned().unwrap_or(Value::Null);
        let explode = truthy(step.get("explode"))
            || (!matches!(again, Value::Null | Value::Bool(false))
                && again != json!(0)
                && step.get("instrument").and_then(Value::as_str) != Some("storyteller"));
        let mut faces = if explode && self.external_roller {
            let threshold = if truthy(Some(&again)) {
                int_or_zero(&self.eval(&again)?)
            } else {
                sides
            };
            let Some(grown) = self.live_explosion(
                &name,
                count,
                sides,
                threshold,
                as_i64(step.get("zero")),
                None,
            )?
            else {
                return Ok("wait");
            };
            grown
        } else {
            let Some(mut faces) = self.draw_faces(&name, count, sides)? else {
                return Ok("wait");
            };
            if let Some(zero) = as_i64(step.get("zero")) {
                for face in &mut faces {
                    if *face == zero {
                        *face = 0;
                    }
                }
            }
            faces
        };
        if explode && !self.external_roller {
            let threshold = if truthy(Some(&again)) {
                int_or_zero(&self.eval(&again)?)
            } else {
                sides
            };
            let mut guard = 0;
            let mut index = 0;
            while index < faces.len() && guard < 80 {
                if faces[index] >= threshold {
                    let again = format!("{name}.explode");
                    match self.force_pop(&again) {
                        Some(face) => faces.push(face),
                        // A thrown die is kept on the tape, so the table shows it.
                        None => faces.extend(self.faces_for(&again, 1, sides)),
                    }
                }
                index += 1;
                guard += 1;
            }
        }
        if matches!(
            step.get("keep").and_then(Value::as_str),
            Some("highest" | "lowest")
        ) {
            let keep_n = as_i64(step.get("keep_n")).unwrap_or(1).max(0) as usize;
            let highest = step.get("keep").and_then(Value::as_str) == Some("highest");
            faces.sort_by(|a, b| if highest { b.cmp(a) } else { a.cmp(b) });
            faces.truncate(keep_n);
        }
        match step.get("instrument").and_then(Value::as_str) {
            Some("family") => return self.family_roll(step, &faces),
            Some("storyteller") => return self.storyteller_roll(step, &faces),
            _ => {}
        }
        let mode = step.get("mode").and_then(Value::as_str).unwrap_or("sum");
        let (base, successes) = if mode == "successes" {
            let threshold = if step
                .get("success_at")
                .map(|v| v.is_object())
                .unwrap_or(false)
            {
                int_or_zero(&self.eval(step.get("success_at").unwrap())?)
            } else {
                as_i64(step.get("success_at")).unwrap_or(0)
            };
            let ones = if truthy(step.get("cancel_ones")) {
                faces.iter().filter(|f| **f == 1).count() as i64
            } else {
                0
            };
            let raw = faces.iter().filter(|f| **f >= threshold).count() as i64;
            let base = if truthy(step.get("cancel_ones")) {
                (raw - ones).max(0)
            } else {
                raw
            };
            (base, Some(base))
        } else {
            let base = match mode {
                "highest" => faces.iter().copied().max().unwrap_or(0),
                "lowest" => faces.iter().copied().min().unwrap_or(0),
                _ => faces.iter().sum(),
            };
            (base, None)
        };
        let mut parts = vec![(
            "base".into(),
            base,
            step.get("source")
                .map(json_str)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| name.clone()),
        )];
        let mut bonus = 0;
        for modifier in step
            .get("modifiers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let value = int_or_zero(&self.eval(modifier.get("value").unwrap_or(&Value::Null))?);
            bonus += value;
            parts.push((
                modifier
                    .get("label")
                    .map(json_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "modifier".into()),
                value,
                modifier.get("source").map(json_str).unwrap_or_default(),
            ));
        }
        for (label, value, source) in self.condition_bonus() {
            bonus += value;
            parts.push((label, value, source));
        }
        let final_total = crate::resolution::checked_add(base, bonus).ok_or("Total overflow")?;
        let against = if step.get("against").is_some() {
            let n = int_or_zero(&self.eval(&step["against"])?);
            parts.push(("required".into(), n, "difficulty".into()));
            Some(n)
        } else {
            None
        };
        let margin = match against {
            Some(n) => Some(crate::resolution::margin(final_total, n)?),
            None => None,
        };
        let successes_n = successes.unwrap_or(final_total);
        let scored = self.scored_margin(step, successes, &faces);
        self.store_roll(step, &faces, successes_n, margin.unwrap_or(0));
        let idx = self.stack.len() - 1;
        let cap_name = name.clone();
        if let Some(cap) = self.stack[idx]
            .map
            .get_mut("captures")
            .and_then(Value::as_object_mut)
            .and_then(|m| m.get_mut(&cap_name))
        {
            cap["readings"]["sum"] = json!(faces.iter().sum::<i64>());
            cap["bonus"] = json!(bonus);
            cap["against"] = against.map(|n| json!(n)).unwrap_or(Value::Null);
            cap["mode"] = json!(mode);
            if mode == "successes" {
                cap["readings"]["successes"] = json!(successes.unwrap_or(0));
                cap["readings"]["margin"] = json!(scored);
            } else {
                cap["readings"]["successes"] = json!(final_total);
                cap["readings"]["margin"] = json!(margin.unwrap_or(0));
            }
            cap["value"] = cap["readings"]["successes"].clone();
        }
        self.explain(&parts, final_total, against, margin);
        Ok("next")
    }

    fn op_read(&mut self, step: &Value) -> Result<&'static str, String> {
        let cap = self.capture(step.get("roll").map(json_str).unwrap_or_default())?;
        let at = match step.get("at") {
            Some(node) if node.is_object() => Some(self.eval(node)?),
            Some(node) => Some(node.clone()),
            None => None,
        };
        let value = reading(
            &cap,
            step.get("reading").and_then(Value::as_str).unwrap_or("sum"),
            at.as_ref(),
        );
        if let Some(name) = step.get("as").and_then(Value::as_str) {
            self.bind(name, value, "number", "procedure", "temporary", "public");
        }
        Ok("next")
    }

    fn op_compare(&mut self, step: &Value) -> Result<&'static str, String> {
        let left = self.eval(step.get("left").unwrap_or(&Value::Null))?;
        let right = self.eval(step.get("right").unwrap_or(&Value::Null))?;
        let margin = if truthy(step.get("lower_wins")) {
            int_or_zero(&right) - int_or_zero(&left)
        } else {
            int_or_zero(&left) - int_or_zero(&right)
        };
        let name = step
            .get("as")
            .map(json_str)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "compare".into());
        let source = format!(
            "{}:{}",
            self.top().map["id"].as_str().unwrap_or(""),
            self.key_of(self.stack.len() - 1)
        );
        let cap = json!({
            "type": "number", "value": margin, "faces": [], "original": [left, right],
            "revisions": [], "readings": {"margin": margin, "sum": margin, "highest": margin, "successes": margin, "left": left, "right": right},
            "scope": step.get("scope").cloned().unwrap_or(json!("procedure")), "lifetime": "retained",
            "visibility": step.get("visibility").cloned().unwrap_or(json!("public")),
            "owner": self.top().map["actor"].clone(), "source": source, "level": "compare"
        });
        self.top_mut().map.get_mut("captures").unwrap()[&name] = cap;
        self.bind(
            &name,
            json!(margin),
            "number",
            "procedure",
            "retained",
            step.get("visibility")
                .and_then(Value::as_str)
                .unwrap_or("public"),
        );
        self.line_top("compare", &format!("margin {margin}"));
        Ok("next")
    }

    fn op_set(&mut self, step: &Value) -> Result<&'static str, String> {
        let mut value = self.eval(step.get("value").unwrap_or(&Value::Null))?;
        let name = step
            .get("name")
            .or_else(|| step.get("as"))
            .map(json_str)
            .unwrap_or_default();
        if !self.listeners.is_empty() && is_int(&value) && self.settled.is_none() {
            let proposed = as_i64(Some(&value)).unwrap_or(0);
            self.settled = Some(settle(proposed, &self.listeners, &name));
            self.originals.insert(name.clone(), json!(proposed));
            value = self.settled.as_ref().unwrap()["value"].clone();
        }
        let kind = step
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or(if value.is_boolean() {
                "boolean"
            } else {
                "number"
            });
        self.bind(
            &name,
            value,
            kind,
            step.get("scope")
                .and_then(Value::as_str)
                .unwrap_or("procedure"),
            step.get("lifetime")
                .and_then(Value::as_str)
                .unwrap_or("temporary"),
            step.get("visibility")
                .and_then(Value::as_str)
                .unwrap_or("public"),
        );
        if let Some(original) = self.originals.get(&name).cloned() {
            self.top_mut().map["locals_meta"][&name]["original"] = original;
        }
        Ok("next")
    }

    /// A number or permission of this character, worked out now.
    fn derived(&mut self, id: &str, actor: &str) -> Result<Value, String> {
        let book = json!({"derived": self.doc["derived"], "modifiers": self.doc["modifiers"]});
        let mut map = Obj::new();
        map.insert("actor".into(), json!(actor));
        self.stack.push(Frame { map, parent: None });
        let worked = crate::modifiers::value(&book, id, &mut |node, rule| match rule {
            true => Ok(json!(self.truth_top(node)?)),
            false => self.eval(node),
        });
        self.stack.pop();
        Ok(worked?.value)
    }

    fn in_condition(&self, id: &str, actor: &str) -> bool {
        let mut held = self.conditions.iter();
        held.any(|row| row["id"] == id && row["owner"] == actor)
    }

    fn live_doc(&self) -> Value {
        crate::piles::live_doc(&self.doc, &json!(self.cards))
    }

    fn party_actors(&self) -> Vec<String> {
        let mut actors = std::collections::BTreeSet::new();
        if let Some(actor) = self
            .stack
            .last()
            .and_then(|frame| frame.map.get("actor"))
            .and_then(Value::as_str)
        {
            if !actor.is_empty() {
                actors.insert(actor.to_string());
            }
        }
        for seat in &self.seats {
            if !seat.is_empty() {
                actors.insert(seat.clone());
            }
        }
        for key in self.values.keys() {
            if let Ok(Value::Array(parts)) = serde_json::from_str::<Value>(key) {
                if let Some(actor) = parts.first().and_then(Value::as_str) {
                    if actor != "shared" && actor != "track" && !actor.is_empty() {
                        actors.insert(actor.to_string());
                    }
                }
            }
        }
        actors.into_iter().collect()
    }

    fn matching_count(&mut self, resource: &str, want: i64) -> i64 {
        let actors = self.party_actors();
        actors
            .into_iter()
            .filter(|actor| {
                self.readable(resource, actor).is_ok() && self.held(resource, actor) == want
            })
            .count() as i64
    }

    fn held(&self, resource: &str, actor: &str) -> i64 {
        if let Some(value) = as_i64(self.values.get(&self.slot(resource, actor))) {
            return value;
        }
        as_i64(
            self.resources
                .get(resource)
                .and_then(|meta| meta.get("initial")),
        )
        .unwrap_or(0)
    }

    /// The margin of a pool that counts successes. A botch reads one below a
    /// miss, so a branch can tell them apart. An older book kept them the same.
    fn scored_margin(&self, step: &Value, successes: Option<i64>, faces: &[i64]) -> i64 {
        let scored = successes.unwrap_or(0);
        if scored == 0
            && truthy(step.get("botch"))
            && faces.contains(&1)
            && crate::input_sources::explicit(&self.doc)
        {
            return -1;
        }
        scored
    }

    fn op_place(&mut self, step: &Value) -> Result<&'static str, String> {
        let card = if step["new"] == true {
            self.new_card(step)?
        } else {
            self.named_card(step)?
        };
        let zone = step.get("zone").map(json_str).unwrap_or_default();
        if card.is_empty() || zone.is_empty() {
            return Err("place needs a card and a zone".into());
        }
        let actor = self
            .top()
            .map
            .get("actor")
            .and_then(Value::as_str)
            .unwrap_or("table")
            .to_string();
        self.ensure_actor(&actor);
        let key = crate::piles::stored_key(&self.doc, &self.zones, &zone, &actor);
        let pile = self.zones.entry(key).or_insert_with(|| json!([]));
        let already = pile
            .as_array()
            .into_iter()
            .flatten()
            .any(|item| card_id(item) == card);
        if !already {
            pile.as_array_mut()
                .ok_or_else(|| "a zone holds cards".to_string())?
                .push(json!(card));
        }
        self.write_card(step, card)?;
        Ok("next")
    }

    /// The card a step names, or the one an earlier answer picked.
    fn named_card(&mut self, step: &Value) -> Result<String, String> {
        let card = self.eval_maybe(step.get("card"))?;
        Ok(card_id(&card))
    }

    /// A card nobody wrote in the book, called after how many there are.
    fn new_card(&mut self, step: &Value) -> Result<String, String> {
        if self.cards.len() >= CARDS {
            return Err("There is no room for another card".into());
        }
        let used: std::collections::BTreeSet<String> = self.cards.iter().map(card_id).collect();
        let card = (1..=CARDS + 1)
            .map(|n| format!("made-{n}"))
            .find(|id| !used.contains(id))
            .unwrap_or_default();
        if let Some(name) = step.get("as").and_then(Value::as_str) {
            self.bind(
                name,
                json!(card),
                "card",
                "procedure",
                "temporary",
                "public",
            );
        }
        Ok(card)
    }

    /// What a step writes on a card: words and cards it is given, or picked.
    fn write_card(&mut self, step: &Value, card: String) -> Result<(), String> {
        let mut row = json!({"id": card});
        for field in ["label", "text"] {
            if step.get(field).is_some() {
                row[field] = json!(json_str(&self.eval(&step[field])?));
            }
        }
        if let Some(cites) = step.get("cites") {
            let mut cited = vec![];
            if step["keep_cites"] == true {
                let held = self.cards.iter().find(|held| card_id(held) == card);
                let held = held.and_then(|held| held["cites"].as_array());
                cited.extend(held.into_iter().flatten().cloned());
            }
            for cite in cites.as_array().into_iter().flatten() {
                let cite = json!(json_str(&self.eval(cite)?));
                if cite != "" && !cited.contains(&cite) {
                    cited.push(cite);
                }
            }
            row["cites"] = json!(cited);
        }
        for field in ["gap", "icons"] {
            if let Some(value) = step.get(field) {
                row[field] = value.clone();
            }
        }
        crate::piles::upsert_card(&mut self.cards, row);
        Ok(())
    }

    fn op_amend(&mut self, step: &Value) -> Result<&'static str, String> {
        let card = self.named_card(step)?;
        if card.is_empty() {
            return Err("amend needs a card".into());
        }
        self.write_card(step, card)?;
        Ok("next")
    }

    /// One seat for each balance a step on the whole party changes. Seats that
    /// share a balance change it once between them.
    fn keepers(&self, step: &Value) -> Vec<String> {
        let mut changed = std::collections::BTreeSet::new();
        let mut actors = self.party_actors();
        actors.retain(|actor| {
            changed.insert(match step.get("track").and_then(Value::as_str) {
                Some(track) => py_key(&self.track(track, actor).0),
                None => self.slot(step["resource"].as_str().unwrap_or(""), actor),
            })
        });
        actors
    }

    fn op_adjust(&mut self, step: &Value) -> Result<&'static str, String> {
        if step.get("target").and_then(Value::as_str) == Some("party") {
            for actor in self.keepers(step) {
                let mut copy = step.clone();
                copy["target"] = json!(actor);
                self.op_adjust(&copy)?;
            }
            return Ok("next");
        }
        let actor = if step.get("target").and_then(Value::as_str) == Some("other") {
            let resource = step
                .get("resource")
                .and_then(Value::as_str)
                .and_then(|id| self.resources.get(id));
            if self.aim.is_empty()
                || self.top().map.get("actor").and_then(Value::as_str) == Some(self.aim.as_str())
                || step.get("track").is_some()
                || !resource.is_some_and(crate::offers::permits_other_write)
            {
                return Err("This resource cannot be changed by another seat".into());
            }
            self.aim.clone()
        } else {
            self.target_actor(step.get("target"))?
        };
        if let Some(tid) = step.get("track").and_then(Value::as_str) {
            let (slot, before) = self.track(tid, &actor);
            let key = py_key(&slot);
            let after_raw = if step.get("set").is_some() {
                let raw = &step["set"];
                if raw.is_object() {
                    int_or_zero(&self.eval(raw)?)
                } else {
                    as_i64(Some(raw)).unwrap_or(0)
                }
            } else {
                before + int_or_zero(&self.eval(step.get("amount").unwrap_or(&Value::Null))?)
            };
            let meta = self.tracks.get(tid).cloned().unwrap_or(Value::Null);
            let after = clamp(
                after_raw,
                as_i64(meta.get("min")).unwrap_or(0),
                meta.get("max").and_then(i64_of),
            );
            self.values.insert(key.clone(), json!(after));
            self.record("track", "staged", false, json!(slot), before, after);
            self.check_events();
            return Ok("next");
        }
        let table = step.get("resource").and_then(Value::as_str).unwrap_or("");
        let named = match step.get("by") {
            Some(by) => crate::sheet::entry_id(table, &json_str(&self.eval(by)?)),
            None => table.to_string(),
        };
        let resource = named.as_str();
        if step.get("set").is_some() {
            let raw = &step["set"];
            let value = if raw.is_object() {
                int_or_zero(&self.eval(raw)?)
            } else {
                as_i64(Some(raw)).unwrap_or(0)
            };
            let current = self.amount(resource, &actor)?;
            let change = value.checked_sub(current).ok_or("Balance overflow")?;
            self.adjust_top(resource, &actor, change, "staged", false, None)?;
        } else {
            let value = int_or_zero(&self.eval(step.get("amount").unwrap_or(&Value::Null))?);
            self.adjust_top(resource, &actor, value, "staged", false, None)?;
        }
        // Whoever this leaves with nothing falls, as they do from a blow.
        if let Some(book) = self.book.clone() {
            let by = self.acting();
            self.fall(&book, &actor, resource, &by)?;
        }
        Ok("next")
    }

    fn op_condition(&mut self, step: &Value) -> Result<&'static str, String> {
        let cid = step
            .get("id")
            .or_else(|| step.get("as"))
            .map(json_str)
            .unwrap_or_default();
        let current = self.top().map["actor"].as_str().unwrap_or("table");
        let actor = match step.get("target") {
            None | Some(Value::Null) => current.to_string(),
            Some(target) if target == "self" => current.to_string(),
            Some(target) if target == "other" => {
                if self.aim.is_empty()
                    || self.aim == current
                    || !crate::offers::permits_other_condition(&self.doc["conditions"], &cid)
                {
                    return Err("This condition cannot be changed by another seat".into());
                }
                self.aim.clone()
            }
            _ => return Err("Choose a self action".into()),
        };
        if truthy(step.get("remove")) {
            self.conditions.retain(|row| {
                !(row.get("id").and_then(Value::as_str) == Some(cid.as_str())
                    && row.get("owner").and_then(Value::as_str) == Some(actor.as_str()))
            });
            return Ok("next");
        }
        let duration = step
            .get("duration")
            .cloned()
            .unwrap_or(json!({"until": "removed"}));
        let source = self.top().map["id"].as_str().unwrap_or("").to_string();
        self.conditions.push(json!({"id": cid, "owner": actor, "duration": duration, "source": source, "type": "condition"}));
        self.line_top("condition", &cid);
        Ok("next")
    }

    /// The step with only the answers whose rule holds for whoever is asked.
    fn open_answers(&mut self, step: &Value) -> Result<Value, String> {
        let rows = step["options"].as_array();
        let changes = |row: &Value| !row["when"].is_null() || !row["each"].is_null();
        if !rows.is_some_and(|rows| rows.iter().any(changes)) {
            return Ok(step.clone());
        }
        let mut open = vec![];
        for row in rows.into_iter().flatten() {
            if !row["when"].is_null() && !self.truth_top(&row["when"])? {
                continue;
            }
            match row["each"].as_str() {
                Some(table) => open.extend(self.one_for_each(table, row)),
                None => open.push(row.clone()),
            }
        }
        if open.is_empty() {
            return Err(commitments::NO_ANSWER.into());
        }
        let mut step = step.clone();
        step["options"] = open.into();
        Ok(step)
    }

    /// An answer for every number the asked character has in a table, or for
    /// every card in a pile.
    fn one_for_each(&mut self, table: &str, row: &Value) -> Vec<Value> {
        let actor = self.top().map["actor"].as_str().unwrap_or("table");
        let actor = actor.to_string();
        self.ensure_actor(&actor);
        if table == "dice" {
            return crate::symbol_dice::faces_to_pick(self.dice.get(&actor), &row["shows"]);
        }
        let cards = match table.split_once('.') {
            Some(("zone", zone)) => Some(self.pile_ids(zone, &actor)),
            Some(("trick", trick)) => Some(self.trick_cards(trick, &actor)),
            _ => None,
        };
        if let Some(cards) = cards {
            let live = self.live_doc();
            return (cards.into_iter())
                .map(|id| json!({"id": id, "label": crate::journeys::label(&live, "cards", &id)}))
                .collect();
        }
        crate::sheet::own_entries(self.values.iter(), table, row, &actor)
    }

    /// The answer whoever called this rule has already given, when it is open.
    fn settled(&self, step: &Value) -> Option<Value> {
        let answer = &self.top().map.get("settled")?[step["as"].as_str()?];
        let rows = step["options"].as_array()?;
        let row = rows
            .iter()
            .find(|row| !answer.is_null() && (row["id"] == *answer || row["label"] == *answer))?;
        Some(row["id"].clone())
    }

    /// A number the caller asked for that this character does not have. It counts
    /// as nothing, so the player cannot answer with a better one.
    fn settled_without(&self, step: &Value) -> Option<Value> {
        let name = &self.top().map.get("settled")?[step["as"].as_str()?];
        let mut rows = step["options"].as_array()?.iter();
        let own = rows.clone().any(|row| !row["each"].is_null())
            && !rows.any(|row| row["id"] == *name || row["label"] == *name);
        (own && name.is_string()).then(|| name.clone())
    }

    fn op_choice(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        if self.mem_get(&key, "value").is_none() {
            if step["tell"].is_object() {
                self.told_seats(step)?;
            }
            if !self.queue.is_empty() {
                let value = self.queue.remove(0);
                self.mem_set(&key, "value", value);
            } else {
                let open = self.open_answers(step);
                match open.as_ref().ok().and_then(|open| self.settled(open)) {
                    Some(answer) => self.mem_set(&key, "value", json!({"option": answer})),
                    None => {
                        if let Some(name) = self.settled_without(step) {
                            // Named for the player, but not on this character's sheet.
                            if let Some(said) = step["name_as"].as_str() {
                                self.bind(said, name, "entity", "procedure", "temporary", "public");
                            }
                            if let Some(own) = step["as"].as_str() {
                                self.bind(
                                    own,
                                    json!(0),
                                    "number",
                                    "procedure",
                                    "temporary",
                                    "public",
                                );
                            }
                            self.mem_set(&key, "phase", json!("done"));
                            return Ok("next");
                        }
                        self.pause_choice(&open?, &key);
                        self.wind(step)?;
                        return Ok("wait");
                    }
                }
            }
        }
        if crate::questions::together(step) {
            let raw = self.mem_get(&key, "value").cloned().unwrap_or(Value::Null);
            let answers = raw.get("answers").cloned().unwrap_or(raw);
            if let Some(name) = step.get("as").and_then(Value::as_str) {
                self.bind(name, answers, "text", "procedure", "temporary", "public");
            }
            self.mem_set(&key, "phase", json!("done"));
            return Ok("next");
        }
        let raw = self.mem_get(&key, "value").cloned().unwrap_or(Value::Null);
        // What a message says, in the words of its answer.
        let mut says = String::new();
        let value = if let Some(most) = step.get("write").and_then(i64_of) {
            says = written(&raw, most)?;
            if step["tell"].is_object() {
                self.may_say(step, &says)?;
            }
            json!(says)
        } else if step.get("external").is_some() {
            match external_value(step, &raw) {
                Some(value) => value,
                None => {
                    self.mem_remove(&key, "value");
                    self.pause_choice(step, &key);
                    return Ok("wait");
                }
            }
        } else {
            let picked = raw.get("option").unwrap_or(&raw);
            let found = |rows: &Value| {
                let mut rows = rows.as_array().into_iter().flatten();
                rows.find(|row| row["id"] == *picked).cloned()
            };
            let open = self.open_answers(step)?;
            let given = found(&open["options"]);
            let rows = step["options"].as_array().into_iter().flatten();
            let every = rows.into_iter().any(|row| !row["each"].is_null());
            if given.is_none() && (every || found(&step["options"]).is_some()) {
                return Err("Unknown option".into());
            }
            if let Some(row) = &given {
                let label = row["label"].as_str().map(str::to_string);
                says = label.unwrap_or_else(|| json_str(&row["id"]));
            }
            if let Some(name) = step["name_as"].as_str() {
                let said = given
                    .as_ref()
                    .map_or(Value::Null, |row| match &row["label"] {
                        Value::Null => row["id"].clone(),
                        label => label.clone(),
                    });
                self.bind(name, said, "entity", "procedure", "temporary", "public");
            }
            // An answer can stand for a number the character has, or a sum.
            match choice_value(&open, &raw) {
                given @ Value::Object(_) => self.eval_maybe(Some(&given))?,
                given => given,
            }
        };
        if self.top().map["procedure"].get("journey").is_some() {
            // What a player writes, and what a GM settles, is checked above.
            let offered = step.get("options").and_then(Value::as_array);
            if offered.is_some_and(|rows| !rows.iter().any(|row| row["id"] == value)) {
                return Err("Unknown option".into());
            }
        }
        if let Some(name) = step.get("as").and_then(Value::as_str) {
            let visibility = step.get("visibility").and_then(Value::as_str).unwrap_or(
                if step.get("participant").is_some() || step["tell"].is_object() {
                    "owner"
                } else {
                    "public"
                },
            );
            let kind = step
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("boolean");
            self.bind(name, value, kind, "procedure", "temporary", visibility);
            if let Some(participant) = step.get("participant") {
                self.top_mut().map["locals_meta"][name]["owner"] = participant.clone();
            }
        }
        if step["tell"].is_object() {
            self.send_message(step, &key, &says)?;
        }
        self.mem_set(&key, "phase", json!("done"));
        Ok("next")
    }

    fn op_wait(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        let phase = self.mem_phase(&key);
        if phase == "done" {
            return Ok("next");
        }
        if phase == "called" {
            self.mem_set(&key, "phase", json!("done"));
            return Ok("next");
        }
        if self.mem_get(&key, "value").is_none() {
            if !self.queue.is_empty() {
                let value = self.queue.remove(0);
                self.mem_set(&key, "value", value);
            } else {
                let window = step.get("kind").and_then(Value::as_str);
                if matches!(window, Some("reaction" | "before" | "after")) {
                    self.pause_window(step, &key, window.unwrap_or("reaction"));
                } else {
                    self.pause = self.offer(
                        step,
                        json!({
                            "kind": "waiting_participant",
                            "procedure": step.get("procedure").cloned().unwrap_or(Value::Null),
                            "prompt": step.get("prompt").cloned().unwrap_or(json!("")),
                            "key": key,
                            "optional": truthy(step.get("optional"))
                        }),
                    );
                }
                self.top_mut().map.insert("waiting_key".into(), json!(key));
                return Ok("wait");
            }
        }
        let stored = self.mem_get(&key, "value").cloned().unwrap_or(Value::Null);
        let mut name = reaction_name(&stored);
        if is_timing_window(step.get("kind").and_then(Value::as_str)) {
            let procedure = step.get("procedure").map(json_str).unwrap_or_default();
            match name.as_str() {
                "pass" => {
                    self.mem_set(&key, "phase", json!("done"));
                    return Ok("next");
                }
                "play" => name = procedure,
                _ => return Err("Unknown option".into()),
            }
        }
        if name.is_empty() || name == "pass" || name == "refuse" {
            self.mem_set(&key, "phase", json!("done"));
            return Ok("next");
        }
        let limit = as_i64(step.get("max_depth")).unwrap_or(8);
        if self.stack.len() as i64 >= limit {
            self.mem_set(&key, "phase", json!("done"));
            self.line_top("halt", "bounded repetition");
            return Ok("next");
        }
        let actor = self.top().map["actor"]
            .as_str()
            .unwrap_or("table")
            .to_string();
        let parent = Some(self.stack.len() - 1);
        let child = self.open(&name, &json!({}), &actor, parent)?;
        if child.map.get("status").and_then(Value::as_str) == Some("refused") {
            let reason = child
                .map
                .get("reason")
                .map(json_str)
                .unwrap_or_else(|| "refused".into());
            self.mem_set(&key, "phase", json!("done"));
            // The payment was not kept. The parent continues with this spend omitted.
            let window = step.get("kind").and_then(Value::as_str);
            if is_timing_window(window) {
                let procedure = self.top().map.get("id").cloned().unwrap_or(Value::Null);
                self.trace.push(json!({
                    "procedure": procedure,
                    "kind": "timing",
                    "text": reason,
                    "window": window,
                    "step": key
                }));
            } else {
                self.line_top("reaction", &reason);
            }
            return Ok("next");
        }
        self.mem_set(&key, "phase", json!("called"));
        self.top_mut().map.insert("waiting_call".into(), json!(key));
        self.stack.push(child);
        Ok("call")
    }

    fn op_call(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        let phase = self.mem_phase(&key);
        if phase == "called" {
            let outputs = self.mem_get(&key, "outputs").cloned().unwrap_or(json!({}));
            self.mem_set(&key, "phase", json!("done"));
            self.take_outputs(step, &outputs);
            return Ok("next");
        }
        if phase == "done" {
            return Ok("next");
        }
        let mut inputs = Obj::new();
        if let Some(spec) = step.get("inputs").and_then(Value::as_object) {
            for (name, value) in spec {
                inputs.insert(name.clone(), self.eval(value)?);
            }
        }
        let limit = as_i64(step.get("max_depth")).unwrap_or(8);
        if self.stack.len() as i64 >= limit {
            self.mem_set(&key, "phase", json!("done"));
            self.line_top("halt", "bounded repetition");
            if let Some(name) = step.get("as").and_then(Value::as_str) {
                self.bind(
                    name,
                    json!(false),
                    "boolean",
                    "procedure",
                    "temporary",
                    "public",
                );
            }
            return Ok("next");
        }
        let proc = step.get("procedure").map(json_str).unwrap_or_default();
        // A foe's move is rolled with the foe's own numbers.
        let other = step.get("by").and_then(Value::as_str);
        let actor = match other.and_then(|name| self.top().map["locals"][name].as_str()) {
            Some(other) => other.to_string(),
            None => self.top().map["actor"]
                .as_str()
                .unwrap_or("table")
                .to_string(),
        };
        self.ensure_actor(&actor);
        let parent = Some(self.stack.len() - 1);
        let mut child = self.open(&proc, &Value::Object(inputs), &actor, parent)?;
        if child.map.get("status").and_then(Value::as_str) == Some("refused") {
            self.mem_set(&key, "phase", json!("done"));
            if let Some(name) = step.get("as").and_then(Value::as_str) {
                self.bind(
                    name,
                    json!(false),
                    "boolean",
                    "procedure",
                    "temporary",
                    "public",
                );
            }
            return Ok("next");
        }
        self.mem_set(&key, "phase", json!("called"));
        self.top_mut().map.insert("waiting_call".into(), json!(key));
        if !step["settled"].is_null() {
            child.map.insert("settled".into(), step["settled"].clone());
        }
        self.stack.push(child);
        Ok("call")
    }

    fn op_repeat(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "running" {
            self.mem_set(&key, "phase", json!("ready"));
        }
        let iter = as_i64(self.mem_get(&key, "iter")).unwrap_or(0);
        let maximum = as_i64(step.get("max")).unwrap_or(1);
        if iter >= maximum {
            return Ok("next");
        }
        if let Some(stop) = step.get("stop_when") {
            if self.truth_top(stop)? {
                return Ok("next");
            }
        }
        if let Some(over) = step.get("over") {
            let items = self.eval(over)?;
            let list = items.as_array().cloned().unwrap_or_default();
            if iter >= list.len() as i64 {
                return Ok("next");
            }
            if let Some(name) = step.get("as").and_then(Value::as_str) {
                self.bind(
                    name,
                    list[iter as usize].clone(),
                    "entity",
                    "procedure",
                    "temporary",
                    "public",
                );
            }
        }
        let next = iter + 1;
        self.mem_set(&key, "iter", json!(next));
        self.mem_set(&key, "phase", json!("running"));
        let steps = step.get("steps").cloned().unwrap_or(json!([]));
        self.top_mut().map["seq"]
            .as_array_mut()
            .unwrap()
            .push(json!({"steps": steps, "ip": 0, "kind": "repeat-body", "iter": next}));
        Ok("push")
    }

    fn op_branch(&mut self, step: &Value) -> Result<&'static str, String> {
        let taken = if self.truth_top(step.get("when").unwrap_or(&Value::Null))? {
            step.get("then").cloned().unwrap_or(json!([]))
        } else {
            step.get("else").cloned().unwrap_or(json!([]))
        };
        if taken.as_array().map(|a| a.is_empty()).unwrap_or(true) {
            return Ok("next");
        }
        self.top_mut().map["seq"]
            .as_array_mut()
            .unwrap()
            .push(json!({"steps": taken, "ip": 0, "kind": "nested"}));
        Ok("push")
    }

    fn op_commit(&mut self) -> Result<&'static str, String> {
        for mutation in &mut self.mutations {
            if mutation.get("committed") != Some(&json!(true))
                && mutation.get("refunded") != Some(&json!(true))
            {
                mutation["committed"] = json!(true);
            }
        }
        self.line_top("commit", "committed");
        Ok("next")
    }

    fn op_cancel(&mut self, step: &Value) -> Result<&'static str, String> {
        let groups: Vec<String> = step
            .get("refund")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(json_str)
            .collect();
        let group_set: Vec<String> = unique(groups.clone());
        for index in (0..self.mutations.len()).rev() {
            let group = self.mutations[index]
                .get("group")
                .map(json_str)
                .unwrap_or_default();
            let refunded = self.mutations[index].get("refunded") == Some(&json!(true));
            if refunded || !group_set.iter().any(|g| g == &group) {
                continue;
            }
            let key = self.mutations[index]
                .get("key")
                .cloned()
                .unwrap_or(json!([]));
            let before = self.mutations[index]
                .get("before")
                .cloned()
                .unwrap_or(Value::Null);
            if let Some(items) = key.as_array() {
                self.values.insert(py_key(items), before);
            }
            self.mutations[index]["refunded"] = json!(true);
        }
        self.line_top("cancel", &format!("refund {}", group_set.join(",")));
        if step.get("stop").and_then(Value::as_bool).unwrap_or(true) {
            self.top_mut()
                .map
                .insert("status".into(), json!("cancelled"));
            self.top_mut()
                .map
                .insert("reason".into(), json!("cancelled"));
            return Ok("stop");
        }
        Ok("next")
    }

    fn op_draw(&mut self, step: &Value) -> Result<&'static str, String> {
        let source = step
            .get("from")
            .and_then(Value::as_str)
            .unwrap_or("draw")
            .to_string();
        let dest = step
            .get("to")
            .and_then(Value::as_str)
            .unwrap_or("hand")
            .to_string();
        let actor = self
            .top()
            .map
            .get("actor")
            .and_then(Value::as_str)
            .unwrap_or("table")
            .to_string();
        self.ensure_actor(&actor);
        let source_key = crate::piles::stored_key(&self.doc, &self.zones, &source, &actor);
        let dest_key = crate::piles::stored_key(&self.doc, &self.zones, &dest, &actor);
        let mut count = self.draw_bonus(as_i64(step.get("count")).unwrap_or(1));
        count = count.max(0);
        let mut drawn = vec![];
        let refill = step
            .get("reshuffle_from")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| self.reshuffles(&source));
        for _ in 0..count {
            if self.pile_full(&dest, &actor) {
                break;
            }
            if self
                .zones
                .get(&source_key)
                .and_then(Value::as_array)
                .map(|a| a.is_empty())
                .unwrap_or(true)
            {
                if let Some(reshuffle) = refill.as_deref() {
                    let reshuffle_key =
                        crate::piles::stored_key(&self.doc, &self.zones, reshuffle, &actor);
                    if self
                        .zones
                        .get(&reshuffle_key)
                        .and_then(Value::as_array)
                        .map(|a| !a.is_empty())
                        .unwrap_or(false)
                    {
                        self.shuffle_into(&reshuffle_key, &source_key);
                    }
                }
                if self
                    .zones
                    .get(&source_key)
                    .and_then(Value::as_array)
                    .map(|a| a.is_empty())
                    .unwrap_or(true)
                {
                    self.events.push(
                        json!({"id": "empty_supply", "for": "table", "payload": {"zone": source}}),
                    );
                    break;
                }
            }
            let card = self
                .zones
                .get_mut(&source_key)
                .and_then(Value::as_array_mut)
                .unwrap()
                .remove(0);
            self.record_zone(&source, &dest, &card);
            self.zones
                .entry(dest_key.clone())
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .unwrap()
                .push(card.clone());
            drawn.push(card);
        }
        if let Some(name) = step.get("as").and_then(Value::as_str) {
            let value = if drawn.len() == 1 {
                drawn[0].clone()
            } else {
                Value::Array(drawn.clone())
            };
            let source_path = format!("{}:draw", self.top().map["id"].as_str().unwrap_or(""));
            let owner = self.top().map["actor"].clone();
            self.top_mut().map["captures"][name] = json!({
                "type": "card", "value": value, "faces": [], "original": drawn, "revisions": [],
                "readings": {"count": drawn.len()}, "visibility": "owner", "owner": owner,
                "empty": drawn.is_empty(), "source": source_path
            });
            let kind = if drawn.len() == 1 {
                "card"
            } else {
                "collection"
            };
            self.bind(
                name,
                if drawn.len() == 1 {
                    drawn[0].clone()
                } else {
                    Value::Array(drawn.clone())
                },
                kind,
                "procedure",
                "temporary",
                "owner",
            );
        }
        self.line_top("draw", &format!("{} from {source}", drawn.len()));
        Ok("next")
    }

    fn op_shuffle(&mut self, step: &Value) -> Result<&'static str, String> {
        let zone = step
            .get("zone")
            .and_then(Value::as_str)
            .unwrap_or("discard");
        let into = step
            .get("into")
            .and_then(Value::as_str)
            .unwrap_or("draw")
            .to_string();
        let actor = self
            .top()
            .map
            .get("actor")
            .and_then(Value::as_str)
            .unwrap_or("table")
            .to_string();
        self.ensure_actor(&actor);
        let zone_key = crate::piles::stored_key(&self.doc, &self.zones, zone, &actor);
        let into_key = crate::piles::stored_key(&self.doc, &self.zones, &into, &actor);
        self.shuffle_into(&zone_key, &into_key);
        self.line_top(
            "shuffle",
            step.get("into").and_then(Value::as_str).unwrap_or("draw"),
        );
        Ok("next")
    }

    fn seed_dice(&mut self, actor: &str) {
        crate::staged::dice(&self.doc, &mut self.dice, actor);
    }

    fn face_room(
        &self,
        actor: &str,
        step: &Value,
    ) -> Result<crate::symbol_dice::FaceChange, String> {
        let resource = step
            .get("resource")
            .and_then(Value::as_str)
            .and_then(|key| self.resources.get(key));
        if resource.is_none_or(|row| row.get("owner").and_then(Value::as_str) != Some("personal")) {
            return Err("Bind a personal resource in Studio".into());
        }
        let id = step.get("die").and_then(Value::as_str).unwrap_or("");
        let index = as_i64(step.get("index")).and_then(|n| usize::try_from(n).ok());
        let attribute = step.get("attribute").and_then(Value::as_str).unwrap_or("");
        crate::symbol_dice::saved_raise(self.dice.get(actor), id, index, attribute)
    }

    fn op_pool(&mut self, step: &Value) -> Result<&'static str, String> {
        let actor = self.top().map["actor"]
            .as_str()
            .unwrap_or("table")
            .to_string();
        self.ensure_actor(&actor);
        let dice = self
            .dice
            .get(&actor)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let (count, sides) =
            crate::symbol_dice::pool_draw(dice.iter().map(crate::symbol_dice::saved_die_width))?;
        let Some(drawn) = self.draw_faces("pool", count, sides)? else {
            return Ok("wait");
        };
        let mut gathered = crate::symbol_dice::Pips::new();
        for (die, face_no) in dice.iter().zip(drawn) {
            let index = usize::try_from(face_no)
                .ok()
                .and_then(|position| position.checked_sub(1))
                .ok_or("roll face count")?;
            let face = die["faces"].get(index).ok_or("roll face count")?;
            crate::symbol_dice::gather(&mut gathered, crate::symbol_dice::saved_pips(face))?;
        }
        // Each number the author names takes what the dice show of its symbol.
        for (symbol, resource) in step["gives"].as_object().into_iter().flatten() {
            let resource = resource.as_str().unwrap_or_default();
            let shown = gathered.get(symbol).copied().unwrap_or(0);
            let change = shown - self.amount(resource, &actor)?;
            self.adjust_top(resource, &actor, change, "staged", false, None)?;
        }
        if step["gives"].is_null() {
            self.pool.insert(actor, json!(gathered));
        }
        Ok("next")
    }

    fn op_react(&mut self, step: &Value) -> Result<&'static str, String> {
        let actor = self.top().map["actor"]
            .as_str()
            .unwrap_or("table")
            .to_string();
        self.ensure_actor(&actor);
        let width = crate::resolution::reaction_width(
            step,
            self.blows.get(&actor),
            self.pool.get(&actor),
            self.dice.get(&actor),
        )?;
        let Some(drawn) = self.draw_faces("react", 1, width)? else {
            return Ok("wait");
        };
        let rolled = drawn.first().copied().unwrap_or(0);
        let attribute = step
            .get("attribute")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let cost = as_i64(step.get("cost")).unwrap_or(0);
        {
            let pool = self
                .pool
                .get_mut(&actor)
                .and_then(Value::as_object_mut)
                .ok_or_else(|| crate::offers::unaffordable_pool(&attribute, cost, 0))?;
            let have = as_i64(pool.get(&attribute)).unwrap_or(0);
            let left = have - cost;
            if left <= 0 {
                pool.remove(&attribute);
            } else {
                pool.insert(attribute, json!(left));
            }
        }
        let blow_id = step.get("blow").and_then(Value::as_str).unwrap_or("");
        let defence = as_i64(step.get("defence")).unwrap_or(0);
        let blow = self
            .blows
            .get_mut(&actor)
            .and_then(Value::as_object_mut)
            .and_then(|rows| rows.get_mut(blow_id))
            .and_then(Value::as_object_mut)
            .ok_or_else(|| crate::offers::NO_INCOMING_ATTACK.to_string())?;
        let face = as_i64(blow.get("face")).unwrap_or(0);
        if rolled >= face {
            let previous = as_i64(blow.get("defence")).unwrap_or(0);
            let ac = as_i64(blow.get("ac")).unwrap_or(0);
            let to_hit = as_i64(blow.get("to_hit")).unwrap_or(0);
            let (added, hit) = crate::resolution::defended(face, to_hit, ac, previous, defence)?;
            blow.insert("defence".into(), json!(added));
            blow.insert("would_hit".into(), json!(hit));
        }
        Ok("next")
    }

    fn op_strike(&mut self, step: &Value) -> Result<&'static str, String> {
        let actor = self.top().map["actor"]
            .as_str()
            .unwrap_or("table")
            .to_string();
        self.ensure_actor(&actor);
        let (attribute, rule, damage, ac) = crate::resolution::strike_terms(step)?;
        let aim = self.aim.clone();
        if aim.is_empty() {
            return Err("no target".into());
        }
        if aim == actor {
            return Err("Choose another actor".into());
        }
        let have = self
            .pool
            .get(&actor)
            .and_then(|pool| pool.get(attribute))
            .and_then(|value| as_i64(Some(value)))
            .unwrap_or(0);
        let left = rule.balance_after(attribute, have)?;
        let Some(drawn) = self.draw_faces("strike", 1, i64::from(rule.sides))? else {
            return Ok("wait");
        };
        let natural = drawn.first().copied().unwrap_or(0);
        // The step names the balance that lowers its roll. A book made before
        // sources were chosen keeps the one balance this step always read.
        let penalty = match step.get("penalty").and_then(Value::as_str) {
            Some(resource) => self.amount(resource, &actor)?,
            None if crate::input_sources::explicit(&self.doc) => 0,
            None => self.amount(crate::resolution::OLD_STRIKE_PENALTY, &actor)?,
        };
        let hit = rule.hits_after_penalty(natural, ac, penalty)?;
        let pool = self
            .pool
            .get_mut(&actor)
            .and_then(Value::as_object_mut)
            .ok_or_else(|| crate::offers::unaffordable_pool(attribute, i64::from(rule.cost), 0))?;
        if left <= 0 {
            pool.remove(attribute);
        } else {
            pool.insert(attribute.into(), json!(left));
        }
        if hit {
            let sofar = self
                .wounds
                .get(&aim)
                .and_then(|value| as_i64(Some(value)))
                .unwrap_or(0);
            self.wounds.insert(
                aim,
                json!(sofar.checked_add(damage).ok_or("Wound overflow")?),
            );
        }
        Ok("next")
    }

    fn op_face(&mut self, step: &Value) -> Result<&'static str, String> {
        let actor = self.top().map["actor"]
            .as_str()
            .unwrap_or("table")
            .to_string();
        self.ensure_actor(&actor);
        if step["new"] == true {
            let sides = step["sides"].as_i64().unwrap_or(4).clamp(2, 100);
            let cap = crate::symbol_dice::kept_on_sheet(&self.doc).map_or(1, |(_, cap)| cap);
            let name = step["label"].as_str().unwrap_or("New die");
            let blank = vec![json!({}); sides as usize];
            let dice = self.dice.entry(actor).or_insert_with(|| json!([]));
            if let Some(dice) = dice.as_array_mut() {
                dice.push(json!({"id": name, "cap": cap, "faces": blank}));
            }
            return Ok("next");
        }
        if !step["picked"].is_null() {
            let spot = json_str(&self.eval(&step["picked"])?);
            let name = (step["clear"] != true).then(|| step["attribute"].as_str().unwrap_or(""));
            let dice = self.dice.get_mut(&actor).ok_or("no such die")?;
            crate::symbol_dice::change_picked(dice, &spot, name)?;
            return Ok("next");
        }
        let change = self.face_room(&actor, step)?;
        let dice = self.dice.get_mut(&actor).ok_or("no such die")?;
        dice[change.die]["faces"][change.index] = json!(change.pips);
        if change.new_symbol {
            self.adjust_top(
                step["resource"].as_str().ok_or("Missing resource")?,
                &actor,
                1,
                "effect",
                true,
                None,
            )?;
        }
        Ok("next")
    }

    fn op_move(&mut self, step: &Value) -> Result<&'static str, String> {
        let card = if step.get("card").map(|v| v.is_object()).unwrap_or(false)
            && step["card"].get("lit").is_some()
            || step
                .get("card")
                .map(|v| {
                    v.as_object()
                        .map(|o| {
                            o.contains_key("ref")
                                || o.contains_key("calc")
                                || o.contains_key("read")
                        })
                        .unwrap_or(false)
                })
                .unwrap_or(false)
        {
            self.eval(step.get("card").unwrap_or(&Value::Null))?
        } else if step
            .get("card")
            .map(|v| {
                v.is_object()
                    && v.get("op").is_none()
                    && (v.get("lit").is_some() || v.get("ref").is_some())
            })
            .unwrap_or(false)
        {
            self.eval(&step["card"])?
        } else {
            self.eval_maybe(step.get("card"))?
        };
        let dest = step.get("to").map(json_str).unwrap_or_default();
        let source = step.get("from").and_then(Value::as_str);
        let actor = self
            .top()
            .map
            .get("actor")
            .and_then(Value::as_str)
            .unwrap_or("table")
            .to_string();
        self.ensure_actor(&actor);
        let source_key =
            source.map(|name| crate::piles::stored_key(&self.doc, &self.zones, name, &actor));
        let dest_key = crate::piles::stored_key(&self.doc, &self.zones, &dest, &actor);
        if self.pile_full(&dest, &actor) {
            return Err(format!(
                "{} is full",
                crate::journeys::label(&self.doc, "zones", &dest)
            ));
        }
        let moved = take_card(&mut self.zones, &card, source_key.as_deref());
        if moved.is_none() {
            self.events
                .push(json!({"id": "invalid_target", "for": "table", "payload": {"card": card}}));
            return Ok("next");
        }
        let moved = moved.unwrap();
        let frame_source = source.unwrap_or("");
        self.record_zone(frame_source, &dest, &moved);
        self.zones
            .entry(dest_key)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .unwrap()
            .push(moved);
        Ok("next")
    }

    fn op_reveal(&mut self, step: &Value) -> Result<&'static str, String> {
        self.revealed = true;
        let card = self.eval_maybe(step.get("card"))?;
        self.events.push(
            json!({"id": "card_revealed", "for": "audio", "payload": {"card": card_id(&card)}}),
        );
        self.check_events();
        Ok("next")
    }

    fn op_search(&mut self, step: &Value) -> Result<&'static str, String> {
        let zone = step.get("zone").and_then(Value::as_str).unwrap_or("");
        let actor = self
            .top()
            .map
            .get("actor")
            .and_then(Value::as_str)
            .unwrap_or("table")
            .to_string();
        self.ensure_actor(&actor);
        let key = crate::piles::stored_key(&self.doc, &self.zones, zone, &actor);
        let want = step.get("card").map(json_str).unwrap_or_default();
        let found = self
            .zones
            .get(&key)
            .and_then(Value::as_array)
            .and_then(|pile| pile.iter().find(|item| card_id(item) == want))
            .cloned()
            .unwrap_or(Value::Null);
        if let Some(name) = step.get("as").and_then(Value::as_str) {
            self.bind(name, found, "card", "procedure", "temporary", "public");
        }
        Ok("next")
    }

    fn op_exchange(&mut self, step: &Value) -> Result<&'static str, String> {
        let left = self.eval_maybe(step.get("left"))?;
        let right = self.eval_maybe(step.get("right"))?;
        swap_cards(&mut self.zones, &left, &right);
        Ok("next")
    }

    fn op_mark(&mut self, step: &Value, exhausted: bool) -> Result<&'static str, String> {
        let card = self.eval_maybe(step.get("card"))?;
        mark_card(&mut self.zones, &card, exhausted);
        Ok("next")
    }

    fn op_token_draw(&mut self, step: &Value) -> Result<&'static str, String> {
        let source = step
            .get("from")
            .and_then(Value::as_str)
            .unwrap_or("bag")
            .to_string();
        let len = self
            .zones
            .get(&source)
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let len = match len {
            0 if self.bag_filled(step, &source)? => {
                self.zones[&source].as_array().map_or(0, Vec::len)
            }
            len => len,
        };
        if len == 0 {
            self.events
                .push(json!({"id": "empty_supply", "for": "table", "payload": {"zone": source}}));
            return Ok("next");
        }
        let index = self.rng.index(len as i64) as usize;
        let mut token = self
            .zones
            .get_mut(&source)
            .unwrap()
            .as_array_mut()
            .unwrap()
            .remove(index);
        let kept = token.clone();
        let reveal = step.get("reveal").and_then(Value::as_bool).unwrap_or(true);
        if token.is_object() {
            token["hidden"] = json!(!reveal);
        }
        let dest = if reveal { "revealed" } else { "held" };
        let keep_in = step["keep_in"] == true;
        if let Some(name) = step.get("as").and_then(Value::as_str) {
            let face = token.get("face").cloned().unwrap_or(Value::Null);
            let visibility = if reveal { "public" } else { "owner" };
            let owner = self.top().map["actor"].clone();
            let source_path = format!("{}:token_draw", self.top().map["id"].as_str().unwrap_or(""));
            self.top_mut().map["captures"][name] = json!({
                "type": "token", "value": token, "original": token, "revisions": [],
                "faces": if token.is_object() { json!([face]) } else { json!([]) },
                "readings": {}, "visibility": visibility, "owner": owner, "source": source_path
            });
            self.bind(
                name,
                token.clone(),
                "token",
                "procedure",
                "temporary",
                visibility,
            );
        }
        if keep_in {
            // What came up is known, and the token itself never left the bag.
            if let Some(bag) = self.zones[&source].as_array_mut() {
                bag.insert(index, kept);
            }
            return Ok("next");
        }
        self.zones
            .entry(dest.to_string())
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .unwrap()
            .push(token.clone());
        Ok("next")
    }

    fn op_token_transfer(&mut self, step: &Value) -> Result<&'static str, String> {
        let token = self.eval_maybe(step.get("token"))?;
        let owner = step.get("to").map(json_str).unwrap_or_else(|| {
            self.top().map["actor"]
                .as_str()
                .unwrap_or("table")
                .to_string()
        });
        if token.is_object() {
            self.touch_token(&token, |item| item["owner"] = json!(owner));
        }
        Ok("next")
    }

    fn op_token_face(&mut self, step: &Value) -> Result<&'static str, String> {
        let token = self.eval_maybe(step.get("token"))?;
        let face = step.get("face").cloned().unwrap_or(Value::Null);
        if token.is_object() {
            self.touch_token(&token, |item| {
                let before = item.get("face").cloned().unwrap_or(Value::Null);
                item["face"] = face.clone();
                item.as_object_mut()
                    .unwrap()
                    .entry("revisions")
                    .or_insert_with(|| json!([]))
                    .as_array_mut()
                    .unwrap()
                    .push(before);
            });
        }
        Ok("next")
    }

    fn op_token_return(&mut self, step: &Value) -> Result<&'static str, String> {
        let token = self.eval_maybe(step.get("token"))?;
        let dest = step
            .get("to")
            .and_then(Value::as_str)
            .unwrap_or("bag")
            .to_string();
        take_token(&mut self.zones, &token);
        self.zones
            .entry(dest)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .unwrap()
            .push(token);
        Ok("next")
    }

    fn op_effect(&mut self, step: &Value) -> Result<&'static str, String> {
        let rounds = step
            .get("duration")
            .and_then(|d| d.get("rounds"))
            .and_then(i64_of);
        let id = step
            .get("id")
            .or_else(|| step.get("as"))
            .map(json_str)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "effect".into());
        let owner = step
            .get("owner")
            .cloned()
            .unwrap_or_else(|| self.top().map["actor"].clone());
        let source = self.top().map["id"].clone();
        let mut effect = json!({
            "id": id, "priority": as_i64(step.get("priority")).unwrap_or(0),
            "while": step.get("while").cloned().unwrap_or(Value::Null),
            "listen": step.get("listen").cloned().unwrap_or(Value::Null),
            "resource": step.get("resource").cloned().unwrap_or(Value::Null),
            "add": as_i64(step.get("add")).unwrap_or(0),
            "rounds": rounds.map(|n| json!(n)).unwrap_or(Value::Null),
            "when_other": truthy(step.get("when_other")),
            "owner": owner, "on_expire": step.get("on_expire").cloned().unwrap_or(Value::Null),
            "expired": false, "source": source
        });
        if let Some(value) = as_i64(step.get("replace")) {
            effect["replace"] = json!(value);
        }
        self.effects.push(effect);
        self.effects.sort_by(|a, b| {
            as_i64(a.get("priority"))
                .unwrap_or(0)
                .cmp(&as_i64(b.get("priority")).unwrap_or(0))
                .then(
                    json_str(a.get("id").unwrap_or(&Value::Null))
                        .cmp(&json_str(b.get("id").unwrap_or(&Value::Null))),
                )
        });
        Ok("next")
    }

    fn op_emit(&mut self, step: &Value) -> Result<&'static str, String> {
        let source = self.top().map["id"].clone();
        self.events.push(json!({
            "id": step.get("event").cloned().unwrap_or(Value::Null),
            "for": step.get("for").cloned().unwrap_or(json!("narrative")),
            "payload": step.get("payload").cloned().filter(|v| !v.is_null()).unwrap_or(json!({})),
            "source": source
        }));
        Ok("next")
    }

    fn op_end(&mut self, step: &Value) -> Result<&'static str, String> {
        self.ended = step
            .get("outcome")
            .cloned()
            .filter(|v| !v.is_null())
            .unwrap_or(json!("ended"));
        self.events
            .push(json!({"id": self.ended, "for": "scenario", "payload": {}}));
        Ok("next")
    }

    fn op_advance(&mut self, step: &Value) -> Result<&'static str, String> {
        let tid = step.get("track").map(json_str).unwrap_or_default();
        let current = self.top().map["actor"].as_str().unwrap_or("table");
        if step["target"] == "party" {
            for actor in self.keepers(step) {
                self.advance_for(step, &tid, &actor)?;
            }
            return Ok("next");
        }
        let actor = if step["target"] == "other" {
            if self.aim.is_empty()
                || self.aim == current
                || !self
                    .tracks
                    .get(&tid)
                    .is_some_and(crate::offers::permits_other_write)
            {
                return Err("This track cannot be changed by another seat".into());
            }
            self.aim.clone()
        } else {
            current.to_string()
        };
        self.advance_for(step, &tid, &actor)?;
        Ok("next")
    }

    fn advance_for(&mut self, step: &Value, tid: &str, actor: &str) -> Result<(), String> {
        let (slot, before) = self.track(tid, actor);
        let key = py_key(&slot);
        let amount = if step.get("amount").map(|v| v.is_object()).unwrap_or(false) {
            int_or_zero(&self.eval(&step["amount"])?)
        } else {
            as_i64(step.get("amount")).unwrap_or(1)
        };
        let meta = self.tracks.get(tid).cloned().unwrap_or(Value::Null);
        let after = clamp(
            before.checked_add(amount).ok_or("Track overflow")?,
            as_i64(meta.get("min")).unwrap_or(0),
            meta.get("max").and_then(i64_of),
        );
        self.values.insert(key, json!(after));
        let source = format!("{}:advance", self.top().map["id"].as_str().unwrap_or(""));
        self.record(&source, "staged", true, json!(slot), before, after);
        self.check_events();
        Ok(())
    }

    fn op_unlock(&mut self, step: &Value) -> Result<&'static str, String> {
        let actor = self.target_actor(step.get("target"))?;
        let ability = step.get("ability").map(json_str).unwrap_or_default();
        let list = self.unlocked.entry(actor).or_insert_with(|| json!([]));
        if !list
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item.as_str() == Some(ability.as_str()))
        {
            list.as_array_mut().unwrap().push(json!(ability));
        }
        self.line_top("unlock", &ability);
        Ok("next")
    }

    /// Give a seat another turn, take its next one, or end the phase or round.
    fn op_turn(&mut self, step: &Value) -> Result<&'static str, String> {
        let does = step["do"].as_str().unwrap_or("").to_string();
        let seat = match step["target"] == "other" {
            true => self.aim.clone(),
            false => self.target_actor(step.get("target"))?,
        };
        let amount = match step.get("amount") {
            None | Some(Value::Null) => 1,
            Some(amount) => as_i64(Some(&self.eval(amount)?)).unwrap_or(0),
        };
        let now = crate::turns::now(&self.doc, &self.seating, &self.seats)
            .ok_or("This book does not say whose turn it is")?;
        let turn = now.give(step, &seat, amount)?;
        if !self.seating.is_object() {
            self.seating = json!({});
        }
        self.seating["turn"] = turn;
        self.line_top("turn", &format!("{does} {seat}"));
        Ok("next")
    }

    /// Put a character in a team or a role, hand it to another player, or take
    /// it out of the game.
    fn op_seat(&mut self, step: &Value) -> Result<&'static str, String> {
        let actor = json_str(&self.top().map["actor"]);
        let (seat, other) = match step["do"].as_str() {
            // What is taken goes to whoever acts, and what is given to whoever was chosen.
            Some("take") => (self.aim.clone(), actor),
            _ if step["target"] == "other" => (self.aim.clone(), actor),
            _ => (self.target_actor(step.get("target"))?, self.aim.clone()),
        };
        if !self.seating["order"].is_array() {
            self.seating = crate::seats::seating(&self.seating, &self.seats);
        }
        let next = crate::teams::change(&self.doc, &self.seating, step, &seat, &other)?;
        let sits = crate::seats::order(&next, &[]);
        let gone = crate::teams::plays_on(&self.seating, &seat);
        self.seating = next;
        if step["do"] == "out" && gone {
            // They take no more turns from here on.
            let sits: Vec<String> = sits.into_iter().filter(|name| *name != seat).collect();
            self.seating = crate::seats::seating(&self.seating, &sits);
        } else if step["do"] == "back" && !gone {
            let sits: Vec<String> = sits.into_iter().chain([seat.clone()]).collect();
            self.seating = crate::seats::seating(&self.seating, &sits);
        }
        crate::teams::mark_piles(&mut self.doc, &self.seating);
        let does = step["do"].as_str().unwrap_or("").to_string();
        self.line_top("seat", &format!("{does} {seat}"));
        Ok("next")
    }

    fn op_target(&mut self, step: &Value) -> Result<&'static str, String> {
        let items = self
            .eval(step.get("of").unwrap_or(&Value::Null))?
            .as_array()
            .cloned()
            .unwrap_or_default();
        let who = step.get("who").and_then(Value::as_str).unwrap_or("");
        let (chosen, kind) = match who {
            "everyone" => (Value::Array(items), "collection"),
            "random" => {
                if items.is_empty() {
                    (Value::Null, "entity")
                } else {
                    let index = self.rng.index(items.len() as i64) as usize;
                    (items[index].clone(), "entity")
                }
            }
            "self" => (self.top().map["actor"].clone(), "entity"),
            _ => (items.first().cloned().unwrap_or(Value::Null), "entity"),
        };
        if let Some(name) = step.get("as").and_then(Value::as_str) {
            self.bind(name, chosen, kind, "procedure", "temporary", "public");
        }
        Ok("next")
    }

    fn op_reroll(&mut self, step: &Value) -> Result<&'static str, String> {
        let roll = step.get("roll").map(json_str).unwrap_or_default();
        let mut cap = self.capture(roll.clone())?;
        let count = as_i64(step.get("count")).unwrap_or(1) as usize;
        let faces_len = cap
            .get("faces")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let indices: Vec<usize> = if let Some(pick) = step["picked"].as_str() {
            // The player picked these out of the same roll. None picked throws none.
            let held = &self.top().map["locals"][crate::selection::ledger(pick)];
            let picked = crate::selection::rows(held, &Value::Null).into_iter();
            let at = |row: &Value| {
                let (from, at) = row["id"].as_str()?.rsplit_once('-')?;
                let at = at.parse::<usize>().ok()?.checked_sub(1)?;
                (from == roll && at < faces_len).then_some(at)
            };
            let picked: Vec<usize> = picked.filter_map(at).collect();
            if picked.is_empty() {
                return Ok("next");
            }
            picked
        } else if let Some(list) = step.get("indices").and_then(Value::as_array) {
            list.iter().filter_map(i64_of).map(|n| n as usize).collect()
        } else {
            (0..count.min(faces_len)).collect()
        };
        let name = step
            .get("as")
            .map(json_str)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("{roll}.reroll"));
        let sides = as_i64(step.get("sides")).unwrap_or(10);
        let Some(replacement) = self.draw_faces(&name, indices.len() as i64, sides)? else {
            return Ok("wait");
        };
        let mut faces: Vec<i64> = cap
            .get("faces")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(i64_of)
            .collect();
        for (offset, index) in indices.iter().enumerate() {
            if *index < faces.len() && offset < replacement.len() {
                faces[*index] = replacement[offset];
            }
        }
        cap["revisions"].as_array_mut().unwrap().push(json!(faces));
        cap["faces"] = json!(faces);
        cap["readings"] = readings_of(&faces, None, None, None);
        recount(&mut cap, step);
        let shown = faces
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        self.write_capture(&roll, cap)?;
        self.line_top("reroll", &format!("{roll} [{shown}]"));
        Ok("next")
    }

    fn store_roll(&mut self, step: &Value, faces: &[i64], successes: i64, margin: i64) {
        let name = step
            .get("as")
            .map(json_str)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "roll".into());
        let readings = readings_of(faces, Some(successes), Some(margin), None);
        let local = readings
            .get("successes")
            .cloned()
            .or_else(|| readings.get("sum").cloned())
            .unwrap_or(json!(0));
        let source = format!(
            "{}:{}",
            self.top().map["id"].as_str().unwrap_or(""),
            self.key_of(self.stack.len() - 1)
        );
        let owner = self.top().map["actor"].clone();
        let cap = json!({
            "type": "roll", "faces": faces, "original": faces, "revisions": [],
            "readings": readings, "scope": step.get("scope").cloned().unwrap_or(json!("procedure")),
            "lifetime": step.get("lifetime").cloned().unwrap_or(json!("retained")),
            "visibility": step.get("visibility").cloned().unwrap_or(json!("public")),
            "owner": owner, "source": source, "level": Value::Null, "value": readings_of(faces, Some(successes), Some(margin), None).get("sum").cloned().unwrap_or(json!(0))
        });
        self.top_mut().map["captures"][&name] = cap;
        self.top_mut().map["locals"][&name] = local;
    }

    fn instrument_die(&self, step: &Value) -> Option<Value> {
        let name = step.get("instrument").and_then(Value::as_str)?;
        if name.is_empty() || name == "family" || name == "storyteller" {
            return None;
        }
        self.doc
            .get("instruments")
            .and_then(Value::as_array)?
            .iter()
            .find(|row| {
                row.get("id").and_then(Value::as_str) == Some(name)
                    && row
                        .get("faces")
                        .and_then(Value::as_array)
                        .is_some_and(|faces| !faces.is_empty())
            })
            .cloned()
    }

    fn condition_bonus(&self) -> Vec<(String, i64, String)> {
        let mut parts = self.journey_bonus();
        parts.extend(self.catalog_bonus());
        parts
    }

    fn catalog_bonus(&self) -> Vec<(String, i64, String)> {
        let Some(frame) = self.stack.last() else {
            return Vec::new();
        };
        let actor = frame.map.get("actor").and_then(Value::as_str).unwrap_or("");
        let proc_id = frame.map.get("id").and_then(Value::as_str).unwrap_or("");
        let Some(catalog) = self.doc.get("conditions").and_then(Value::as_array) else {
            return Vec::new();
        };
        let mut parts = Vec::new();
        for active in &self.conditions {
            if active.get("owner").and_then(Value::as_str) != Some(actor) {
                continue;
            }
            let id = active.get("id").and_then(Value::as_str).unwrap_or("");
            let Some(spec) = catalog
                .iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
            else {
                continue;
            };
            let label = spec
                .get("label")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .unwrap_or(id);
            for modifier in spec
                .get("modifiers")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if modifier.get("target").and_then(Value::as_str) != Some(proc_id) {
                    continue;
                }
                let delta = delta_of(modifier.get("delta"));
                if delta != 0 {
                    parts.push((label.to_string(), delta, id.to_string()));
                }
            }
        }
        parts
    }

    fn instrument_roll(
        &mut self,
        step: &Value,
        name: &str,
        count: i64,
        sides: i64,
        die: &Value,
    ) -> Result<&'static str, String> {
        let faces = if truthy(step.get("again")) || truthy(step.get("explode")) {
            let threshold = expansion_threshold(die, step)?;
            let Some(numbers) =
                self.live_explosion(name, count, sides, threshold, None, Some(die))?
            else {
                return Ok("wait");
            };
            numbers.into_iter().map(Value::from).collect()
        } else {
            let Some(faces) = self.draw_instrument(name, count, sides, die)? else {
                return Ok("wait");
            };
            faces
        };
        let numbers = numeric_faces(&faces);
        let sum = numbers
            .iter()
            .try_fold(0i64, |n, v| n.checked_add(*v))
            .ok_or("Roll total overflow")?;
        if let (Some(min), Some(max)) = (numbers.iter().min(), numbers.iter().max()) {
            max.checked_sub(*min).ok_or("Roll range overflow")?;
        }
        let mode = step.get("mode").and_then(Value::as_str).unwrap_or("sum");
        let (base, successes) = if mode == "successes" {
            let threshold = if step
                .get("success_at")
                .map(|v| v.is_object())
                .unwrap_or(false)
            {
                int_or_zero(&self.eval(step.get("success_at").unwrap())?)
            } else {
                as_i64(step.get("success_at")).unwrap_or(0)
            };
            let ones = if truthy(step.get("cancel_ones")) {
                numbers.iter().filter(|face| **face == 1).count() as i64
            } else {
                0
            };
            let raw = numbers.iter().filter(|face| **face >= threshold).count() as i64;
            let base = if truthy(step.get("cancel_ones")) {
                (raw - ones).max(0)
            } else {
                raw
            };
            (base, Some(base))
        } else {
            let base = match mode {
                "highest" => numbers.iter().copied().max().unwrap_or(0),
                "lowest" => numbers.iter().copied().min().unwrap_or(0),
                _ => sum,
            };
            (base, None)
        };
        let mut parts = vec![(
            "base".into(),
            base,
            step.get("source")
                .map(json_str)
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| name.to_string()),
        )];
        let mut bonus = 0i64;
        for modifier in step
            .get("modifiers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let value = int_or_zero(&self.eval(modifier.get("value").unwrap_or(&Value::Null))?);
            bonus = bonus.checked_add(value).ok_or("Roll bonus overflow")?;
            parts.push((
                modifier
                    .get("label")
                    .map(json_str)
                    .filter(|text| !text.is_empty())
                    .unwrap_or_else(|| "modifier".into()),
                value,
                modifier.get("source").map(json_str).unwrap_or_default(),
            ));
        }
        for (label, value, source) in self.condition_bonus() {
            bonus = bonus.checked_add(value).ok_or("Roll bonus overflow")?;
            parts.push((label, value, source));
        }
        let final_total = crate::resolution::checked_add(base, bonus).ok_or("Total overflow")?;
        let against = if step.get("against").is_some() {
            let n = int_or_zero(&self.eval(&step["against"])?);
            parts.push(("required".into(), n, "difficulty".into()));
            Some(n)
        } else {
            None
        };
        let margin = match against {
            Some(n) => Some(crate::resolution::margin(final_total, n)?),
            None => None,
        };
        let successes_n = successes.unwrap_or(final_total);
        let scored = self.scored_margin(step, successes, &numbers);
        self.store_mixed(step, &faces, &numbers, successes_n, margin.unwrap_or(0));
        let cap_name = name.to_string();
        let idx = self.stack.len() - 1;
        if let Some(cap) = self.stack[idx]
            .map
            .get_mut("captures")
            .and_then(Value::as_object_mut)
            .and_then(|map| map.get_mut(&cap_name))
        {
            cap["readings"]["sum"] = json!(sum);
            cap["bonus"] = json!(bonus);
            cap["against"] = against.map(|n| json!(n)).unwrap_or(Value::Null);
            cap["mode"] = json!(mode);
            if mode == "successes" {
                cap["readings"]["successes"] = json!(successes.unwrap_or(0));
                cap["readings"]["margin"] = json!(scored);
            } else {
                cap["readings"]["successes"] = json!(final_total);
                cap["readings"]["margin"] = json!(margin.unwrap_or(0));
            }
            cap["value"] = cap["readings"]["successes"].clone();
        }
        self.explain(&parts, final_total, against, margin);
        Ok("next")
    }

    fn store_mixed(
        &mut self,
        step: &Value,
        faces: &[Value],
        numbers: &[i64],
        successes: i64,
        margin: i64,
    ) {
        let name = step
            .get("as")
            .map(json_str)
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "roll".into());
        let mut readings = readings_of(numbers, Some(successes), Some(margin), None);
        if let Some(map) = readings.as_object_mut() {
            map.insert("count".into(), json!(faces.len()));
        }
        let local = readings
            .get("successes")
            .cloned()
            .or_else(|| readings.get("sum").cloned())
            .unwrap_or(json!(0));
        let summed = readings.get("sum").cloned().unwrap_or(json!(0));
        let source = format!(
            "{}:{}",
            self.top().map["id"].as_str().unwrap_or(""),
            self.key_of(self.stack.len() - 1)
        );
        let owner = self.top().map["actor"].clone();
        let shown = Value::Array(faces.to_vec());
        let cap = json!({
            "type": "roll", "faces": shown, "original": shown, "revisions": [],
            "readings": readings, "scope": step.get("scope").cloned().unwrap_or(json!("procedure")),
            "lifetime": step.get("lifetime").cloned().unwrap_or(json!("retained")),
            "visibility": step.get("visibility").cloned().unwrap_or(json!("public")),
            "owner": owner, "source": source, "level": Value::Null,
            "value": summed
        });
        self.top_mut().map["captures"][&name] = cap;
        self.top_mut().map["locals"][&name] = local;
    }

    fn draw_instrument(
        &mut self,
        name: &str,
        count: i64,
        sides: i64,
        die: &Value,
    ) -> Result<Option<Vec<Value>>, String> {
        self.width = sides;
        let supply = die
            .get("faces")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !self.external_roller || self.named_dice(name).is_some() {
            return Ok(Some(self.instrument_faces(name, count, &supply)?));
        }
        let key = self.key_of(self.stack.len() - 1);
        let supplied = self
            .top()
            .map
            .get("mem")
            .and_then(|mem| mem.get(&key))
            .and_then(|slot| slot.get("value"))
            .cloned();
        if let Some(value) = supplied {
            let drawn = value
                .get("faces")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if drawn.len() != count.max(0) as usize {
                return Err("roll face count".into());
            }
            if let Some(slot) = self
                .top_mut()
                .map
                .get_mut("mem")
                .and_then(|mem| mem.get_mut(&key))
            {
                slot["phase"] = json!("done");
                if let Some(map) = slot.as_object_mut() {
                    map.remove("value");
                }
            }
            self.tape
                .push(json!({"name": name, "faces": drawn, "forced": false}));
            return Ok(Some(drawn));
        }
        let procedure = self.top().map.get("id").cloned().unwrap_or(json!(""));
        refuse_illegal_dice(count, sides, !supply.is_empty())?;
        self.pause = json!({
            "kind": "waiting_roll",
            "name": name,
            "count": count.max(0),
            "sides": sides,
            "key": key,
            "procedure": procedure,
            "instrument": die.get("id").cloned().unwrap_or(Value::Null),
            "supply": supply,
            "tickets": supply_total(&supply)?,
        });
        self.top_mut().map.insert("waiting_key".into(), json!(key));
        Ok(None)
    }

    fn instrument_faces(
        &mut self,
        name: &str,
        count: i64,
        supply: &[Value],
    ) -> Result<Vec<Value>, String> {
        let count = count.max(0) as usize;
        let taken = if let Some(key) = self.named_dice(name) {
            let mut nums = self.take_named(&key, count);
            if key == ANY_ROLL {
                // These are throws of the die, not the faces it shows.
                let total = supply_total(supply)?;
                nums = nums
                    .iter()
                    .filter_map(i64_of)
                    .map(|ticket| face_at(supply, ticket.min(total)))
                    .collect::<Result<_, _>>()?;
            }
            while nums.len() < count {
                nums.push(self.roll_supply_face(supply)?);
            }
            self.tape
                .push(json!({"name": name, "faces": nums.clone(), "forced": true}));
            nums
        } else {
            let mut nums = Vec::with_capacity(count);
            for _ in 0..count {
                nums.push(self.roll_supply_face(supply)?);
            }
            self.tape
                .push(json!({"name": name, "faces": nums.clone(), "forced": false}));
            nums
        };
        Ok(taken)
    }

    fn roll_supply_face(&mut self, supply: &[Value]) -> Result<Value, String> {
        let total = supply_total(supply)?;
        let ticket = self.rng.face(total);
        face_at(supply, ticket)
    }

    fn draw_faces(
        &mut self,
        name: &str,
        count: i64,
        sides: i64,
    ) -> Result<Option<Vec<i64>>, String> {
        self.width = sides;
        if !self.external_roller || self.named_dice(name).is_some() {
            return Ok(Some(self.faces_for(name, count, sides)));
        }
        let key = self.key_of(self.stack.len() - 1);
        let supplied = self
            .top()
            .map
            .get("mem")
            .and_then(|mem| mem.get(&key))
            .and_then(|slot| slot.get("value"))
            .cloned();
        if let Some(value) = supplied {
            let nums: Vec<i64> = value
                .get("faces")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(i64_of)
                .collect();
            let need = count.max(0) as usize;
            if nums.len() != need || nums.iter().any(|face| *face < 1 || *face > sides) {
                return Err("roll face count".into());
            }
            if let Some(slot) = self
                .top_mut()
                .map
                .get_mut("mem")
                .and_then(|mem| mem.get_mut(&key))
            {
                slot["phase"] = json!("done");
                if let Some(map) = slot.as_object_mut() {
                    map.remove("value");
                }
            }
            self.tape
                .push(json!({"name": name, "faces": nums, "forced": false}));
            return Ok(Some(nums));
        }
        let procedure = self.top().map.get("id").cloned().unwrap_or(json!(""));
        refuse_illegal_dice(count, sides, false)?;
        self.pause = json!({
            "kind": "waiting_roll",
            "name": name,
            "count": count.max(0),
            "sides": sides,
            "key": key,
            "procedure": procedure,
        });
        self.top_mut().map.insert("waiting_key".into(), json!(key));
        Ok(None)
    }

    fn faces_for(&mut self, name: &str, count: i64, sides: i64) -> Vec<i64> {
        let count = count.max(0) as usize;
        let taken = if let Some(key) = self.named_dice(name) {
            let mut nums: Vec<i64> = self
                .take_named(&key, count)
                .iter()
                .filter_map(i64_of)
                .collect();
            if key == ANY_ROLL {
                nums.iter_mut().for_each(|face| *face = (*face).min(sides));
            }
            while nums.len() < count {
                nums.push(self.rng.face(sides));
            }
            self.tape
                .push(json!({"name": name, "faces": nums, "forced": true}));
            nums
        } else {
            let nums: Vec<i64> = (0..count).map(|_| self.rng.face(sides)).collect();
            self.tape
                .push(json!({"name": name, "faces": nums, "forced": false}));
            nums
        };
        taken
    }

    /// Where a named roll's dice are set out, if a rehearsal or a test set any.
    fn named_dice(&self, name: &str) -> Option<String> {
        let set = |key: &str| {
            let faces = self.force.get(key).and_then(Value::as_array);
            faces.is_some_and(|faces| !faces.is_empty())
        };
        [name, ANY_ROLL]
            .into_iter()
            .find(|key| set(key))
            .map(String::from)
    }

    fn take_named(&mut self, key: &str, count: usize) -> Vec<Value> {
        let Some(faces) = self.force.get_mut(key).and_then(Value::as_array_mut) else {
            return Vec::new();
        };
        faces.drain(..count.min(faces.len())).collect()
    }

    fn force_pop(&mut self, name: &str) -> Option<i64> {
        as_i64(self.take_named(name, 1).first())
    }

    fn family_roll(&mut self, step: &Value, faces: &[i64]) -> Result<&'static str, String> {
        let mut params = Map::new();
        if let Some(with) = step.get("with").and_then(Value::as_object) {
            for (key, node) in with {
                params.insert(key.clone(), self.eval(node)?);
            }
        }
        if step.get("against").is_some() {
            let bound = self.eval(&step["against"])?;
            let Some(number) = bound.as_i64() else {
                return Err("ignored argument against".into());
            };
            if !bind_difficulty(&mut params, number) {
                return Err("ignored argument against".into());
            }
        }
        let family = step.get("family").and_then(Value::as_str).unwrap_or("");
        let call = step.get("call").and_then(Value::as_str).unwrap_or("");
        let outcome = crate::catalogues::resolve(family, call, faces, &params)?;
        let hit = if outcome.level == "partial" || !outcome.success {
            0
        } else {
            1
        };
        let total = outcome.total;
        let margin = outcome.margin;
        let source_name = if call.is_empty() { "family" } else { call };
        self.store_catalog(
            step,
            faces,
            total,
            margin,
            &outcome.level,
            json!(hit),
            "hit",
            "family",
            None,
            None,
        );
        self.explain(
            &[("base".into(), total, source_name.into())],
            total,
            None,
            Some(margin),
        );
        Ok("next")
    }

    fn storyteller_roll(&mut self, step: &Value, faces: &[i64]) -> Result<&'static str, String> {
        let difficulty = self.storyteller_number(step.get("difficulty"), 6)?;
        let extra = self.storyteller_number(step.get("extra"), 0)?.max(0);
        let again = storyteller_again(step.get("again"));
        let marginal = storyteller_or(step.get("marginal_at"), 1);
        let complete = storyteller_or(step.get("complete_at"), 3);
        let exceptional = storyteller_or(step.get("exceptional_at"), 5);
        let ones = step.get("cancel_ones").cloned().unwrap_or(Value::Null);
        let botch = step.get("botch").cloned().unwrap_or(Value::Null);
        let (outcome, detail) = crate::catalogues::storyteller_roll(
            faces,
            difficulty,
            again,
            optional_bool(&ones),
            optional_bool(&botch),
            marginal,
            complete,
            exceptional,
            extra,
        );
        let shown = detail
            .get("dice")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(i64_of).collect::<Vec<_>>())
            .unwrap_or_else(|| faces.to_vec());
        let mark = if outcome.level == "botch" {
            -1
        } else {
            outcome.total
        };
        let rules = json!({
            "difficulty": difficulty, "again": again, "ones_cancel": ones, "botch_on_ones": botch,
            "marginal_at": marginal, "complete_at": complete, "exceptional_at": exceptional,
            "instrument": "storyteller"
        });
        self.store_catalog(
            step,
            &shown,
            outcome.total,
            mark,
            &outcome.level,
            json!(outcome.success),
            "success",
            "successes",
            Some(rules),
            Some(detail),
        );
        Ok("next")
    }

    fn storyteller_number(&mut self, node: Option<&Value>, default: i64) -> Result<i64, String> {
        let Some(node) = node else {
            return Ok(default);
        };
        let value = if node.is_object() {
            self.eval(node)?
        } else {
            node.clone()
        };
        Ok(storyteller_or(Some(&value), default))
    }

    #[allow(clippy::too_many_arguments)]
    fn store_catalog(
        &mut self,
        step: &Value,
        faces: &[i64],
        total: i64,
        margin: i64,
        level: &str,
        extra: Value,
        extra_key: &str,
        mode: &str,
        rules: Option<Value>,
        detail: Option<Value>,
    ) {
        let name = step
            .get("as")
            .map(json_str)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "roll".into());
        let mut readings = readings_of(
            faces,
            Some(total),
            Some(margin),
            if level.is_empty() { None } else { Some(level) },
        );
        readings[extra_key] = extra;
        let source = format!(
            "{}:{}",
            self.top().map["id"].as_str().unwrap_or(""),
            self.key_of(self.stack.len() - 1)
        );
        let owner = self.top().map["actor"].clone();
        let mut cap = json!({
            "type": "roll", "faces": faces, "original": faces, "revisions": [],
            "readings": readings, "scope": step.get("scope").cloned().unwrap_or(json!("procedure")),
            "lifetime": step.get("lifetime").cloned().unwrap_or(json!("retained")),
            "visibility": step.get("visibility").cloned().unwrap_or(json!("public")),
            "owner": owner, "source": source, "level": level,
            "value": readings_of(faces, None, None, None).get("sum").cloned().unwrap_or(json!(0)),
            "bonus": 0, "mode": mode
        });
        if let Some(rules) = rules {
            cap["rules"] = rules;
        }
        if let Some(detail) = detail {
            cap["detail"] = detail;
        }
        self.top_mut().map["captures"][&name] = cap;
        self.top_mut().map["locals"][&name] = json!(total);
    }

    fn explain(
        &mut self,
        parts: &[(String, i64, String)],
        final_total: i64,
        against: Option<i64>,
        margin: Option<i64>,
    ) {
        let procedure = self.top().map["id"].as_str().unwrap_or("").to_string();
        let step = self.key_of(self.stack.len() - 1);
        let mut path = vec![];
        for (label, value, source) in parts {
            let shown = if label == "required" {
                format!("required {value}")
            } else if label == "base" {
                format!("base {value}")
            } else {
                format!("{label} {value:+}")
            };
            if !source.is_empty() {
                path.push(source.clone());
            }
            self.explanation.push(json!({
                "text": shown, "value": value, "source": if source.is_empty() { label } else { source },
                "procedure": procedure, "step": step
            }));
        }
        if let (Some(_against), Some(margin)) = (against, margin) {
            let text = if crate::resolution::succeeds(margin) {
                format!("succeeded by {margin}")
            } else {
                format!("failed by {}", margin.abs())
            };
            self.explanation.push(json!({
                "text": format!("final {final_total}, {text}"), "value": final_total,
                "source": path.join(" > "), "procedure": procedure, "step": step
            }));
        }
    }

    fn bind(
        &mut self,
        name: &str,
        value: Value,
        kind: &str,
        scope: &str,
        lifetime: &str,
        visibility: &str,
    ) {
        let owner = self.top().map["actor"].clone();
        self.top_mut().map["locals"][name] = value.clone();
        self.top_mut().map["locals_meta"][name] = json!({
            "type": kind, "scope": scope, "lifetime": lifetime, "visibility": visibility, "owner": owner, "value": value
        });
    }

    fn bind_outputs(&mut self) {
        let outputs_spec = self
            .top()
            .map
            .get("procedure")
            .and_then(|p| p.get("outputs"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut outputs = Obj::new();
        for out in outputs_spec {
            let Some(name) = out.get("name").and_then(Value::as_str) else {
                continue;
            };
            if let Some(original) = self.originals.get(name) {
                outputs.insert(name.into(), original.clone());
            } else if let Some(local) = self.top().map.get("locals").and_then(|m| m.get(name)) {
                outputs.insert(name.into(), local.clone());
            }
        }
        self.top_mut()
            .map
            .insert("outputs".into(), Value::Object(outputs));
    }

    fn take_outputs(&mut self, step: &Value, outputs: &Value) {
        let pairs: Vec<(String, Value)> = outputs
            .as_object()
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();
        if let Some(prefix) = step.get("as").and_then(Value::as_str) {
            for (key, value) in &pairs {
                self.bind(
                    &format!("{prefix}.{key}"),
                    value.clone(),
                    "number",
                    "procedure",
                    "temporary",
                    "public",
                );
            }
            if pairs.len() == 1 {
                self.bind(
                    prefix,
                    pairs[0].1.clone(),
                    "number",
                    "procedure",
                    "temporary",
                    "public",
                );
            }
        }
        for (key, value) in &pairs {
            // The return replaces a same-named local so the caller can read it.
            let kind = if value.is_boolean() {
                "boolean"
            } else {
                "number"
            };
            self.bind(key, value.clone(), kind, "procedure", "temporary", "public");
        }
    }

    fn eval(&mut self, node: &Value) -> Result<Value, String> {
        if node.is_null() {
            return Ok(Value::Null);
        }
        let Some(object) = node.as_object() else {
            return Ok(node.clone());
        };
        if object.contains_key("lit")
            && !object.contains_key("calc")
            && !object.contains_key("ref")
            && !object.contains_key("read")
        {
            return Ok(object["lit"].clone());
        }
        if let (Some(refer), Some(by)) =
            (object.get("ref").and_then(Value::as_str), object.get("by"))
        {
            let named = crate::sheet::entry_id(refer, &json_str(&self.eval(by)?));
            return self.resolve(&named);
        }
        if let Some(refer) = object.get("ref").and_then(Value::as_str) {
            if let Some(reading) = object.get("reading").and_then(Value::as_str) {
                let actor = self
                    .top()
                    .map
                    .get("actor")
                    .and_then(Value::as_str)
                    .unwrap_or("table")
                    .to_string();
                let at = match object.get("at") {
                    Some(node) if node.is_object() => Some(self.eval(node)?),
                    Some(node) => Some(node.clone()),
                    None => None,
                };
                if reading == "matching" {
                    let resource = refer
                        .strip_prefix("resource.")
                        .ok_or_else(|| "a matching reading needs a resource".to_string())?;
                    let want = as_i64(at.as_ref()).unwrap_or(0);
                    return Ok(json!(self.matching_count(resource, want)));
                }
                let live = self.live_doc();
                if let Some(zone) = refer.strip_prefix("aim.zone.") {
                    if reading != "icons" {
                        return Err("an opposed pile reading is icons".into());
                    }
                    let icon = at
                        .as_ref()
                        .and_then(Value::as_str)
                        .filter(|name| !name.is_empty())
                        .ok_or_else(|| "an icon reading needs the icon name".to_string())?;
                    let total =
                        crate::piles::opposing_icons(&live, &self.zones, &self.aim, zone, icon)?;
                    return Ok(json!(total));
                }
                return crate::piles::read_ref(
                    &live,
                    &Value::Object(self.zones.clone()),
                    &actor,
                    refer,
                    reading,
                    at.as_ref(),
                );
            }
            return self.resolve(refer);
        }
        if let Some(name) = object.get("read").and_then(Value::as_str) {
            let cap = self.capture(name.to_string())?;
            let at = match object.get("at") {
                Some(node) if node.is_object() => Some(self.eval(node)?),
                Some(node) => Some(node.clone()),
                None => None,
            };
            return Ok(reading(
                &cap,
                object
                    .get("reading")
                    .and_then(Value::as_str)
                    .unwrap_or("sum"),
                at.as_ref(),
            ));
        }
        if let Some(op) = object.get("calc").and_then(Value::as_str) {
            let mut args = vec![];
            for arg in object
                .get("of")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                args.push(self.eval(arg)?);
            }
            let round = object
                .get("round")
                .and_then(Value::as_str)
                .unwrap_or("floor");
            return calc(op, &args, round);
        }
        if let Some(inner) = object.get("not") {
            return Ok(json!(!self.truth_top(inner)?));
        }
        if let Some(parts) = object.get("all").and_then(Value::as_array) {
            for part in parts {
                if !self.truth_top(part)? {
                    return Ok(json!(false));
                }
            }
            return Ok(json!(true));
        }
        if let Some(parts) = object.get("any").and_then(Value::as_array) {
            for part in parts {
                if self.truth_top(part)? {
                    return Ok(json!(true));
                }
            }
            return Ok(json!(false));
        }
        if let Some(fact) = object.get("fact") {
            return Ok(json!(fact_known(&self.facts, fact)));
        }
        if object.contains_key("asked") {
            return Ok(json!(self.answered(node).len()));
        }
        if object.contains_key("pieces") {
            return Ok(json!(self.count_pieces(&object["pieces"])?));
        }
        if let Some(field) = object.get("item").and_then(Value::as_str) {
            return self.of_item(field);
        }
        if object.contains_key("event") {
            return self.of_event(node);
        }
        if object.contains_key("done") {
            return Ok(self.of_history(node));
        }
        if object.contains_key("pot") {
            return Ok(self.of_pot(node));
        }
        if object.contains_key("graded") {
            return Ok(json!(self.graded(node)));
        }
        if object.contains_key("picked") {
            return self.over_picked(node);
        }
        Ok(node.clone())
    }

    fn eval_maybe(&mut self, node: Option<&Value>) -> Result<Value, String> {
        match node {
            Some(value)
                if value.is_object()
                    && (value.get("lit").is_some()
                        || value.get("ref").is_some()
                        || value.get("read").is_some()
                        || value.get("calc").is_some()
                        || value.get("not").is_some()) =>
            {
                self.eval(value)
            }
            Some(value) => Ok(value.clone()),
            None => Ok(Value::Null),
        }
    }

    fn truth_top(&mut self, node: &Value) -> Result<bool, String> {
        self.truth_at(node)
    }

    fn truth(&mut self, frame: &Frame, node: &Value) -> Result<bool, String> {
        // Used before the frame is on the stack. Push a temporary view by evaluating against a copy.
        self.stack.push(frame.clone_frame());
        let result = self.truth_at(node);
        self.stack.pop();
        result
    }

    fn truth_at(&mut self, node: &Value) -> Result<bool, String> {
        if let Some(object) = node.as_object() {
            if let Some(below) = object.get("below").and_then(Value::as_object) {
                let track = below.get("track").map(json_str).unwrap_or_default();
                let than = if let Some(node) = below.get("than") {
                    if node.is_object() {
                        int_or_zero(&self.eval(node)?)
                    } else {
                        as_i64(Some(node)).unwrap_or(0)
                    }
                } else {
                    0
                };
                return Ok(self.event_track(&track) < than);
            }
            if let Some(guard) = object.get("journey") {
                return self.journey_guard(guard);
            }
            if object.contains_key("fact")
                && !object.contains_key("lit")
                && !object.contains_key("ref")
            {
                return Ok(fact_known(&self.facts, &object["fact"]));
            }
            if object.contains_key("not") && !object.contains_key("lit") {
                return Ok(!self.truth_at(&object["not"])?);
            }
            if let Some(parts) = object.get("all").and_then(Value::as_array) {
                for part in parts.clone() {
                    if !self.truth_at(&part)? {
                        return Ok(false);
                    }
                }
                return Ok(true);
            }
            if let Some(parts) = object.get("any").and_then(Value::as_array) {
                for part in parts.clone() {
                    if self.truth_at(&part)? {
                        return Ok(true);
                    }
                }
                return Ok(false);
            }
            if let Some(name) = object.get("after").and_then(Value::as_str) {
                return Ok(self
                    .done_procs
                    .iter()
                    .any(|item| item.as_str() == Some(name)));
            }
        }
        let value = self.eval(node)?;
        Ok(truthy_value(&value))
    }

    fn resolve(&mut self, refer: &str) -> Result<Value, String> {
        let frame = self.top();
        if let Some(name) = refer.strip_prefix("input.") {
            return Ok(frame
                .map
                .get("inputs")
                .and_then(|m| m.get(name))
                .cloned()
                .unwrap_or(Value::Null));
        }
        if let Some(name) = refer.strip_prefix("parent.") {
            let parent = frame
                .parent
                .and_then(|i| self.stack.get(i))
                .ok_or_else(|| format!("missing reference {refer}"))?;
            if let Some(value) = parent.map.get("captures").and_then(|m| m.get(name)) {
                return Ok(value.clone());
            }
            return Ok(parent
                .map
                .get("locals")
                .and_then(|m| m.get(name))
                .cloned()
                .unwrap_or(Value::Null));
        }
        if let Some(name) = refer.strip_prefix("aim.resource.") {
            let acting = frame.map["actor"].as_str().unwrap_or("table");
            let mut aim = self.aim.clone();
            if aim.is_empty() {
                // In a foe's turn, whoever it strikes faces that foe.
                let turn = self.stack.first().map(|root| root.map.get("locals"));
                let foe = turn
                    .flatten()
                    .and_then(|held| held["foe"].as_str())
                    .unwrap_or("");
                if foe != acting {
                    aim = foe.to_string();
                }
            }
            if aim.is_empty() || aim == acting {
                // A foe's own roll faces whoever it was called to strike.
                let callers = std::iter::successors(frame.parent, |at| self.stack.get(*at)?.parent);
                let mut callers =
                    callers.filter_map(|at| self.stack.get(at)?.map["actor"].as_str());
                match callers.find(|name| *name != acting) {
                    Some(struck) => aim = struck.to_string(),
                    None if aim.is_empty() => return Err(format!("missing reference {refer}")),
                    None => {}
                }
            }
            let name = name.to_string();
            return Ok(json!(self.amount(&name, &aim)?));
        }
        if let Some(name) = refer.strip_prefix("resource.") {
            let actor = frame
                .map
                .get("actor")
                .and_then(Value::as_str)
                .unwrap_or("table")
                .to_string();
            let name = name.to_string();
            return Ok(json!(self.amount(&name, &actor)?));
        }
        for (start, aimed) in [("derived.", false), ("aim.derived.", true)] {
            if let Some(name) = refer.strip_prefix(start) {
                let actor = frame.map["actor"].as_str().unwrap_or("table");
                let actor = if aimed { &self.aim } else { actor }.to_string();
                if actor.is_empty() {
                    return Err(format!("missing reference {refer}"));
                }
                return self.derived(name, &actor);
            }
        }
        if let Some(name) = refer.strip_prefix("condition.") {
            let actor = frame.map["actor"].as_str().unwrap_or("table");
            return Ok(json!(self.in_condition(name, actor)));
        }
        if let Some(name) = refer.strip_prefix("value.") {
            return self
                .profile
                .get(name)
                .cloned()
                .ok_or_else(|| format!("missing reference {refer}"));
        }
        if refer == crate::journeys::FOES_NEAR {
            let actor = frame.map["actor"].as_str().unwrap_or("table");
            let near = (self.book.as_deref())
                .map(|book| crate::journeys::state::foes_near(book, &self.journey, actor));
            return Ok(json!(near.unwrap_or(0)));
        }
        if refer.contains("seat.") || refer.starts_with("seats.") {
            let actor = frame.map["actor"].as_str().unwrap_or("table");
            if let Some(number) = crate::teams::read(&self.seating, refer, actor, &self.aim) {
                return Ok(json!(number));
            }
        }
        if refer.starts_with("turn.") {
            let actor = frame.map["actor"].as_str().unwrap_or("table");
            let now = crate::turns::now(&self.doc, &self.seating, &self.seats);
            if let Some(number) = now.and_then(|now| now.read(refer, actor)) {
                return Ok(json!(number));
            }
        }
        if let Some(name) = refer.strip_prefix("track.") {
            let actor = frame.map["actor"].as_str().unwrap_or("table");
            return Ok(json!(self.track(name, actor).1));
        }
        if let Some(value) = frame.map.get("locals").and_then(|m| m.get(refer)) {
            return Ok(value.clone());
        }
        if let Some(cap) = frame.map.get("captures").and_then(|m| m.get(refer)) {
            return Ok(cap
                .get("readings")
                .and_then(|r| r.get("sum"))
                .or_else(|| cap.get("value"))
                .cloned()
                .unwrap_or(Value::Null));
        }
        let parent_index = frame.parent;
        let declared = declares_parent_read(&frame.map, refer);
        if declared {
            if let Some(parent) = parent_index.and_then(|i| self.stack.get(i)) {
                if let Some(value) = parent.map.get("captures").and_then(|m| m.get(refer)) {
                    return Ok(value.clone());
                }
                if let Some(value) = parent.map.get("locals").and_then(|m| m.get(refer)) {
                    return Ok(value.clone());
                }
            }
        }
        Err(format!("missing reference {refer}"))
    }

    fn write_capture(&mut self, name: &str, cap: Value) -> Result<(), String> {
        let mut index = Some(self.stack.len() - 1);
        while let Some(i) = index {
            if self.stack[i]
                .map
                .get("captures")
                .and_then(|m| m.get(name))
                .is_some()
            {
                self.stack[i].map["captures"][name] = cap;
                return Ok(());
            }
            index = self.stack[i].parent;
        }
        Err(format!("missing reference {name}"))
    }

    fn capture(&self, name: String) -> Result<Value, String> {
        let mut index = Some(self.stack.len() - 1);
        let mut hopped = false;
        while let Some(i) = index {
            if let Some(cap) = self.stack[i].map.get("captures").and_then(|m| m.get(&name)) {
                return Ok(cap.clone());
            }
            if !hopped && !declares_parent_read(&self.stack[i].map, &name) {
                break;
            }
            hopped = true;
            index = self.stack[i].parent;
        }
        Err(format!("missing reference {name}"))
    }

    fn amount(&mut self, resource: &str, actor: &str) -> Result<i64, String> {
        self.ensure_actor(actor);
        self.readable(resource, actor)?;
        Ok(as_i64(self.values.get(&self.slot(resource, actor))).unwrap_or(0))
    }

    /// Refuse a number the sheet should give and does not. Only its own player learns which.
    fn readable(&self, resource: &str, actor: &str) -> Result<(), String> {
        let Some(reason) = self
            .unread
            .get(actor)
            .and_then(|rows| rows.get(resource))
            .and_then(Value::as_str)
        else {
            return Ok(());
        };
        if actor == self.aim {
            return Err("No available target".into());
        }
        let own = self.stack.first().and_then(|frame| frame.map.get("actor"));
        let shown = self
            .balance(resource)
            .and_then(|meta| meta.get("visibility"));
        if own.and_then(Value::as_str) == Some(actor) && shown.and_then(Value::as_str) != Some("gm")
        {
            return Err(reason.into());
        }
        Err("A character sheet is missing a number this needs".into())
    }

    fn seed_scene_actors(&mut self) {
        let mut names = self.seats.clone();
        if !self.aim.is_empty() {
            names.push(self.aim.clone());
        }
        if let Some(zones) = self.doc.get("zones").and_then(Value::as_array) {
            for zone in zones {
                if let Some(starts) = zone.get("starts").and_then(Value::as_object) {
                    names.extend(starts.keys().cloned());
                }
            }
        }
        names.sort();
        names.dedup();
        for name in names {
            if !name.is_empty() {
                crate::piles::seed_personal(&self.doc, &mut self.zones, &name);
            }
        }
    }

    fn ensure_actor(&mut self, actor: &str) {
        self.seed_dice(actor);
        crate::staged::pool(&self.doc, &mut self.pool, actor);
        crate::staged::blows(&self.doc, &mut self.blows, actor);
        crate::piles::seed_personal(&self.doc, &mut self.zones, actor);
        let resources = self.resources.clone();
        for (rid, meta) in resources {
            if meta
                .get("owner")
                .and_then(Value::as_str)
                .unwrap_or("personal")
                == "personal"
                && meta["each"] != true
            {
                if self
                    .unread
                    .get(actor)
                    .is_some_and(|rows| rows.get(&rid).is_some())
                {
                    continue;
                }
                let key = py_key(&[json!(actor), json!(rid)]);
                self.values
                    .entry(key)
                    .or_insert_with(|| json!(as_i64(meta.get("initial")).unwrap_or(0)));
            }
        }
        let tracks = self.tracks.clone();
        for (tid, meta) in tracks {
            if meta.get("owner").and_then(Value::as_str) == Some("personal") {
                let key = py_key(&crate::offers::track_slot(&meta, &tid, actor));
                self.values
                    .entry(key)
                    .or_insert_with(|| json!(as_i64(meta.get("initial")).unwrap_or(0)));
            }
        }
    }

    fn event_track(&self, track: &str) -> i64 {
        let actor = self
            .stack
            .last()
            .and_then(|frame| frame.map.get("actor"))
            .and_then(Value::as_str)
            .unwrap_or("table");
        self.track(track, actor).1
    }

    /// What the rules say of a balance, or of the table one number belongs to.
    fn balance(&self, id: &str) -> Option<&Value> {
        crate::sheet::balance_of(|id| self.resources.get(id), id)
    }

    fn slot(&self, resource: &str, actor: &str) -> String {
        let owner = self
            .balance(resource)
            .and_then(|m| m.get("owner"))
            .and_then(Value::as_str)
            .unwrap_or("personal");
        let keeper =
            crate::journeys::state::keeper(self.book.as_deref(), Some(&self.journey), owner, actor);
        py_key(&[json!(keeper), json!(resource)])
    }

    fn track(&self, id: &str, actor: &str) -> (Vec<Value>, i64) {
        let meta = self.tracks.get(id).unwrap_or(&Value::Null);
        let slot = crate::offers::track_slot(meta, id, actor);
        let current = as_i64(self.values.get(&py_key(&slot))).unwrap_or_else(|| {
            if slot.len() == 3 {
                as_i64(meta.get("initial")).unwrap_or(0)
            } else {
                0
            }
        });
        (slot, current)
    }

    fn adjust_top(
        &mut self,
        resource: &str,
        actor: &str,
        delta: i64,
        group: &str,
        committed: bool,
        source: Option<&str>,
    ) -> Result<(), String> {
        let frame_id = self.top().map["id"].as_str().unwrap_or("").to_string();
        let frame_actor = self.top().map["actor"]
            .as_str()
            .unwrap_or("table")
            .to_string();
        self.adjust_with(
            resource,
            actor,
            delta,
            group,
            committed,
            source,
            &frame_id,
            &frame_actor,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn adjust(
        &mut self,
        frame: &Frame,
        resource: &str,
        actor: &str,
        delta: i64,
        group: &str,
        committed: bool,
        source: Option<&str>,
    ) -> Result<(), String> {
        let frame_id = frame
            .map
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let frame_actor = frame
            .map
            .get("actor")
            .and_then(Value::as_str)
            .unwrap_or("table")
            .to_string();
        self.adjust_with(
            resource,
            actor,
            delta,
            group,
            committed,
            source,
            &frame_id,
            &frame_actor,
        )
    }

    /// A lasting effect reaches a personal balance only on the seat it belongs to.
    fn another_seats_balance(&self, effect: &Value, resource: &str, actor: &str) -> bool {
        let meta = self.balance(resource).unwrap_or(&Value::Null);
        let personal = meta["owner"].as_str().unwrap_or("personal") == "personal";
        let owner = effect["owner"].as_str().unwrap_or("");
        personal && meta["other_write"] != json!(true) && !owner.is_empty() && owner != actor
    }

    #[allow(clippy::too_many_arguments)]
    fn adjust_with(
        &mut self,
        resource: &str,
        actor: &str,
        mut delta: i64,
        group: &str,
        committed: bool,
        source: Option<&str>,
        frame_id: &str,
        frame_actor: &str,
    ) -> Result<(), String> {
        if self.balance(resource).is_none() {
            return Err(format!("missing reference {resource}"));
        }
        self.ensure_actor(actor);
        self.readable(resource, actor)?;
        if !self.in_listen {
            let effects = self.effects.clone();
            for effect in effects {
                if effect.get("listen").and_then(Value::as_str) != Some("adjust") {
                    continue;
                }
                if let Some(watched) = effect.get("resource").and_then(Value::as_str) {
                    if watched != resource {
                        continue;
                    }
                }
                if !self.effect_live(&effect) {
                    continue;
                }
                if self.another_seats_balance(&effect, resource, actor) {
                    continue;
                }
                // Priority decides the order, so a replacement drops only what came before it.
                if let Some(value) = as_i64(effect.get("replace")) {
                    delta = value;
                }
                delta = delta
                    .checked_add(as_i64(effect.get("add")).unwrap_or(0))
                    .ok_or("Balance overflow")?;
            }
        }
        let key = self.slot(resource, actor);
        let before = as_i64(self.values.get(&key)).unwrap_or(0);
        let meta = self.balance(resource).cloned().unwrap_or(Value::Null);
        let raw = before.checked_add(delta).ok_or("Balance overflow")?;
        let after = clamp(
            raw,
            as_i64(meta.get("min")).unwrap_or(0),
            meta.get("max").and_then(i64_of),
        );
        let applied = after.checked_sub(before).ok_or("Balance overflow")?;
        self.values.insert(key.clone(), json!(after));
        let label = source.unwrap_or(&format!("{frame_id}:adjust")).to_string();
        self.record(
            &label,
            group,
            committed,
            Value::Array(vec![
                json!(self.slot_parts(resource, actor).0),
                json!(self.slot_parts(resource, actor).1),
            ]),
            before,
            after,
        );
        self.listen_gain(resource, actor, applied, frame_actor);
        self.check_events();
        Ok(())
    }

    fn slot_parts(&self, resource: &str, actor: &str) -> (String, String) {
        let owner = self
            .balance(resource)
            .and_then(|m| m.get("owner"))
            .and_then(Value::as_str)
            .unwrap_or("personal");
        let keeper =
            crate::journeys::state::keeper(self.book.as_deref(), Some(&self.journey), owner, actor);
        (keeper, resource.into())
    }

    fn record(
        &mut self,
        source: &str,
        group: &str,
        committed: bool,
        key: Value,
        before: i64,
        after: i64,
    ) {
        if before == after {
            return;
        }
        self.mutations.push(json!({
            "source": source, "group": group, "committed": committed, "key": key,
            "before": before, "after": after, "refunded": false
        }));
    }

    fn listen_gain(&mut self, resource: &str, actor: &str, delta: i64, frame_actor: &str) {
        if delta <= 0 || self.in_listen {
            return;
        }
        self.in_listen = true;
        let effects = self.effects.clone();
        for effect in effects {
            if effect.get("listen").and_then(Value::as_str) != Some("gain")
                || !truthy(effect.get("when_other"))
            {
                continue;
            }
            if let Some(watched) = effect.get("resource").and_then(Value::as_str) {
                if watched != resource {
                    continue;
                }
            }
            let owner = effect
                .get("owner")
                .and_then(Value::as_str)
                .unwrap_or(frame_actor)
                .to_string();
            if owner == actor {
                continue;
            }
            if !self.effect_live(&effect) {
                continue;
            }
            let add = as_i64(effect.get("add")).unwrap_or(1);
            let source = effect
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("effect")
                .to_string();
            let _ = self.adjust_with(
                resource,
                &owner,
                add,
                "effect",
                true,
                Some(&source),
                frame_actor,
                frame_actor,
            );
        }
        self.in_listen = false;
    }

    fn tick(&mut self) {
        let mut effects = Vec::new();
        for mut effect in std::mem::take(&mut self.effects) {
            if effect.get("rounds").is_none_or(Value::is_null) {
                effects.push(effect);
                continue;
            }
            let left = as_i64(effect.get("rounds")).unwrap_or(0) - 1;
            if let Some(map) = effect.as_object_mut() {
                map.insert("rounds".into(), json!(left));
            }
            if left <= 0 {
                if let Some(map) = effect.as_object_mut() {
                    map.insert("expired".into(), json!(true));
                }
                let expire = effect.get("on_expire").cloned().unwrap_or(Value::Null);
                if let Some(clock) = expire.get("clock").filter(|clock| {
                    !clock.is_null() && clock.as_str().is_none_or(|text| !text.is_empty())
                }) {
                    self.events.push(json!({
                        "id": "clock",
                        "for": "world",
                        "payload": {
                            "clock": clock,
                            "advance": as_i64(expire.get("advance")).unwrap_or(1),
                        },
                        "source": effect.get("id").cloned().unwrap_or(Value::Null),
                    }));
                }
            } else {
                effects.push(effect);
            }
        }
        self.effects = effects;
        let mut conditions = Vec::new();
        for mut row in std::mem::take(&mut self.conditions) {
            let Some(span) = duration_span(&row) else {
                conditions.push(row);
                continue;
            };
            let left = as_i64(row.get("duration").and_then(|d| d.get(&span))).unwrap_or(0) - 1;
            if let Some(duration) = row.get_mut("duration").and_then(Value::as_object_mut) {
                duration.insert(span, json!(left));
            }
            if left <= 0 {
                let cid = row.get("id").cloned().unwrap_or(Value::Null);
                self.events.push(json!({
                    "id": "condition_expired",
                    "for": "world",
                    "payload": {"id": cid, "owner": row.get("owner").cloned().unwrap_or(Value::Null)},
                    "source": cid,
                    "expired": cid,
                }));
            } else {
                conditions.push(row);
            }
        }
        self.conditions = conditions;
    }

    fn effect_live(&self, effect: &Value) -> bool {
        if let Some(guard) = effect.get("while").and_then(Value::as_object) {
            if let Some(zone) = guard.get("zone").and_then(Value::as_str) {
                let pile = self.zones.get(zone).and_then(Value::as_array);
                if let Some(need) = guard.get("has").map(json_str).filter(|s| !s.is_empty()) {
                    if !pile.into_iter().flatten().any(|item| card_id(item) == need) {
                        return false;
                    }
                }
            }
        }
        if let Some(rounds) = effect.get("rounds").and_then(i64_of) {
            if rounds <= 0 {
                return false;
            }
        }
        !truthy(effect.get("expired"))
    }

    fn check_events(&mut self) {
        let events = arr(&self.doc, "events")
            .into_iter()
            .cloned()
            .collect::<Vec<_>>();
        for event in events {
            let id = event.get("id").cloned().unwrap_or(Value::Null);
            if self.fired.iter().any(|item| item == &id) {
                continue;
            }
            if self.event_on(event.get("when").unwrap_or(&json!({}))) {
                self.fired.push(id.clone());
                self.events.push(json!({"id": id, "for": event.get("for").cloned().unwrap_or(json!("narrative")), "payload": {}, "source": "event"}));
            }
        }
        if self.ended.is_null() {
            let ends = arr(&self.doc, "ends")
                .into_iter()
                .cloned()
                .collect::<Vec<_>>();
            for ending in ends {
                if !self.ended.is_null() {
                    break;
                }
                if self.event_on(ending.get("when").unwrap_or(&json!({}))) {
                    self.ended = ending
                        .get("outcome")
                        .cloned()
                        .filter(|v| !v.is_null())
                        .unwrap_or_else(|| ending.get("id").cloned().unwrap_or(Value::Null));
                    self.events
                        .push(json!({"id": self.ended, "for": "scenario", "payload": {}}));
                }
            }
        }
    }

    fn event_on(&self, when: &Value) -> bool {
        let Some(when) = when.as_object() else {
            return false;
        };
        if when.is_empty() {
            return false;
        }
        if let (Some(track), Some(at)) = (when.get("track").and_then(Value::as_str), when.get("at"))
        {
            if !at.is_boolean() {
                if let Some(mark) = as_i64(Some(at)) {
                    return self.event_track(track) >= mark;
                }
            }
        }
        if let (Some(track), Some(below)) = (
            when.get("track").and_then(Value::as_str),
            when.get("below").and_then(i64_of),
        ) {
            return self.event_track(track) < below;
        }
        if truthy(when.get("at_max")) {
            if let Some(track) = when.get("track").and_then(Value::as_str) {
                let max = as_i64(self.tracks.get(track).and_then(|m| m.get("max"))).unwrap_or(0);
                return self.event_track(track) >= max;
            }
        }
        if truthy(when.get("reveal")) {
            return self.revealed;
        }
        if let Some(resource) = when.get("resource").and_then(Value::as_str) {
            if truthy(when.get("at_min")) {
                let minimum =
                    as_i64(self.resources.get(resource).and_then(|m| m.get("min"))).unwrap_or(0);
                return self.values.iter().any(|(key, value)| {
                    serde_json::from_str::<Vec<Value>>(key)
                        .ok()
                        .filter(|parts| parts.len() == 2 && parts[1].as_str() == Some(resource))
                        .is_some()
                        && as_i64(Some(value)).unwrap_or(0) <= minimum
                });
            }
        }
        false
    }

    fn target_actor(&mut self, target: Option<&Value>) -> Result<String, String> {
        match target {
            None | Some(Value::Null) => Ok(self.top().map["actor"]
                .as_str()
                .unwrap_or("table")
                .to_string()),
            Some(value) if value.as_str() == Some("self") => Ok(self.top().map["actor"]
                .as_str()
                .unwrap_or("table")
                .to_string()),
            Some(value) if value.is_object() => Ok(json_str(&self.eval(value)?)),
            Some(value) => Ok(json_str(value)),
        }
    }

    /// Pause until this seat plays the named procedure or passes.
    /// An action is not a window: it pays when the step runs.
    fn pause_window(&mut self, step: &Value, key: &str, window: &str) {
        let authored = step
            .get("prompt")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string);
        let prompt = authored.unwrap_or_else(|| match window {
            "before" => "Play before this step or pass.".into(),
            "after" => "Play after this step or pass.".into(),
            _ => String::new(),
        });
        let mut pause = json!({
            "kind": "waiting_reaction",
            "procedure": step.get("procedure").cloned().unwrap_or(Value::Null),
            "prompt": prompt,
            "key": key,
            "optional": truthy(step.get("optional")) || is_timing_window(Some(window))
        });
        let offer_step = if is_timing_window(Some(window)) {
            pause["window"] = json!(window);
            pause["options"] = json!([
                {"id": "play", "label": "Play"},
                {"id": "pass", "label": "Pass"}
            ]);
            json!({
                "options": [
                    {"id": "play", "label": "Play"},
                    {"id": "pass", "label": "Pass"}
                ]
            })
        } else {
            step.clone()
        };
        self.pause = self.offer(&offer_step, pause);
    }

    fn pause_choice(&mut self, step: &Value, key: &str) {
        let seats = simultaneous_seats(step);
        let kind = if step.get("participant").is_some() && seats.len() < 2 {
            "waiting_participant"
        } else {
            "waiting_choice"
        };
        let mut pause = json!({
            "kind": kind, "options": step.get("options").cloned().unwrap_or(json!([])),
            "prompt": step.get("prompt").cloned().unwrap_or(json!("")),
            "procedure": self.top().map["id"].clone(),
            "participant": step.get("participant").cloned().unwrap_or(Value::Null),
            "key": key
        });
        if crate::questions::together(step) {
            pause["participants"] = json!(seats);
            if step["chosen"] == true {
                pause["chosen"] = json!(true);
            }
            pause["answers"] = json!({});
            pause["prompt"] = step
                .get("prompt")
                .cloned()
                .filter(|value| value.as_str().is_some_and(|text| !text.is_empty()))
                .unwrap_or_else(|| json!("Choose at the same time."));
        }
        if let Some(most) = step.get("write") {
            pause["write"] = most.clone();
        }
        if step["tell"].is_object() {
            pause["tell"] = json!(true);
        }
        if step.get("external").map(|v| v.is_object()).unwrap_or(false) {
            pause["external"] = step["external"].clone();
            pause["type"] = step.get("type").cloned().unwrap_or(Value::Null);
        }
        if self.answers_another() && !crate::questions::together(step) {
            pause["asked"] = self.top().map["actor"].clone();
        }
        self.pause = self.offer(step, pause);
        self.top_mut().map.insert("waiting_key".into(), json!(key));
    }

    fn resume_simultaneous(&mut self, choice: Value) -> Result<Value, String> {
        let pause = self.pause.clone();
        let seats = pause
            .get("participants")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let seat = choice
            .get("actor")
            .or_else(|| choice.get("seat"))
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| "Wrong seat".to_string())?
            .to_string();
        if !seats.iter().any(|row| row.as_str() == Some(seat.as_str())) {
            return Err("Wrong seat".into());
        }
        let mut answers = pause
            .get("answers")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if answers.contains_key(&seat) {
            return Err("That seat already answered".into());
        }
        let picked = choice_value(
            &json!({"options": pause.get("options").cloned().unwrap_or(json!([]))}),
            &choice,
        );
        if picked.is_null() {
            return Err("Unknown option".into());
        }
        // A rule chose these seats, and later steps look for the answer by its id.
        let picked = match pause["chosen"] == true {
            true => choice.get("option").cloned().unwrap_or(picked),
            false => picked,
        };
        answers.insert(seat, picked);
        let mut held = pause;
        held["answers"] = Value::Object(answers);
        self.settle_together(held)
    }

    fn offer(&mut self, step: &Value, mut pause: Value) -> Value {
        self.prompt_epoch += 1;
        let mut handles = vec![];
        for option in step
            .get("options")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(id) = option.get("id").filter(|v| truthy(Some(v))) {
                handles.push(json_str(id));
            } else if truthy(Some(option)) {
                handles.push(json_str(option));
            }
        }
        if let Some(proc) = step.get("procedure").filter(|v| truthy(Some(v))) {
            handles.push(json_str(proc));
        }
        if truthy(step.get("optional")) {
            handles.push("pass".into());
        }
        pause["decision_id"] = json!(format!(
            "d-{}",
            pause.get("key").map(json_str).unwrap_or_default()
        ));
        pause["prompt_epoch"] = json!(self.prompt_epoch);
        let actor = self
            .top()
            .map
            .get("actor")
            .map(json_str)
            .unwrap_or_default();
        pause["recipient"] = json!(step
            .get("participant")
            .map(json_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(actor));
        pause["handles"] = json!(handles);
        let frame = &self.top().map;
        if frame
            .get("began")
            .is_some_and(|began| *began != frame["actor"])
            && !crate::questions::together(&pause)
        {
            // The steps run for another seat, which cannot call the action off.
            pause["asked"] = frame["actor"].clone();
        }
        pause
    }

    fn touch_token(&mut self, token: &Value, change: impl Fn(&mut Value)) {
        let want = card_id(token);
        let mut updated = None;
        for pile in self.zones.values_mut() {
            if let Some(items) = pile.as_array_mut() {
                for item in items.iter_mut() {
                    if updated.is_none() && card_id(item) == want {
                        change(item);
                        updated = Some(item.clone());
                    }
                }
            }
        }
        let Some(updated) = updated else { return };
        for frame in &mut self.stack {
            for key in ["locals", "locals_meta", "captures"] {
                let Some(map) = frame.map.get_mut(key).and_then(Value::as_object_mut) else {
                    continue;
                };
                for value in map.values_mut() {
                    let target = if key == "locals" {
                        Some(value)
                    } else {
                        value.get_mut("value")
                    };
                    if let Some(target) = target {
                        if target.is_object() && card_id(target) == want {
                            *target = updated.clone();
                        }
                    }
                }
            }
        }
    }

    fn draw_bonus(&self, count: i64) -> i64 {
        let extra: i64 = self
            .effects
            .iter()
            .filter(|effect| {
                effect.get("listen").and_then(Value::as_str) == Some("draw")
                    && self.effect_live(effect)
            })
            .map(|effect| as_i64(effect.get("add")).unwrap_or(0))
            .sum();
        (count + extra).max(0)
    }

    fn shuffle_into(&mut self, source: &str, dest: &str) {
        let mut pile = self
            .zones
            .get(source)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        self.zones.insert(source.into(), json!([]));
        for index in (1..pile.len()).rev() {
            let swap = self.rng.index(index as i64 + 1) as usize;
            pile.swap(index, swap);
        }
        self.zones
            .entry(dest.to_string())
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .unwrap()
            .extend(pile);
    }

    fn record_zone(&mut self, source: &str, dest: &str, card: &Value) {
        let id = self.top().map["id"].as_str().unwrap_or("");
        self.mutations.push(json!({
            "source": format!("{id}:move"), "group": "staged", "committed": false,
            "key": ["zone", source, dest], "before": card_id(card), "after": dest,
            "refunded": false, "card": card, "zone_from": source
        }));
        if self.book.is_some() {
            let actor = self.top().map["actor"].as_str().unwrap_or("").to_string();
            self.entered.push((dest.into(), card_id(card), actor));
        }
    }

    fn line(&mut self, frame: &Frame, kind: &str, text: &str) {
        let step = if frame.map.get("seq").map(|v| !v.is_null()).unwrap_or(false) {
            key_from(frame)
        } else {
            String::new()
        };
        self.trace.push(json!({"procedure": frame.map.get("id").cloned().unwrap_or(Value::Null), "kind": kind, "text": text, "step": step}));
    }

    fn line_top(&mut self, kind: &str, text: &str) {
        let step = self.key_of(self.stack.len() - 1);
        let procedure = self.top().map.get("id").cloned().unwrap_or(Value::Null);
        self.trace
            .push(json!({"procedure": procedure, "kind": kind, "text": text, "step": step}));
    }

    fn key_of(&self, index: usize) -> String {
        key_from(&self.stack[index])
    }

    fn mem_phase(&mut self, key: &str) -> String {
        self.mem_slot(key);
        self.top().map["mem"][key]
            .get("phase")
            .and_then(Value::as_str)
            .unwrap_or("ready")
            .to_string()
    }
    fn mem_get(&self, key: &str, field: &str) -> Option<&Value> {
        self.top()
            .map
            .get("mem")
            .and_then(|m| m.get(key))
            .and_then(|slot| slot.get(field))
    }
    fn mem_set(&mut self, key: &str, field: &str, value: Value) {
        self.mem_slot(key);
        self.top_mut().map["mem"][key][field] = value;
    }
    fn mem_remove(&mut self, key: &str, field: &str) {
        if let Some(slot) = self
            .top_mut()
            .map
            .get_mut("mem")
            .and_then(|m| m.get_mut(key))
            .and_then(Value::as_object_mut)
        {
            slot.remove(field);
        }
    }
    fn mem_slot(&mut self, key: &str) {
        let mem = self.top_mut().map.entry("mem").or_insert_with(|| json!({}));
        mem.as_object_mut()
            .unwrap()
            .entry(key.to_string())
            .or_insert_with(|| json!({"phase": "ready"}));
    }

    fn pop_seq(&mut self) {
        self.top_mut().map["seq"].as_array_mut().unwrap().pop();
    }
    fn bump_ip(&mut self) {
        let seq = self
            .top_mut()
            .map
            .get_mut("seq")
            .and_then(Value::as_array_mut);
        if let Some(seq) = seq {
            if let Some(last) = seq.last_mut() {
                let ip = as_i64(last.get("ip")).unwrap_or(0) + 1;
                last["ip"] = json!(ip);
            }
        }
    }

    fn close_top(&mut self) -> Frame {
        let frame = self.stack.pop().unwrap();
        let mut entry = json!({
            "locals_meta": frame.map.get("locals_meta").cloned().unwrap_or(json!({})),
            "outputs": frame.map.get("outputs").cloned().unwrap_or(json!({}))
        });
        if frame.parent.is_some() {
            if let Some(captures) = frame.map.get("captures").and_then(Value::as_object) {
                if !captures.is_empty() {
                    entry["captures"] = Value::Object(captures.clone());
                }
            }
        }
        self.projection.push(entry);
        let mark = self.projection.len();
        let id = frame.map.get("id").map(json_str).unwrap_or_default();
        let kept = frame
            .map
            .get("captures")
            .and_then(Value::as_object)
            .cloned();
        if let Some(parent) = frame.parent.and_then(|i| self.stack.get_mut(i)) {
            if let Some(captures) = kept {
                let dest = parent
                    .map
                    .entry("captures")
                    .or_insert_with(|| json!({}))
                    .as_object_mut()
                    .unwrap();
                for (name, cap) in captures {
                    dest.entry(name.clone()).or_insert_with(|| cap.clone());
                    dest.insert(format!("{id}.{name}.{mark}"), cap);
                }
            }
            if let Some(key) = parent
                .map
                .get("waiting_call")
                .and_then(Value::as_str)
                .map(str::to_string)
            {
                if parent.map.get("mem").and_then(|m| m.get(&key)).is_some() {
                    let outputs = frame.map.get("outputs").cloned().unwrap_or(json!({}));
                    parent.map["mem"][&key]["outputs"] = outputs;
                    parent.map.insert("waiting_call".into(), Value::Null);
                }
            }
        }
        frame
    }

    fn snapshot(&self) -> Value {
        json!({"values": self.values, "rng": self.rng.to_value()})
    }

    fn result(&self, frame: &Frame) -> Value {
        let mut status = if self.pause.is_object() {
            self.pause
                .get("kind")
                .map(json_str)
                .unwrap_or_else(|| "completed".into())
        } else {
            frame
                .map
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("completed")
                .to_string()
        };
        if status == "running" {
            status = "completed".into();
        }
        let actor = frame
            .map
            .get("actor")
            .and_then(Value::as_str)
            .unwrap_or("table");
        let mut zones = self.zones.clone();
        for zone in crate::piles::zone_ids(&self.doc) {
            let key = crate::piles::stored_key(&self.doc, &self.zones, &zone, actor);
            if key != zone {
                if let Some(pile) = self.zones.get(&key).cloned() {
                    zones.insert(zone, pile);
                }
            }
        }
        let mut result = json!({
            "status": status,
            "reason": frame.map.get("reason").cloned().unwrap_or(json!("")),
            "outputs": frame.map.get("outputs").cloned().unwrap_or(json!({})),
            "trace": self.trace,
            "explanation": self.explanation,
            "events": self.events,
            "mutations": self.mutations,
            "captures": public_captures(self, frame),
            "spent": self.spent,
            "ended": self.ended,
            "unlocked": self.unlocked,
            "conditions": self.conditions,
            "zones": zones,
            "waiting": if self.pause.is_null() { Value::Null } else { self.pause.clone() },
            "session": self.to_session(),
            "values": self.values
        });
        if let Some(settled) = &self.settled {
            result["settled"] = settled.clone();
        }
        if !self.rolled.is_empty() {
            result["rolled"] = json!(self.rolled);
        }
        if !self.originals.is_empty() {
            result["originals"] = Value::Object(self.originals.clone());
        }
        result
    }

    fn to_session(&self) -> Value {
        let mut frames = vec![];
        for frame in &self.stack {
            let mut item = frame.map.clone();
            if let Some(id) = frame
                .map
                .get("procedure")
                .and_then(|p| p.get("id"))
                .cloned()
            {
                item.insert("procedure".into(), id);
            }
            item.insert("parent".into(), json!(frame.parent.is_some()));
            frames.push(Value::Object(item));
        }
        let mut session = json!({
            "revision": self.revision,
            "document": self.doc,
            "seed_state": self.rng.to_value(),
            "force": self.force,
            "queue": self.queue,
            "stepping": self.stepping,
            "values": self.values,
            "facts": self.facts,
            "zones": self.zones,
            "effects": self.effects,
            "conditions": self.conditions,
            "mutations": self.mutations,
            "events": self.events,
            "fired": self.fired,
            "trace": self.trace,
            "explanation": self.explanation,
            "done_procs": self.done_procs,
            "unlocked": self.unlocked,
            "ended": self.ended,
            "spent": self.spent,
            "applied": self.applied,
            "pause": if self.pause.is_null() { Value::Null } else { self.pause.clone() },
            "revealed": self.revealed,
            "frames": frames,
            "projection": self.projection,
            "tape": self.tape,
            "prompt_epoch": self.prompt_epoch,
            "snapshots": self.snapshots
        });
        if self.external_roller {
            session["external_roller"] = json!(true);
        }
        if let Some(notes) = &self.watch {
            session["watch"] = json!(notes);
        }
        if !self.dice.is_empty() {
            session["dice"] = json!(self.dice);
        }
        if !self.pool.is_empty() {
            session["pool"] = json!(self.pool);
        }
        if !self.blows.is_empty() {
            session["blows"] = json!(self.blows);
        }
        if !self.wounds.is_empty() {
            session["wounds"] = json!(self.wounds);
        }
        if !self.aim.is_empty() {
            session["aim"] = json!(self.aim);
        }
        if !self.unread.is_empty() {
            session["unread"] = json!(self.unread);
        }
        if !self.seats.is_empty() {
            session["seats"] = json!(self.seats);
        }
        if !self.seating.is_null() {
            session["seating"] = self.seating.clone();
        }
        if !self.boards.is_null() {
            session["boards"] = self.boards.clone();
        }
        if !self.scorebook.is_null() {
            session[crate::scoring::KEPT] = self.scorebook.clone();
        }
        if !self.sealed.is_empty() {
            session["sealed"] = json!(self.sealed);
        }
        if !self.observed.is_empty() {
            session["observed"] = json!(self.observed);
        }
        if !self.pushed.is_empty() {
            session["pushed"] = json!(self.pushed);
        }
        if !self.drawings.is_empty() {
            session["drawings"] = json!(self.drawings);
        }
        if !self.physical.is_empty() {
            session["physical"] = json!(self.physical);
        }
        if !self.signals.is_empty() {
            session["signals"] = json!(self.signals);
        }
        if json!(self.cards) != crate::piles::seed_cards(&self.doc) {
            session["cards"] = json!(self.cards);
        }
        if self.book.is_some() {
            session["journey"] = self.journey_value();
        }
        session
    }

    fn top(&self) -> &Frame {
        self.stack.last().unwrap()
    }
    fn top_mut(&mut self) -> &mut Frame {
        self.stack.last_mut().unwrap()
    }

    /// Drop an open reaction or timing window. The steps after the pause have
    /// not run, so the balances at the pause are the balances that remain.
    fn cancel_window(&mut self, choice: &Value) -> Result<Value, String> {
        let pause = self.pause.clone();
        if pause.get("kind").and_then(Value::as_str) != Some("waiting_reaction") {
            return Err("This choice stays open until it is answered".into());
        }
        if let Some(seat) = choice
            .get("actor")
            .or_else(|| choice.get("seat"))
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
        {
            let recipient = pause.get("recipient").and_then(Value::as_str).unwrap_or("");
            if !recipient.is_empty() && seat != recipient {
                return Err("Wrong seat".into());
            }
        }
        self.stack.clear();
        self.pause = Value::Null;
        self.trace.clear();
        self.events.clear();
        self.explanation.clear();
        self.mutations.clear();
        let mut map = Obj::new();
        map.insert("status".into(), json!("cancelled"));
        map.insert("reason".into(), json!("Cancelled"));
        map.insert("outputs".into(), json!({}));
        map.insert("captures".into(), json!({}));
        map.insert("id".into(), json!(""));
        Ok(self.result(&Frame { map, parent: None }))
    }
}

impl Frame {
    fn clone_frame(&self) -> Frame {
        Frame {
            map: self.map.clone(),
            parent: self.parent,
        }
    }
}

fn public_captures(runner: &Runner, frame: &Frame) -> Value {
    let mut captures = Obj::new();
    let mut current = Some(frame);
    let mut via_stack: Option<usize> = None;
    loop {
        let map = if let Some(frame) = current {
            &frame.map
        } else if let Some(index) = via_stack {
            &runner.stack[index].map
        } else {
            break;
        };
        if let Some(found) = map.get("captures").and_then(Value::as_object) {
            for (name, cap) in found {
                captures.entry(name.clone()).or_insert_with(|| {
                    json!({
                        "type": cap.get("type").cloned().unwrap_or(Value::Null),
                        "faces": cap.get("faces").cloned().unwrap_or(json!([])),
                        "original": cap.get("original").cloned().unwrap_or(Value::Null),
                        "revisions": cap.get("revisions").cloned().unwrap_or(json!([])),
                        "readings": cap.get("readings").cloned().unwrap_or(json!({})),
                        "level": cap.get("level").cloned().unwrap_or(Value::Null),
                        "scope": cap.get("scope").cloned().unwrap_or(Value::Null),
                        "lifetime": cap.get("lifetime").cloned().unwrap_or(Value::Null),
                        "visibility": cap.get("visibility").cloned().unwrap_or(Value::Null),
                        "owner": cap.get("owner").cloned().unwrap_or(Value::Null),
                        "source": cap.get("source").cloned().unwrap_or(Value::Null),
                        "detail": cap.get("detail").cloned().unwrap_or(Value::Null),
                        "rules": cap.get("rules").cloned().unwrap_or(Value::Null)
                    })
                });
            }
        }
        if current.is_some() {
            via_stack = frame.parent.filter(|index| *index < runner.stack.len());
            current = None;
            if via_stack.is_none() {
                break;
            }
        } else {
            via_stack = via_stack.and_then(|index| runner.stack.get(index).and_then(|f| f.parent));
        }
    }
    Value::Object(captures)
}

fn bind_difficulty(params: &mut Map<String, Value>, bound: i64) -> bool {
    for key in ["dc", "difficulty", "ac", "target"] {
        if params.contains_key(key) {
            params.insert(key.into(), json!(bound));
            return true;
        }
    }
    false
}

fn storyteller_or(value: Option<&Value>, default: i64) -> i64 {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => default,
        Some(Value::String(text)) if text.is_empty() => default,
        Some(Value::Number(number)) if number.as_i64() == Some(0) => default,
        Some(value) => i64_of(value).unwrap_or(default),
    }
}

fn storyteller_again(value: Option<&Value>) -> Option<i64> {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => None,
        Some(Value::String(text)) if text.is_empty() => None,
        Some(Value::Number(number)) if number.as_i64() == Some(0) => None,
        Some(Value::Number(number)) => number.as_i64(),
        _ => None,
    }
}

fn optional_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Null => None,
        Value::Bool(flag) => Some(*flag),
        Value::Number(number) => Some(number.as_i64().unwrap_or(0) != 0),
        Value::String(text) => Some(!text.is_empty()),
        _ => None,
    }
}

fn declares_parent_read(frame: &Map<String, Value>, name: &str) -> bool {
    frame
        .get("procedure")
        .and_then(|proc| proc.get("reads"))
        .and_then(Value::as_array)
        .is_some_and(|reads| {
            reads.iter().any(|read| {
                read.get("name").and_then(Value::as_str) == Some(name)
                    && read
                        .get("scope")
                        .and_then(Value::as_str)
                        .unwrap_or("parent")
                        == "parent"
            })
        })
}

fn delta_of(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0),
        Some(Value::Object(map)) => map
            .get("literal")
            .or_else(|| map.get("lit"))
            .and_then(i64_of)
            .unwrap_or(0),
        _ => 0,
    }
}

fn numeric_faces(faces: &[Value]) -> Vec<i64> {
    faces.iter().filter_map(i64_of).collect()
}

/// A named instrument must resolve uniquely. The declared face values, not
/// the number of weight tickets, determine whether another draw is requested.
pub(crate) fn live_instrument<'a>(
    doc: &'a Value,
    name: &str,
    step: &Value,
) -> Result<&'a Value, String> {
    let mut matches = doc
        .get("instruments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|row| row.get("id").and_then(Value::as_str) == Some(name));
    let die = matches.next().ok_or("Missing roll instrument")?;
    if name.is_empty() || matches.next().is_some() {
        return Err("Ambiguous roll instrument".into());
    }
    let faces = die
        .get("faces")
        .and_then(Value::as_array)
        .ok_or("Invalid action dice")?;
    let total = supply_total(faces)?;
    if total > 1000 {
        return Err("Invalid action dice".into());
    }
    for face in faces {
        die_face_value(face)?;
        if face.get("weight").is_some_and(|v| v.as_i64().is_none()) {
            return Err("Invalid action dice".into());
        }
    }
    if truthy(step.get("again")) || truthy(step.get("explode")) {
        expansion_threshold(die, step)?;
    }
    Ok(die)
}

fn expansion_threshold(die: &Value, step: &Value) -> Result<i64, String> {
    let faces = die
        .get("faces")
        .and_then(Value::as_array)
        .ok_or("Invalid action dice")?;
    let mut min = i64::MAX;
    let mut max = i64::MIN;
    for face in faces {
        let n = face
            .pointer("/value/number")
            .and_then(Value::as_i64)
            .ok_or("Explosion requires numeric faces")?;
        min = min.min(n);
        max = max.max(n);
    }
    let threshold = if truthy(step.get("again")) {
        step["again"]
            .as_i64()
            .ok_or("Check the explosion threshold")?
    } else {
        max
    };
    if min >= threshold || threshold > max || step.get("zero").is_some() {
        return Err("Check the explosion threshold".into());
    }
    Ok(threshold)
}

pub(crate) fn weighted_faces(supply: &Value, tickets: Vec<i64>) -> Result<Value, String> {
    let faces = supply.as_array().ok_or("Invalid action dice")?;
    let total = supply_total(faces)?;
    let mut drawn = Vec::new();
    for ticket in tickets {
        if !(1..=total).contains(&ticket) {
            return Err("Invalid roll ticket".into());
        }
        drawn.push(face_at(faces, ticket)?);
    }
    Ok(Value::Array(drawn))
}

fn supply_total(faces: &[Value]) -> Result<i64, String> {
    let mut total = 0i64;
    if faces.is_empty() {
        return Err("Invalid action dice".into());
    }
    for face in faces {
        let weight = face.get("weight").and_then(i64_of).unwrap_or(1);
        if weight < 1 {
            return Err("Invalid action dice".into());
        }
        total = total.checked_add(weight).ok_or("Invalid action dice")?;
    }
    if total < 1 {
        return Err("Invalid action dice".into());
    }
    Ok(total)
}

fn face_at(faces: &[Value], mut ticket: i64) -> Result<Value, String> {
    for face in faces {
        let weight = face.get("weight").and_then(i64_of).unwrap_or(1);
        if ticket <= weight {
            return die_face_value(face);
        }
        ticket -= weight;
    }
    faces
        .last()
        .map(die_face_value)
        .unwrap_or_else(|| Err("Invalid action dice".into()))
}

fn die_face_value(face: &Value) -> Result<Value, String> {
    let Some(value) = face.get("value") else {
        return Err("Invalid action dice".into());
    };
    if value.as_str() == Some("blank") {
        return Ok(Value::Null);
    }
    let Some(map) = value.as_object() else {
        return Err("Invalid action dice".into());
    };
    if map.len() == 1 && map.contains_key("number") {
        let number = map
            .get("number")
            .and_then(i64_of)
            .ok_or("Invalid action dice")?;
        return Ok(json!(number));
    }
    if map.len() == 1 && map.contains_key("symbol") {
        let text = map
            .get("symbol")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .ok_or("Invalid action dice")?;
        return Ok(json!(text));
    }
    Err("Invalid action dice".into())
}

fn readings_of(
    faces: &[i64],
    successes: Option<i64>,
    margin: Option<i64>,
    level: Option<&str>,
) -> Value {
    let mut base = if faces.is_empty() {
        json!({"highest": 0, "lowest": 0, "sum": 0, "difference": 0, "count": 0, "faces": []})
    } else {
        let max = faces.iter().copied().max().unwrap();
        let min = faces.iter().copied().min().unwrap();
        json!({"highest": max, "lowest": min, "sum": faces.iter().sum::<i64>(), "difference": max - min, "count": faces.len(), "faces": faces})
    };
    if let Some(n) = successes {
        base["successes"] = json!(n);
    }
    if let Some(n) = margin {
        base["margin"] = json!(n);
    }
    if let Some(level) = level {
        base["level"] = json!(level);
    }
    base
}

/// The authored symbol a reading counts. Blank faces are counted as `blank`.
pub(crate) fn symbol_name(at: Option<&Value>) -> &str {
    at.map(|node| node.get("lit").unwrap_or(node))
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn reading(cap: &Value, kind: &str, at: Option<&Value>) -> Value {
    if kind == "symbols" {
        let name = symbol_name(at);
        let faces = cap.get("faces").and_then(Value::as_array);
        let shown = faces.into_iter().flatten().filter(|face| {
            if name == "blank" {
                face.is_null()
            } else {
                face.as_str() == Some(name)
            }
        });
        return json!(shown.count());
    }
    if kind == "count" {
        if let Some(at) = at.and_then(i64_of) {
            let faces = cap
                .get("faces")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(i64_of);
            return json!(faces.filter(|face| *face >= at).count());
        }
    }
    if kind == "faces" {
        return cap.get("faces").cloned().unwrap_or(json!([]));
    }
    if kind == "width" || kind == "height" {
        let faces: Vec<i64> = cap
            .get("faces")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(i64_of)
            .collect();
        let need = at.and_then(i64_of).unwrap_or(0).max(0);
        return match crate::resolution::matching_set(&faces, need) {
            Some((width, height)) => json!(if kind == "width" { width } else { height }),
            None => json!(0),
        };
    }
    if let Some(value) = cap.get("readings").and_then(|r| r.get(kind)) {
        return value.clone();
    }
    let faces: Vec<i64> = cap
        .get("faces")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(i64_of)
        .collect();
    readings_of(&faces, None, None, None)
        .get(kind)
        .cloned()
        .unwrap_or(json!(0))
}

fn recount(cap: &mut Value, step: &Value) {
    let mode = cap.get("mode").and_then(Value::as_str).unwrap_or("sum");
    let bonus = as_i64(cap.get("bonus")).unwrap_or(0);
    let faces: Vec<i64> = cap
        .get("faces")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(i64_of)
        .collect();
    let base = match mode {
        "highest" => faces.iter().copied().max().unwrap_or(0),
        "lowest" => faces.iter().copied().min().unwrap_or(0),
        "successes" if step.get("success_at").is_some() => faces
            .iter()
            .filter(|f| **f >= as_i64(step.get("success_at")).unwrap_or(0))
            .count() as i64,
        _ => faces.iter().sum(),
    };
    let final_total = base + bonus;
    let against = cap.get("against").and_then(i64_of);
    cap["readings"]["successes"] = json!(final_total);
    let scored = match against {
        Some(n) => crate::resolution::margin(final_total, n)
            .unwrap_or_else(|_| final_total.wrapping_sub(n)),
        None => final_total,
    };
    cap["readings"]["margin"] = json!(scored);
    cap["value"] = json!(final_total);
}

fn settle(proposed: i64, listeners: &[Value], lineage: &str) -> Value {
    let stages = ["propose", "replace", "before", "apply", "after", "close"];
    let mut delta = proposed;
    let mut committed: Option<i64> = None;
    let mut used: Vec<(String, String, String, String)> = vec![];
    let mut trace = vec![];
    for stage in stages {
        let mut rows: Vec<&Value> = listeners
            .iter()
            .filter(|row| row.get("stage").and_then(Value::as_str).unwrap_or("before") == stage)
            .collect();
        if stage == "propose" {
            trace.push(json!({"stage": stage, "delta": delta}));
            continue;
        }
        if stage == "apply" {
            committed = Some(delta);
            trace.push(json!({"stage": stage, "delta": delta}));
            continue;
        }
        if rows.is_empty() {
            trace.push(json!({"stage": stage, "stop": "empty", "delay": 0}));
            if stage == "close" {
                trace.push(json!({"stage": stage, "delta": committed.unwrap_or(delta)}));
            }
            continue;
        }
        if stage == "before" {
            rows.sort_by(|a, b| {
                let mandatory = |row: &Value| {
                    if row
                        .get("mandatory")
                        .and_then(Value::as_bool)
                        .unwrap_or(true)
                    {
                        0
                    } else {
                        1
                    }
                };
                mandatory(a)
                    .cmp(&mandatory(b))
                    .then(
                        as_i64(b.get("priority"))
                            .unwrap_or(0)
                            .cmp(&as_i64(a.get("priority")).unwrap_or(0)),
                    )
                    .then(
                        json_str(a.get("source").unwrap_or(&json!("")))
                            .cmp(&json_str(b.get("source").unwrap_or(&json!("")))),
                    )
                    .then(
                        json_str(a.get("id").unwrap_or(&json!("")))
                            .cmp(&json_str(b.get("id").unwrap_or(&json!("")))),
                    )
            });
        } else {
            rows.sort_by(|a, b| {
                json_str(a.get("source").unwrap_or(&json!("")))
                    .cmp(&json_str(b.get("source").unwrap_or(&json!(""))))
                    .then(
                        json_str(a.get("id").unwrap_or(&json!("")))
                            .cmp(&json_str(b.get("id").unwrap_or(&json!("")))),
                    )
            });
        }
        for row in rows {
            let source = json_str(row.get("source").unwrap_or(&json!("")));
            let id = json_str(row.get("id").unwrap_or(&json!("")));
            let key = (
                lineage.to_string(),
                stage.to_string(),
                source.clone(),
                id.clone(),
            );
            if used.contains(&key) {
                continue;
            }
            let once = row.get("once").and_then(Value::as_bool).unwrap_or(true);
            if once
                && used
                    .iter()
                    .any(|item| item.0 == lineage && item.2 == source && item.3 == id)
            {
                continue;
            }
            if truthy(row.get("pass")) {
                trace.push(json!({"stage": stage, "id": row.get("id").cloned().unwrap_or(Value::Null), "passed": true, "uses": as_i64(row.get("uses")).unwrap_or(0)}));
                continue;
            }
            used.push(key);
            if matches!(stage, "after" | "close") && committed.is_some() && row.get("set").is_some()
            {
                trace.push(json!({"stage": stage, "id": row.get("id").cloned().unwrap_or(Value::Null), "refused": "committed"}));
                continue;
            }
            if row.get("replace").is_some() && stage == "replace" {
                delta = as_i64(row.get("replace")).unwrap_or(delta);
            } else if row.get("add").is_some() && stage != "close" {
                delta += as_i64(row.get("add")).unwrap_or(0);
            }
            trace.push(json!({"stage": stage, "id": row.get("id").cloned().unwrap_or(Value::Null), "delta": delta}));
        }
        if stage == "close" {
            trace.push(json!({"stage": stage, "delta": committed.unwrap_or(delta)}));
        }
    }
    json!({"proposed": proposed, "value": committed.unwrap_or(delta), "trace": trace})
}

pub(crate) fn calc(op: &str, args: &[Value], rounding: &str) -> Result<Value, String> {
    let numbers: Vec<Value> = args
        .iter()
        .map(|arg| {
            if arg.is_boolean() {
                arg.clone()
            } else if let Some(object) = arg.as_object() {
                object
                    .get("readings")
                    .and_then(|r| r.get("margin"))
                    .or_else(|| object.get("value"))
                    .cloned()
                    .unwrap_or(json!(0))
            } else {
                arg.clone()
            }
        })
        .collect();
    if matches!(op, "eq" | "gt" | "lt" | "gte" | "lte") {
        let left = numbers.first().cloned().unwrap_or(Value::Null);
        let right = numbers.get(1).cloned().unwrap_or(Value::Null);
        let cmp = match op {
            "eq" => left == right,
            "gt" => num(&left) > num(&right),
            "lt" => num(&left) < num(&right),
            "gte" => num(&left) >= num(&right),
            _ => num(&left) <= num(&right),
        };
        return Ok(json!(cmp));
    }
    if numbers.iter().any(Value::is_boolean) {
        return Err("a boolean is not a number".into());
    }
    let vals: Vec<i64> = numbers
        .iter()
        .map(|n| as_i64(Some(n)).unwrap_or(0))
        .collect();
    let fit = |value: i64| -> Result<Value, String> { Ok(json!(value)) };
    match op {
        "add" => fit(vals.iter().sum()),
        "sub" => fit(vals.first().copied().unwrap_or(0) - vals.iter().skip(1).sum::<i64>()),
        "mul" => fit(vals.iter().product()),
        "div" => {
            if vals.len() < 2 || vals[1] == 0 {
                return Err("division by zero".into());
            }
            fit(round_mode(vals[0] as f64 / vals[1] as f64, rounding))
        }
        "half" => fit(round_mode(
            vals.first().copied().unwrap_or(0) as f64 / 2.0,
            rounding,
        )),
        "cap" => fit(vals
            .first()
            .copied()
            .unwrap_or(0)
            .min(*vals.get(1).unwrap_or(&0))),
        "min" => fit(vals.iter().copied().min().unwrap_or(0)),
        "max" => fit(vals.iter().copied().max().unwrap_or(0)),
        _ => Err(format!("unknown arithmetic {op}")),
    }
}

fn round_mode(value: f64, mode: &str) -> i64 {
    match mode {
        "ceil" => value.ceil() as i64,
        "zero" => value as i64,
        "even" => value.round_ties_even() as i64,
        "nearest" => {
            if value >= 0.0 {
                (value + 0.5).floor() as i64
            } else {
                (value - 0.5).ceil() as i64
            }
        }
        _ => value.floor() as i64,
    }
}

fn choice_value(step: &Value, raw: &Value) -> Value {
    let mut raw = raw.clone();
    if let Some(object) = raw.as_object() {
        raw = object
            .get("option")
            .or_else(|| object.get("value"))
            .or_else(|| object.get("reaction"))
            .cloned()
            .unwrap_or(Value::Null);
    }
    for option in step
        .get("options")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if option.get("id") == Some(&raw) {
            return option.get("value").cloned().unwrap_or(raw);
        }
        if option == &raw {
            return raw;
        }
    }
    raw
}

/// The words a player typed, trimmed and no longer than the author allows.
fn written(raw: &Value, most: i64) -> Result<String, String> {
    let words = raw["text"].as_str().or(raw.as_str()).unwrap_or("").trim();
    if words.is_empty() {
        return Err("Write something first".into());
    }
    if words.chars().count() as i64 > most {
        return Err(format!("Write at most {most} characters"));
    }
    Ok(words.into())
}

fn external_value(step: &Value, raw: &Value) -> Option<Value> {
    let mut raw = raw.clone();
    if let Some(object) = raw.as_object() {
        raw = if object.contains_key("value") {
            object["value"].clone()
        } else if object.contains_key("option") {
            object["option"].clone()
        } else {
            object.get("reaction").cloned().unwrap_or(Value::Null)
        };
    }
    let spec = step.get("external").and_then(Value::as_object);
    if let Some(allowed) = spec
        .and_then(|s| s.get("allowed"))
        .and_then(Value::as_array)
    {
        if !allowed.is_empty() {
            raw = match_allowed(allowed, &raw)?;
        }
    }
    let domain = spec.and_then(|s| s.get("domain"));
    let kind = step.get("type").and_then(Value::as_str).unwrap_or("number");
    let integer = kind == "number"
        || domain.and_then(Value::as_str) == Some("integer")
        || domain.and_then(|d| d.get("type")).and_then(Value::as_str) == Some("integer");
    if integer {
        let number = as_i64(Some(&raw))?;
        if let Some(domain) = domain.and_then(Value::as_object) {
            if let Some(min) = domain.get("min").and_then(i64_of) {
                if number < min {
                    return None;
                }
            }
            if let Some(max) = domain.get("max").and_then(i64_of) {
                if number > max {
                    return None;
                }
            }
        }
        return Some(json!(number));
    }
    if kind == "boolean" {
        return if raw.is_boolean() { Some(raw) } else { None };
    }
    Some(raw)
}

fn match_allowed(allowed: &[Value], raw: &Value) -> Option<Value> {
    for item in allowed {
        if item.get("id") == Some(raw) {
            return Some(item.get("value").cloned().unwrap_or_else(|| raw.clone()));
        }
        if item == raw {
            return Some(raw.clone());
        }
    }
    None
}

fn is_timing_window(kind: Option<&str>) -> bool {
    matches!(kind, Some("before" | "after"))
}

/// Play or pass, from the seat the window is waiting on.
/// A reaction pause is left to the existing procedure-name answer.
fn simultaneous_seats(step: &Value) -> Vec<String> {
    step.get("participants")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|seat| !seat.is_empty())
        .map(str::to_string)
        .collect()
}

fn check_simultaneous_pause(
    pause: &Value,
    command: &Value,
    choice: &Value,
    kind: &str,
) -> Result<(), String> {
    if kind != "answer" {
        return Ok(());
    }
    let seats: Vec<&str> = pause
        .get("participants")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let seat = crate::questions::named_seat(command, choice)
        .filter(|seat| seats.contains(seat))
        .ok_or("Wrong seat")?;
    if pause["sealed"].is_object() {
        return crate::commitments::take(pause, seat, choice).map(|_| ());
    }
    if pause
        .get("answers")
        .and_then(Value::as_object)
        .is_some_and(|rows| rows.contains_key(seat))
    {
        return Err("That seat already answered".into());
    }
    let picked = choice_value(
        &json!({"options": pause.get("options").cloned().unwrap_or(json!([]))}),
        choice,
    );
    if picked.is_null() {
        return Err("Unknown option".into());
    }
    Ok(())
}

fn accept_timing_answer(pause: &Value, choice: &Value) -> Result<(), String> {
    if !is_timing_window(pause.get("window").and_then(Value::as_str)) {
        return Ok(());
    }
    if let Some(seat) = choice
        .as_object()
        .and_then(|object| object.get("seat").or_else(|| object.get("actor")))
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
    {
        let recipient = pause.get("recipient").and_then(Value::as_str).unwrap_or("");
        if seat != recipient {
            return Err("Wrong seat".into());
        }
    }
    let name = reaction_name(choice);
    if name != "play" && name != "pass" {
        return Err("Unknown option".into());
    }
    Ok(())
}

fn reaction_name(raw: &Value) -> String {
    if let Some(object) = raw.as_object() {
        return object
            .get("reaction")
            .or_else(|| object.get("option"))
            .or_else(|| object.get("procedure"))
            .map(json_str)
            .unwrap_or_default();
    }
    json_str(raw)
}

fn card_id(card: &Value) -> String {
    if let Some(id) = card.get("id") {
        return json_str(id);
    }
    json_str(card)
}

fn take_card(zones: &mut Obj, card: &Value, source: Option<&str>) -> Option<Value> {
    let want = card_id(card);
    let names: Vec<String> = if let Some(source) = source {
        vec![source.into()]
    } else {
        zones.keys().cloned().collect()
    };
    for name in names {
        let Some(pile) = zones.get_mut(&name).and_then(Value::as_array_mut) else {
            continue;
        };
        if let Some(index) = pile.iter().position(|item| card_id(item) == want) {
            return Some(pile.remove(index));
        }
    }
    None
}

fn swap_cards(zones: &mut Obj, left: &Value, right: &Value) {
    let want = [card_id(left), card_id(right)];
    let mut found = vec![];
    for (name, pile) in zones.iter() {
        if let Some(items) = pile.as_array() {
            for (index, item) in items.iter().enumerate() {
                if want.iter().any(|id| id == &card_id(item)) {
                    found.push((name.clone(), index));
                }
            }
        }
    }
    if found.len() == 2 {
        let (n1, i1) = found[0].clone();
        let (n2, i2) = &found[1];
        if n1 == *n2 {
            let pile = zones.get_mut(&n1).unwrap().as_array_mut().unwrap();
            pile.swap(i1, *i2);
        } else {
            let a = zones.get(&n1).unwrap()[i1].clone();
            let b = zones.get(n2).unwrap()[*i2].clone();
            zones.get_mut(&n1).unwrap()[i1] = b;
            zones.get_mut(n2).unwrap()[*i2] = a;
        }
    }
}

fn mark_card(zones: &mut Obj, card: &Value, exhausted: bool) {
    let want = card_id(card);
    for pile in zones.values_mut() {
        if let Some(items) = pile.as_array_mut() {
            for item in items {
                if item.is_object() && card_id(item) == want {
                    item["exhausted"] = json!(exhausted);
                }
            }
        }
    }
}

fn take_token(zones: &mut Obj, token: &Value) {
    let want = card_id(token);
    for pile in zones.values_mut() {
        if let Some(items) = pile.as_array_mut() {
            if let Some(index) = items.iter().position(|item| card_id(item) == want) {
                items.remove(index);
                return;
            }
        }
    }
}

fn key_from(frame: &Frame) -> String {
    let mut bits = vec![];
    for seq in frame
        .map
        .get("seq")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        bits.push(as_i64(seq.get("ip")).unwrap_or(0).to_string());
        if seq.get("kind").and_then(Value::as_str) == Some("repeat-body") {
            bits.push(format!("i{}", as_i64(seq.get("iter")).unwrap_or(0)));
        }
    }
    bits.join(".")
}

pub(crate) fn py_key(parts: &[Value]) -> String {
    let mut out = String::from("[");
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push_str(&match part {
            Value::String(text) => serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into()),
            Value::Number(number) => number.to_string(),
            Value::Bool(true) => "true".into(),
            Value::Bool(false) => "false".into(),
            Value::Null => "null".into(),
            other => serde_json::to_string(other).unwrap_or_else(|_| "null".into()),
        });
    }
    out.push(']');
    out
}

fn fact_token(item: &Value) -> Option<String> {
    if let Some(id) = item.as_str().filter(|id| !id.is_empty()) {
        return Some(id.to_string());
    }
    item.get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

fn fact_ids(rows: impl IntoIterator<Item = Value>) -> Vec<Value> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for row in rows {
        if let Some(id) = fact_token(&row) {
            if seen.insert(id.clone()) {
                out.push(json!(id));
            }
        }
    }
    out
}

fn fact_known(facts: &[Value], fact: &Value) -> bool {
    let Some(wanted) = fact_token(fact) else {
        return false;
    };
    facts
        .iter()
        .any(|item| fact_token(item).as_deref() == Some(wanted.as_str()))
}

fn arr<'a>(value: &'a Value, key: &str) -> Vec<&'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|rows| rows.iter().collect())
        .unwrap_or_default()
}
fn arr_owned(_value: &Value, _key: &str) -> Vec<Value> {
    vec![]
}

fn duration_span(row: &Value) -> Option<String> {
    let duration = row.get("duration")?.as_object()?;
    for key in ["turns", "rounds"] {
        if duration.get(key).is_some_and(is_int) {
            return Some(key.to_string());
        }
    }
    None
}

fn i64_of(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|n| i64::try_from(n).ok()))
            .or_else(|| number.as_f64().map(|n| n as i64)),
        Value::Bool(true) => Some(1),
        Value::Bool(false) => Some(0),
        _ => None,
    }
}
fn as_i64(value: Option<&Value>) -> Option<i64> {
    value.and_then(i64_of)
}
fn is_int(value: &Value) -> bool {
    matches!(value, Value::Number(_))
}
fn truthy(value: Option<&Value>) -> bool {
    value.map(truthy_value).unwrap_or(false)
}
fn truthy_value(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => {
            as_i64(Some(value)).unwrap_or(0) != 0 || number.as_f64().unwrap_or(0.0) != 0.0
        }
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}
fn int_or_zero(value: &Value) -> i64 {
    if !truthy_value(value) {
        0
    } else {
        as_i64(Some(value)).unwrap_or(0)
    }
}
fn json_str(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".into(),
        other => other.to_string().trim_matches('"').to_string(),
    }
}
fn clamp(value: i64, min: i64, max: Option<i64>) -> i64 {
    let capped = max.map(|max| value.min(max)).unwrap_or(value);
    capped.max(min)
}
fn unique(items: Vec<String>) -> Vec<String> {
    let mut out = vec![];
    for item in items {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}
fn num(value: &Value) -> f64 {
    as_i64(Some(value)).unwrap_or(0) as f64
}

const OUTCOME: &[&str] = &[
    "status",
    "reason",
    "outputs",
    "events",
    "mutations",
    "captures",
    "spent",
    "ended",
    "unlocked",
    "conditions",
    "zones",
    "waiting",
    "values",
    "settled",
    "originals",
];

pub fn tape_digests(result: &Value) -> Value {
    let mut outcome = Obj::new();
    for key in OUTCOME {
        if let Some(value) = result.get(*key) {
            outcome.insert((*key).into(), value.clone());
        }
    }
    let text = json!({"trace": result.get("trace").cloned().unwrap_or(Value::Null), "explanation": result.get("explanation").cloned().unwrap_or(Value::Null)});
    let state = result
        .get("session")
        .and_then(Value::as_object)
        .map(|session| {
            let mut copy = session.clone();
            for key in ["facts", "fired"] {
                if let Some(list) = copy.get_mut(key).and_then(Value::as_array_mut) {
                    list.sort_by_key(canonical);
                }
            }
            copy.remove("document");
            digest(&Value::Object(copy))
        });
    json!({"outcome": digest(&Value::Object(outcome)), "text": digest(&text), "state": state, "status": result.get("status").cloned().unwrap_or(Value::Null)})
}

fn digest(value: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(canonical(value).as_bytes());
    format!("{:x}", hasher.finalize())
}

fn canonical(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(true) => "true".into(),
        Value::Bool(false) => "false".into(),
        Value::Number(number) => {
            if let Some(n) = number.as_i64() {
                n.to_string()
            } else if let Some(n) = number.as_u64() {
                n.to_string()
            } else {
                number.as_f64().unwrap_or(0.0).to_string()
            }
        }
        Value::String(text) => serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into()),
        Value::Array(items) => {
            let mut out = String::from("[");
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&canonical(item));
            }
            out.push(']');
            out
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = String::from("{");
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap());
                out.push(':');
                out.push_str(&canonical(&map[*key]));
            }
            out.push('}');
            out
        }
    }
}
