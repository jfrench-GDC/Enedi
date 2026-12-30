//! A practice shop and social sync that run inside Studio, on a file. Studio
//! uses them only when `DM_PLATFORM_STATE` names that file. Otherwise a package
//! that was "sent" would never have left this computer.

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
    std::env::var_os("DM_PLATFORM_STATE")
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// `name` is the variable that gives a service's address.
fn uses_http(name: &str) -> bool {
    let given = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    given(name) || !given("DM_PLATFORM_STATE")
}

fn lock() -> &'static Mutex<()> {
    static LOCK: Mutex<()> = Mutex::new(());
    &LOCK
}

pub fn shop_uses_http() -> bool {
    uses_http("DM_PLATFORM_SHOP")
}

pub fn sync_uses_http() -> bool {
    uses_http("DM_PLATFORM_SYNC")
}

fn load_state() -> Result<Value, String> {
    match fs::read_to_string(state_path()) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(_) => Err("The store could not read its saved state.".into()),
        Ok(text) => serde_json::from_str(&text)
            .map_err(|_| "The store's saved state is unreadable.".to_string()),
    }
}

fn save_state(state: &Value) -> Result<(), String> {
    let path = state_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| "The store could not save.".to_string())?;
    }
    fs::write(path, state.to_string()).map_err(|_| "The store could not save.".to_string())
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
    if let Some(existing) = accounts.get_mut(&session.user_id) {
        existing["name"] = json!(session.name);
        existing["admin"] = json!(session.is_admin_role());
        return;
    }
    accounts[&session.user_id] = json!({
        "name": session.name,
        "email_verified": session.email_verified,
        "banned": session.banned,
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

fn commit_if_ok(reply: &Value) -> Result<(), String> {
    if reply.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(reply
            .get("error")
            .or_else(|| reply.get("reason"))
            .and_then(Value::as_str)
            .unwrap_or("The store refused that")
            .to_string());
    }
    if let Some(next) = reply.get("state") {
        save_state(next)?;
    }
    Ok(())
}

pub fn shop_post(session: &Session, route: &str, body: &Value) -> Result<Value, String> {
    let _guard = lock().lock().unwrap_or_else(|err| err.into_inner());
    let mut state = load_state()?;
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
    commit_if_ok(&reply)?;
    Ok(reply.get("result").cloned().unwrap_or(json!({})))
}

pub fn put_signed(url: &str, bytes: &[u8]) -> Result<(), String> {
    let _guard = lock().lock().unwrap_or_else(|err| err.into_inner());
    let key = enedi_core::platform::verify_object_url_for(
        secret().as_bytes(),
        &native_url(url),
        now_secs(),
        "PUT",
    )
    .map_err(|err| err)?;
    let state = load_state()?;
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
    commit_if_ok(&reply)?;
    Ok(())
}

pub fn fetch_signed(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let _guard = lock().lock().unwrap_or_else(|err| err.into_inner());
    let key = enedi_core::platform::verify_object_url_for(
        secret().as_bytes(),
        &native_url(url),
        now_secs(),
        "GET",
    )?;
    let state = load_state()?;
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
    if shop_uses_http() {
        return false;
    }
    url.contains("packages.test/")
}

fn native_url(url: &str) -> String {
    if let Some((_, rest)) = url.split_once("/object/") {
        format!("https://packages.test/{rest}")
    } else {
        url.to_string()
    }
}

pub fn listings(
    session: &Session,
    admin: bool,
) -> Result<
    (
        Vec<Value>,
        Vec<Value>,
        Option<Vec<Value>>,
        Option<Vec<Value>>,
    ),
    String,
> {
    let _guard = lock().lock().unwrap_or_else(|err| err.into_inner());
    let state = load_state()?;
    let submissions = state
        .get("submissions")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut listings = Vec::new();
    let mut mine = Vec::new();
    let mut queue = Vec::new();
    for row in submissions.values() {
        if row.get("status").and_then(Value::as_str) == Some("approved") {
            listings.push(listing_row(row));
        }
        if row.get("owner_id").and_then(Value::as_str) == Some(session.user_id.as_str()) {
            mine.push(row.clone());
        }
        if admin && row.get("status").and_then(Value::as_str) != Some("draft") {
            queue.push(row.clone());
        }
    }
    let reports = if admin {
        Some(
            state
                .get("reports")
                .and_then(Value::as_object)
                .map(|rows| rows.values().cloned().collect())
                .unwrap_or_default(),
        )
    } else {
        None
    };
    Ok((listings, mine, admin.then_some(queue), reports))
}

fn listing_row(row: &Value) -> Value {
    let text = |name: &str| row.get(name).and_then(Value::as_str).unwrap_or("");
    json!({
        "id": row.get("id"),
        "kind": row.get("kind"),
        "item_id": row.get("item_id"),
        "title": row.get("title"),
        "summary": row.get("summary"),
        "price_minor": row.get("price_minor").and_then(Value::as_i64).unwrap_or(0),
        "price_currency": text("price_currency"),
        "credits": row.get("credits"),
        "version": row.get("version"),
        "owner_name": row.get("owner_name"),
        "package_bytes": row.get("package_bytes"),
        "package_sha256": row.get("package_sha256"),
        "has_cover": !text("cover_key").is_empty(),
        "approved_at": row.get("reviewed_at").or_else(|| row.get("updated_at")),
        "listing_key": enedi_core::packages::listing_key(
            text("owner_id"),
            text("kind"),
            text("item_id"),
        ),
    })
}

pub fn social_posts() -> Result<Vec<Value>, String> {
    let _guard = lock().lock().unwrap_or_else(|err| err.into_inner());
    let state = load_state()?;
    Ok(state
        .get("posts")
        .and_then(Value::as_object)
        .map(|rows| rows.values().cloned().collect())
        .unwrap_or_default())
}

pub fn sync(session: &Session) -> Result<String, String> {
    let _guard = lock().lock().unwrap_or_else(|err| err.into_inner());
    let mut state = load_state()?;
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
    commit_if_ok(&reply)?;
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
            banned: false,
            email_verified: true,
        }
    }

    fn test_lock() -> &'static Mutex<()> {
        static LOCK: Mutex<()> = Mutex::new(());
        &LOCK
    }

    struct StateGuard {
        _lock: std::sync::MutexGuard<'static, ()>,
        state: PathBuf,
    }

    impl StateGuard {
        fn path(&self) -> &PathBuf {
            &self.state
        }
    }

    fn with_state(name: &str) -> StateGuard {
        let guard = test_lock().lock().unwrap_or_else(|err| err.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "enedi-native-platform-{}-{}-{name}",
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
        StateGuard {
            _lock: guard,
            state,
        }
    }

    #[test]
    fn studio_shop_and_sync_run_on_the_rust_path() {
        let guard = with_state("ok");
        let state = guard.path();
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
        assert!(fetch_signed(url, 1024).is_err());
        let key = url
            .trim_start_matches("https://packages.test/")
            .split('?')
            .next()
            .unwrap();
        let download =
            enedi_core::platform::sign_object_url(secret().as_bytes(), key, now_secs() + 600);
        let stored = fetch_signed(&download, 1024).expect("native download");
        assert_eq!(stored, b"package-bytes");

        let admin = session("admin-native", true);
        let body = sync(&admin).expect("native sync");
        assert!(body.contains("report"));
        assert!(!body.contains("enedi-local-signing-secret"));
        let saved = fs::read_to_string(state).unwrap();
        assert!(!saved.contains("enedi-local-signing-secret"));
        let (listings, mine, _, _) = listings(&seller, false).unwrap();
        assert!(mine.iter().any(|row| row["item_id"] == "fog-chapel"));
        let _ = listings;
        let _ = fs::remove_dir_all(state.parent().unwrap());
    }

    #[test]
    fn packages_go_to_the_real_shop_unless_a_practice_file_is_named() {
        let _guard = with_state("address");
        assert!(!shop_uses_http() && !sync_uses_http());
        unsafe { std::env::remove_var("DM_PLATFORM_STATE") };
        assert!(shop_uses_http() && sync_uses_http());
    }

    #[test]
    fn a_refused_shop_call_leaves_moderation_state() {
        let guard = with_state("refuse");
        let state = guard.path();
        fs::write(
            state,
            json!({
                "accounts": {
                    "seller-native": {
                        "name": "Ada",
                        "email_verified": false,
                        "banned": true,
                        "admin": false,
                        "created_at": "2024-02-02T00:00:00Z",
                        "approved": 3,
                        "rejected": 1,
                        "reports": 2
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        let seller = session("seller-native", false);
        let err = shop_post(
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
        .unwrap_err();
        assert!(
            err.contains("banned") || err.contains("verified") || err.contains("refused"),
            "{err}"
        );
        let saved: Value = serde_json::from_str(&fs::read_to_string(state).unwrap()).unwrap();
        assert_eq!(saved["accounts"]["seller-native"]["banned"], true);
        assert_eq!(saved["accounts"]["seller-native"]["email_verified"], false);
        assert_eq!(saved["accounts"]["seller-native"]["approved"], 3);
        let _ = fs::remove_dir_all(state.parent().unwrap());
    }

    #[test]
    fn a_native_listing_carries_what_the_shop_shows() {
        let row = json!({
            "id": "a", "owner_id": "seller-1", "kind": "scenario", "item_id": "fog-chapel",
            "title": "Fog", "summary": "", "credits": {}, "owner_name": "Ada", "version": 3,
            "package_bytes": 10, "package_sha256": "x", "cover_key": "x/cover.png",
            "price_minor": 450, "price_currency": "GBP",
        });
        let listing: crate::store::Listing = serde_json::from_value(listing_row(&row)).unwrap();
        assert_eq!((listing.version, listing.package_bytes), (3, 10));
        assert!(listing.has_cover);
        assert_eq!(
            (listing.price_minor, listing.price_currency.as_str()),
            (450, "GBP")
        );
        assert_eq!(
            listing.listing_key,
            enedi_core::packages::listing_key("seller-1", "scenario", "fog-chapel")
        );
    }

    #[test]
    fn a_later_admin_role_is_written_onto_an_existing_account() {
        let guard = with_state("role");
        let state = guard.path();
        fs::write(
            state,
            json!({
                "accounts": {
                    "seller-native": {
                        "name": "Ada",
                        "email_verified": true,
                        "banned": false,
                        "admin": false,
                        "created_at": "2024-02-02T00:00:00Z",
                        "approved": 1,
                        "rejected": 0,
                        "reports": 0
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        let admin = session("seller-native", true);
        let body = sync(&admin).expect("admin sync after role change");
        assert!(body.contains("report"), "{body}");
        let saved: Value = serde_json::from_str(&fs::read_to_string(state).unwrap()).unwrap();
        assert_eq!(saved["accounts"]["seller-native"]["admin"], true);
        assert_eq!(saved["accounts"]["seller-native"]["approved"], 1);
        let _ = fs::remove_dir_all(state.parent().unwrap());
    }

    #[test]
    fn corrupt_platform_state_is_not_replaced() {
        let guard = with_state("corrupt");
        let state = guard.path();
        fs::write(state, "{not json").unwrap();
        let seller = session("seller-native", false);
        let err = shop_post(
            &seller,
            "/submit/start",
            &json!({"kind": "scenario", "item_id": "fog-chapel", "title": "Fog"}),
        )
        .unwrap_err();
        assert!(err.contains("unreadable"), "{err}");
        assert_eq!(fs::read_to_string(state).unwrap(), "{not json");
        let _ = fs::remove_dir_all(state.parent().unwrap());
    }

    #[test]
    fn http_object_urls_are_not_treated_as_local() {
        let _guard = test_lock().lock().unwrap_or_else(|err| err.into_inner());
        unsafe {
            std::env::set_var("DM_PLATFORM_SHOP", "http://127.0.0.1:9");
        }
        assert!(!is_native_object_url(
            "http://127.0.0.1:9/object/submissions/a/package.zip?expires=1&method=GET&sig=ab"
        ));
        unsafe {
            std::env::remove_var("DM_PLATFORM_SHOP");
        }
        assert!(!is_native_object_url(
            "http://192.168.1.8:8000/object/submissions/a/package.zip"
        ));
    }
}
