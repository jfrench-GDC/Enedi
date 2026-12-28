//! Preview one protocol move on the Studio sample Pulse.
//!
//! The sample seats, Frame, and Ledger are fixed. A blocked move leaves that
//! sample unchanged. The live campaign is not opened.

use crate::kernel_check;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

const MOVES: &[&str] = &[
    "cite",
    "challenge",
    "revise",
    "propose",
    "retrieve",
    "seal",
    "pass",
];
const ROLES: &[&str] = &["composer", "critic", "scout"];
const SAMPLE_FACE: i64 = 4;

/// Run one move for the sample seat and report the Pulse before and after.
pub fn preview(request: &Value) -> Result<Value, String> {
    let spec = kernel_check::validate(request.get("kernels").unwrap_or(&Value::Null))?;
    let move_id = request
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let role = request
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !MOVES.contains(&move_id.as_str()) || !ROLES.contains(&role.as_str()) {
        return Err("Choose a Quorum move and role to preview.".into());
    }
    let protocol = Protocol::from_spec(spec.get("protocol").unwrap_or(&Value::Null))?;
    let mut sample = Sample::new(&protocol, &role, &move_id);
    let before = sample.snapshot();
    let blocked = sample.act(&move_id).err();
    let after = sample.snapshot();
    Ok(json!({
        "before": before,
        "after": after,
        "blocked": blocked,
    }))
}

type MoveCost = (String, i64, Vec<(String, i64)>);

#[derive(Clone)]
struct Protocol {
    costs: Vec<MoveCost>,
    min_seals: MinSeals,
    max_open: Option<i64>,
    ticks_lte: i64,
    drift_gte: i64,
}

#[derive(Clone)]
enum MinSeals {
    All,
    Count(i64),
}

impl Protocol {
    fn from_spec(value: &Value) -> Result<Self, String> {
        let mut costs = Vec::new();
        for row in value
            .get("moves")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = row
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let attention = row
                .pointer("/cost/Attention")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let mut discounts = Vec::new();
            if let Some(map) = row.get("discounts").and_then(Value::as_object) {
                for (role, amount) in map {
                    discounts.push((role.clone(), amount.as_i64().unwrap_or(0)));
                }
            }
            costs.push((id, attention, discounts));
        }
        let min_seals = match value.pointer("/win/min_seals") {
            Some(Value::String(text)) if text == "all" => MinSeals::All,
            Some(other) => MinSeals::Count(other.as_i64().unwrap_or(1)),
            None => MinSeals::All,
        };
        let max_open = match value.pointer("/win/max_open_challenges") {
            Some(Value::Null) | None => None,
            Some(other) => other.as_i64(),
        };
        Ok(Self {
            costs,
            min_seals,
            max_open,
            ticks_lte: value
                .pointer("/lose/ticks_lte")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            drift_gte: value
                .pointer("/lose/drift_gte")
                .and_then(Value::as_i64)
                .unwrap_or(3),
        })
    }

    fn cost(&self, role: &str, move_id: &str, used_challenge: bool, used_propose: bool) -> i64 {
        let Some((_, attention, discounts)) = self.costs.iter().find(|(id, _, _)| id == move_id)
        else {
            return 0;
        };
        let used = if move_id == "challenge" {
            used_challenge
        } else {
            used_propose
        };
        let discount = if used || (move_id != "challenge" && move_id != "propose") {
            0
        } else {
            discounts
                .iter()
                .find(|(name, _)| name == role)
                .map(|(_, amount)| *amount)
                .unwrap_or(0)
        };
        attention - discount
    }

    fn discount(&self, role: &str, move_id: &str) -> i64 {
        self.costs
            .iter()
            .find(|(id, _, _)| id == move_id)
            .and_then(|(_, _, discounts)| {
                discounts
                    .iter()
                    .find(|(name, _)| name == role)
                    .map(|(_, amount)| *amount)
            })
            .unwrap_or(0)
    }
}

