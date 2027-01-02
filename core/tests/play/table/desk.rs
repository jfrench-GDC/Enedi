//! One open campaign and the browsers at it. Every action goes through the same
//! desk that a browser uses, so a test is refused as a player is refused.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use enedi_core::native_desk;
use enedi_core::native_host::{HttpMessage, NativeHost};
use enedi_core::scenario_seed::campaign_from_scenario;
use serde_json::{json, Value};

const HOST: &str = "host-token";
const GUEST: &str = "guest-token";

pub struct Desk {
    pub host: NativeHost,
    jars: HashMap<String, BTreeMap<String, String>>,
    /// The time that a test has set.
    pub now: Option<i64>,
}

fn text(body: &Value, key: &str) -> String {
    body[key].as_str().unwrap_or("").to_string()
}

/// Open a table from its file. A browser that was there before keeps its cookies.
pub fn open(body: &Value, before: Option<Desk>) -> Result<Desk, String> {
    let now = before.as_ref().and_then(|desk| desk.now);
    let jars = before.map(|desk| desk.jars).unwrap_or_default();
    let (scenario, id) = (text(body, "scenario"), text(body, "campaign"));
    let mut campaign = campaign_from_scenario(Path::new(&scenario), &id)?;
    if !body["seed"].is_null() {
        campaign["seed"] = body["seed"].clone();
    }
    let host = NativeHost::open(&text(body, "db"), &id, campaign)?.with_scenario(&scenario, false);
    host.set_clock(now);
    host.follow_scenario()?;
    if !host.has_table_tokens() {
        host.request(json!({"op": "tokens", "host_token": HOST, "guest_token": GUEST}))?;
    }
    Ok(Desk { host, jars, now })
}

impl Desk {
    /// One request from someone's browser. `who` is a seat, or "gm".
    pub fn ask(&mut self, body: &Value) -> Result<Value, String> {
        let who = text(body, "who");
        let jar = self.jars.entry(who.clone()).or_default();
        let token = if who == "gm" { HOST } else { GUEST };
        jar.entry("dm_token".into()).or_insert(token.into());
        let cookies: Vec<String> = jar.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let sent = match &body["body"] {
            Value::Null => String::new(),
            sent => sent.to_string(),
        };
        let path = text(body, "path");
        let (path, query) = path.split_once('?').unwrap_or((&path, ""));
        let http = HttpMessage {
            method: if sent.is_empty() { "GET" } else { "POST" }.into(),
            path: path.into(),
            query: query.into(),
            headers: format!(
                "Cookie: {}\r\nContent-Type: application/json\r\n",
                cookies.join("; ")
            ),
            raw: sent.clone().into_bytes(),
            body: sent,
        };
        // A press can reach the host before the time at which it gets its turn.
        let handled = || native_desk::handle(&self.host, &http);
        let reply = match body["body"]["reached"].as_i64() {
            Some(reached) => self.host.pressed_at(reached, handled),
            None => handled(),
        };
        let reply = reply.ok_or("the desk has no such page")?;
        for cookie in &reply.cookies {
            let pair = cookie.split(';').next().unwrap_or("");
            if let Some((name, value)) = pair.split_once('=') {
                jar.insert(name.trim().into(), value.trim().into());
            }
        }
        let said = serde_json::from_slice(&reply.body)
            .unwrap_or_else(|_| json!(String::from_utf8_lossy(&reply.body)));
        Ok(json!({"status": reply.status, "body": said}))
    }

    /// The campaign as the rules hold it, without the commands already settled.
    pub fn campaign(&self) -> Value {
        self.host.table()["campaigns"][&self.host.campaign_id].clone()
    }

    /// Lay out the campaign by hand, as a test's starting point.
    pub fn keep(&self, campaign: &Value) -> Result<Value, String> {
        let mut campaign = campaign.clone();
        let whole = self.host.snapshot();
        let log = &whole["campaigns"][&self.host.campaign_id]["session"]["command_log"];
        if campaign["session"].is_object() && !log.is_null() {
            campaign["session"]["command_log"] = log.clone();
        }
        self.host
            .request(json!({"op": "save", "campaign": campaign}))?;
        Ok(Value::Null)
    }
}
