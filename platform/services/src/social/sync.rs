//! Social sync core: fetch through a test provider, upsert on (platform, external_id),
//! restore refreshed Instagram and TikTok tokens.

use super::parse::{
    bare, channel_id_from_page, parse_bluesky, parse_discord, parse_instagram, parse_tiktok,
    parse_x, parse_youtube, Post, LIMIT,
};
use serde_json::{json, Value};
use std::collections::HashMap;

const DAY_MS: i64 = 86_400_000;

#[derive(Debug, Clone)]
pub struct SyncSkip(pub String);

#[derive(Debug, Clone)]
pub struct SyncFail(pub String);

#[derive(Debug, Clone)]
pub enum SourceError {
    Skip(SyncSkip),
    Fail(SyncFail),
}

impl SourceError {
    pub fn message(&self) -> String {
        match self {
            SourceError::Skip(s) => s.0.clone(),
            SourceError::Fail(s) => format!("Sync failed: {}", s.0),
        }
    }
}

pub fn only_platform(body: &Value) -> Option<String> {
    body.get("platform")
        .and_then(Value::as_str)
        .map(str::to_string)
}

pub fn include_account(only: Option<&str>, platform: &str) -> bool {
    match only {
        Some(wanted) if !wanted.is_empty() => wanted == platform,
        _ => true,
    }
}

pub fn sync_error_message(skip: bool, message: &str) -> String {
    let text = if skip {
        message.to_string()
    } else {
        format!("Sync failed: {message}")
    };
    text.chars().take(500).collect()
}

pub fn sync_ok_report(posts: usize) -> Value {
    json!({ "ok": true, "posts": posts })
}

pub fn sync_fail_report(error: &str) -> Value {
    json!({ "ok": false, "error": error })
}

pub fn unauthorized_body(reason: &str) -> Value {
    json!({ "error": "unauthorized", "reason": reason })
}

pub fn upsert_identity(platform: &str, external_id: &str) -> Result<(String, String), String> {
    if platform.trim().is_empty() || external_id.trim().is_empty() {
        return Err("A social post needs a platform and an external id.".into());
    }
    Ok((platform.to_string(), external_id.to_string()))
}

#[derive(Debug, Clone)]
pub struct Account {
    pub platform: String,
    pub handle: String,
    pub source_id: String,
    pub enabled: bool,
    pub last_error: String,
}

#[derive(Debug, Clone)]
pub struct StoredToken {
    pub value: String,
    pub updated_at_ms: i64,
}

pub trait TokenStore {
    fn get(&self, key: &str) -> Option<StoredToken>;
    fn set(&mut self, key: &str, value: &str, now_ms: i64);
}

pub trait PostStore {
    fn upsert(&mut self, platform: &str, post: &Post);
    fn get(&self, platform: &str, external_id: &str) -> Option<Post>;
    fn count(&self, platform: &str) -> usize;
}

pub trait AccountStore {
    fn enabled(&self) -> Vec<Account>;
    fn mark_ok(&mut self, platform: &str, source_id: Option<&str>);
    fn mark_error(&mut self, platform: &str, message: &str);
}

#[derive(Debug, Clone)]
pub struct FetchRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FetchResponse {
    pub status: u16,
    pub body: String,
}

pub trait Fetcher {
    fn fetch(&self, req: &FetchRequest) -> Result<FetchResponse, String>;
}

pub trait Env {
    fn get(&self, key: &str) -> Option<String>;
}

#[derive(Default)]
pub struct MapEnv(pub HashMap<String, String>);

impl Env for MapEnv {
    fn get(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }
}

fn get(url: &str) -> FetchRequest {
    FetchRequest {
        method: "GET".into(),
        url: url.into(),
        headers: Vec::new(),
        body: None,
    }
}

#[derive(Debug, Clone)]
pub struct TokenWrite {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone)]
pub enum SourceStep {
    Fetch(FetchRequest),
    Done {
        posts: Vec<Post>,
        tokens: Vec<TokenWrite>,
        source_id: Option<String>,
    },
    Skip(String),
    Fail(String),
}