struct Sample {
    protocol: Protocol,
    role: String,
    attention: i64,
    used_challenge: bool,
    used_propose: bool,
    state: Map<String, Value>,
    status: String,
}

impl Sample {
    fn new(protocol: &Protocol, role: &str, move_id: &str) -> Self {
        let mut state = Map::new();
        state.insert("ticks".into(), json!(6));
        state.insert("max_drift".into(), json!(protocol.drift_gte));
        state.insert("opacity".into(), json!(1));
        state.insert("drift".into(), json!(0));
        state.insert(
            "frame".into(),
            json!([{
                "id": "relay",
                "text": "The relay answered.",
                "author": "partner",
                "cites": ["signal"]
            }]),
        );
        state.insert(
            "ledger".into(),
            json!([{"id": "signal", "text": "The relay is online."}]),
        );
        state.insert(
            "cache".into(),
            json!([{"id": "relay-log", "text": "The relay logged an arrival."}]),
        );
        state.insert("seals".into(), json!({}));
        state.insert("acted_this_pulse".into(), json!(["partner"]));
        state.insert("pulse".into(), json!(1));
        state.insert("locked".into(), json!(false));
        state.insert("failed".into(), json!(false));
        state.insert("fail_reason".into(), json!(""));
        if move_id == "cite" || move_id == "revise" {
            state.insert(
                "challenges".into(),
                json!([{"warrant": "relay", "by": "partner", "due_pulse": 1}]),
            );
        } else {
            state.insert("challenges".into(), json!([]));
        }
        Self {
            protocol: protocol.clone(),
            role: role.to_string(),
            attention: 3,
            used_challenge: false,
            used_propose: false,
            state,
            status: "active".into(),
        }
    }

    fn snapshot(&self) -> Value {
        json!({
            "attention": self.attention,
            "ticks": self.int("ticks"),
            "drift": self.int("drift"),
            "seals": self.state.get("seals").and_then(Value::as_object).map(|map| map.len()).unwrap_or(0),
            "open_challenges": self.state.get("challenges").and_then(Value::as_array).map(|rows| rows.len()).unwrap_or(0),
            "status": self.status,
        })
    }

    fn act(&mut self, move_id: &str) -> Result<(), String> {
        if self.flag("locked") {
            return Err("the Frame is already locked".into());
        }
        if self.flag("failed") {
            return Err(self
                .state
                .get("fail_reason")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .unwrap_or("the cell has failed")
                .to_string());
        }
        let acted = self.strings("acted_this_pulse");
        if acted.iter().any(|id| id == "sample") {
            return Err("Sample seat already acted this Pulse".into());
        }
        let cost = self
            .protocol
            .cost(&self.role, move_id, self.used_challenge, self.used_propose);
        if cost > self.attention {
            return Err(format!(
                "Sample seat needs {cost} Attention (has {})",
                self.attention
            ));
        }
        match move_id {
            "pass" => {}
            "propose" => self.propose()?,
            "challenge" => self.challenge()?,
            "cite" => self.cite()?,
            "revise" => self.revise()?,
            "retrieve" => self.retrieve()?,
            "seal" => self.seal()?,
            _ => return Err(format!("unknown Quorum move {move_id:?}")),
        }
        if move_id == "propose" && self.protocol.discount(&self.role, move_id) > 0 {
            self.used_propose = true;
        }
        if move_id == "challenge" && self.protocol.discount(&self.role, move_id) > 0 {
            self.used_challenge = true;
        }
        if cost > 0 {
            self.attention -= cost;
        }
        let mut acted = acted;
        acted.push("sample".into());
        self.state.insert("acted_this_pulse".into(), json!(acted));
        if ["sample", "partner"]
            .iter()
            .all(|id| acted.iter().any(|seen| seen == id))
        {
            self.close_pulse();
        }
        Ok(())
    }

