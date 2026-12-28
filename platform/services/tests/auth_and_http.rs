use enedi_platform::auth::{decide_shop_caller, decide_social_caller, SellerProfile, SocialCaller};
use enedi_platform::http::{
    handle_shop, handle_social, ShopRequest, ShopRuntime, SocialRequest, SocialRuntime,
};
use enedi_platform::jwt::{Hs256Verifier, JwtVerifier};
use enedi_platform::memory::{
    json_body, MapFetcher, MemoryAccounts, MemoryObjects, MemoryPosts, MemoryShop, MemoryTokens,
};
use enedi_platform::shop::checks::sha256_hex;
use enedi_platform::social::sync::{Account, MapEnv, PostStore};
use serde_json::json;
use std::collections::HashMap;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn profile(banned: bool, verified: bool, admin: bool) -> SellerProfile {
    SellerProfile {
        name: "Ada".into(),
        email_verified: verified,
        created_at: "2026-01-01T00:00:00Z".into(),
        banned,
        admin,
        approved: 0,
        rejected: 0,
        reports: 0,
    }
}

fn zip_scenario() -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("enedi.json", options).unwrap();
    zip.write_all(br#"{"kind":"scenario","item_id":"fog-chapel","main":"scenario.yaml"}"#)
        .unwrap();
    zip.start_file("scenario.yaml", options).unwrap();
    zip.write_all(
        b"title: Fog\nsummary: A drowned chapel waits under the fog while the keeper hums.\n",
    )
    .unwrap();
    zip.finish().unwrap().into_inner()
}

#[test]
fn shop_jwt_matrix_rejects_missing_expired_invalid_banned_and_unverified() {
    let verifier = Hs256Verifier::new(b"test-secret");
    let now = 1_800_000_000;
    let lookup = |_: &str| Some(profile(false, true, false));

    let missing = decide_shop_caller("", true, &verifier, now, lookup).unwrap_err();
    assert_eq!(missing.status, 401);
    assert_eq!(missing.error, "Sign in to use the store.");

    let expired = format!("Bearer {}", verifier.mint(Some("seller"), Some(now - 1)));
    let err = decide_shop_caller(&expired, true, &verifier, now, lookup).unwrap_err();
    assert_eq!(err.error, "Session expired.");

    let invalid = decide_shop_caller("Bearer not-a-jwt", true, &verifier, now, lookup).unwrap_err();
    assert_eq!(invalid.error, "Invalid session.");

    let token = format!("Bearer {}", verifier.mint(Some("seller"), Some(now + 60)));
    let banned = decide_shop_caller(&token, true, &verifier, now, |_| {
        Some(profile(true, true, false))
    })
    .unwrap_err();
    assert_eq!(banned.status, 403);
    assert_eq!(banned.error, "This account is banned.");

    let caller = decide_shop_caller(&token, true, &verifier, now, |_| {
        Some(profile(false, false, false))
    })
    .unwrap();
    let mut store = MemoryShop::default();
    let objects = MemoryObjects::default();
    let err = enedi_platform::shop::service::start(
        &mut store,
        &objects,
        &caller,
        &json!({
            "kind": "scenario",
            "item_id": "fog-chapel",
            "title": "Fog",
            "package": { "bytes": 12, "sha256": "a".repeat(64) },
            "declarations": { "owns_rights": true, "ai_use": "none", "credits_sources": true, "accepts_terms": true }
        }),
    )
    .unwrap_err();
    assert_eq!(err.status, 403);
    assert_eq!(
        err.error,
        "Verify your email before submitting to the store."
    );
}

#[test]
fn social_auth_accepts_schedule_and_rejects_jwt_failures() {
    let verifier = Hs256Verifier::new(b"test-secret");
    let now = 1_800_000_000;
    let schedule = decide_social_caller(Some("inv-1"), "", true, &verifier, now, |_| false);
    assert_eq!(schedule.caller, Some(SocialCaller::Schedule));

    let missing = decide_social_caller(None, "", true, &verifier, now, |_| true);
    assert_eq!(
        missing.reason.as_deref(),
        Some("sign in as a platform admin")
    );

    let expired = format!("Bearer {}", verifier.mint(Some("admin"), Some(now - 5)));
    let err = decide_social_caller(None, &expired, true, &verifier, now, |_| true);
    assert_eq!(err.reason.as_deref(), Some("session expired"));

    let invalid = decide_social_caller(None, "Bearer nope", true, &verifier, now, |_| true);
    assert_eq!(invalid.reason.as_deref(), Some("invalid token"));

    let token = format!("Bearer {}", verifier.mint(Some("user"), Some(now + 30)));
    let not_admin = decide_social_caller(None, &token, true, &verifier, now, |_| false);
    assert_eq!(not_admin.reason.as_deref(), Some("not a platform admin"));

    let no_jwks = decide_social_caller(None, &token, false, &verifier, now, |_| true);
    assert_eq!(
        no_jwks.reason.as_deref(),
        Some("AUTH_BASE_URL is not set on this function")
    );
}

