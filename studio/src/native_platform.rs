//! In-process shop and social-sync calls. Studio uses this Rust path unless
//! `DM_PLATFORM_SHOP` or `DM_PLATFORM_SYNC` names an HTTP host.

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::platform::Session;

const ISSUER: &str = "https://auth.test";

fn secret() -> String {
    std::env::var("DM_PLATFORM_SIGNING_SECRET")
        .unwrap_or_else(|_| "enedi-local-signing-secret".into())
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(1_700_000_000)
}

fn state_path() -> PathBuf {
    if let Ok(path) = std::env::var("DM_PLATFORM_STATE") {
        return PathBuf::from(path);
    }
    crate::hold::data_root().join("platform-native.json")
}

fn lock() -> &'static Mutex<()> {
    static LOCK: Mutex<()> = Mutex::new(());
    &LOCK
}

pub fn shop_uses_http() -> bool {
    std::env::var("DM_PLATFORM_SHOP")
        .ok()
        .is_some_and(|url| !url.is_empty())
}

pub fn sync_uses_http() -> bool {
    std::env::var("DM_PLATFORM_SYNC")
        .ok()
        .is_some_and(|url| !url.is_empty())
}

fn load_state() -> Value {
    fs::read_to_string(state_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(json!({}))
}

fn save_state(state: &Value) {
    let path = state_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, state.to_string());
}

fn seed_account(state: &mut Value, session: &Session) {
    if !state.is_object() {
        *state = json!({});
    }
    let accounts = state
        .as_object_mut()
        .unwrap()
        .entry("accounts")
        .or_insert_with(|| json!({}));
    if !accounts.is_object() {
        *accounts = json!({});
    }
    accounts[&session.user_id] = json!({
        "name": session.name,
        "email_verified": true,
        "banned": false,
        "admin": session.is_admin_role(),
        "created_at": "2026-01-01T00:00:00Z",
        "approved": 0,
        "rejected": 0,
        "reports": 0
    });
}

fn providers() -> Value {
    json!({
        "signing_secret": secret(),
        "issuer": ISSUER,
    })
}

fn call(request: Value) -> Result<Value, String> {
    let raw = enedi_core::platform::platform_service(&request.to_string())
        .map_err(|_| "The store refused that.".to_string())?;
    serde_json::from_str(&raw).map_err(|_| "The store's reply was unreadable.".to_string())
}

fn bearer(session: &Session) -> String {
    enedi_core::platform::sign_token(
        secret().as_bytes(),
        &session.user_id,
        ISSUER,
        now_secs() + 600,
    )
}

pub fn shop_post(session: &Session, route: &str, body: &Value) -> Result<Value, String> {
    let _guard = lock().lock().unwrap_or_else(|err| err.into_inner());
    let mut state = load_state();
    seed_account(&mut state, session);
    let reply = call(json!({
        "op": "shop",
        "route": route,
        "method": "POST",
        "now": now_secs(),
        "headers": {"authorization": format!("Bearer {}", bearer(session))},
        "body": body,
        "state": state,
        "providers": providers(),
    }))?;
    if let Some(next) = reply.get("state") {
        save_state(next);
    }
    if reply.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(reply
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("The store refused that")
            .to_string());
    }
    Ok(reply.get("result").cloned().unwrap_or(json!({})))
}

pub fn put_signed(url: &str, bytes: &[u8]) -> Result<(), String> {
    let _guard = lock().lock().unwrap_or_else(|err| err.into_inner());
    let key =
        enedi_core::platform::verify_object_url(secret().as_bytes(), &native_url(url), now_secs())
            .map_err(|err| err)?;
    let state = load_state();
    let reply = call(json!({
        "op": "shop",
        "route": "/upload",
        "method": "PUT",
        "now": now_secs(),
        "state": state,
        "providers": providers(),
        "body": {
            "key": key,
            "bytes_b64": enedi_core::platform::b64_encode(bytes),
        },
    }))?;
    if let Some(next) = reply.get("state") {
        save_state(next);
    }
    if reply.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(reply
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("The upload was refused.")
            .to_string());
    }
    Ok(())
}