/// Stateless social fetch plan. Node supplies live HTTP responses in order.
pub fn advance_source(
    account: &Account,
    env: &dyn Env,
    tokens: &dyn TokenStore,
    now_ms: i64,
    responses: &[FetchResponse],
) -> SourceStep {
    match account.platform.as_str() {
        "bluesky" => advance_bluesky(account, responses),
        "youtube" => advance_youtube(account, responses),
        "x" => advance_x(account, env, responses),
        "discord" => advance_discord(account, env, responses),
        "instagram" => advance_instagram(account, env, tokens, now_ms, responses),
        "tiktok" => advance_tiktok(account, env, tokens, responses),
        other => SourceStep::Fail(format!("Unknown platform {other}.")),
    }
}

fn fail_http(url: &str, res: &FetchResponse, with_body: bool) -> SourceStep {
    let host = url.split('/').nth(2).unwrap_or(url);
    if with_body {
        SourceStep::Fail(format!(
            "{host} {}: {}",
            res.status,
            res.body.chars().take(200).collect::<String>()
        ))
    } else {
        SourceStep::Fail(format!("{host} {}", res.status))
    }
}

fn json_after(url: &str, res: &FetchResponse) -> Result<Value, SourceStep> {
    if res.status < 200 || res.status >= 300 {
        return Err(fail_http(url, res, true));
    }
    if res.body.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(&res.body).map_err(|e| SourceStep::Fail(e.to_string()))
}

fn text_after(url: &str, res: &FetchResponse) -> Result<String, SourceStep> {
    if res.status < 200 || res.status >= 300 {
        return Err(fail_http(url, res, false));
    }
    Ok(res.body.clone())
}

fn advance_bluesky(account: &Account, responses: &[FetchResponse]) -> SourceStep {
    let actor = bare(if account.source_id.is_empty() {
        &account.handle
    } else {
        &account.source_id
    });
    if actor.is_empty() {
        return SourceStep::Skip("Set the Bluesky handle (e.g. enedi.bsky.social).".into());
    }
    let url = format!(
        "https://public.api.bsky.app/xrpc/app.bsky.feed.getAuthorFeed?actor={}&limit={LIMIT}&filter=posts_no_replies",
        urlencoding_lite(&actor)
    );
    if responses.is_empty() {
        return SourceStep::Fetch(get(&url));
    }
    match json_after(&url, &responses[0]) {
        Ok(json) => SourceStep::Done {
            posts: parse_bluesky(&json, &actor),
            tokens: Vec::new(),
            source_id: None,
        },
        Err(step) => step,
    }
}

fn youtube_text_request(url: &str) -> FetchRequest {
    FetchRequest {
        method: "GET".into(),
        url: url.into(),
        headers: vec![(
            "user-agent".into(),
            "Mozilla/5.0 (compatible; EnediSocialSync/1.0)".into(),
        )],
        body: None,
    }
}

fn advance_youtube(account: &Account, responses: &[FetchResponse]) -> SourceStep {
    let mut channel = account.source_id.trim().to_string();
    let mut learned = None;
    let mut idx = 0usize;
    if channel.is_empty() {
        let handle = bare(&account.handle);
        if handle.is_empty() {
            return SourceStep::Skip(
                "Set the YouTube handle (e.g. @enedi) or channel id (UC…).".into(),
            );
        }
        let page_url = format!("https://www.youtube.com/@{}", urlencoding_lite(&handle));
        if responses.is_empty() {
            return SourceStep::Fetch(youtube_text_request(&page_url));
        }
        let page = match text_after(&page_url, &responses[0]) {
            Ok(page) => page,
            Err(step) => return step,
        };
        channel = channel_id_from_page(&page);
        if channel.is_empty() {
            return SourceStep::Fail(format!(
                "Could not find the channel id for @{handle}; paste the UC… id instead."
            ));
        }
        learned = Some(channel.clone());
        idx = 1;
    }
    let rss = format!("https://www.youtube.com/feeds/videos.xml?channel_id={channel}");
    if responses.len() <= idx {
        return SourceStep::Fetch(youtube_text_request(&rss));
    }
    match text_after(&rss, &responses[idx]) {
        Ok(xml) => SourceStep::Done {
            posts: parse_youtube(&xml),
            tokens: Vec::new(),
            source_id: learned,
        },
        Err(step) => step,
    }
}

