//! Native table host. Two clients talk to one saved campaign.
//!
//! The host restores session presence from the campaign file, applies attached
//! procedure commands, and projects each seat. It does not start Python.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{json, Value};

use crate::session_host::session_host;

pub struct NativeHost {
    pub path: String,
    pub campaign_id: String,
    state: Mutex<Value>,
}

impl NativeHost {
    pub fn open(path: &str, campaign_id: &str, campaign: Value) -> Result<Self, String> {
        let restored = call(json!({
            "op": "restore",
            "path": path,
            "campaign_id": campaign_id,
        }))?;
        let mut state = restored.get("state").cloned().unwrap_or(json!({}));
        let already = state
            .get("campaigns")
            .and_then(|campaigns| campaigns.get(campaign_id))
            .is_some();
        if !already {
            let saved = call(json!({
                "op": "save",
                "state": state,
                "campaign_id": campaign_id,
                "campaign": campaign,
            }))?;
            state = saved.get("state").cloned().unwrap_or(state);
        }
        persist(path, campaign_id, &state)?;
        Ok(Self {
            path: path.to_string(),
            campaign_id: campaign_id.to_string(),
            state: Mutex::new(state),
        })
    }

    pub fn request(&self, body: Value) -> Result<Value, String> {
        let mut request = body;
        let mut state = self.state.lock().map_err(|err| err.to_string())?;
        request["state"] = state.clone();
        if request.get("campaign_id").is_none() {
            request["campaign_id"] = json!(self.campaign_id);
        }
        if request.get("path").is_none() {
            request["path"] = json!(self.path);
        }
        let response = call(request)?;
        if let Some(next) = response.get("state") {
            *state = next.clone();
            persist(&self.path, &self.campaign_id, next)?;
        }
        Ok(response)
    }
}

fn persist(path: &str, campaign_id: &str, state: &Value) -> Result<(), String> {
    let saved = call(json!({
        "op": "persist",
        "state": state,
        "path": path,
        "campaign_id": campaign_id,
    }))?;
    if saved.get("ok") == Some(&json!(true)) {
        Ok(())
    } else {
        Err(saved
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("could not persist session presence")
            .to_string())
    }
}

fn call(request: Value) -> Result<Value, String> {
    let body = session_host(&request.to_string())?;
    serde_json::from_str(&body).map_err(|err| err.to_string())
}

pub fn serve(_host: Arc<NativeHost>, addr: &str) -> Result<TcpListener, String> {
    let listener = TcpListener::bind(addr).map_err(|err| err.to_string())?;
    listener
        .set_nonblocking(false)
        .map_err(|err| err.to_string())?;
    Ok(listener)
}

pub fn serve_forever(host: Arc<NativeHost>, listener: TcpListener) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let host = Arc::clone(&host);
        thread::spawn(move || {
            let _ = handle(host, stream);
        });
    }
}

fn handle(host: Arc<NativeHost>, mut stream: TcpStream) -> Result<(), String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let n = stream.read(&mut chunk).map_err(|err| err.to_string())?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        if buf.len() > 1_000_000 {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("").trim();
    let request: Value = if body.is_empty() {
        json!({"op": "lobby", "connection_id": "table"})
    } else {
        serde_json::from_str(body).map_err(|err| err.to_string())?
    };
    let response = host.request(request)?;
    let payload = response.to_string();
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        payload.len(),
        payload
    );
    stream
        .write_all(reply.as_bytes())
        .map_err(|err| err.to_string())?;
    Ok(())
}
