//! A versioned Frame program for catalogue tables. Move ids, order and prices
//! come from the pin; operation tags select reusable transitions on a Frame.
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

type Result<T> = std::result::Result<T, String>;
type Row = Map<String, Value>;
const LIMIT: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Op {
    InsertWarrant,
    OpenChallenge,
    AddCites,
    AmendWarrant,
    RevealFact,
    SealFrame,
    Wait,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    id: String,
    op: Op,
    cost: i64,
    discounts: BTreeMap<String, i64>,
    used_field: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Seals {
    All(String),
    Count(usize),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Program {
    version: u32,
    moves: Vec<Move>,
    roles: BTreeSet<String>,
    default_role: String,
    min_seals: Seals,
    max_open_challenges: Option<usize>,
    ticks_lte: i64,
    drift_gte: i64,
    challenge_delay: i64,
    tick_cost: i64,
    peek_drift: i64,
    text_limit: usize,
    scenario_drift: bool,
    ordered_batch: bool,
}

fn read<T: DeserializeOwned>(value: Value, path: &str) -> Result<T> {
    serde_json::from_value(value).map_err(|e| format!("{path}: {e}"))
}

fn key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 64
        && key
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

impl Program {
    fn parse(value: &Value) -> Result<Self> {
        let plan: Self = read(value.clone(), "frame program")?;
        if plan.version != 1 {
            return Err("frame.version must be 1".into());
        }
        if !plan.roles.contains(&plan.default_role) || plan.roles.iter().any(|r| !key(r)) {
            return Err("frame.default_role must name a declared role".into());
        }
        if plan.ticks_lte < 0
            || plan.drift_gte < 1
            || plan.challenge_delay < 1
            || plan.tick_cost < 1
            || plan.peek_drift < 0
            || !(1..=LIMIT).contains(&plan.text_limit)
            || !match &plan.min_seals {
                Seals::All(s) => s == "all",
                Seals::Count(n) => (1..=LIMIT).contains(n),
            }
        {
            return Err("frame limits must be non-negative with positive costs, drift, delay, text and seal limits where required".into());
        }
        let mut ids = BTreeSet::new();
        let mut ops = BTreeSet::new();
        let mut fields = BTreeSet::new();
        for action in &plan.moves {
            if !key(&action.id) || !ids.insert(&action.id) || !ops.insert(action.op) {
                return Err(format!(
                    "frame.moves.{} needs a unique id and operation",
                    action.id
                ));
            }
            if action.cost < 0
                || action
                    .discounts
                    .iter()
                    .any(|(role, n)| !plan.roles.contains(role) || *n < 0 || *n > action.cost)
            {
                return Err(format!(
                    "frame.moves.{} has an invalid cost or role discount",
                    action.id
                ));
            }
            if action
                .used_field
                .as_ref()
                .is_some_and(|field| !key(field) || !fields.insert(field))
                || (!action.discounts.is_empty() && action.used_field.is_none())
            {
                return Err(format!(
                    "frame.moves.{} needs its own discount counter",
                    action.id
                ));
            }
        }
        if ops.len() != 7 {
            return Err("frame.moves must bind each Frame operation".into());
        }
        Ok(plan)
    }

    fn role<'a>(&'a self, sheet: &Value) -> &'a str {
        let entered = text(&sheet["role"]).to_lowercase();
        self.roles.get(&entered).unwrap_or(&self.default_role)
    }
}

