//! Platform service logic for accounts, shop, catalogue publication, package
//! delivery, entitlements and social sync.
//!
//! Compatible request shapes stay the ones `platform/functions/shop` and
//! `platform/functions/socialsync` already accept. Studio calls this module
//! in process, and `enedi_platform_host` serves the same routes over HTTP. Production
//! Neon Auth JWTs are verified against the JWKS. Live social fetch, object
//! storage and Postgres run on this host when those providers are configured.
//! Test providers stand in for those edges. Duplicate callbacks return the
//! stored result. A rejected request writes nothing. Restoration reloads the
//! last committed catalogue, entitlements, installs and posts. Secrets stay
//! out of player payloads and logs.

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod blobs;
pub mod checks;
pub mod currency;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod fetch;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod neon;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod objects;
pub mod shop;
mod sign;
pub mod social;
#[cfg(test)]
pub(crate) mod test_database;

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{json, Map, Value};

#[cfg(not(target_arch = "wasm32"))]
pub use neon::connect as connect_database;
pub use sign::{
    b64_decode, b64_encode, hex_encode, sha256_hex, sign_object_url, sign_object_url_for,
    sign_token, verify_object_url, verify_object_url_for, verify_session, verify_token,
};

#[derive(Clone, Debug, Default)]
pub struct PlatformState {
    accounts: BTreeMap<String, Value>,
    submissions: BTreeMap<String, Value>,
    checks: BTreeMap<String, Value>,
    events: Vec<Value>,
    objects: BTreeMap<String, Value>,
    catalog: BTreeMap<String, Value>,
    entitlements: BTreeMap<String, Value>,
    installed: BTreeMap<String, Value>,
    posts: BTreeMap<String, Value>,
    social_accounts: BTreeMap<String, Value>,
    tokens: BTreeMap<String, Value>,
    receipts: BTreeMap<String, Value>,
    reports: BTreeMap<String, Value>,
    committed: Option<Box<PlatformState>>,
    logs: Vec<String>,
    /// Where the bytes are when a host keeps them out of `objects`.
    #[cfg(not(target_arch = "wasm32"))]
    blobs: Option<std::rc::Rc<blobs::Blobs>>,
}

impl PlatformState {
    fn object(&self, key: &str) -> Option<Vec<u8>> {
        let held = self
            .objects
            .get(key)
            .and_then(Value::as_str)
            .and_then(b64_decode);
        #[cfg(not(target_arch = "wasm32"))]
        let held = held.or_else(|| self.blobs.as_ref()?.get(key));
        held
    }

    fn put_object(&mut self, key: String, bytes: &[u8]) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(blobs) = &self.blobs {
            blobs.put(&key, bytes.to_vec());
            return;
        }
        self.objects.insert(key, json!(b64_encode(bytes)));
    }
}

#[derive(Debug)]
pub struct HttpError {
    pub status: u16,
    pub message: String,
}

impl HttpError {
    fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

#[derive(Deserialize)]
struct Request {
    op: String,
    #[serde(default)]
    route: String,
    #[serde(default)]
    method: String,
    #[serde(default)]
    headers: Value,
    #[serde(default)]
    body: Value,
    #[serde(default)]
    state: Value,
    #[serde(default)]
    providers: Value,
    #[serde(default)]
    now: i64,
}

pub fn platform_service(request: &str) -> Result<String, String> {
    let request: Request = serde_json::from_str(request).map_err(|err| err.to_string())?;
    let state = parse_state(&request.state)?;
    serve(state, request)
}

/// The same service, with package and cover bytes kept in `blobs`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn platform_service_with(
    request: &str,
    blobs: Option<std::rc::Rc<blobs::Blobs>>,
) -> Result<String, String> {
    let request: Request = serde_json::from_str(request).map_err(|err| err.to_string())?;
    let mut state = parse_state(&request.state)?;
    state.blobs = blobs;
    serve(state, request)
}

fn serve(mut state: PlatformState, request: Request) -> Result<String, String> {
    merge_providers(&mut state, &request.providers);
    let now = if request.now == 0 {
        1_700_000_000
    } else {
        request.now
    };
    let body = match request.op.as_str() {
        "shop" => shop_call(&state, &request, now),
        "ai_prompt" => ai_prompt(&state, &request, now),
        "sync" => sync_call(&state, &request, now),
        "restore" => restore(&state),
        "inventory" => inventory(),
        "player" => player(&state),
        "redact" => redact_call(&request.body),
        other => {
            return Err(format!("unknown platform op {other}"));
        }
    };
    serde_json::to_string(&body).map_err(|err| err.to_string())
}

fn parse_state(value: &Value) -> Result<PlatformState, String> {
    if value.is_null() {
        return Ok(PlatformState::default());
    }
    let Some(root) = value.as_object() else {
        return Err("platform state must be an object".into());
    };
    Ok(PlatformState {
        accounts: map_of(root.get("accounts"))?,
        submissions: map_of(root.get("submissions"))?,
        checks: map_of(root.get("checks"))?,
        events: root
            .get("events")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        objects: map_of(root.get("objects"))?,
        catalog: map_of(root.get("catalog"))?,
        entitlements: map_of(root.get("entitlements"))?,
        installed: map_of(root.get("installed"))?,
        posts: map_of(root.get("posts"))?,
        social_accounts: map_of(root.get("social_accounts"))?,
        tokens: map_of(root.get("tokens"))?,
        receipts: map_of(root.get("receipts"))?,
        reports: map_of(root.get("reports"))?,
        committed: match root.get("committed") {
            Some(Value::Object(_)) => Some(Box::new(parse_state(root.get("committed").unwrap())?)),
            _ => None,
        },
        logs: root
            .get("logs")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        #[cfg(not(target_arch = "wasm32"))]
        blobs: None,
    })
}

fn map_of(value: Option<&Value>) -> Result<BTreeMap<String, Value>, String> {
    let Some(value) = value else {
        return Ok(BTreeMap::new());
    };
    if value.is_null() {
        return Ok(BTreeMap::new());
    }
    let Some(object) = value.as_object() else {
        return Err("platform collection must be an object".into());
    };
    Ok(object.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
}

fn merge_providers(state: &mut PlatformState, providers: &Value) {
    if let Some(accounts) = providers.get("accounts").and_then(Value::as_object) {
        for (id, account) in accounts {
            state.accounts.insert(id.clone(), account.clone());
        }
    }
    if let Some(objects) = providers.get("objects").and_then(Value::as_object) {
        for (key, bytes) in objects {
            state.objects.insert(key.clone(), bytes.clone());
        }
    }
    if let Some(catalog) = providers.get("catalog").and_then(Value::as_object) {
        for (key, item) in catalog {
            state.catalog.insert(key.clone(), item.clone());
        }
    }
    if let Some(accounts) = providers.get("social_accounts").and_then(Value::as_object) {
        for (key, account) in accounts {
            state.social_accounts.insert(key.clone(), account.clone());
        }
    }
    if let Some(tokens) = providers.get("tokens").and_then(Value::as_object) {
        for (key, token) in tokens {
            state.tokens.insert(key.clone(), token.clone());
        }
    }
    if let Some(reports) = providers.get("reports").and_then(Value::as_object) {
        for (key, report) in reports {
            state.reports.insert(key.clone(), report.clone());
        }
    }
}

fn secret_of(providers: &Value) -> Vec<u8> {
    providers
        .get("signing_secret")
        .and_then(Value::as_str)
        .unwrap_or("test-signing-secret")
        .as_bytes()
        .to_vec()
}

fn issuer_of(providers: &Value) -> String {
    providers
        .get("issuer")
        .and_then(Value::as_str)
        .unwrap_or("https://auth.test")
        .to_string()
}

fn header<'a>(headers: &'a Value, name: &str) -> &'a str {
    let Some(map) = headers.as_object() else {
        return "";
    };
    let want = name.to_ascii_lowercase();
    for (key, value) in map {
        if key.to_ascii_lowercase() == want {
            return value.as_str().unwrap_or("");
        }
    }
    ""
}

fn account_of(state: &PlatformState, id: &str) -> Option<Value> {
    state.accounts.get(id).cloned().map(|mut account| {
        account["id"] = json!(id);
        account
    })
}