pub fn fetch_signed(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let _guard = lock().lock().unwrap_or_else(|err| err.into_inner());
    let key =
        enedi_core::platform::verify_object_url(secret().as_bytes(), &native_url(url), now_secs())?;
    let state = load_state();
    let stored = state
        .get("objects")
        .and_then(|objects| objects.get(&key))
        .and_then(Value::as_str)
        .and_then(enedi_core::platform::b64_decode)
        .ok_or_else(|| "The download failed (404).".to_string())?;
    if stored.len() > limit {
        return Err("The download is larger than the store allows.".into());
    }
    Ok(stored)
}

pub fn is_native_object_url(url: &str) -> bool {
    url.contains("packages.test/") || url.contains("/object/")
}

fn native_url(url: &str) -> String {
    if let Some((_, rest)) = url.split_once("/object/") {
        format!("https://packages.test/{rest}")
    } else {
        url.to_string()
    }
}

pub fn sync(session: &Session) -> Result<String, String> {
    let _guard = lock().lock().unwrap_or_else(|err| err.into_inner());
    let mut state = load_state();
    seed_account(&mut state, session);
    if session.is_admin_role() {
        seed_social_accounts(&mut state, session);
    }
    let reply = call(json!({
        "op": "sync",
        "method": "POST",
        "now": now_secs(),
        "headers": {"authorization": format!("Bearer {}", bearer(session))},
        "body": {},
        "state": state,
        "providers": providers(),
    }))?;
    if let Some(next) = reply.get("state") {
        save_state(next);
    }
    if reply.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(reply
            .get("reason")
            .or_else(|| reply.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("The social sync did not run")
            .to_string());
    }
    Ok(reply
        .get("result")
        .cloned()
        .unwrap_or(json!({}))
        .to_string())
}

fn seed_social_accounts(state: &mut Value, session: &Session) {
    let Ok(token) = crate::platform::bearer(Some(session)) else {
        return;
    };
    let Ok(rows) = crate::platform::rows::<Value>(&token, "social_accounts?select=*") else {
        return;
    };
    if !state.is_object() {
        *state = json!({});
    }
    let accounts = state
        .as_object_mut()
        .unwrap()
        .entry("social_accounts")
        .or_insert_with(|| json!({}));
    if !accounts.is_object() {
        *accounts = json!({});
    }
    for row in rows {
        let Some(platform) = row.get("platform").and_then(Value::as_str) else {
            continue;
        };
        accounts[platform] = row.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, admin: bool) -> Session {
        Session {
            cookie: "cookie".into(),
            user_id: id.into(),
            email: format!("{id}@example.test"),
            name: id.into(),
            role: if admin { "admin".into() } else { String::new() },
        }
    }

    #[test]
    fn studio_shop_and_sync_run_on_the_rust_path() {
        let dir = std::env::temp_dir().join(format!(
            "enedi-native-platform-{}-{}",
            std::process::id(),
            now_secs()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let state = dir.join("platform-native.json");
        unsafe {
            std::env::set_var("DM_PLATFORM_STATE", &state);
            std::env::remove_var("DM_PLATFORM_SHOP");
            std::env::remove_var("DM_PLATFORM_SYNC");
        }
        assert!(!shop_uses_http());
        assert!(!sync_uses_http());

        let seller = session("seller-native", false);
        let started = shop_post(
            &seller,
            "/submit/start",
            &json!({
                "kind": "scenario",
                "item_id": "fog-chapel",
                "title": "Fog chapel",
                "package": {"bytes": 12, "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
                "declarations": {"owns_rights": true, "ai_use": "none", "credits_sources": true, "accepts_terms": true}
            }),
        )
        .expect("native start");
        let url = started["upload_url"].as_str().expect("upload url");
        assert!(is_native_object_url(url));
        put_signed(url, b"package-bytes").expect("native upload");
        let stored = fetch_signed(url, 1024).expect("native download");
        assert_eq!(stored, b"package-bytes");

        let admin = session("admin-native", true);
        let body = sync(&admin).expect("native sync");
        assert!(body.contains("report"));
        assert!(!body.contains("enedi-local-signing-secret"));
        let saved = fs::read_to_string(&state).unwrap();
        assert!(!saved.contains("enedi-local-signing-secret"));
        let _ = fs::remove_dir_all(&dir);
    }
}
