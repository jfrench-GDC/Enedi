//! The browser build's stand-in for `ureq`: the same calls, always offline.
//! The Enedi platform (accounts, store, Google sign-in) is desktop-only for now;
//! every request reports a transport failure, which callers already show as
//! "Can't reach Enedi".

use std::time::Duration;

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

impl Agent {
    pub fn get(&self, _: &str) -> Request {
        Request
    }

    pub fn post(&self, _: &str) -> Request {
        Request
    }

    pub fn put(&self, _: &str) -> Request {
        Request
    }

    pub fn delete(&self, _: &str) -> Request {
        Request
    }

    pub fn patch(&self, _: &str) -> Request {
        Request
    }

    pub fn request(&self, _: &str, _: &str) -> Request {
        Request
    }
}

pub struct Request;

pub struct Transport;

pub enum Error {
    Status(u16, Response),
    Transport(Transport),
}

type Sent = Result<Response, Error>;

impl Request {
    pub fn set(self, _: &str, _: &str) -> Self {
        self
    }

    pub fn query(self, _: &str, _: &str) -> Self {
        self
    }

    pub fn call(self) -> Sent {
        Err(Error::Transport(Transport))
    }

    pub fn send_string(self, _: &str) -> Sent {
        Err(Error::Transport(Transport))
    }

    pub fn send_bytes(self, _: &[u8]) -> Sent {
        Err(Error::Transport(Transport))
    }

    pub fn send_form(self, _: &[(&str, &str)]) -> Sent {
        Err(Error::Transport(Transport))
    }

    pub fn send_json(self, _: impl serde::Serialize) -> Sent {
        Err(Error::Transport(Transport))
    }
}

pub struct Response;

impl Response {
    pub fn status(&self) -> u16 {
        0
    }

    pub fn header(&self, _: &str) -> Option<&str> {
        None
    }

    pub fn all(&self, _: &str) -> Vec<&str> {
        Vec::new()
    }

    pub fn into_reader(self) -> Box<dyn std::io::Read + Send + Sync + 'static> {
        Box::new(std::io::empty())
    }

    pub fn into_string(self) -> std::io::Result<String> {
        Ok(String::new())
    }
}