#[derive(Deserialize, Default)]
struct Input {
    text: Option<String>,
    warrant: Option<String>,
    warrant_id: Option<String>,
    id: Option<String>,
    replace: Option<String>,
    cites: Option<Cites>,
    gap: Option<bool>,
    strike: Option<bool>,
    drop: Option<bool>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Cites {
    Csv(String),
    List(Vec<String>),
}

impl Input {
    fn target(&self) -> &str {
        [
            self.warrant.as_deref(),
            self.warrant_id.as_deref(),
            self.id.as_deref(),
        ]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or_default()
    }
    fn citations(&self) -> Result<Vec<&str>> {
        let entries: Vec<_> = match &self.cites {
            None => Vec::new(),
            Some(Cites::Csv(s)) => s.split(',').collect(),
            Some(Cites::List(v)) => v.iter().map(String::as_str).collect(),
        };
        if entries.len() > LIMIT {
            return Err("Too many Ledger citations".into());
        }
        Ok(entries
            .into_iter()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect())
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default().trim()
}

fn flag(value: &Value) -> bool {
    value.as_bool().unwrap_or_default()
}

fn number(value: &Value) -> i64 {
    value.as_i64().unwrap_or_default()
}

fn rows<'a>(state: &'a Value, field: &str) -> Result<&'a [Value]> {
    let rows = state[field]
        .as_array()
        .ok_or_else(|| format!("Frame state is missing {field}"))?;
    if rows.len() > LIMIT {
        return Err(format!("Frame state {field} exceeds its row budget"));
    }
    Ok(rows)
}

fn grounded(row: &Value) -> bool {
    flag(&row["gap"])
        || row["cites"]
            .as_array()
            .is_some_and(|xs| xs.iter().any(|v| !text(v).is_empty()))
}

fn valid(frame: &[Value]) -> bool {
    !frame.is_empty() && frame.iter().all(grounded)
}

pub(crate) fn digest(frame: &[Value]) -> String {
    let canonical: Vec<_> = frame.iter().map(|w| {
        let mut cites: Vec<_> = w["cites"].as_array().into_iter().flatten()
            .map(text).filter(|s| !s.is_empty()).collect();
        cites.sort_unstable();
        json!({"cites": cites, "gap": flag(&w["gap"]), "id": text(&w["id"]), "text": text(&w["text"])})
    }).collect();
    // Keep the existing public seal digest byte-for-byte, including Python's
    // ASCII escaping for warrant prose and the sorted object keys.
    let mut ascii = String::new();
    for c in serde_json::to_string(&canonical)
        .expect("canonical Frame JSON")
        .chars()
    {
        if (' '..='~').contains(&c) {
            ascii.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                write!(ascii, "\\u{unit:04x}").expect("writing to a String");
            }
        }
    }
    format!("{:x}", Sha256::digest(ascii.as_bytes()))[..12].to_owned()
}

fn limit(state: &Value, plan: &Program) -> i64 {
    if plan.scenario_drift {
        number(&state["max_drift"]).max(1)
    } else {
        plan.drift_gte
    }
}

fn recount(frame: &[Value], state: &Value, plan: &Program) -> i64 {
    let ungrounded = frame.iter().filter(|w| !grounded(w)).count() as i64;
    ungrounded.saturating_add(if flag(&state["peeked"]) {
        plan.peek_drift
    } else {
        0
    })
}

fn index(rows: &[Value], field: &str, id: &str) -> Option<usize> {
    rows.iter().position(|row| row[field].as_str() == Some(id))
}

fn quote(s: &str) -> String {
    format!("'{s}'")
}

fn warrant_index(frame: &[Value], id: &str) -> Result<usize> {
    index(frame, "id", id).ok_or_else(|| format!("no warrant {} on the Frame", quote(id)))
}

fn check_cites(ledger: &[Value], cites: &[&str]) -> Result<()> {
    for id in cites {
        if index(ledger, "id", id).is_none() {
            return Err(format!("cite {} is not on the Ledger", quote(id)));
        }
    }
    Ok(())
}

struct Table<'a> {
    plan: Program,
    state: &'a Value,
    party: &'a Row,
    frame: &'a [Value],
    ledger: &'a [Value],
    cache: &'a [Value],
    acted: &'a [Value],
    challenges: &'a [Value],
    seals: &'a Row,
}

