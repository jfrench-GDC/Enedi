use serde_json::{json, Value};

use enedi_core::session_host::session_host;

pub const CLI_CONNECTION: &str = "cli";

#[derive(Debug, Clone)]
pub struct Presence {
    pub state: Value,
}

impl Default for Presence {
    fn default() -> Self {
        Self::new()
    }
}

impl Presence {
    pub fn new() -> Self {
        Self {
            state: json!({"campaigns": {}, "connections": {}}),
        }
    }

    pub fn save(&mut self, campaign_id: &str, campaign: &Value) -> Result<Value, String> {
        self.call(json!({
            "op": "save",
            "campaign_id": campaign_id,
            "campaign": campaign,
        }))
    }

    pub fn attach(&mut self, connection_id: &str, campaign_id: &str) -> Result<Value, String> {
        self.call(json!({
            "op": "attach",
            "connection_id": connection_id,
            "campaign_id": campaign_id,
        }))
    }

    pub fn detach(&mut self, connection_id: &str) -> Result<Value, String> {
        self.call(json!({
            "op": "detach",
            "connection_id": connection_id,
        }))
    }

    pub fn submit(&mut self, connection_id: &str, command: &Value) -> Result<Value, String> {
        self.call(json!({
            "op": "submit",
            "connection_id": connection_id,
            "command": command,
        }))
    }

    fn call(&mut self, mut request: Value) -> Result<Value, String> {
        request["state"] = self.state.clone();
        let raw = session_host(&request.to_string())?;
        let body: Value = serde_json::from_str(&raw).map_err(|err| err.to_string())?;
        if let Some(state) = body.get("state") {
            self.state = state.clone();
        }
        Ok(body)
    }
}