#[test]
fn shop_http_rejects_bad_declarations_checksum_and_unknown_review() {
    let verifier = Hs256Verifier::new(b"test-secret");
    let now = 1_800_000_000;
    let token = format!("Bearer {}", verifier.mint(Some("seller"), Some(now + 60)));
    let admin = format!("Bearer {}", verifier.mint(Some("admin"), Some(now + 60)));
    let mut store = MemoryShop::default();
    store.sellers.insert(
        "seller".into(),
        enedi_platform::shop::checks::SellerRecord {
            created_at: "2026-01-01T00:00:00Z".into(),
            approved: 1,
            rejected: 0,
            reports: 0,
        },
    );
    let mut objects = MemoryObjects::default();
    let profile_for = |id: &str| {
        if id == "admin" {
            Some(profile(false, true, true))
        } else if id == "seller" {
            Some(profile(false, true, false))
        } else {
            None
        }
    };

    let bad_decl = handle_shop(
        ShopRequest {
            method: "POST",
            path: "/submit/start",
            authorization: &token,
            body: json!({
                "kind": "scenario",
                "item_id": "fog-chapel",
                "title": "Fog",
                "package": { "bytes": 12, "sha256": "ab".repeat(32) },
                "declarations": { "owns_rights": false, "ai_use": "none", "credits_sources": true, "accepts_terms": true }
            }),
        },
        ShopRuntime {
            store: &mut store,
            objects: &mut objects,
            jwks_configured: true,
            verifier: &verifier,
            now_unix: now,
            now_ms: now * 1000,
            profile: profile_for,
        },
    );
    assert_eq!(bad_decl.status, 422);
    assert!(bad_decl.body["error"].as_str().unwrap().contains("rights"));

    let bytes = zip_scenario();
    let hash = sha256_hex(&bytes);
    let started = handle_shop(
        ShopRequest {
            method: "POST",
            path: "/submit/start",
            authorization: &token,
            body: json!({
                "kind": "scenario",
                "item_id": "fog-chapel",
                "title": "Fog",
                "package": { "bytes": bytes.len(), "sha256": hash },
                "declarations": { "owns_rights": true, "ai_use": "none", "credits_sources": true, "accepts_terms": true }
            }),
        },
        ShopRuntime {
            store: &mut store,
            objects: &mut objects,
            jwks_configured: true,
            verifier: &verifier,
            now_unix: now,
            now_ms: now * 1000,
            profile: profile_for,
        },
    );
    assert_eq!(started.status, 200);
    let id = started.body["id"].as_str().unwrap().to_string();
    let key = format!("submissions/seller/{id}/package.zip");
    objects.blobs.insert(key, b"not-the-package".to_vec());

    let checksum = handle_shop(
        ShopRequest {
            method: "POST",
            path: "/submit/finish",
            authorization: &token,
            body: json!({ "id": id }),
        },
        ShopRuntime {
            store: &mut store,
            objects: &mut objects,
            jwks_configured: true,
            verifier: &verifier,
            now_unix: now,
            now_ms: now * 1000,
            profile: profile_for,
        },
    );
    assert_eq!(checksum.status, 422);
    assert!(checksum.body["error"]
        .as_str()
        .unwrap()
        .contains("checksum"));

    objects.blobs.insert(
        format!("submissions/seller/{id}/package.zip"),
        bytes.clone(),
    );
    // Restore matching length by rewriting the row's expected size to the wrong blob? The row still
    // expects the original zip length, so finish stays rejected. Upload the real zip and finish.
    let finished = handle_shop(
        ShopRequest {
            method: "POST",
            path: "/submit/finish",
            authorization: &token,
            body: json!({ "id": id }),
        },
        ShopRuntime {
            store: &mut store,
            objects: &mut objects,
            jwks_configured: true,
            verifier: &verifier,
            now_unix: now,
            now_ms: now * 1000,
            profile: profile_for,
        },
    );
    assert_eq!(finished.status, 200, "{}", finished.body);

    let unknown = handle_shop(
        ShopRequest {
            method: "POST",
            path: "/admin/review",
            authorization: &admin,
            body: json!({ "id": id, "action": "publish_now" }),
        },
        ShopRuntime {
            store: &mut store,
            objects: &mut objects,
            jwks_configured: true,
            verifier: &verifier,
            now_unix: now,
            now_ms: now * 1000,
            profile: profile_for,
        },
    );
    assert_eq!(unknown.status, 400);
    assert_eq!(unknown.body["error"], "Unknown review action.");

    let banned = handle_shop(
        ShopRequest {
            method: "POST",
            path: "/download",
            authorization: &token,
            body: json!({ "id": id }),
        },
        ShopRuntime {
            store: &mut store,
            objects: &mut objects,
            jwks_configured: true,
            verifier: &verifier,
            now_unix: now,
            now_ms: now * 1000,
            profile: |_: &str| Some(profile(true, true, false)),
        },
    );
    assert_eq!(banned.status, 403);
    assert_eq!(banned.body, json!({ "error": "This account is banned." }));
}