    fn propose(&mut self) -> Result<(), String> {
        let text = "An arrival was logged.";
        let cites = vec!["signal".to_string()];
        let ledger = self.strings_from_facts("ledger");
        if !ledger.iter().any(|id| id == "signal") {
            return Err("cite 'signal' is not on the Ledger".into());
        }
        let warrant = json!({
            "id": "arrival",
            "text": text,
            "cites": cites,
            "gap": false,
            "author": "sample",
        });
        let mut frame = self.array("frame");
        frame.retain(|row| row.get("id").and_then(Value::as_str) != Some("arrival"));
        frame.push(warrant);
        self.state
            .insert("frame".into(), Value::Array(frame.clone()));
        self.state.insert("seals".into(), json!({}));
        self.state
            .insert("drift".into(), json!(recount_drift(&frame)));
        Ok(())
    }

    fn challenge(&mut self) -> Result<(), String> {
        let frame = self.array("frame");
        let Some(target) = frame
            .iter()
            .find(|row| row.get("id").and_then(Value::as_str) == Some("relay"))
        else {
            return Err("no warrant 'relay' on the Frame".into());
        };
        let mut challenges = self.array("challenges");
        if challenges
            .iter()
            .any(|row| row.get("warrant").and_then(Value::as_str) == Some("relay"))
        {
            return Err("warrant 'relay' is already challenged".into());
        }
        challenges.push(json!({
            "warrant": "relay",
            "by": "sample",
            "author": target.get("author").and_then(Value::as_str).unwrap_or(""),
            "due_pulse": self.int("pulse") + 1,
        }));
        self.state
            .insert("challenges".into(), Value::Array(challenges));
        Ok(())
    }

    fn cite(&mut self) -> Result<(), String> {
        self.answer_challenge(false)
    }

    fn revise(&mut self) -> Result<(), String> {
        self.answer_challenge(true)
    }

    fn answer_challenge(&mut self, revise: bool) -> Result<(), String> {
        let mut frame = self.array("frame");
        let Some(index) = frame
            .iter()
            .position(|row| row.get("id").and_then(Value::as_str) == Some("relay"))
        else {
            return Err("no warrant 'relay' on the Frame".into());
        };
        if revise {
            frame[index]["text"] = json!("The relay is online.");
        } else {
            let mut cites = frame[index]
                .get("cites")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if !cites.iter().any(|cite| cite.as_str() == Some("signal")) {
                cites.push(json!("signal"));
            }
            frame[index]["cites"] = Value::Array(cites);
            frame[index]["gap"] = json!(false);
        }
        self.state
            .insert("frame".into(), Value::Array(frame.clone()));
        let challenges: Vec<Value> = self
            .array("challenges")
            .into_iter()
            .filter(|row| row.get("warrant").and_then(Value::as_str) != Some("relay"))
            .collect();
        self.state
            .insert("challenges".into(), Value::Array(challenges));
        self.state.insert("seals".into(), json!({}));
        self.state
            .insert("drift".into(), json!(recount_drift(&frame)));
        Ok(())
    }

    fn retrieve(&mut self) -> Result<(), String> {
        let mut cache = self.array("cache");
        if cache.is_empty() {
            return Err("the retrieve cache is empty".into());
        }
        let opacity = self.int("opacity").max(1);
        let bonus = if self.role == "scout" { 2 } else { 0 };
        if SAMPLE_FACE + bonus < opacity {
            return Ok(());
        }
        let fact = cache.remove(0);
        self.state.insert("cache".into(), Value::Array(cache));
        let mut ledger = self.array("ledger");
        let fact_id = fact.get("id").and_then(Value::as_str).unwrap_or("");
        if !ledger
            .iter()
            .any(|row| row.get("id").and_then(Value::as_str) == Some(fact_id))
        {
            ledger.push(fact);
        }
        self.state.insert("ledger".into(), Value::Array(ledger));
        Ok(())
    }