impl<'a> Table<'a> {
    fn new(snapshot: &'a Value) -> Result<Self> {
        let plan = Program::parse(&snapshot["program"])?;
        let state = &snapshot["state"];
        let party = snapshot["party"]
            .as_object()
            .ok_or("Frame party is missing")?;
        if party.len() > LIMIT {
            return Err("Frame party exceeds its seat budget".into());
        }
        Ok(Self {
            plan,
            state,
            party,
            frame: rows(state, "frame")?,
            ledger: rows(state, "ledger")?,
            cache: rows(state, "cache")?,
            acted: rows(state, "acted_this_pulse")?,
            challenges: rows(state, "challenges")?,
            seals: state["seals"]
                .as_object()
                .ok_or("Frame state is missing seals")?,
        })
    }

    fn admit(&self, actor: &str, action: &Move) -> Result<(i64, i64)> {
        let seat = self
            .party
            .get(actor)
            .ok_or("only party seats make Quorum moves")?;
        if flag(&self.state["locked"]) {
            return Err("the Frame is already locked".into());
        }
        if flag(&self.state["failed"]) {
            return Err(self.state["fail_reason"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("the cell has failed")
                .into());
        }
        let name = text(&seat["name"]);
        if self.acted.iter().any(|a| a.as_str() == Some(actor)) {
            return Err(format!("{name} already acted this Pulse"));
        }
        let sheet = &seat["sheet"];
        let used = action
            .used_field
            .as_ref()
            .is_some_and(|field| flag(&sheet[field]));
        let discount = *action.discounts.get(self.plan.role(sheet)).unwrap_or(&0);
        let cost = action.cost - if used { 0 } else { discount };
        let attention = number(&sheet["attention"]);
        if cost > attention {
            return Err(format!("{name} needs {cost} Attention (has {attention})"));
        }
        match action.op {
            Op::RevealFact if self.cache.is_empty() => Err("the retrieve cache is empty".into()),
            Op::SealFrame if self.frame.is_empty() => Err("cannot Seal an empty Frame".into()),
            Op::SealFrame if !valid(self.frame) => {
                Err("cannot Seal — every warrant needs a cite or Gap".into())
            }
            _ => Ok((cost, discount)),
        }
    }

    fn inspect(&self, actor: Option<&str>) -> Value {
        let mut public = json!({
            "ticks": number(&self.state["ticks"]), "max_drift": limit(self.state, &self.plan),
            "drift": number(&self.state["drift"]), "opacity": number(&self.state["opacity"]),
            "ticks_lte": self.plan.ticks_lte, "min_seals": match self.plan.min_seals {
                Seals::All(_) => json!("all"), Seals::Count(n) => json!(n),
            },
            "max_open_challenges": self.plan.max_open_challenges,
            "pulse": number(&self.state["pulse"]).max(1), "frame": self.frame, "ledger": self.ledger,
            "cache_remaining": self.cache.len(), "seals": self.seals, "challenges": self.challenges,
            "acted_this_pulse": self.acted, "digest": digest(self.frame),
            "locked": flag(&self.state["locked"]), "failed": flag(&self.state["failed"]),
            "fail_reason": text(&self.state["fail_reason"]),
        });
        if let Some(actor) = actor {
            public["offers"] = json!(self.plan.moves.iter().map(|action| {
                let targets: Vec<_> = self.frame.iter().map(|w| text(&w["id"]))
                    .filter(|id| action.op != Op::OpenChallenge || index(self.challenges, "warrant", id).is_none())
                    .collect();
                let admitted = self.admit(actor, action).and_then(|_| match action.op {
                    Op::OpenChallenge | Op::AddCites | Op::AmendWarrant if targets.is_empty() =>
                        Err("No available warrant on the Frame".into()),
                    Op::AddCites if self.ledger.is_empty() => Err("The Ledger is empty".into()),
                    _ => Ok(()),
                });
                let targets = match action.op {
                    Op::OpenChallenge | Op::AddCites | Op::AmendWarrant if admitted.is_ok() => targets,
                    _ => Vec::new(),
                };
                json!({"id": action.id, "op": action.op, "blocked": admitted.is_err(), "reason": admitted.err(), "targets": targets})
            }).collect::<Vec<_>>());
        }
        public
    }

    fn apply(&self, check: &Value, command: &Value) -> Result<Value> {
        let actor = text(&command["actor"]);
        let move_id = text(&command["move"]);
        let action = self
            .plan
            .moves
            .iter()
            .find(|m| m.id == move_id)
            .ok_or_else(|| format!("unknown Quorum move {}", quote(move_id)))?;
        let (cost, discount) = self.admit(actor, action)?;
        let args: Input = read(command["inputs"].clone(), "Frame move inputs")?;
        let seat = &self.party[actor];
        let role = self.plan.role(&seat["sheet"]);
        let actor_name = {
            let name = text(&seat["name"]);
            if name.is_empty() {
                actor
            } else {
                name
            }
        };
        let mut state = self.state.clone();
        let mut frame = self.frame.to_vec();
        let mut challenges = self.challenges.to_vec();
        let mut seals = self.seals.clone();
        let mut acted = self.acted.to_vec();
        let mut changes = json!({});
        let mut status = Value::Null;
        let pulse = number(&state["pulse"]).max(1);
        let ticks = number(&state["ticks"]);
        let mut out = json!({"kind":"quorum_move", "move":move_id, "op":action.op, "actor":actor,
                             "actor_name":actor_name, "role":role, "pulse":pulse, "in_pulse":pulse});
        let mut edited = false;
        match action.op {
            Op::Wait => out["note"] = json!("pass"),
            Op::InsertWarrant => {
                let prose = args
                    .text
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .or(args.warrant.as_deref())
                    .unwrap_or_default()
                    .trim();
                if prose.is_empty() {
                    return Err("the warrant needs text".into());
                }
                let cites = args.citations()?;
                let gap = args.gap.unwrap_or(false);
                if cites.is_empty() && !gap {
                    return Err("the warrant needs a Ledger cite or an honest Gap".into());
                }
                check_cites(self.ledger, &cites)?;
                let replace = args.replace.as_deref().unwrap_or_default().trim();
                if !replace.is_empty() {
                    let at = warrant_index(&frame, replace)?;
                    frame.remove(at);
                }
                let generated = format!("w_{:x}", Sha256::digest(format!("{pulse}:{actor}")));
                let id = [
                    args.id.as_deref(),
                    args.warrant_id.as_deref(),
                    Some(replace),
                ]
                .into_iter()
                .flatten()
                .map(str::trim)
                .find(|id| !id.is_empty())
                .unwrap_or(&generated[..14]);
                if frame.len() == LIMIT && index(&frame, "id", id).is_none() {
                    return Err("The Frame is full".into());
                }
                frame.retain(|w| w["id"].as_str() != Some(id));
                let warrant = json!({"id":id, "text":prose.chars().take(self.plan.text_limit).collect::<String>(),
                                     "cites":cites, "gap":gap, "author":actor});
                frame.push(warrant.clone());
                out["warrant"] = warrant;
                out["frame_size"] = json!(frame.len());
                edited = true;
            }
            Op::OpenChallenge => {
                let id = args.target();
                if id.is_empty() {
                    return Err("challenge needs a warrant id".into());
                }
                let target = &frame[warrant_index(&frame, id)?];
                if index(&challenges, "warrant", id).is_some() {
                    return Err(format!("warrant {} is already challenged", quote(id)));
                }
                let due = pulse
                    .checked_add(self.plan.challenge_delay)
                    .ok_or("Pulse is out of range")?;
                let challenge = json!({"warrant":id, "by":actor, "author":text(&target["author"]), "due_pulse":due});
                challenges.push(challenge.clone());
                out["challenge"] = challenge;
            }
            Op::AddCites | Op::AmendWarrant => {
                let id = args.target();
                let cites = args.citations()?;
                let add = action.op == Op::AddCites;
                if add && (id.is_empty() || cites.is_empty()) {
                    return Err("cite needs warrant id and ledger cite ids".into());
                }
                if id.is_empty() {
                    return Err("revise needs a warrant id".into());
                }
                let at = warrant_index(&frame, id)?;
                if !add && (args.strike == Some(true) || args.drop == Some(true)) {
                    frame.remove(at);
                    out["struck"] = json!(true);
                } else {
                    check_cites(self.ledger, &cites)?;
                    let warrant = &mut frame[at];
                    if add {
                        let mut existing = warrant["cites"].as_array().cloned().unwrap_or_default();
                        for cite in &cites {
                            let cite = json!(cite);
                            if !existing.contains(&cite) {
                                existing.push(cite);
                            }
                        }
                        if existing.len() > LIMIT {
                            return Err("Too many Ledger citations".into());
                        }
                        warrant["cites"] = json!(existing);
                        warrant["gap"] = json!(false);
                        out["cites"] = json!(cites);
                    } else {
                        if let Some(prose) = args
                            .text
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            warrant["text"] =
                                json!(prose.chars().take(self.plan.text_limit).collect::<String>());
                        }
                        if args.cites.is_some() {
                            warrant["cites"] = json!(cites);
                        }
                        if let Some(gap) = args.gap {
                            warrant["gap"] = json!(gap);
                        }
                        if !grounded(warrant) {
                            return Err("revise must leave cites or an honest Gap".into());
                        }
                        out["revised"] = json!(true);
                    }
                }
                challenges.retain(|ch| ch["warrant"].as_str() != Some(id));
                out["warrant_id"] = json!(id);
                edited = true;
            }
            Op::RevealFact => {
                let mut sheet = seat["sheet"].clone();
                sheet["role"] = json!(role);
                let request = json!({"program":check["program"], "rules":check["rules"], "sheet":sheet,
                    "inputs":{"standalone":false, "opacity":state["opacity"], "dc":null, "spend":0},
                    "faces":command["faces"]});
                let mut result: Value =
                    serde_json::from_str(&crate::checks::evaluate(&request.to_string())?)
                        .map_err(|e| e.to_string())?;
                if result["status"] == "waiting_roll" {
                    return Ok(result);
                }
                out["opacity"] = result["difficulty"].clone();
                if flag(&result["success"]) {
                    let mut fact = self.cache[0].clone();
                    state["cache"] = json!(&self.cache[1..]);
                    let mut ledger = self.ledger.to_vec();
                    if index(&ledger, "id", text(&fact["id"])).is_none() {
                        if ledger.len() >= LIMIT {
                            return Err("The Ledger is full".into());
                        }
                        if text(&fact["source"]).is_empty() {
                            fact["source"] = json!(move_id);
                        }
                        ledger.push(fact.clone());
                    }
                    out["fact"] = fact;
                    out["ledger_size"] = json!(ledger.len());
                    state["ledger"] = json!(ledger);
                } else {
                    out["note"] = json!("retrieve failed — cache undisturbed");
                }
                result
                    .as_object_mut()
                    .ok_or("Invalid Retrieve result")?
                    .remove("dice");
                out["check"] = result;
            }
            Op::SealFrame => {
                seals.insert(actor.into(), json!(digest(&frame)));
                out["seals"] = json!(seals);
            }
        }
        if edited {
            seals.clear();
            state["drift"] = json!(recount(&frame, &state, &self.plan));
        }
        if let Some(field) = action.used_field.as_ref().filter(|_| discount > 0) {
            changes[actor][field] = json!(true);
        }
        if cost > 0 {
            let balance = number(&seat["sheet"]["attention"]) - cost;
            changes[actor]["attention"] = json!(balance);
            out["attention_spent"] = json!(cost);
            out["attention"] = json!(balance);
        }
        acted.push(json!(actor));
        out["digest"] = json!(digest(&frame));
        out["drift"] = state["drift"].clone();
        out["ticks"] = json!(ticks);

        if self
            .party
            .keys()
            .all(|id| acted.iter().any(|v| v.as_str() == Some(id)))
        {
            out["pulse_closed"] = json!(true);
            let mut struck = Vec::new();
            challenges.retain(|ch| {
                if number(&ch["due_pulse"]) > pulse {
                    return true;
                }
                let id = text(&ch["warrant"]);
                if let Some(at) = index(&frame, "id", id) {
                    frame.remove(at);
                    struck.push(id.to_owned());
                    seals.clear();
                }
                false
            });
            if !struck.is_empty() {
                out["struck"] = json!(struck);
            }
            let drift = recount(&frame, &state, &self.plan);
            state["drift"] = json!(drift);
            out["drift"] = json!(drift);
            acted.clear();
            for id in self.party.keys() {
                for field in self.plan.moves.iter().filter_map(|m| m.used_field.as_ref()) {
                    changes[id][field] = json!(false);
                }
            }
            let digest = digest(&frame);
            let matching = self
                .party
                .keys()
                .filter(|id| seals.get(*id).and_then(Value::as_str) == Some(&digest))
                .count();
            let min = match self.plan.min_seals {
                Seals::All(_) => self.party.len(),
                Seals::Count(n) => n,
            };
            let cap = limit(&state, &self.plan);
            if ticks > self.plan.ticks_lte
                && drift < cap
                && valid(&frame)
                && matching >= min
                && self
                    .plan
                    .max_open_challenges
                    .is_none_or(|n| challenges.len() <= n)
            {
                state["locked"] = json!(true);
                out["locked"] = json!(true);
                out["digest"] = json!(digest);
                status = json!("won");
            } else {
                let ticks = ticks.saturating_sub(self.plan.tick_cost).max(0);
                let pulse = pulse.checked_add(1).ok_or("Pulse is out of range")?;
                state["ticks"] = json!(ticks);
                state["pulse"] = json!(pulse);
                out["ticks"] = json!(ticks);
                out["pulse"] = json!(pulse);
                let reason = if drift >= cap {
                    "Drift fractured the cell"
                } else if ticks <= self.plan.ticks_lte {
                    "the inbound signal hit before the Frame locked"
                } else {
                    ""
                };
                if !reason.is_empty() {
                    state["failed"] = json!(true);
                    state["fail_reason"] = json!(reason);
                    out["failed"] = json!(true);
                    out["fail_reason"] = json!(reason);
                    status = json!("lost");
                }
            }
        }
        state["frame"] = json!(frame);
        state["challenges"] = json!(challenges);
        state["seals"] = json!(seals);
        state["acted_this_pulse"] = json!(acted);
        Ok(
            json!({"status":"applied", "campaign_status":status, "state":state, "sheets":changes, "result":out}),
        )
    }
}