#[test]
fn social_http_keeps_unauthorized_shape_and_duplicate_callbacks_update_one_row() {
    let verifier = Hs256Verifier::new(b"test-secret");
    let fetch = MapFetcher::new();
    fetch.on(
        "getAuthorFeed",
        200,
        json_body(json!({
            "feed": [{
                "post": {
                    "uri": "at://did:plc:abc/app.bsky.feed.post/3kxyz",
                    "author": { "handle": "enedi.bsky.social", "displayName": "Enedi" },
                    "record": { "text": "Dicebound is live", "createdAt": "2026-12-01T10:00:00Z" }
                }
            }]
        })),
    );
    let mut accounts = MemoryAccounts {
        rows: vec![Account {
            platform: "bluesky".into(),
            handle: "enedi.bsky.social".into(),
            source_id: String::new(),
            enabled: true,
            last_error: String::new(),
        }],
    };
    let mut posts = MemoryPosts::default();
    let mut tokens = MemoryTokens::default();
    let env = MapEnv(HashMap::new());

    let denied = handle_social(
        SocialRequest {
            method: "POST",
            trigger_invocation_id: None,
            authorization: "Bearer nope",
            body: json!({}),
        },
        SocialRuntime {
            accounts: &mut accounts,
            posts: &mut posts,
            tokens: &mut tokens,
            fetch: &fetch,
            env: &env,
            jwks_configured: true,
            verifier: &verifier,
            now_unix: 1_800_000_000,
            now_ms: 1_800_000_000_000,
            is_admin: |_: &str| true,
        },
    );
    assert_eq!(denied.status, 401);
    assert_eq!(
        denied.body,
        json!({ "error": "unauthorized", "reason": "invalid token" })
    );

    let first = handle_social(
        SocialRequest {
            method: "POST",
            trigger_invocation_id: Some("sched-1"),
            authorization: "",
            body: json!({ "data": { "scheduled_at": "2026-12-23T00:00:00Z" } }),
        },
        SocialRuntime {
            accounts: &mut accounts,
            posts: &mut posts,
            tokens: &mut tokens,
            fetch: &fetch,
            env: &env,
            jwks_configured: true,
            verifier: &verifier,
            now_unix: 1_800_000_000,
            now_ms: 1_800_000_000_000,
            is_admin: |_: &str| false,
        },
    );
    assert_eq!(first.status, 200);
    assert_eq!(first.body["ok"], true);
    assert_eq!(posts.count("bluesky"), 1);

    fetch.on(
        "getAuthorFeed",
        200,
        json_body(json!({
            "feed": [{
                "post": {
                    "uri": "at://did:plc:abc/app.bsky.feed.post/3kxyz",
                    "author": { "handle": "enedi.bsky.social", "displayName": "Enedi Desk" },
                    "record": { "text": "Dicebound is live, again", "createdAt": "2026-12-01T10:00:00Z" }
                }
            }]
        })),
    );
    let second = handle_social(
        SocialRequest {
            method: "POST",
            trigger_invocation_id: Some("sched-2"),
            authorization: "",
            body: json!({}),
        },
        SocialRuntime {
            accounts: &mut accounts,
            posts: &mut posts,
            tokens: &mut tokens,
            fetch: &fetch,
            env: &env,
            jwks_configured: true,
            verifier: &verifier,
            now_unix: 1_800_000_000,
            now_ms: 1_800_000_000_000,
            is_admin: |_: &str| false,
        },
    );
    assert_eq!(second.status, 200);
    assert_eq!(posts.count("bluesky"), 1);
    let row = posts
        .get("bluesky", "at://did:plc:abc/app.bsky.feed.post/3kxyz")
        .unwrap();
    assert_eq!(row.author, "Enedi Desk");
    assert_eq!(row.text, "Dicebound is live, again");
}

