//! The browser build's stand-in for `ureq`: the same blocking calls over a
//! synchronous `XMLHttpRequest`.
//!
//! Enedi platform calls (Neon Auth, the Data API, the sync and shop functions)
//! go through the table's `/api/platform` relay: browsers refuse to set the
//! `Origin` and `Cookie` headers Neon Auth needs, and hide its `Set-Cookie`
//! replies. The relay forwards only to the platform addresses the table is
//! configured with. Other https links (store package links, News pictures) are
//! fetched directly and need the far side to allow cross-origin reads.

use std::io::Cursor;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

pub struct Agent;

pub struct AgentBuilder;

impl AgentBuilder {
    pub fn new() -> Self {
        Self
    }

    pub fn timeout_connect(self, _: Duration) -> Self {
        self
    }

    pub fn timeout(self, _: Duration) -> Self {
        self
    }

    pub fn user_agent(self, _: &str) -> Self {
        self
    }

    pub fn build(self) -> Agent {
        Agent
    }
}

#[allow(dead_code)]
impl Agent {
    pub fn get(&self, url: &str) -> Request {
        self.request("GET", url)
    }

    pub fn post(&self, url: &str) -> Request {
        self.request("POST", url)
    }

    pub fn put(&self, url: &str) -> Request {
        self.request("PUT", url)
    }

    pub fn delete(&self, url: &str) -> Request {
        self.request("DELETE", url)
    }

    pub fn patch(&self, url: &str) -> Request {
        self.request("PATCH", url)
    }

    pub fn request(&self, method: &str, url: &str) -> Request {
        Request {
            method: method.into(),
            url: url.into(),
            headers: Vec::new(),
        }
    }
}

pub struct Request {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
}

pub struct Transport;

pub enum Error {
    Status(u16, Response),
    Transport(Transport),
}

type Sent = Result<Response, Error>;

#[allow(dead_code)]
impl Request {
    pub fn set(mut self, name: &str, value: &str) -> Self {
        self.headers
            .retain(|(known, _)| !known.eq_ignore_ascii_case(name));
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn query(mut self, name: &str, value: &str) -> Self {
        let mark = if self.url.contains('?') { '&' } else { '?' };
        self.url = format!(
            "{}{mark}{}={}",
            self.url,
            crate::platform::encode(name),
            crate::platform::encode(value)
        );
        self
    }

    pub fn call(self) -> Sent {
        self.send(None)
    }

    pub fn send_string(self, body: &str) -> Sent {
        self.send(Some(body.as_bytes()))
    }

    pub fn send_bytes(self, body: &[u8]) -> Sent {
        self.send(Some(body))
    }

    pub fn send_form(self, fields: &[(&str, &str)]) -> Sent {
        let body = fields
            .iter()
            .map(|(name, value)| {
                format!(
                    "{}={}",
                    crate::platform::encode(name),
                    crate::platform::encode(value)
                )
            })
            .collect::<Vec<_>>()
            .join("&");
        self.set("Content-Type", "application/x-www-form-urlencoded")
            .send(Some(body.as_bytes()))
    }

    pub fn send_json(self, body: impl serde::Serialize) -> Sent {
        let body = serde_json::to_vec(&body).map_err(|_| Error::Transport(Transport))?;
        self.set("Content-Type", "application/json")
            .send(Some(&body))
    }

    fn send(self, body: Option<&[u8]>) -> Sent {
        let response = if relayed(&self.url) {
            self.relay(body)
        } else {
            self.direct(body)
        }
        .ok_or(Error::Transport(Transport))?;
        if response.status >= 400 {
            return Err(Error::Status(response.status, response));
        }
        Ok(response)
    }

    fn relay(&self, body: Option<&[u8]>) -> Option<Response> {
        let envelope = json!({
            "method": self.method,
            "url": self.url,
            "headers": self.headers,
            "body": body.map(|body| STANDARD.encode(body)),
        })
        .to_string();
        let (status, text) = crate::net::fetch_blocking(
            "POST",
            "/api/platform",
            &[
                ("Content-Type", "application/json"),
                ("Accept", "application/json"),
            ],
            Some(envelope.as_bytes()),
        )
        .ok()?;
        if status != 200 {
            return None;
        }
        let reply: Value = serde_json::from_str(&text).ok()?;
        let headers = reply["headers"]
            .as_array()?
            .iter()
            .filter_map(|pair| {
                Some((
                    pair[0].as_str()?.to_ascii_lowercase(),
                    pair[1].as_str()?.to_string(),
                ))
            })
            .collect();
        let body = STANDARD
            .decode(reply["body"].as_str().unwrap_or_default())
            .ok()?;
        Some(Response {
            status: reply["status"].as_u64()? as u16,
            headers,
            body,
        })
    }

    fn direct(&self, body: Option<&[u8]>) -> Option<Response> {
        if !self.url.starts_with("https://") {
            return None;
        }
        let xhr = web_sys::XmlHttpRequest::new().ok()?;
        xhr.open_with_async(&self.method, &self.url, false).ok()?;
        // Bytes come back intact as one char per byte under this charset.
        xhr.override_mime_type("text/plain; charset=x-user-defined")
            .ok()?;
        for (name, value) in &self.headers {
            let _ = xhr.set_request_header(name, value);
        }
        xhr.send_with_opt_u8_array(body).ok()?;
        let status = xhr.status().ok()?;
        if status == 0 {
            return None;
        }
        let text = xhr.response_text().ok()??;
        let body = text.chars().map(|c| (c as u32 & 0xFF) as u8).collect();
        let headers = xhr
            .get_all_response_headers()
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let (name, value) = line.split_once(':')?;
                Some((name.trim().to_ascii_lowercase(), value.trim().to_string()))
            })
            .collect();
        Some(Response {
            status,
            headers,
            body,
        })
    }
}

/// Addresses the table relays: the platform's own services, nothing else.
fn relayed(url: &str) -> bool {
    [
        crate::platform::auth_url(),
        crate::platform::rest_url(),
        crate::platform::sync_url(),
        crate::platform::shop_url(),
    ]
    .iter()
    .any(|base| url.starts_with(base.trim_end_matches('/')))
}

pub struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Response {
    pub fn status(&self) -> u16 {
        self.status
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        let name = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn all(&self, name: &str) -> Vec<&str> {
        let name = name.to_ascii_lowercase();
        self.headers
            .iter()
            .filter(|(known, _)| *known == name)
            .map(|(_, value)| value.as_str())
            .collect()
    }

    pub fn into_reader(self) -> Box<dyn std::io::Read + Send + Sync + 'static> {
        Box::new(Cursor::new(self.body))
    }

    pub fn into_string(self) -> std::io::Result<String> {
        String::from_utf8(self.body)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))
    }
}