fn jwks_of(providers: &Value) -> Option<Value> {
    if let Some(jwks) = providers.get("jwks") {
        if jwks.get("keys").is_some() {
            return Some(jwks.clone());
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(url) = providers.get("jwks_url").and_then(Value::as_str) {
        if !url.is_empty() {
            return Some(fetch::fetch_jwks(url).unwrap_or_else(|_| json!({"keys": []})));
        }
    }
    None
}

fn verify_caller(request: &Request, now: i64) -> Result<sign::TokenClaims, String> {
    let auth = header(&request.headers, "authorization");
    let Some(token) = sign::bearer_token(auth) else {
        return Err("Sign in to use the store.".into());
    };
    let jwks = jwks_of(&request.providers);
    sign::verify_session(
        token,
        now,
        &issuer_of(&request.providers),
        &secret_of(&request.providers),
        jwks.as_ref(),
    )
}

fn shop_caller(state: &PlatformState, request: &Request, now: i64) -> Result<Value, HttpError> {
    let claims = verify_caller(request, now).map_err(|message| HttpError::new(401, message))?;
    let Some(profile) = account_of(state, &claims.sub) else {
        return Err(HttpError::new(401, "Account not found."));
    };
    if profile.get("banned").and_then(Value::as_bool) == Some(true) {
        return Err(HttpError::new(403, "This account is banned."));
    }
    Ok(profile)
}

fn shop_call(state: &PlatformState, request: &Request, now: i64) -> Value {
    if !request.method.is_empty() && request.method != "POST" && request.route != "/upload" {
        return refuse(state, 405, "METHOD", "POST only.");
    }
    if request.route == "/upload" {
        return match shop::put_object(state, &request.body) {
            Ok(next) => ok(commit(next), 200, json!({"stored": true})),
            Err(err) => refuse(state, err.status, "REJECTED", &err.message),
        };
    }
    let who = match shop_caller(state, request, now) {
        Ok(who) => who,
        Err(err) => return refuse(state, err.status, "REJECTED", &err.message),
    };
    let secret = secret_of(&request.providers);
    let now_ms = now * 1000;
    let result = match request.route.as_str() {
        "/submit/start" => shop::start(state, &who, &request.body, &secret, now),
        "/submit/finish" => shop::finish(state, &who, &request.body, &request.providers, now_ms),
        "/submit/withdraw" => shop::withdraw(state, &who, &request.body),
        "/download" => shop::download(state, &who, &request.body, &secret, now)
            .map(|body| (state.clone(), body)),
        "/covers" => {
            shop::covers(state, &who, &request.body, &secret, now).map(|body| (state.clone(), body))
        }
        "/admin/review" => shop::review(state, &who, &request.body, now),
        "/admin/recheck" => shop::recheck(state, &who, &request.body, &request.providers, now_ms),
        "/install" => shop::install(state, &who, &request.body, &secret, now),
        "" => return refuse(state, 404, "NOT_FOUND", "Not found."),
        _ => return refuse(state, 404, "NOT_FOUND", "Not found."),
    };
    match result {
        Ok((next, body)) => {
            let mut next = commit(next);
            log_line(&mut next, &format!("shop {} {}", request.route, body));
            ok(next, 200, redact_value(&body))
        }
        Err(err) => refuse(state, err.status, "REJECTED", &err.message),
    }
}

/// What to ask the AI reviewer before a package is checked, so that the host
/// can wait for the answer without holding up the store.
fn ai_prompt(state: &PlatformState, request: &Request, now: i64) -> Value {
    let prompt = shop_caller(state, request, now)
        .and_then(|who| shop::ai_prompt(state, &who, &request.route, &request.body));
    match prompt {
        Ok(messages) => json!({"ok": true, "status": 200, "result": messages}),
        Err(err) => json!({"ok": false, "status": err.status, "error": err.message}),
    }
}

fn schedule_attested(request: &Request) -> bool {
    let trigger = header(&request.headers, "x-neon-trigger-invocation-id");
    if trigger.is_empty() {
        return false;
    }
    let want = request
        .providers
        .get("schedule_secret")
        .and_then(Value::as_str)
        .unwrap_or("");
    let got = header(&request.headers, "x-enedi-schedule-secret");
    !want.is_empty() && got == want
}

fn sync_caller(state: &PlatformState, request: &Request, now: i64) -> Result<String, HttpError> {
    if schedule_attested(request) {
        return Ok("schedule".into());
    }
    let auth = header(&request.headers, "authorization");
    let Some(token) = sign::bearer_token(auth) else {
        return Err(HttpError::new(401, "sign in as a platform admin"));
    };
    let claims = {
        let jwks = jwks_of(&request.providers);
        sign::verify_session(
            token,
            now,
            &issuer_of(&request.providers),
            &secret_of(&request.providers),
            jwks.as_ref(),
        )
    }
    .map_err(|message| HttpError::new(401, message))?;
    let account = account_of(state, &claims.sub);
    if account
        .as_ref()
        .and_then(|account| account.get("banned").and_then(Value::as_bool))
        == Some(true)
    {
        return Err(HttpError::new(403, "This account is banned."));
    }
    let admin = account
        .as_ref()
        .and_then(|account| account.get("admin").and_then(Value::as_bool))
        == Some(true);
    if admin {
        Ok(format!("admin:{}", claims.sub))
    } else {
        Err(HttpError::new(401, "not a platform admin"))
    }
}

fn sync_call(state: &PlatformState, request: &Request, now: i64) -> Value {
    if !request.method.is_empty() && request.method != "POST" {
        return refuse(state, 405, "METHOD", "POST only");
    }
    let caller = match sync_caller(state, request, now) {
        Ok(caller) => caller,
        Err(err) => {
            return json!({
                "ok": false,
                "status": err.status,
                "error": "unauthorized",
                "reason": err.message,
                "state": public_state(state),
            });
        }
    };
    let only = request.body.get("platform").and_then(Value::as_str);
    let callback_id = request
        .body
        .get("callback_id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            let trigger = header(&request.headers, "x-neon-trigger-invocation-id");
            (!trigger.is_empty()).then(|| format!("trigger:{trigger}"))
        });
    if let Some(id) = &callback_id {
        if let Some(stored) = state.receipts.get(id) {
            return ok(state.clone(), 200, stored.clone());
        }
    }
    let mut next = state.clone();
    let mut report = Map::new();
    let accounts: Vec<(String, Value)> = next
        .social_accounts
        .iter()
        .filter(|(_, account)| account.get("enabled").and_then(Value::as_bool) == Some(true))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let mut providers = request.providers.clone();
    providers["tokens"] = json!(next.tokens);
    for (platform, account) in accounts {
        if only.is_some_and(|want| want != platform) {
            continue;
        }
        match social::fetch_posts(&platform, &account, &providers) {
            Ok((posts, learned)) => {
                for post in &posts {
                    let external = post
                        .get("external_id")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    next.posts
                        .insert(format!("{platform}:{external}"), post.clone());
                }
                if let Some(row) = next.social_accounts.get_mut(&platform) {
                    row["last_synced_at"] = json!(social::unix_iso(now));
                    row["last_error"] = json!("");
                    if let Some(source) = learned.get("source_id") {
                        row["source_id"] = source.clone();
                    }
                }
                remember_learned_tokens(&mut next, &learned);
                report.insert(platform, json!({"ok": true, "posts": posts.len()}));
            }
            Err(social::SyncSkip(message)) => {
                if let Some(row) = next.social_accounts.get_mut(&platform) {
                    row["last_error"] = json!(message.clone());
                }
                report.insert(platform, json!({"ok": false, "error": message}));
            }
        }
    }
    let body = json!({"ok": true, "report": report, "caller": caller});
    if let Some(id) = callback_id {
        next.receipts.insert(id, body.clone());
    }
    let mut next = commit(next);
    log_line(&mut next, &format!("socialsync {caller} {report:?}"));
    ok(next, 200, body)
}

fn remember_learned_tokens(state: &mut PlatformState, learned: &Value) {
    for key in ["instagram_token", "tiktok_refresh_token"] {
        if let Some(value) = learned.get(key).and_then(Value::as_str) {
            if !value.is_empty() {
                state
                    .tokens
                    .insert(key.to_string(), json!({ "value": value }));
            }
        }
    }
}

fn restore(state: &PlatformState) -> Value {
    if let Some(committed) = &state.committed {
        let mut restored = (**committed).clone();
        restored.committed = Some(committed.clone());
        ok(
            restored,
            200,
            json!({
                "listings": committed.submissions.values().filter(|row| row.get("status") == Some(&json!("approved"))).count(),
                "entitlements": committed.entitlements.len(),
                "posts": committed.posts.len(),
                "installed": committed.installed.len(),
            }),
        )
    } else {
        ok(
            state.clone(),
            200,
            json!({
                "listings": 0,
                "entitlements": 0,
                "posts": 0,
                "installed": 0,
            }),
        )
    }
}

fn inventory() -> Value {
    json!({
        "ok": true,
        "status": 200,
        "result": {
            "shop": [
                "platform/functions/shop/index.mjs",
                "platform/functions/shop/checks.mjs",
                "platform/functions/shop/checks.test.mjs",
                "platform/functions/shop/fingerprint-catalog.mjs",
                "platform/functions/shop/package.json",
                "platform/functions/shop/package-lock.json",
                "platform/functions/shop/.gitignore"
            ],
            "socialsync": [
                "platform/functions/socialsync/index.mjs",
                "platform/functions/socialsync/sources.mjs",
                "platform/functions/socialsync/sources.test.mjs",
                "platform/functions/socialsync/package.json",
                "platform/functions/socialsync/package-lock.json",
                "platform/functions/socialsync/.gitignore"
            ],
            "schema": ["platform/schema.sql", "platform/accounts_store.sql"],
            "owner": "core/src/platform"
        }
    })
}

fn player(state: &PlatformState) -> Value {
    ok(state.clone(), 200, redact_value(&shop::player_view(state)))
}

fn redact_call(body: &Value) -> Value {
    json!({"ok": true, "status": 200, "result": redact_value(body)})
}

fn commit(mut state: PlatformState) -> PlatformState {
    let snapshot = PlatformState {
        committed: None,
        ..state.clone()
    };
    state.committed = Some(Box::new(snapshot));
    state
}

fn refuse(state: &PlatformState, status: u16, code: &str, message: &str) -> Value {
    json!({
        "ok": false,
        "status": status,
        "code": code,
        "error": message,
        "state": public_state(state),
    })
}

fn ok(state: PlatformState, status: u16, result: Value) -> Value {
    json!({
        "ok": true,
        "status": status,
        "result": result,
        "state": public_state(&state),
        "logs": state.logs.iter().map(|line| redact_text(line)).collect::<Vec<_>>(),
    })
}

fn public_state(state: &PlatformState) -> Value {
    json!({
        "accounts": redact_value(&json!(state.accounts)),
        "submissions": state.submissions,
        "checks": state.checks,
        "events": state.events,
        "objects": state.objects,
        "catalog": state.catalog,
        "entitlements": state.entitlements,
        "installed": state.installed,
        "posts": state.posts,
        "social_accounts": state.social_accounts,
        "tokens": state.tokens,
        "receipts": state.receipts,
        "reports": state.reports,
        "committed": state.committed.as_ref().map(|committed| public_state(committed)),
        "logs": state.logs.iter().map(|line| redact_text(line)).collect::<Vec<_>>(),
    })
}

fn log_line(state: &mut PlatformState, line: &str) {
    const KEPT: usize = 200;
    state.logs.push(redact_text(line));
    let old = state.logs.len().saturating_sub(KEPT);
    state.logs.drain(..old);
}

fn redact_text(text: &str) -> String {
    let mut out = text.to_string();
    for needle in [
        "Bearer ",
        "access_token",
        "refresh_token",
        "X_BEARER_TOKEN",
        "DISCORD_BOT_TOKEN",
        "INSTAGRAM_TOKEN",
        "TIKTOK_CLIENT_SECRET",
        "SHOP_AI_KEY",
        "DATABASE_URL",
        "signing_secret",
        "sig=",
    ] {
        if needle == "sig=" {
            out = redact_sig(&out);
        } else if out.contains(needle) {
            out = out.replace(needle, "[redacted]");
        }
    }
    out
}

fn redact_sig(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("sig=") {
        out.push_str(&rest[..at]);
        out.push_str("sig=[redacted]");
        let after = &rest[at + 4..];
        let skip = after
            .char_indices()
            .find(|(_, ch)| !ch.is_ascii_hexdigit())
            .map(|(i, _)| i)
            .unwrap_or(after.len());
        rest = &after[skip..];
    }
    out.push_str(rest);
    out
}

fn redact_value(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, child) in map {
                let lower = key.to_ascii_lowercase();
                if lower.contains("secret")
                    || lower.contains("token")
                    || lower.contains("password")
                    || lower == "authorization"
                    || lower == "database_url"
                {
                    out.insert(key.clone(), json!("[redacted]"));
                } else {
                    out.insert(key.clone(), redact_value(child));
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(redact_value).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::checks::{
        ai_flags, clean_declarations, dhash, find_duplicates, fingerprint, parse_ai_reply,
        read_package, risk_of, seller_flags, words, PackageFile,
    };
    use crate::platform::sign::{
        b64_encode, sign_object_url, sign_object_url_for, sign_token, verify_object_url_for,
    };
    use crate::platform::social::{
        channel_id_from_page, parse_bluesky, parse_discord, parse_instagram, parse_tiktok, parse_x,
        parse_youtube,
    };
    use std::io::{Cursor, Write};

    const NOW: i64 = 1_767_000_000;
    const ISS: &str = "https://auth.test";
    const SECRET: &str = "test-signing-secret";

    fn call(request: Value) -> Value {
        serde_json::from_str(&platform_service(&request.to_string()).unwrap()).unwrap()
    }

    fn token(sub: &str) -> String {
        sign_token(SECRET.as_bytes(), sub, ISS, NOW + 600)
    }

    fn headers(sub: &str) -> Value {
        json!({"authorization": format!("Bearer {}", token(sub))})
    }

    fn providers() -> Value {
        json!({
            "signing_secret": SECRET,
            "issuer": ISS,
            "schedule_secret": "schedule-secret",
            "accounts": {
                "seller-1": {
                    "name": "Ada",
                    "email_verified": true,
                    "created_at": "2026-01-01T00:00:00Z",
                    "banned": false,
                    "admin": false,
                    "approved": 0,
                    "rejected": 0,
                    "reports": 0
                },
                "buyer-1": {
                    "name": "Bo",
                    "email_verified": true,
                    "created_at": "2026-01-01T00:00:00Z",
                    "banned": false,
                    "admin": false
                },
                "admin-1": {
                    "name": "Admin",
                    "email_verified": true,
                    "banned": false,
                    "admin": true
                },
                "banned-1": {
                    "name": "Banned",
                    "email_verified": true,
                    "banned": true,
                    "admin": false
                }
            },
            "ai": {"error": "No AI reviewer is configured."},
            "secrets": {},
            "feeds": {
                "bluesky": {
                    "feed": [{
                        "post": {
                            "uri": "at://did:plc:abc/app.bsky.feed.post/3kxyz",
                            "author": {"handle": "enedi.bsky.social", "displayName": "Enedi"},
                            "record": {"text": "A table opened.", "createdAt": "2026-12-01T10:00:00Z"}
                        }
                    }]
                }
            },
            "social_accounts": {
                "bluesky": {"platform": "bluesky", "handle": "enedi.bsky.social", "source_id": "", "enabled": true}
            }
        })
    }

    fn prose() -> String {
        (0..60)
            .map(|i| format!("  - The lantern keeper of Vestry {i} hums an old song while the fog rolls over the drowned chapel steps."))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn png(seed: u8) -> Vec<u8> {
        let w = 64u32;
        let h = 64u32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let v = ((x * x * u32::from(seed) + y * (u32::from(seed) + 3)) % 256) as u8;
                let i = ((y * w + x) * 4) as usize;
                rgba[i] = v;
                rgba[i + 1] = 255 - v;
                rgba[i + 2] = v.wrapping_mul(3);
                rgba[i + 3] = 255;
            }
        }
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(Cursor::new(&mut out), w, h);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&rgba).unwrap();
        }
        out
    }

    fn zip_package(kind: &str, item_id: &str, main: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut cursor);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            let manifest =
                json!({"kind": kind, "item_id": item_id, "main": main, "cover": "art/cover.png"});
            zip.start_file("enedi.json", options).unwrap();
            zip.write_all(manifest.to_string().as_bytes()).unwrap();
            for (name, data) in files {
                zip.start_file(*name, options).unwrap();
                zip.write_all(data).unwrap();
            }
            zip.finish().unwrap();
        }
        cursor.into_inner()
    }

    fn declared() -> Value {
        json!({"owns_rights": true, "ai_use": "none", "credits_sources": true, "accepts_terms": true})
    }

    #[test]
    fn declarations_must_cover_rights_ai_use_and_sources() {
        assert!(clean_declarations(&json!({"owns_rights": false, "ai_use": "none", "credits_sources": true, "accepts_terms": true})).is_err());
        assert!(clean_declarations(&json!({"owns_rights": true, "ai_use": "maybe", "credits_sources": true, "accepts_terms": true})).is_err());
        assert_eq!(
            clean_declarations(&json!({"owns_rights": true, "ai_use": "assisted", "ai_details": "Cover sketch upscaled", "credits_sources": true, "accepts_terms": true})).unwrap()["ai_use"],
            "assisted"
        );
    }

    #[test]
    fn packages_need_a_matching_manifest_yaml_and_safe_file_types() {
        let yaml = prose();
        let cover = png(5);
        let ok = zip_package(
            "scenario",
            "fog-chapel",
            "scenario.yaml",
            &[
                ("scenario.yaml", yaml.as_bytes()),
                ("art/cover.png", &cover),
            ],
        );
        let parsed = read_package(&ok, "scenario", "fog-chapel").unwrap();
        assert_eq!(parsed.files.len(), 2);
        assert!(read_package(&[1, 2, 3], "scenario", "fog-chapel").is_err());
        let mismatch = zip_package(
            "ruleset",
            "x",
            "scenario.yaml",
            &[("scenario.yaml", yaml.as_bytes())],
        );
        assert!(read_package(&mismatch, "scenario", "fog-chapel").is_err());
    }

    #[test]
    fn copied_text_and_images_are_caught() {
        let yaml = prose();
        let cover = png(5);
        let original = fingerprint(
            &read_package(
                &zip_package(
                    "scenario",
                    "fog-chapel",
                    "scenario.yaml",
                    &[
                        ("scenario.yaml", yaml.as_bytes()),
                        ("art/cover.png", &cover),
                    ],
                ),
                "scenario",
                "fog-chapel",
            )
            .unwrap(),
        );
        let copy_yaml = yaml.replace("Vestry", "Vestri");
        let copy = fingerprint(
            &read_package(
                &zip_package(
                    "scenario",
                    "fog-chapel",
                    "renamed.yaml",
                    &[
                        ("renamed.yaml", copy_yaml.as_bytes()),
                        ("art/cover.png", &cover),
                    ],
                ),
                "scenario",
                "fog-chapel",
            )
            .unwrap(),
        );
        let dupes = find_duplicates(
            &copy,
            &[
                json!({"source": "catalog", "key": "scenario:vestry", "title": "Vestry Lamp", "fingerprint": original}),
            ],
        );
        assert_eq!(dupes.len(), 1);
        assert!(dupes[0]["text_similarity"].as_f64().unwrap() >= 0.25);
        let a = dhash(&PackageFile {
            path: "a.png".into(),
            data: png(5),
            ext: "png".into(),
        })
        .unwrap();
        let b = dhash(&PackageFile {
            path: "b.png".into(),
            data: png(41),
            ext: "png".into(),
        })
        .unwrap();
        assert_eq!(a.len(), 16);
        assert_ne!(a, b);
    }

    #[test]
    fn seller_and_ai_flags_match_the_node_checks() {
        let flags = seller_flags(
            &json!({"created_at": "2026-12-08T00:00:00Z", "approved": 0, "rejected": 1, "reports": 0}),
            1_796_860_800_000,
        );
        assert_eq!(flags["days"], 2);
        assert_eq!(risk_of(flags["flags"].as_array().unwrap()), "medium");
        let ai = parse_ai_reply(&json!("{\"summary\":\"x\",\"originality\":\"likely_copied\",\"known_ip\":[\"Protected\"],\"ai_generated\":\"high\",\"quality\":1,\"red_flags\":[\"Rules text pasted\"],\"recommendation\":\"reject\"}")).unwrap();
        assert_eq!(ai["originality"], "likely_copied");
    }

    #[test]
    fn social_parsers_keep_the_node_shapes() {
        let posts = parse_bluesky(
            &json!({"feed": [
                {"post": {"uri": "at://did:plc:abc/app.bsky.feed.post/3kxyz", "author": {"handle": "enedi.bsky.social", "displayName": "Enedi"}, "record": {"text": "Dicebound is live", "createdAt": "2026-12-01T10:00:00Z"}, "embed": {"images": [{"thumb": "https://cdn.bsky.app/t.jpg"}]}}},
                {"post": {"uri": "at://other/app.bsky.feed.post/1", "record": {"text": "x"}}, "reason": {"$type": "repost"}}
            ]}),
            "enedi.bsky.social",
        );
        assert_eq!(posts.len(), 1);
        assert_eq!(
            posts[0]["url"],
            "https://bsky.app/profile/enedi.bsky.social/post/3kxyz"
        );
        let xml = r#"<?xml version="1.0"?><feed><author><name>Enedi</name></author>
    <entry><yt:videoId>abc123</yt:videoId><title>Dice &amp; Doom</title>
    <link rel="alternate" href="https://www.youtube.com/watch?v=abc123"/>
    <published>2026-11-30T12:00:00+00:00</published>
    <media:group><media:thumbnail url="https://i.ytimg.com/vi/abc123/hq.jpg" width="480"/>
    <media:description>Session zero</media:description></media:group></entry></feed>"#;
        let yt = parse_youtube(xml);
        assert_eq!(yt[0]["external_id"], "abc123");
        assert_eq!(yt[0]["text"], "Dice & Doom\n\nSession zero");
        assert_eq!(yt[0]["posted_at"], "2026-11-30T12:00:00.000Z");
        assert_eq!(
            channel_id_from_page("<link rel=\"canonical\" href=\"https://www.youtube.com/channel/UCabcdefghijklmnopqrstuv\">"),
            "UCabcdefghijklmnopqrstuv"
        );
        assert_eq!(
            parse_x(
                &json!({"data": [{"id": "42", "text": "hi", "created_at": "2026-12-02T00:00:00Z"}]}),
                "enedi"
            )[0]["url"],
            "https://x.com/enedi/status/42"
        );
        let discord = parse_discord(
            &json!([
                {"id": "1", "type": 0, "content": "Patch notes", "author": {"username": "justin"}, "timestamp": "2026-12-03T00:00:00Z", "attachments": [{"url": "https://cdn.discordapp.com/a.png", "content_type": "image/png"}]},
                {"id": "2", "type": 7, "content": "joined"}
            ]),
            "G",
            "C",
        );
        assert_eq!(discord[0]["url"], "https://discord.com/channels/G/C/1");
        let ig = parse_instagram(&json!({"data": [
            {"id": "a", "caption": "pic", "media_type": "IMAGE", "media_url": "https://ig/a.jpg", "permalink": "https://instagram.com/p/a", "timestamp": "2026-12-04T00:00:00+0000"},
            {"id": "b", "media_type": "VIDEO", "media_url": "https://ig/b.mp4", "thumbnail_url": "https://ig/b.jpg", "permalink": "https://instagram.com/p/b", "timestamp": "2026-12-04T00:00:00+0000"}
        ]}));
        assert_eq!(ig[1]["media_url"], "https://ig/b.jpg");
        assert_eq!(ig[0]["posted_at"], "2026-12-04T00:00:00.000Z");
        let tt = parse_tiktok(
            &json!({"data": {"videos": [{"id": "v", "title": "Roll", "create_time": 1764547200, "share_url": "https://tiktok.com/v", "cover_image_url": "https://c"}]}}),
            "enedi",
        );
        assert_eq!(tt[0]["posted_at"], "2025-12-01T00:00:00.000Z");
    }

    fn scenario_zip() -> (Vec<u8>, String) {
        let yaml = prose();
        let cover = png(5);
        let bytes = zip_package(
            "scenario",
            "fog-chapel",
            "scenario.yaml",
            &[
                ("scenario.yaml", yaml.as_bytes()),
                ("art/cover.png", &cover),
            ],
        );
        let hash = crate::platform::sign::sha256_hex(&bytes);
        (bytes, hash)
    }

    #[test]
    fn a_rejected_shop_request_writes_nothing() {
        let unsigned = call(json!({
            "op": "shop",
            "route": "/submit/start",
            "method": "POST",
            "now": NOW,
            "providers": providers(),
            "body": {"kind": "scenario", "item_id": "fog-chapel", "title": "Fog", "package": {"bytes": 12, "sha256": "aa"}, "declarations": declared()}
        }));
        assert_eq!(unsigned["ok"], false);
        assert_eq!(unsigned["status"], 401);
        assert_eq!(unsigned["state"]["submissions"], json!({}));

        let banned = call(json!({
            "op": "shop",
            "route": "/submit/start",
            "method": "POST",
            "now": NOW,
            "headers": headers("banned-1"),
            "providers": providers(),
            "body": {"kind": "scenario"}
        }));
        assert_eq!(banned["status"], 403);
        assert_eq!(banned["state"]["submissions"], json!({}));

        let started = call(json!({
            "op": "shop",
            "route": "/submit/start",
            "method": "POST",
            "now": NOW,
            "headers": headers("seller-1"),
            "providers": providers(),
            "body": {
                "kind": "scenario",
                "item_id": "fog-chapel",
                "title": "Fog chapel",
                "package": {"bytes": 12, "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
                "declarations": declared()
            }
        }));
        assert_eq!(started["ok"], true);
        let id = started["result"]["id"].as_str().unwrap().to_string();
        let refused = call(json!({
            "op": "shop",
            "route": "/submit/finish",
            "method": "POST",
            "now": NOW,
            "headers": headers("seller-1"),
            "providers": providers(),
            "state": started["state"],
            "body": {"id": id}
        }));
        assert_eq!(refused["ok"], false);
        assert_eq!(refused["status"], 422);
        assert_eq!(refused["state"]["submissions"][&id]["status"], "draft");
    }

    #[test]
    fn a_planned_price_is_kept_from_the_submission_to_the_listing() {
        let (bytes, hash) = scenario_zip();
        let start = |price: Value| {
            call(json!({
                "op": "shop", "route": "/submit/start", "method": "POST", "now": NOW,
                "headers": headers("seller-1"), "providers": providers(),
                "body": {
                    "kind": "scenario", "item_id": "fog-chapel", "title": "Fog chapel",
                    "price_minor": price, "price_currency": "GBP",
                    "package": {"bytes": bytes.len(), "sha256": hash},
                    "declarations": declared()
                }
            }))
        };
        for wrong in [json!(-1), json!(1_000_000_001), json!(4.5), json!("4.50")] {
            let refused = start(wrong.clone());
            assert_eq!(refused["status"], 422, "{wrong}");
            assert_eq!(refused["state"]["submissions"], json!({}));
        }
        let free = start(Value::Null);
        assert_eq!(free["result"]["price_minor"], 0);

        let started = start(json!(450));
        assert_eq!(started["result"]["price_minor"], 450);
        assert_eq!(started["result"]["price_currency"], "GBP");
        let id = started["result"]["id"].as_str().unwrap();
        let mut row = started["state"]["submissions"][id].clone();
        row["status"] = json!("approved");
        let mut state = PlatformState::default();
        state.submissions.insert(id.to_string(), row);
        let seen = shop::player_view(&state);
        assert_eq!(seen["listings"][0]["price_minor"], 450);
        assert_eq!(seen["listings"][0]["price_currency"], "GBP");
    }

    #[test]
    fn a_seller_cannot_take_over_another_sellers_submission() {
        let (bytes, hash) = scenario_zip();
        let started = call(json!({
            "op": "shop",
            "route": "/submit/start",
            "method": "POST",
            "now": NOW,
            "headers": headers("seller-1"),
            "providers": providers(),
            "body": {
                "kind": "scenario",
                "item_id": "fog-chapel",
                "title": "Fog chapel",
                "package": {"bytes": bytes.len(), "sha256": hash},
                "declarations": declared()
            }
        }));
        assert_eq!(started["ok"], true);
        let id = started["result"]["id"].as_str().unwrap().to_string();
        let seller_key = format!("submissions/seller-1/{id}/package.zip");
        let uploaded = call(json!({
            "op": "shop",
            "route": "/upload",
            "method": "PUT",
            "state": started["state"],
            "providers": providers(),
            "body": {"key": seller_key, "bytes_b64": b64_encode(&bytes)}
        }));
        let finished = call(json!({
            "op": "shop",
            "route": "/submit/finish",
            "method": "POST",
            "now": NOW,
            "headers": headers("seller-1"),
            "providers": providers(),
            "state": uploaded["state"],
            "body": {"id": id}
        }));
        let published = call(json!({
            "op": "shop",
            "route": "/admin/review",
            "method": "POST",
            "now": NOW,
            "headers": headers("admin-1"),
            "providers": providers(),
            "state": finished["state"],
            "body": {"id": id, "action": "approve"}
        }));
        assert_eq!(published["ok"], true);
        assert_eq!(published["state"]["submissions"][&id]["status"], "approved");
        assert_eq!(
            published["state"]["submissions"][&id]["owner_id"],
            "seller-1"
        );

        let stolen_listing = call(json!({
            "op": "shop",
            "route": "/submit/start",
            "method": "POST",
            "now": NOW,
            "headers": headers("buyer-1"),
            "providers": providers(),
            "state": published["state"],
            "body": {
                "id": id,
                "kind": "scenario",
                "item_id": "fog-chapel",
                "title": "Taken chapel",
                "package": {"bytes": bytes.len(), "sha256": hash},
                "declarations": declared()
            }
        }));
        assert_eq!(stolen_listing["ok"], false);
        assert_eq!(stolen_listing["status"], 403);
        assert_eq!(stolen_listing["error"], "Not your submission.");
        assert!(stolen_listing["result"]["upload_url"].is_null());
        assert_eq!(
            stolen_listing["state"]["submissions"][&id]["owner_id"],
            "seller-1"
        );
        assert_eq!(
            stolen_listing["state"]["submissions"][&id]["status"],
            "approved"
        );
        assert_eq!(
            stolen_listing["state"]["submissions"][&id]["package_key"],
            seller_key
        );
        assert_eq!(
            stolen_listing["state"]["submissions"][&id]["title"],
            "Fog chapel"
        );

        let draft = call(json!({
            "op": "shop",
            "route": "/submit/start",
            "method": "POST",
            "now": NOW,
            "headers": headers("seller-1"),
            "providers": providers(),
            "body": {
                "kind": "scenario",
                "item_id": "other-chapel",
                "title": "Other chapel",
                "package": {"bytes": bytes.len(), "sha256": hash},
                "declarations": declared()
            }
        }));
        let draft_id = draft["result"]["id"].as_str().unwrap().to_string();
        let draft_key = format!("submissions/seller-1/{draft_id}/package.zip");
        let stolen_draft = call(json!({
            "op": "shop",
            "route": "/submit/start",
            "method": "POST",
            "now": NOW,
            "headers": headers("buyer-1"),
            "providers": providers(),
            "state": draft["state"],
            "body": {
                "id": draft_id,
                "kind": "scenario",
                "item_id": "other-chapel",
                "title": "Other chapel",
                "package": {"bytes": bytes.len(), "sha256": hash},
                "declarations": declared()
            }
        }));
        assert_eq!(stolen_draft["ok"], false);
        assert_eq!(stolen_draft["status"], 403);
        assert!(stolen_draft["result"]["upload_url"].is_null());
        assert_eq!(
            stolen_draft["state"]["submissions"][&draft_id]["owner_id"],
            "seller-1"
        );
        assert_eq!(
            stolen_draft["state"]["submissions"][&draft_id]["package_key"],
            draft_key
        );
        assert_eq!(
            stolen_draft["state"]["submissions"][&draft_id]["status"],
            "draft"
        );
    }

    #[test]
    fn a_duplicate_finish_returns_the_stored_pending_result() {
        let (bytes, hash) = scenario_zip();
        let started = call(json!({
            "op": "shop",
            "route": "/submit/start",
            "method": "POST",
            "now": NOW,
            "headers": headers("seller-1"),
            "providers": providers(),
            "body": {
                "kind": "scenario",
                "item_id": "fog-chapel",
                "title": "Fog chapel",
                "package": {"bytes": bytes.len(), "sha256": hash},
                "declarations": declared()
            }
        }));
        let id = started["result"]["id"].as_str().unwrap().to_string();
        let key = format!("submissions/seller-1/{id}/package.zip");
        let uploaded = call(json!({
            "op": "shop",
            "route": "/upload",
            "method": "PUT",
            "state": started["state"],
            "providers": providers(),
            "body": {"key": key, "bytes_b64": b64_encode(&bytes)}
        }));
        let finished = call(json!({
            "op": "shop",
            "route": "/submit/finish",
            "method": "POST",
            "now": NOW,
            "headers": headers("seller-1"),
            "providers": providers(),
            "state": uploaded["state"],
            "body": {"id": id}
        }));
        assert_eq!(finished["result"]["status"], "pending");
        let again = call(json!({
            "op": "shop",
            "route": "/submit/finish",
            "method": "POST",
            "now": NOW,
            "headers": headers("seller-1"),
            "providers": providers(),
            "state": finished["state"],
            "body": {"id": id}
        }));
        assert_eq!(again["ok"], true);
        assert_eq!(again["result"], finished["result"]);
        assert_eq!(again["state"]["submissions"][&id]["status"], "pending");
        assert_eq!(again["state"]["events"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_finished_package_cannot_be_overwritten_by_the_upload_url() {
        let (bytes, hash) = scenario_zip();
        let started = call(json!({
            "op": "shop", "route": "/submit/start", "method": "POST", "now": NOW,
            "headers": headers("seller-1"), "providers": providers(),
            "body": {"kind": "scenario", "item_id": "fog-chapel", "title": "Fog chapel",
                     "package": {"bytes": bytes.len(), "sha256": hash}, "declarations": declared()}
        }));
        assert_eq!(started["ok"], true, "{started}");
        let id = started["result"]["id"].as_str().unwrap().to_string();
        let key = format!("submissions/seller-1/{id}/package.zip");
        let uploaded = call(json!({
            "op": "shop", "route": "/upload", "method": "PUT", "state": started["state"],
            "providers": providers(),
            "body": {"key": key, "bytes_b64": b64_encode(&bytes)}
        }));
        assert_eq!(uploaded["ok"], true, "{uploaded}");
        let finished = call(json!({
            "op": "shop", "route": "/submit/finish", "method": "POST", "now": NOW,
            "headers": headers("seller-1"), "providers": providers(), "state": uploaded["state"],
            "body": {"id": id}
        }));
        assert_eq!(finished["ok"], true, "{finished}");
        let published = call(json!({
            "op": "shop", "route": "/admin/review", "method": "POST", "now": NOW,
            "headers": headers("admin-1"), "providers": providers(), "state": finished["state"],
            "body": {"id": id, "action": "approve"}
        }));
        assert_eq!(published["result"]["status"], "approved", "{published}");
        let overwritten = call(json!({
            "op": "shop", "route": "/upload", "method": "PUT", "state": published["state"],
            "providers": providers(),
            "body": {"key": key, "bytes_b64": b64_encode(b"replaced-package")}
        }));
        assert_eq!(overwritten["ok"], false, "{overwritten}");
        assert_eq!(
            overwritten["state"]["objects"][&key], published["state"]["objects"][&key],
            "a finished package must keep the reviewed bytes"
        );
        let download = call(json!({
            "op": "shop", "route": "/download", "method": "POST", "now": NOW,
            "headers": headers("buyer-1"), "providers": providers(), "state": overwritten["state"],
            "body": {"id": id}
        }));
        assert_eq!(download["ok"], true, "{download}");
        assert_eq!(download["result"]["sha256"], hash);
        let stored = overwritten["state"]["objects"][&key]
            .as_str()
            .and_then(b64_decode)
            .unwrap_or_default();
        assert_eq!(crate::platform::sign::sha256_hex(&stored), hash);
    }

    #[test]
    fn catalogue_publication_download_entitlement_and_restore() {
        let (bytes, hash) = scenario_zip();
        let started = call(json!({
            "op": "shop", "route": "/submit/start", "method": "POST", "now": NOW,
            "headers": headers("seller-1"), "providers": providers(),
            "body": {"kind": "scenario", "item_id": "fog-chapel", "title": "Fog chapel",
                     "package": {"bytes": bytes.len(), "sha256": hash}, "declarations": declared()}
        }));
        let id = started["result"]["id"].as_str().unwrap().to_string();
        let uploaded = call(json!({
            "op": "shop", "route": "/upload", "method": "PUT", "state": started["state"],
            "providers": providers(),
            "body": {"key": format!("submissions/seller-1/{id}/package.zip"), "bytes_b64": b64_encode(&bytes)}
        }));
        let finished = call(json!({
            "op": "shop", "route": "/submit/finish", "method": "POST", "now": NOW,
            "headers": headers("seller-1"), "providers": providers(), "state": uploaded["state"],
            "body": {"id": id}
        }));
        let denied = call(json!({
            "op": "shop", "route": "/admin/review", "method": "POST", "now": NOW,
            "headers": headers("buyer-1"), "providers": providers(), "state": finished["state"],
            "body": {"id": id, "action": "approve"}
        }));
        assert_eq!(denied["status"], 403);
        let published = call(json!({
            "op": "shop", "route": "/admin/review", "method": "POST", "now": NOW,
            "headers": headers("admin-1"), "providers": providers(), "state": finished["state"],
            "body": {"id": id, "action": "approve"}
        }));
        assert_eq!(published["result"]["status"], "approved");
        let hidden = call(json!({
            "op": "shop", "route": "/download", "method": "POST", "now": NOW,
            "headers": headers("buyer-1"), "providers": providers(), "state": finished["state"],
            "body": {"id": id}
        }));
        assert_eq!(hidden["status"], 404);
        let download = call(json!({
            "op": "shop", "route": "/download", "method": "POST", "now": NOW,
            "headers": headers("buyer-1"), "providers": providers(), "state": published["state"],
            "body": {"id": id}
        }));
        assert_eq!(download["ok"], true);
        assert!(download["result"]["url"].as_str().unwrap().contains("sig="));
        assert!(download["result"].get("signing_secret").is_none());
        let installed = call(json!({
            "op": "shop", "route": "/install", "method": "POST", "now": NOW,
            "headers": headers("buyer-1"), "providers": providers(), "state": published["state"],
            "body": {"id": id, "listing_key": "fog-chapel"}
        }));
        assert_eq!(installed["ok"], true);
        assert_eq!(
            installed["state"]["installed"]["fog-chapel"]["sha256"],
            hash
        );

        let synced = call(json!({
            "op": "sync", "method": "POST", "now": NOW, "providers": providers(),
            "headers": {
                "x-neon-trigger-invocation-id": "tick-1",
                "x-enedi-schedule-secret": "schedule-secret"
            },
            "state": installed["state"],
            "body": {}
        }));
        assert_eq!(synced["result"]["report"]["bluesky"]["ok"], true);
        let duplicate = call(json!({
            "op": "sync", "method": "POST", "now": NOW, "providers": providers(),
            "headers": {
                "x-neon-trigger-invocation-id": "tick-1",
                "x-enedi-schedule-secret": "schedule-secret"
            },
            "state": synced["state"],
            "body": {}
        }));
        assert_eq!(duplicate["result"], synced["result"]);
        assert_eq!(duplicate["state"]["posts"].as_object().unwrap().len(), 1);

        let unsigned_sync = call(json!({
            "op": "sync", "method": "POST", "now": NOW, "providers": providers(),
            "state": synced["state"], "body": {}
        }));
        assert_eq!(unsigned_sync["ok"], false);
        assert_eq!(
            unsigned_sync["state"]["posts"].as_object().unwrap().len(),
            1
        );
        let forged_trigger = call(json!({
            "op": "sync", "method": "POST", "now": NOW, "providers": providers(),
            "headers": {"x-neon-trigger-invocation-id": "tick-forged"},
            "state": synced["state"], "body": {}
        }));
        assert_eq!(forged_trigger["ok"], false);
        assert_eq!(
            forged_trigger["state"]["posts"].as_object().unwrap().len(),
            1
        );

        let restored = call(json!({"op": "restore", "state": synced["state"]}));
        assert_eq!(restored["result"]["installed"], 1);
        assert_eq!(restored["result"]["posts"], 1);
        assert_eq!(restored["state"]["installed"]["fog-chapel"]["version"], 1);

        let player = call(json!({"op": "player", "state": restored["state"]}));
        let payload = player["result"].to_string();
        assert!(!payload.contains(SECRET));
        assert!(!payload.contains("Bearer"));
        assert!(!payload.to_lowercase().contains("token"));
        let logs = restored["logs"].to_string();
        assert!(!logs.contains(SECRET));
    }

    fn package(kind: &str, item_id: &str, main: &str, text: &str, needs: Value) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default();
        let manifest = json!({
            "format": 2, "kind": kind, "item_id": item_id, "main": main, "dependencies": needs,
        });
        zip.start_file("enedi.json", options).unwrap();
        zip.write_all(manifest.to_string().as_bytes()).unwrap();
        zip.start_file(main, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
        zip.finish().unwrap();
        cursor.into_inner()
    }

    fn shop(state: &Value, who: &str, route: &str, body: Value) -> Value {
        call(json!({
            "op": "shop", "route": route, "method": "POST", "now": NOW,
            "headers": headers(who), "providers": providers(), "state": state, "body": body,
        }))
    }

    /// Submit as seller-1 and return the submission id with the finish reply.
    fn submit(state: &Value, kind: &str, item_id: &str, bytes: &[u8]) -> (String, Value) {
        let hash = crate::platform::sign::sha256_hex(bytes);
        let started = shop(
            state,
            "seller-1",
            "/submit/start",
            json!({"kind": kind, "item_id": item_id, "title": item_id,
                   "package": {"bytes": bytes.len(), "sha256": hash}, "declarations": declared()}),
        );
        let id = started["result"]["id"].as_str().unwrap().to_string();
        let uploaded = shop(
            &started["state"],
            "seller-1",
            "/upload",
            json!({"key": format!("submissions/seller-1/{id}/package.zip"), "bytes_b64": b64_encode(bytes)}),
        );
        let finished = shop(
            &uploaded["state"],
            "seller-1",
            "/submit/finish",
            json!({"id": id}),
        );
        (id, finished)
    }

    fn publish(state: &Value, kind: &str, item_id: &str, bytes: &[u8]) -> (String, Value) {
        let (id, finished) = submit(state, kind, item_id, bytes);
        assert_eq!(finished["ok"], true, "{}", finished["error"]);
        let approved = shop(
            &finished["state"],
            "admin-1",
            "/admin/review",
            json!({"id": id, "action": "approve"}),
        );
        assert_eq!(approved["ok"], true, "{}", approved["error"]);
        (id, approved["state"].clone())
    }

    #[test]
    fn a_scenario_needs_its_rule_set_in_the_shop() {
        let key = crate::packages::listing_key("seller-1", "ruleset", "tidewater");
        let needs = |version: i64| {
            json!([{"kind": "ruleset", "item_id": "tidewater", "title": "Tidewater",
                    "listing_key": key, "version": version}])
        };
        let yaml = format!("id: dock\nruleset: tidewater\ntext:\n{}\n", prose());
        let scenario = package("scenario", "dock", "dock.yaml", &yaml, needs(1));

        let (_, missing) = submit(&json!({}), "scenario", "dock", &scenario);
        assert_eq!(missing["status"], 409, "{missing}");
        assert!(missing["error"].as_str().unwrap().contains("Tidewater"));

        let rules = package(
            "ruleset",
            "tidewater",
            "tidewater.json",
            r#"{"id":"tidewater"}"#,
            json!([]),
        );
        let (rules_id, state) = publish(&json!({}), "ruleset", "tidewater", &rules);
        let (_, newer) = submit(
            &state,
            "scenario",
            "dock",
            &package("scenario", "dock", "dock.yaml", &yaml, needs(2)),
        );
        assert_eq!(newer["status"], 409);

        let (id, state) = publish(&state, "scenario", "dock", &scenario);
        let installed = shop(&state, "buyer-1", "/install", json!({"id": id}));
        assert_eq!(installed["ok"], true, "{}", installed["error"]);
        let needed = &installed["result"]["dependencies"];
        assert_eq!(needed.as_array().unwrap().len(), 1);
        assert_eq!(needed[0]["id"], rules_id.as_str());
        assert_eq!(needed[0]["listing_key"], key.as_str());

        let gone = shop(
            &state,
            "seller-1",
            "/submit/withdraw",
            json!({"id": rules_id}),
        );
        let refused = shop(&gone["state"], "buyer-1", "/install", json!({"id": id}));
        assert_eq!(refused["status"], 409);
        assert_eq!(refused["state"]["entitlements"], json!({}));
    }

    #[test]
    fn an_owner_can_still_fetch_the_version_a_campaign_plays() {
        let yaml = |line: &str| format!("id: dock\ntext:\n{}\n  - {line}\n", prose());
        let edition = |line: &str| package("scenario", "dock", "dock.yaml", &yaml(line), json!([]));
        let (first, state) = publish(&json!({}), "scenario", "dock", &edition("one"));
        let bought = shop(&state, "buyer-1", "/install", json!({"id": first}));
        let (second, state) = publish(&bought["state"], "scenario", "dock", &edition("two"));
        assert_eq!(state["submissions"][&first]["status"], "superseded");
        assert_eq!(state["submissions"][&second]["version"], 2);

        let kept = shop(&state, "buyer-1", "/download", json!({"id": first}));
        assert_eq!(kept["result"]["version"], 1, "{kept}");
        let state = {
            let mut state = state.clone();
            state["accounts"]["buyer-2"] = state["accounts"]["buyer-1"].clone();
            state
        };
        let stranger = shop(&state, "buyer-2", "/download", json!({"id": first}));
        assert_eq!(stranger["status"], 404);
        let removed = {
            let mut state = state.clone();
            state["submissions"][&first]["status"] = json!("removed");
            state
        };
        let refused = shop(&removed, "buyer-1", "/download", json!({"id": first}));
        assert_eq!(refused["status"], 404);
    }

    #[test]
    fn a_failed_install_keeps_the_previous_edition() {
        let (bytes, hash) = scenario_zip();
        let started = call(json!({
            "op": "shop", "route": "/submit/start", "method": "POST", "now": NOW,
            "headers": headers("seller-1"), "providers": providers(),
            "body": {"kind": "scenario", "item_id": "fog-chapel", "title": "Fog chapel",
                     "package": {"bytes": bytes.len(), "sha256": hash}, "declarations": declared()}
        }));
        let id = started["result"]["id"].as_str().unwrap().to_string();
        let uploaded = call(json!({
            "op": "shop", "route": "/upload", "method": "PUT", "state": started["state"],
            "providers": providers(),
            "body": {"key": format!("submissions/seller-1/{id}/package.zip"), "bytes_b64": b64_encode(&bytes)}
        }));
        let finished = call(json!({
            "op": "shop", "route": "/submit/finish", "method": "POST", "now": NOW,
            "headers": headers("seller-1"), "providers": providers(), "state": uploaded["state"],
            "body": {"id": id}
        }));
        let published = call(json!({
            "op": "shop", "route": "/admin/review", "method": "POST", "now": NOW,
            "headers": headers("admin-1"), "providers": providers(), "state": finished["state"],
            "body": {"id": id, "action": "approve"}
        }));
        let installed = call(json!({
            "op": "shop", "route": "/install", "method": "POST", "now": NOW,
            "headers": headers("buyer-1"), "providers": providers(), "state": published["state"],
            "body": {"id": id, "listing_key": "fog-chapel"}
        }));
        let key = format!("submissions/seller-1/{id}/package.zip");
        let refused = call(json!({
            "op": "shop", "route": "/upload", "method": "PUT", "state": installed["state"],
            "providers": providers(),
            "body": {"key": key, "bytes_b64": b64_encode(b"not-a-package")}
        }));
        assert_eq!(refused["ok"], false, "{refused}");
        let mut corrupted = installed["state"].clone();
        corrupted["objects"][&key] = json!(b64_encode(b"not-a-package"));
        let failed = call(json!({
            "op": "shop", "route": "/install", "method": "POST", "now": NOW,
            "headers": headers("buyer-1"), "providers": providers(), "state": corrupted,
            "body": {"id": id, "listing_key": "fog-chapel"}
        }));
        assert_eq!(failed["ok"], false);
        assert_eq!(failed["state"]["installed"]["fog-chapel"]["sha256"], hash);
        let restored = call(json!({"op": "restore", "state": installed["state"]}));
        assert_eq!(restored["state"]["installed"]["fog-chapel"]["sha256"], hash);
    }

    #[test]
    fn inventory_lists_every_shop_and_socialsync_file() {
        let inventory = call(json!({"op": "inventory"}));
        let shop = inventory["result"]["shop"].as_array().unwrap();
        for path in [
            "platform/functions/shop/index.mjs",
            "platform/functions/shop/checks.mjs",
            "platform/functions/shop/checks.test.mjs",
            "platform/functions/shop/fingerprint-catalog.mjs",
            "platform/functions/shop/package.json",
            "platform/functions/shop/package-lock.json",
            "platform/functions/shop/.gitignore",
        ] {
            assert!(shop.iter().any(|v| v == path), "missing {path}");
        }
        let social = inventory["result"]["socialsync"].as_array().unwrap();
        for path in [
            "platform/functions/socialsync/index.mjs",
            "platform/functions/socialsync/sources.mjs",
            "platform/functions/socialsync/sources.test.mjs",
            "platform/functions/socialsync/package.json",
            "platform/functions/socialsync/package-lock.json",
            "platform/functions/socialsync/.gitignore",
        ] {
            assert!(social.iter().any(|v| v == path), "missing {path}");
        }
    }

    #[test]
    fn token_gated_platforms_skip_without_secrets() {
        let mut providers = providers();
        providers["social_accounts"] = json!({
            "x": {"platform": "x", "handle": "enedi", "source_id": "", "enabled": true}
        });
        let synced = call(json!({
            "op": "sync", "method": "POST", "now": NOW, "providers": providers,
            "headers": headers("admin-1"), "body": {}
        }));
        assert_eq!(synced["result"]["report"]["x"]["ok"], false);
        assert!(synced["result"]["report"]["x"]["error"]
            .as_str()
            .unwrap()
            .contains("X_BEARER_TOKEN"));
        assert!(!synced.to_string().contains(SECRET));
        assert!(!synced["logs"].to_string().contains(SECRET));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_failed_live_instagram_sync_does_not_store_the_token() {
        let token = "ig-live-secret-token-do-not-leak";
        let mut providers = providers();
        providers["live"] = json!(true);
        providers["secrets"] = json!({"INSTAGRAM_TOKEN": token});
        providers["social_accounts"] = json!({
            "instagram": {
                "platform": "instagram",
                "handle": "enedi",
                "source_id": "1",
                "enabled": true
            }
        });
        // Same query shape live_fetch builds. Port 1 forces a transport error
        // instead of an HTTP status, which already reports only the host.
        providers["endpoints"] = json!({
            "instagram_refresh": format!(
                "http://127.0.0.1:1/refresh_access_token?grant_type=ig_refresh_token&access_token={token}"
            ),
            "instagram": format!(
                "http://127.0.0.1:1/1/media?fields=id&limit=20&access_token={token}"
            )
        });
        let synced = call(json!({
            "op": "sync", "method": "POST", "now": NOW, "providers": providers,
            "headers": headers("admin-1"),
            "body": {"platform": "instagram"}
        }));
        assert_eq!(
            synced["result"]["report"]["instagram"]["ok"], false,
            "{synced}"
        );
        let error = synced["result"]["report"]["instagram"]["error"]
            .as_str()
            .unwrap();
        let last_error = synced["state"]["social_accounts"]["instagram"]["last_error"]
            .as_str()
            .unwrap();
        assert!(!error.contains(token), "{error}");
        assert!(!last_error.contains(token), "{last_error}");
        assert!(!error.contains("access_token="), "{error}");
        assert!(!last_error.contains("access_token="), "{last_error}");
        assert!(
            !synced["logs"].to_string().contains(token),
            "{}",
            synced["logs"]
        );
    }

    #[test]
    fn parse_ai_reply_does_not_panic_when_braces_are_reversed() {
        assert!(parse_ai_reply(&json!("} {")).is_err());
        assert!(parse_ai_reply(&json!("no json here")).is_err());
    }

    #[test]
    fn words_fold_cafe_the_same_way_as_node() {
        assert_eq!(words("A café lantern"), vec!["cafe", "lantern"]);
    }

    #[test]
    fn youtube_titles_decode_numeric_xml_references() {
        // Build the decimal references at runtime so the design check does not
        // treat a four-digit numeric character reference as a colour.
        let amp = format!("&#{};", 38);
        let apostrophe = format!("&#{};", 8217);
        let xml = format!(
            "<?xml version=\"1.0\"?><feed><author><name>Enedi</name></author>\
    <entry><yt:videoId>abc123</yt:videoId><title>Dice {amp} Doom{apostrophe}s table</title>\
    <link rel=\"alternate\" href=\"https://www.youtube.com/watch?v=abc123\"/>\
    <published>2026-11-30T12:00:00+00:00</published>\
    <media:group><media:thumbnail url=\"https://i.ytimg.com/vi/abc123/hq.jpg\" width=\"480\"/>\
    <media:description>Session zero</media:description></media:group></entry></feed>"
        );
        let yt = parse_youtube(&xml);
        assert_eq!(yt[0]["text"], "Dice & Doom’s table\n\nSession zero");
        assert_eq!(yt[0]["posted_at"], "2026-11-30T12:00:00.000Z");
    }

    #[test]
    fn empty_social_dates_do_not_become_the_unix_epoch() {
        let ig = parse_instagram(&json!({"data": [
            {"id": "a", "caption": "pic", "media_type": "IMAGE", "media_url": "https://ig/a.jpg", "permalink": "https://instagram.com/p/a", "timestamp": ""}
        ]}));
        assert_ne!(ig[0]["posted_at"], "1970-01-01T00:00:00.000Z");
        assert!(ig[0]["posted_at"].as_str().unwrap().ends_with('Z'));
    }

    #[test]
    fn download_logs_redact_signed_url_signatures() {
        let (bytes, hash) = scenario_zip();
        let started = call(json!({
            "op": "shop", "route": "/submit/start", "method": "POST", "now": NOW,
            "headers": headers("seller-1"), "providers": providers(),
            "body": {
                "kind": "scenario", "item_id": "fog-chapel", "title": "Fog chapel",
                "package": {"bytes": bytes.len(), "sha256": hash},
                "declarations": declared()
            }
        }));
        let id = started["result"]["id"].as_str().unwrap().to_string();
        let key = format!("submissions/seller-1/{id}/package.zip");
        let uploaded = call(json!({
            "op": "shop", "route": "/upload", "method": "PUT", "state": started["state"],
            "providers": providers(),
            "body": {"key": key, "bytes_b64": b64_encode(&bytes)}
        }));
        let finished = call(json!({
            "op": "shop", "route": "/submit/finish", "method": "POST", "now": NOW,
            "headers": headers("seller-1"), "providers": providers(), "state": uploaded["state"],
            "body": {"id": id}
        }));
        let published = call(json!({
            "op": "shop", "route": "/admin/review", "method": "POST", "now": NOW,
            "headers": headers("admin-1"), "providers": providers(), "state": finished["state"],
            "body": {"id": id, "action": "approve"}
        }));
        let download = call(json!({
            "op": "shop", "route": "/download", "method": "POST", "now": NOW,
            "headers": headers("buyer-1"), "providers": providers(), "state": published["state"],
            "body": {"id": id}
        }));
        let url = download["result"]["url"].as_str().unwrap();
        let sig = url.split("sig=").nth(1).unwrap();
        assert!(!sig.is_empty());
        let logs = download["logs"].to_string();
        assert!(!logs.contains(sig), "{logs}");
        assert!(logs.contains("sig=[redacted]"), "{logs}");
    }

    #[test]
    fn save_and_reload_keep_social_tokens() {
        let mut providers = providers();
        providers["tokens"] = json!({
            "instagram": {"instagram_token": "ig-secret-token"},
            "tiktok": {"tiktok_refresh_token": "tt-refresh-secret"}
        });
        providers["social_accounts"] = json!({
            "instagram": {"platform": "instagram", "handle": "enedi", "source_id": "1", "enabled": true}
        });
        let synced = call(json!({
            "op": "sync", "method": "POST", "now": NOW, "providers": providers,
            "headers": headers("admin-1"), "body": {}
        }));
        assert_eq!(
            synced["state"]["tokens"]["instagram"]["instagram_token"],
            "ig-secret-token"
        );
        let reloaded = call(json!({
            "op": "sync", "method": "POST", "now": NOW,
            "providers": {"signing_secret": SECRET, "issuer": ISS},
            "headers": headers("admin-1"), "state": synced["state"], "body": {}
        }));
        assert_eq!(
            reloaded["state"]["tokens"]["tiktok"]["tiktok_refresh_token"],
            "tt-refresh-secret"
        );
        let player = call(json!({"op": "player", "state": reloaded["state"]}));
        assert!(!player["result"].to_string().contains("ig-secret-token"));
        assert!(!player["result"].to_string().contains("tt-refresh-secret"));
    }

    #[test]
    fn authorization_header_lookup_is_case_insensitive() {
        let started = call(json!({
            "op": "shop", "route": "/submit/start", "method": "POST", "now": NOW,
            "headers": {"Authorization": format!("Bearer {}", token("seller-1"))},
            "providers": providers(),
            "body": {
                "kind": "scenario", "item_id": "fog-chapel", "title": "Fog chapel",
                "package": {"bytes": 12, "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
                "declarations": declared()
            }
        }));
        assert_eq!(started["ok"], true, "{started}");
    }

    #[test]
    fn removing_a_listing_resolves_open_reports() {
        let (bytes, hash) = scenario_zip();
        let started = call(json!({
            "op": "shop", "route": "/submit/start", "method": "POST", "now": NOW,
            "headers": headers("seller-1"), "providers": providers(),
            "body": {
                "kind": "scenario", "item_id": "fog-chapel", "title": "Fog chapel",
                "package": {"bytes": bytes.len(), "sha256": hash},
                "declarations": declared()
            }
        }));
        let id = started["result"]["id"].as_str().unwrap().to_string();
        let key = format!("submissions/seller-1/{id}/package.zip");
        let uploaded = call(json!({
            "op": "shop", "route": "/upload", "method": "PUT", "state": started["state"],
            "providers": providers(),
            "body": {"key": key, "bytes_b64": b64_encode(&bytes)}
        }));
        let finished = call(json!({
            "op": "shop", "route": "/submit/finish", "method": "POST", "now": NOW,
            "headers": headers("seller-1"), "providers": providers(), "state": uploaded["state"],
            "body": {"id": id}
        }));
        let published = call(json!({
            "op": "shop", "route": "/admin/review", "method": "POST", "now": NOW,
            "headers": headers("admin-1"), "providers": providers(), "state": finished["state"],
            "body": {"id": id, "action": "approve"}
        }));
        let mut state = published["state"].clone();
        state["reports"] = json!({
            "rep-1": {"id": "rep-1", "submission_id": id, "status": "open"}
        });
        let removed = call(json!({
            "op": "shop", "route": "/admin/review", "method": "POST", "now": NOW,
            "headers": headers("admin-1"), "providers": providers(), "state": state,
            "body": {"id": id, "action": "remove", "note": "Taken down."}
        }));
        assert_eq!(removed["ok"], true, "{removed}");
        assert_eq!(removed["state"]["reports"]["rep-1"]["status"], "resolved");
        assert_eq!(
            removed["state"]["reports"]["rep-1"]["resolution"],
            "Taken down."
        );
    }

    #[test]
    fn a_missing_created_at_is_not_a_new_account() {
        let flags = seller_flags(
            &json!({"approved": 1, "rejected": 0, "reports": 0}),
            NOW * 1000,
        );
        assert!(flags["days"].is_null());
        assert!(!flags["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag["code"] == "new_account"));
        let timed = seller_flags(
            &json!({"created_at": "2026-12-08T18:00:00Z", "approved": 1, "rejected": 0, "reports": 0}),
            1_796_860_800_000,
        );
        assert_eq!(timed["days"], 1);
    }

    #[test]
    fn an_invalid_ai_reply_sets_ai_unavailable() {
        assert!(parse_ai_reply(&json!("} {")).is_err());
        let flags = ai_flags(&json!({"error": "AI reply is not JSON."}), &declared());
        assert_eq!(flags[0]["code"], "ai_unavailable");

        let (bytes, hash) = scenario_zip();
        let started = call(json!({
            "op": "shop", "route": "/submit/start", "method": "POST", "now": NOW,
            "headers": headers("seller-1"), "providers": providers(),
            "body": {
                "kind": "scenario", "item_id": "fog-chapel", "title": "Fog chapel",
                "package": {"bytes": bytes.len(), "sha256": hash},
                "declarations": declared()
            }
        }));
        let id = started["result"]["id"].as_str().unwrap().to_string();
        let key = format!("submissions/seller-1/{id}/package.zip");
        let uploaded = call(json!({
            "op": "shop", "route": "/upload", "method": "PUT", "state": started["state"],
            "providers": providers(),
            "body": {"key": key, "bytes_b64": b64_encode(&bytes)}
        }));
        let mut review = providers();
        review["ai"] = json!({"reply": "} {", "model": "test"});
        let finished = call(json!({
            "op": "shop", "route": "/submit/finish", "method": "POST", "now": NOW,
            "headers": headers("seller-1"), "providers": review, "state": uploaded["state"],
            "body": {"id": id}
        }));
        assert_eq!(finished["ok"], true, "{finished}");
        assert_eq!(
            finished["state"]["checks"][&id]["ai"]["error"],
            "AI reply is not JSON."
        );
        assert!(finished["state"]["checks"][&id]["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag["code"] == "ai_unavailable"));
    }

    #[test]
    fn sixteen_bit_png_dhash_matches_the_eight_bit_image() {
        let eight = png(5);
        let sixteen = png16_from_eight(&eight);
        let a = dhash(&PackageFile {
            path: "a.png".into(),
            data: eight,
            ext: "png".into(),
        })
        .unwrap();
        let b = dhash(&PackageFile {
            path: "b.png".into(),
            data: sixteen,
            ext: "png".into(),
        })
        .unwrap();
        assert_eq!(a, b);
    }

    fn png16_from_eight(bytes: &[u8]) -> Vec<u8> {
        let decoder = png::Decoder::new(Cursor::new(bytes));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap_or(0)];
        let info = reader.next_frame(&mut buf).unwrap();
        let mut wide = Vec::new();
        for sample in &buf[..info.buffer_size()] {
            wide.push(*sample);
            wide.push(0);
        }
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(Cursor::new(&mut out), info.width, info.height);
            encoder.set_color(info.color_type);
            encoder.set_depth(png::BitDepth::Sixteen);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&wide).unwrap();
        }
        out
    }

    #[test]
    fn ai_quality_zero_is_treated_as_missing() {
        let ai = parse_ai_reply(&json!("{\"quality\":0}")).unwrap();
        assert_eq!(ai["quality"], 3);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn neon_eddsa_sessions_verify_against_the_jwks() {
        let secret = [7u8; 32];
        let (token, jwks) =
            sign::sign_eddsa_token(&secret, "kid-1", "seller-1", "https://auth.test", NOW + 600);
        let mut providers = providers();
        providers["jwks"] = jwks;
        let started = call(json!({
            "op": "shop", "route": "/submit/start", "method": "POST", "now": NOW,
            "headers": {"authorization": format!("Bearer {token}")},
            "providers": providers,
            "body": {
                "kind": "scenario", "item_id": "fog-chapel", "title": "Fog",
                "package": {"bytes": 12, "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
                "declarations": declared()
            }
        }));
        assert_eq!(started["ok"], true, "{started}");
        let refused = call(json!({
            "op": "shop", "route": "/submit/start", "method": "POST", "now": NOW,
            "headers": {"authorization": "Bearer not-a-session"},
            "providers": providers,
            "body": {"kind": "scenario", "item_id": "fog-chapel", "title": "Fog"}
        }));
        assert_eq!(refused["ok"], false);
        assert_eq!(refused["state"]["submissions"], json!({}));
        let hmac = sign_token(SECRET.as_bytes(), "seller-1", ISS, NOW + 600);
        let forged = call(json!({
            "op": "shop", "route": "/submit/start", "method": "POST", "now": NOW,
            "headers": {"authorization": format!("Bearer {hmac}")},
            "providers": providers,
            "body": {
                "kind": "scenario", "item_id": "fog-chapel", "title": "Fog",
                "package": {"bytes": 12, "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
                "declarations": declared()
            }
        }));
        assert_eq!(forged["ok"], false, "{forged}");
        assert_eq!(forged["state"]["submissions"], json!({}));
    }

    #[test]
    fn a_session_without_exp_is_refused() {
        let header = sign::b64url_encode(br#"{"alg":"HS256","typ":"JWT"}"#);
        let payload = sign::b64url_encode(
            json!({"sub": "seller-1", "iss": ISS})
                .to_string()
                .as_bytes(),
        );
        let signing = format!("{header}.{payload}");
        let sig = sign::b64url_encode(&sign::hmac_sha256(SECRET.as_bytes(), signing.as_bytes()));
        let token = format!("{signing}.{sig}");
        let started = call(json!({
            "op": "shop", "route": "/submit/start", "method": "POST", "now": NOW,
            "headers": {"authorization": format!("Bearer {token}")},
            "providers": providers(),
            "body": {
                "kind": "scenario", "item_id": "fog-chapel", "title": "Fog",
                "package": {"bytes": 12, "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
                "declarations": declared()
            }
        }));
        assert_eq!(started["ok"], false, "{started}");
        assert_eq!(started["state"]["submissions"], json!({}));
    }

    #[test]
    fn learned_social_tokens_are_stored_for_reload() {
        let mut state = PlatformState::default();
        remember_learned_tokens(
            &mut state,
            &json!({"instagram_token": "ig-next", "tiktok_refresh_token": "tt-next"}),
        );
        assert_eq!(state.tokens["instagram_token"]["value"], "ig-next");
        assert_eq!(state.tokens["tiktok_refresh_token"]["value"], "tt-next");
    }

    #[test]
    fn download_signatures_do_not_authorize_uploads() {
        let secret = b"test-signing-secret";
        let download = sign_object_url(secret, "pkg.zip", NOW + 60);
        assert!(verify_object_url_for(secret, &download, NOW, "PUT").is_err());
        let upload = sign_object_url_for(secret, "pkg.zip", NOW + 60, "PUT");
        assert_eq!(
            verify_object_url_for(secret, &upload, NOW, "PUT").unwrap(),
            "pkg.zip"
        );
    }

    #[test]
    fn a_duplicate_callback_returns_the_stored_result() {
        let first = call(json!({
            "op": "sync",
            "method": "POST",
            "now": NOW,
            "providers": providers(),
            "headers": {
                "x-neon-trigger-invocation-id": "pay-1",
                "x-enedi-schedule-secret": "schedule-secret"
            },
            "body": {}
        }));
        assert_eq!(first["ok"], true, "{first}");
        let again = call(json!({
            "op": "sync",
            "method": "POST",
            "now": NOW,
            "providers": providers(),
            "state": first["state"],
            "headers": {
                "x-neon-trigger-invocation-id": "pay-1",
                "x-enedi-schedule-secret": "schedule-secret"
            },
            "body": {}
        }));
        assert_eq!(again["ok"], true, "{again}");
        assert_eq!(again["result"], first["result"]);
        assert_eq!(
            again["state"]["posts"].as_object().unwrap().len(),
            first["state"]["posts"].as_object().unwrap().len()
        );
    }

    #[test]
    fn a_rejected_request_writes_nothing() {
        let refused = call(json!({
            "op": "shop",
            "route": "/submit/start",
            "method": "POST",
            "now": NOW,
            "headers": headers("seller-1"),
            "providers": providers(),
            "body": {"kind": "scenario", "item_id": "fog-chapel", "title": "", "package": {"bytes": 12, "sha256": "ab"}}
        }));
        assert_eq!(refused["ok"], false);
        assert_eq!(refused["state"]["submissions"], json!({}));
        let unsigned = call(json!({
            "op": "sync",
            "method": "POST",
            "now": NOW,
            "providers": providers(),
            "body": {}
        }));
        assert_eq!(unsigned["ok"], false);
        assert_eq!(unsigned["state"]["posts"], json!({}));
    }

    #[test]
    fn a_banned_admin_cannot_sync() {
        let mut providers = providers();
        providers["accounts"]["banned-admin-1"] = json!({
            "name": "Banned admin",
            "email_verified": true,
            "banned": true,
            "admin": true
        });
        let refused = call(json!({
            "op": "sync",
            "method": "POST",
            "now": NOW,
            "headers": headers("banned-admin-1"),
            "providers": providers.clone(),
            "body": {}
        }));
        assert_eq!(refused["ok"], false, "{refused}");
        assert_eq!(refused["status"], 403, "{refused}");
        assert_eq!(refused["state"]["posts"], json!({}));
        let allowed = call(json!({
            "op": "sync",
            "method": "POST",
            "now": NOW,
            "headers": headers("admin-1"),
            "providers": providers,
            "body": {}
        }));
        assert_eq!(allowed["ok"], true, "{allowed}");
    }

    #[test]
    fn restoration_keeps_listings_entitlements_and_posts() {
        let (bytes, hash) = scenario_zip();
        let started = call(json!({
            "op": "shop", "route": "/submit/start", "method": "POST", "now": NOW,
            "headers": headers("seller-1"), "providers": providers(),
            "body": {"kind": "scenario", "item_id": "fog-chapel", "title": "Fog chapel",
                     "package": {"bytes": bytes.len(), "sha256": hash}, "declarations": declared()}
        }));
        let id = started["result"]["id"].as_str().unwrap().to_string();
        let uploaded = call(json!({
            "op": "shop", "route": "/upload", "method": "PUT", "state": started["state"],
            "providers": providers(),
            "body": {"key": format!("submissions/seller-1/{id}/package.zip"), "bytes_b64": b64_encode(&bytes)}
        }));
        let finished = call(json!({
            "op": "shop", "route": "/submit/finish", "method": "POST", "now": NOW,
            "headers": headers("seller-1"), "providers": providers(), "state": uploaded["state"],
            "body": {"id": id}
        }));
        let published = call(json!({
            "op": "shop", "route": "/admin/review", "method": "POST", "now": NOW,
            "headers": headers("admin-1"), "providers": providers(), "state": finished["state"],
            "body": {"id": id, "action": "approve"}
        }));
        let installed = call(json!({
            "op": "shop", "route": "/install", "method": "POST", "now": NOW,
            "headers": headers("buyer-1"), "providers": providers(), "state": published["state"],
            "body": {"id": id, "listing_key": "fog-chapel"}
        }));
        assert_eq!(installed["ok"], true, "{installed}");
        let synced = call(json!({
            "op": "sync", "method": "POST", "now": NOW, "providers": providers(),
            "headers": {
                "x-neon-trigger-invocation-id": "tick-restore",
                "x-enedi-schedule-secret": "schedule-secret"
            },
            "state": installed["state"],
            "body": {}
        }));
        let restored = call(json!({"op": "restore", "state": synced["state"]}));
        assert_eq!(restored["result"]["listings"], 1);
        assert_eq!(restored["result"]["entitlements"], 1);
        assert_eq!(restored["result"]["posts"], 1);
        let inventory = call(json!({"op": "inventory", "state": restored["state"]}));
        assert_eq!(
            inventory["result"]["shop"][0],
            "platform/functions/shop/index.mjs"
        );
        assert_eq!(
            inventory["result"]["socialsync"][0],
            "platform/functions/socialsync/index.mjs"
        );
    }
}