#[test]
fn instagram_and_tiktok_restore_refreshed_tokens() {
    let fetch = MapFetcher::new();
    fetch.on(
        "refresh_access_token",
        200,
        json_body(json!({ "access_token": "ig-fresh" })),
    );
    fetch.on(
        "/media?",
        200,
        json_body(json!({
            "data": [{
                "id": "a",
                "caption": "pic",
                "media_type": "IMAGE",
                "media_url": "https://ig/a.jpg",
                "permalink": "https://instagram.com/p/a",
                "timestamp": "2026-12-04T00:00:00+0000",
                "username": "enedi"
            }]
        })),
    );
    fetch.on(
        "oauth/token",
        200,
        json_body(json!({ "access_token": "tt-access", "refresh_token": "tt-refresh-2" })),
    );
    fetch.on(
        "video/list",
        200,
        json_body(json!({
            "data": { "videos": [{ "id": "v", "title": "Roll", "create_time": 1764547200, "share_url": "https://tiktok.com/v", "cover_image_url": "https://c" }] },
            "error": { "code": "ok" }
        })),
    );

    let mut tokens = MemoryTokens::default();
    let mut env_map = HashMap::new();
    env_map.insert("INSTAGRAM_TOKEN".into(), "ig-old".into());
    env_map.insert("TIKTOK_CLIENT_KEY".into(), "key".into());
    env_map.insert("TIKTOK_CLIENT_SECRET".into(), "secret".into());
    env_map.insert("TIKTOK_REFRESH_TOKEN".into(), "tt-refresh-1".into());
    let env = MapEnv(env_map);
    let mut remember = HashMap::new();
    let now = 1_800_000_000_000;

    let ig = Account {
        platform: "instagram".into(),
        handle: "enedi".into(),
        source_id: String::new(),
        enabled: true,
        last_error: String::new(),
    };
    enedi_platform::social::sync::fetch_platform(
        &ig,
        &fetch,
        &env,
        &mut tokens,
        &mut remember,
        now,
    )
    .unwrap();
    assert_eq!(tokens.rows["instagram_token"].value, "ig-fresh");

    // A later sync restores the stored token instead of the original env secret.
    let mut env_without_ig = env.0.clone();
    env_without_ig.remove("INSTAGRAM_TOKEN");
    let env2 = MapEnv(env_without_ig);
    tokens
        .rows
        .get_mut("instagram_token")
        .unwrap()
        .updated_at_ms = now;
    enedi_platform::social::sync::fetch_platform(
        &ig,
        &fetch,
        &env2,
        &mut tokens,
        &mut remember,
        now,
    )
    .unwrap();
    let media_calls: Vec<_> = fetch
        .seen
        .borrow()
        .iter()
        .filter(|r| r.url.contains("/media?"))
        .cloned()
        .collect();
    assert!(media_calls.last().unwrap().url.contains("ig-fresh"));

    let tt = Account {
        platform: "tiktok".into(),
        handle: "enedi".into(),
        source_id: String::new(),
        enabled: true,
        last_error: String::new(),
    };
    enedi_platform::social::sync::fetch_platform(
        &tt,
        &fetch,
        &env,
        &mut tokens,
        &mut remember,
        now,
    )
    .unwrap();
    assert_eq!(tokens.rows["tiktok_refresh_token"].value, "tt-refresh-2");

    let mut env_without_tt = env.0.clone();
    env_without_tt.remove("TIKTOK_REFRESH_TOKEN");
    let env3 = MapEnv(env_without_tt);
    enedi_platform::social::sync::fetch_platform(
        &tt,
        &fetch,
        &env3,
        &mut tokens,
        &mut remember,
        now,
    )
    .unwrap();
    let token_posts: Vec<_> = fetch
        .seen
        .borrow()
        .iter()
        .filter(|r| r.url.contains("oauth/token"))
        .cloned()
        .collect();
    assert!(token_posts
        .last()
        .unwrap()
        .body
        .as_deref()
        .unwrap()
        .contains("tt-refresh-2"));
}

#[test]
fn jwt_verifier_trait_is_object_safe() {
    let verifier = Hs256Verifier::new(b"x");
    let _: &dyn JwtVerifier = &verifier;
}