fn advance_x(account: &Account, env: &dyn Env, responses: &[FetchResponse]) -> SourceStep {
    let Some(token) = env.get("X_BEARER_TOKEN").filter(|s| !s.is_empty()) else {
        return SourceStep::Skip("Add X_BEARER_TOKEN to the socialsync function.".into());
    };
    let handle = bare(&account.handle);
    if handle.is_empty() && account.source_id.is_empty() {
        return SourceStep::Skip("Set the X handle.".into());
    }
    let headers = vec![("authorization".into(), format!("Bearer {token}"))];
    let mut id = account.source_id.trim().to_string();
    let mut learned = None;
    let mut idx = 0usize;
    if id.is_empty() {
        let url = format!(
            "https://api.x.com/2/users/by/username/{}",
            urlencoding_lite(&handle)
        );
        if responses.is_empty() {
            return SourceStep::Fetch(FetchRequest {
                method: "GET".into(),
                url,
                headers,
                body: None,
            });
        }
        let user = match json_after(&url, &responses[0]) {
            Ok(user) => user,
            Err(step) => return step,
        };
        id = user
            .pointer("/data/id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if id.is_empty() {
            return SourceStep::Fail(format!("X user @{handle} not found."));
        }
        learned = Some(id.clone());
        idx = 1;
    }
    let url = format!(
        "https://api.x.com/2/users/{id}/tweets?max_results={LIMIT}&exclude=replies,retweets&tweet.fields=created_at"
    );
    if responses.len() <= idx {
        return SourceStep::Fetch(FetchRequest {
            method: "GET".into(),
            url,
            headers,
            body: None,
        });
    }
    match json_after(&url, &responses[idx]) {
        Ok(json) => {
            let author = if handle.is_empty() { id } else { handle };
            SourceStep::Done {
                posts: parse_x(&json, &author),
                tokens: Vec::new(),
                source_id: learned,
            }
        }
        Err(step) => step,
    }
}

fn advance_discord(account: &Account, env: &dyn Env, responses: &[FetchResponse]) -> SourceStep {
    let Some(token) = env.get("DISCORD_BOT_TOKEN").filter(|s| !s.is_empty()) else {
        return SourceStep::Skip("Add DISCORD_BOT_TOKEN to the socialsync function.".into());
    };
    let channel = account.source_id.trim().to_string();
    if channel.is_empty() {
        return SourceStep::Skip("Set the Discord channel id to mirror.".into());
    }
    let headers = vec![("authorization".into(), format!("Bot {token}"))];
    let meta_url = format!("https://discord.com/api/v10/channels/{channel}");
    if responses.is_empty() {
        return SourceStep::Fetch(FetchRequest {
            method: "GET".into(),
            url: meta_url,
            headers,
            body: None,
        });
    }
    let meta = match json_after(&meta_url, &responses[0]) {
        Ok(meta) => meta,
        Err(step) => return step,
    };
    let msg_url = format!("https://discord.com/api/v10/channels/{channel}/messages?limit={LIMIT}");
    if responses.len() < 2 {
        return SourceStep::Fetch(FetchRequest {
            method: "GET".into(),
            url: msg_url,
            headers,
            body: None,
        });
    }
    match json_after(&msg_url, &responses[1]) {
        Ok(messages) => {
            let guild = meta
                .get("guild_id")
                .and_then(Value::as_str)
                .unwrap_or("@me");
            SourceStep::Done {
                posts: parse_discord(&messages, guild, &channel),
                tokens: Vec::new(),
                source_id: None,
            }
        }
        Err(step) => step,
    }
}