    fn seal(&mut self) -> Result<(), String> {
        let frame = self.array("frame");
        if frame.is_empty() {
            return Err("cannot Seal an empty Frame".into());
        }
        if !frame.iter().all(warrant_grounded) {
            return Err("cannot Seal — every warrant needs a cite or Gap".into());
        }
        let digest = frame_digest(&frame);
        let mut seals = self
            .state
            .get("seals")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        seals.insert("sample".into(), json!(digest));
        self.state.insert("seals".into(), Value::Object(seals));
        Ok(())
    }

    fn close_pulse(&mut self) {
        let due = self.int("pulse");
        let mut pending = Vec::new();
        let mut frame = self.array("frame");
        for challenge in self.array("challenges") {
            let due_pulse = challenge
                .get("due_pulse")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            if due_pulse <= due {
                let warrant = challenge
                    .get("warrant")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if frame
                    .iter()
                    .any(|row| row.get("id").and_then(Value::as_str) == Some(warrant))
                {
                    frame.retain(|row| row.get("id").and_then(Value::as_str) != Some(warrant));
                    self.state.insert("seals".into(), json!({}));
                }
            } else {
                pending.push(challenge);
            }
        }
        self.state
            .insert("frame".into(), Value::Array(frame.clone()));
        self.state
            .insert("challenges".into(), Value::Array(pending));
        self.state
            .insert("drift".into(), json!(recount_drift(&frame)));
        self.state.insert("acted_this_pulse".into(), json!([]));
        self.used_challenge = false;
        self.used_propose = false;
        if self.won(&frame) {
            self.state.insert("locked".into(), json!(true));
            self.status = "won".into();
            return;
        }
        let ticks = (self.int("ticks") - 1).max(0);
        self.state.insert("ticks".into(), json!(ticks));
        self.state
            .insert("pulse".into(), json!(self.int("pulse") + 1));
        if self.int("drift") >= self.int("max_drift") {
            self.state.insert("failed".into(), json!(true));
            self.state
                .insert("fail_reason".into(), json!("Drift fractured the cell"));
            self.status = "lost".into();
        } else if ticks <= self.protocol.ticks_lte {
            self.state.insert("failed".into(), json!(true));
            self.state.insert(
                "fail_reason".into(),
                json!("the inbound signal hit before the Frame locked"),
            );
            self.status = "lost".into();
        }
    }

    fn won(&self, frame: &[Value]) -> bool {
        if self.flag("locked") || self.flag("failed") {
            return false;
        }
        if self.int("ticks") <= self.protocol.ticks_lte {
            return false;
        }
        if self.int("drift") >= self.int("max_drift") {
            return false;
        }
        if frame.is_empty() || !frame.iter().all(warrant_grounded) {
            return false;
        }
        if let Some(max_open) = self.protocol.max_open {
            let open = self
                .state
                .get("challenges")
                .and_then(Value::as_array)
                .map(|rows| rows.len() as i64)
                .unwrap_or(0);
            if open > max_open {
                return false;
            }
        }
        let digest = frame_digest(frame);
        let seals = self
            .state
            .get("seals")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let sample = seals.get("sample").and_then(Value::as_str) == Some(digest.as_str());
        let partner = seals.get("partner").and_then(Value::as_str) == Some(digest.as_str());
        match self.protocol.min_seals {
            MinSeals::All => sample && partner,
            MinSeals::Count(need) => i64::from(sample) + i64::from(partner) >= need,
        }
    }

    fn int(&self, key: &str) -> i64 {
        self.state.get(key).and_then(Value::as_i64).unwrap_or(0)
    }