pub(crate) fn apply(snapshot: &Value, command: &Value) -> Result<Value> {
    Table::new(snapshot)?.apply(&snapshot["check"], command)
}

pub fn project(request: &str) -> Result<String> {
    let request: Value = serde_json::from_str(request).map_err(|e| e.to_string())?;
    let result = match request["type"].as_str() {
        Some("validate") => {
            Program::parse(&request["program"])?;
            json!({"ok":true})
        }
        Some("digest") => json!({"digest":digest(rows(&request, "frame")?)}),
        Some("inspect") => Table::new(&request)?.inspect(request["actor"].as_str()),
        Some("order") => {
            let plan = Program::parse(&request["program"])?;
            let moves = request["moves"]
                .as_array()
                .ok_or("Frame move list is required")?;
            let mut order: Vec<_> = (0..moves.len()).collect();
            if plan.ordered_batch {
                let rank = |i: usize| {
                    plan.moves
                        .iter()
                        .position(|m| moves[i].as_str() == Some(&m.id))
                };
                let mut known: Vec<_> = order
                    .iter()
                    .copied()
                    .filter(|i| rank(*i).is_some())
                    .collect();
                known.sort_by_key(|i| rank(*i));
                let mut sorted = known.into_iter();
                for i in &mut order {
                    if rank(*i).is_some() {
                        *i = sorted.next().expect("sorted the same Frame moves");
                    }
                }
            }
            json!({"order":order})
        }
        _ => return Err("Unknown Frame projection".into()),
    };
    Ok(result.to_string())
}