fn advance_instagram(
    account: &Account,
    env: &dyn Env,
    tokens: &dyn TokenStore,
    now_ms: i64,
    responses: &[FetchResponse],
) -> SourceStep {
    let stored = tokens.get("instagram_token");
    let mut token = stored
        .as_ref()
        .map(|t| t.value.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| env.get("INSTAGRAM_TOKEN"))
        .unwrap_or_default();
    if token.is_empty() {
        return SourceStep::Skip(
            "Add INSTAGRAM_TOKEN (long-lived) to the socialsync function.".into(),
        );
    }
    let stale = stored
        .as_ref()
        .map(|s| now_ms - s.updated_at_ms > 7 * DAY_MS)
        .unwrap_or(true);
    let mut writes = Vec::new();
    let mut idx = 0usize;
    if stale {
        let url = format!(
            "https://graph.instagram.com/refresh_access_token?grant_type=ig_refresh_token&access_token={}",
            urlencoding_lite(&token)
        );
        if responses.is_empty() {
            return SourceStep::Fetch(get(&url));
        }
        let fresh = match json_after(&url, &responses[0]) {
            Ok(fresh) => fresh,
            Err(step) => return step,
        };
        if let Some(access) = fresh.get("access_token").and_then(Value::as_str) {
            token = access.to_string();
            writes.push(TokenWrite {
                key: "instagram_token".into(),
                value: token.clone(),
            });
        }
        idx = 1;
    }
    let user = if account.source_id.trim().is_empty() {
        "me"
    } else {
        account.source_id.trim()
    };
    let fields = "id,caption,media_type,media_url,thumbnail_url,permalink,timestamp,username";
    let url = format!(
        "https://graph.instagram.com/{user}/media?fields={fields}&limit={LIMIT}&access_token={}",
        urlencoding_lite(&token)
    );
    if responses.len() <= idx {
        return SourceStep::Fetch(get(&url));
    }
    match json_after(&url, &responses[idx]) {
        Ok(json) => SourceStep::Done {
            posts: parse_instagram(&json),
            tokens: writes,
            source_id: None,
        },
        Err(step) => step,
    }
}

