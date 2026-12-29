//! Social parsers, with types. The parsing is `enedi_core::platform::social`,
//! which the Rust host's own sync uses too.

use enedi_core::platform::social as core;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub use enedi_core::platform::social::{bare, channel_id_from_page, LIMIT};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Post {
    pub external_id: String,
    pub author: String,
    pub text: String,
    pub url: String,
    pub media_url: String,
    pub posted_at: String,
}

fn typed(posts: Vec<Value>) -> Vec<Post> {
    serde_json::from_value(json!(posts)).expect("the parsers answer in the shape of a post")
}

pub fn parse_bluesky(json: &Value, handle: &str) -> Vec<Post> {
    typed(core::parse_bluesky(json, handle))
}

pub fn parse_youtube(xml: &str) -> Vec<Post> {
    typed(core::parse_youtube(xml))
}

pub fn parse_x(json: &Value, handle: &str) -> Vec<Post> {
    typed(core::parse_x(json, handle))
}

pub fn parse_discord(messages: &Value, guild_id: &str, channel_id: &str) -> Vec<Post> {
    typed(core::parse_discord(messages, guild_id, channel_id))
}

pub fn parse_instagram(json: &Value) -> Vec<Post> {
    typed(core::parse_instagram(json))
}

pub fn parse_tiktok(json: &Value, handle: &str) -> Vec<Post> {
    typed(core::parse_tiktok(json, handle))
}