    fn flag(&self, key: &str) -> bool {
        self.state
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    fn array(&self, key: &str) -> Vec<Value> {
        self.state
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    fn strings(&self, key: &str) -> Vec<String> {
        self.array(key)
            .iter()
            .filter_map(|row| row.as_str().map(str::to_string))
            .collect()
    }

    fn strings_from_facts(&self, key: &str) -> Vec<String> {
        self.array(key)
            .iter()
            .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_string))
            .collect()
    }
}

fn warrant_grounded(warrant: &Value) -> bool {
    if warrant.get("gap").and_then(Value::as_bool).unwrap_or(false) {
        return true;
    }
    warrant
        .get("cites")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|cite| cite.as_str().is_some_and(|text| !text.trim().is_empty()))
}

fn recount_drift(frame: &[Value]) -> i64 {
    frame
        .iter()
        .filter(|warrant| !warrant_grounded(warrant))
        .count() as i64
}

fn frame_digest(frame: &[Value]) -> String {
    let mut rows = Vec::new();
    for warrant in frame {
        let mut cites: Vec<String> = warrant
            .get("cites")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|cite| cite.as_str())
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .collect();
        cites.sort();
        let mut row = Map::new();
        row.insert("cites".into(), json!(cites));
        row.insert(
            "gap".into(),
            json!(warrant.get("gap").and_then(Value::as_bool).unwrap_or(false)),
        );
        row.insert(
            "id".into(),
            json!(warrant
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()),
        );
        row.insert(
            "text".into(),
            json!(warrant
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()),
        );
        rows.push(Value::Object(row));
    }
    let payload = serde_json::to_string(&rows).unwrap_or_default();
    format!("{:x}", Sha256::digest(payload.as_bytes()))[..12].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template() -> Value {
        json!({
            "version": 1,
            "host": "quorum_v1",
            "protocol": {
                "id": "quorum_v1",
                "moves": [
                    {"id": "cite", "cost": {"Attention": 0}},
                    {"id": "challenge", "cost": {"Attention": 1}, "discounts": {"critic": 1}},
                    {"id": "revise", "cost": {"Attention": 0}},
                    {"id": "propose", "cost": {"Attention": 1}, "discounts": {"composer": 1}},
                    {"id": "retrieve", "cost": {"Attention": 1}},
                    {"id": "seal", "cost": {"Attention": 0}},
                    {"id": "pass", "cost": {"Attention": 0}}
                ],
                "win": {"min_seals": "all", "max_open_challenges": null},
                "lose": {"ticks_lte": 0, "drift_gte": 3}
            }
        })
    }

    #[test]
    fn each_sample_move_closes_the_pulse_and_a_costly_pass_is_blocked() {
        let spec = template();
        for action in MOVES {
            let preview = preview(&json!({
                "kernels": spec,
                "action": action,
                "role": "critic"
            }))
            .unwrap();
            assert!(
                preview["blocked"].is_null(),
                "{action}: {}",
                preview["blocked"]
            );
            assert_eq!(
                preview["after"]["ticks"],
                preview["before"]["ticks"].as_i64().unwrap() - 1,
                "{action}"
            );
        }
        let mut costly = spec.clone();
        costly["protocol"]["lose"]["ticks_lte"] = json!(5);
        let pass = costly["protocol"]["moves"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["id"] == "pass")
            .unwrap();
        pass["cost"]["Attention"] = json!(4);
        let blocked = preview(&json!({
            "kernels": costly,
            "action": "pass",
            "role": "critic"
        }))
        .unwrap();
        assert!(blocked["blocked"]
            .as_str()
            .unwrap()
            .contains("needs 4 Attention"));
        assert_eq!(
            blocked["before"]["attention"],
            blocked["after"]["attention"]
        );
        assert_eq!(blocked["before"]["ticks"], blocked["after"]["ticks"]);
        let loss = preview(&json!({
            "kernels": costly,
            "action": "retrieve",
            "role": "critic"
        }))
        .unwrap();
        assert_eq!(loss["after"]["status"], "lost");
        assert_eq!(loss["after"]["ticks"], 5);
    }
}