fn advance_tiktok(
    account: &Account,
    env: &dyn Env,
    tokens: &dyn TokenStore,
    responses: &[FetchResponse],
) -> SourceStep {
    let key = env.get("TIKTOK_CLIENT_KEY").unwrap_or_default();
    let secret = env.get("TIKTOK_CLIENT_SECRET").unwrap_or_default();
    let stored = tokens.get("tiktok_refresh_token");
    let refresh = stored
        .as_ref()
        .map(|t| t.value.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| env.get("TIKTOK_REFRESH_TOKEN"))
        .unwrap_or_default();
    if key.is_empty() || secret.is_empty() || refresh.is_empty() {
        return SourceStep::Skip(
            "Add TIKTOK_CLIENT_KEY, TIKTOK_CLIENT_SECRET and TIKTOK_REFRESH_TOKEN to the socialsync function.".into(),
        );
    }
    let body = format!(
        "client_key={}&client_secret={}&grant_type=refresh_token&refresh_token={}",
        urlencoding_lite(&key),
        urlencoding_lite(&secret),
        urlencoding_lite(&refresh)
    );
    let token_url = "https://open.tiktokapis.com/v2/oauth/token/";
    if responses.is_empty() {
        return SourceStep::Fetch(FetchRequest {
            method: "POST".into(),
            url: token_url.into(),
            headers: vec![(
                "content-type".into(),
                "application/x-www-form-urlencoded".into(),
            )],
            body: Some(body),
        });
    }
    let grant = match json_after(token_url, &responses[0]) {
        Ok(grant) => grant,
        Err(step) => return step,
    };
    let Some(access) = grant.get("access_token").and_then(Value::as_str) else {
        let detail = grant
            .get("error_description")
            .or_else(|| grant.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("no token");
        return SourceStep::Fail(format!("TikTok token refresh failed: {detail}"));
    };
    let mut writes = Vec::new();
    if let Some(new_refresh) = grant.get("refresh_token").and_then(Value::as_str) {
        if new_refresh != refresh {
            writes.push(TokenWrite {
                key: "tiktok_refresh_token".into(),
                value: new_refresh.to_string(),
            });
        }
    }
    let fields = "id,title,video_description,create_time,cover_image_url,share_url";
    let url = format!("https://open.tiktokapis.com/v2/video/list/?fields={fields}");
    if responses.len() < 2 {
        return SourceStep::Fetch(FetchRequest {
            method: "POST".into(),
            url,
            headers: vec![
                ("authorization".into(), format!("Bearer {access}")),
                ("content-type".into(), "application/json".into()),
            ],
            body: Some(json!({ "max_count": LIMIT }).to_string()),
        });
    }
    match json_after(&url, &responses[1]) {
        Ok(json) => {
            if let Some(code) = json.pointer("/error/code").and_then(Value::as_str) {
                if code != "ok" {
                    let message = json
                        .pointer("/error/message")
                        .and_then(Value::as_str)
                        .unwrap_or(code);
                    return SourceStep::Fail(format!("TikTok: {message}"));
                }
            }
            SourceStep::Done {
                posts: parse_tiktok(&json, &bare(&account.handle)),
                tokens: writes,
                source_id: None,
            }
        }
        Err(step) => step,
    }
}

fn step_to_error(step: SourceStep) -> SourceError {
    match step {
        SourceStep::Skip(message) => SourceError::Skip(SyncSkip(message)),
        SourceStep::Fail(message) => SourceError::Fail(SyncFail(message)),
        SourceStep::Fetch(_) | SourceStep::Done { .. } => {
            SourceError::Fail(SyncFail("social fetch plan stalled".into()))
        }
    }
}

pub fn fetch_platform(
    account: &Account,
    fetch: &dyn Fetcher,
    env: &dyn Env,
    tokens: &mut dyn TokenStore,
    remember: &mut HashMap<String, String>,
    now_ms: i64,
) -> Result<Vec<Post>, SourceError> {
    let mut responses = Vec::new();
    loop {
        match advance_source(account, env, tokens, now_ms, &responses) {
            SourceStep::Fetch(req) => {
                let res = fetch
                    .fetch(&req)
                    .map_err(|e| SourceError::Fail(SyncFail(e)))?;
                responses.push(res);
            }
            SourceStep::Done {
                posts,
                tokens: writes,
                source_id,
            } => {
                for write in writes {
                    tokens.set(&write.key, &write.value, now_ms);
                }
                if let Some(id) = source_id {
                    remember.insert("source_id".into(), id);
                }
                return Ok(posts);
            }
            other => return Err(step_to_error(other)),
        }
    }
}

pub fn sync_all(
    accounts: &mut dyn AccountStore,
    posts: &mut dyn PostStore,
    tokens: &mut dyn TokenStore,
    fetch: &dyn Fetcher,
    env: &dyn Env,
    only: Option<&str>,
    now_ms: i64,
) -> Value {
    let mut report = serde_json::Map::new();
    for account in accounts.enabled() {
        if only.is_some_and(|p| p != account.platform) {
            continue;
        }
        let mut learned = HashMap::new();
        match fetch_platform(&account, fetch, env, tokens, &mut learned, now_ms) {
            Ok(found) => {
                for post in &found {
                    posts.upsert(&account.platform, post);
                }
                accounts.mark_ok(
                    &account.platform,
                    learned.get("source_id").map(String::as_str),
                );
                report.insert(
                    account.platform.clone(),
                    json!({ "ok": true, "posts": found.len() }),
                );
            }
            Err(err) => {
                let message: String = err.message().chars().take(500).collect();
                accounts.mark_error(&account.platform, &message);
                report.insert(
                    account.platform.clone(),
                    json!({ "ok": false, "error": message }),
                );
            }
        }
    }
    Value::Object(report)
}

fn urlencoding_lite(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
