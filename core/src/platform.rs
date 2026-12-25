//! Platform service logic for shop and social sync.
//!
//! Compatible request shapes stay the ones `platform/functions/shop` and
//! `platform/functions/socialsync` already accept. Test providers stand in for
//! Neon, object storage, and the social networks. Duplicate callbacks return
//! the stored result. A rejected request writes nothing. Restoration reloads
//! the last committed catalogue.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Default)]
struct PlatformState {
    accounts: BTreeMap<String, Value>,
    submissions: BTreeMap<String, Value>,
    listings: BTreeMap<String, Value>,
    entitlements: BTreeMap<String, Value>,
    posts: BTreeMap<String, Value>,
    callbacks: BTreeMap<String, Value>,
    social_accounts: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct Request {
    op: String,
    #[serde(default)]
    state: Value,
    #[serde(default)]
    account: Value,
    #[serde(default)]
    submission: Value,
    #[serde(default)]
    listing: Value,
    #[serde(default)]
    entitlement: Value,
    #[serde(default)]
    callback: Value,
    #[serde(default)]
    posts: Value,
    #[serde(default)]
    platform: Value,
    #[serde(default)]
    signed: Value,
}

pub fn platform_service(request: &str) -> Result<String, String> {
    let request: Request = serde_json::from_str(request).map_err(|err| err.to_string())?;
    let state = parse_state(&request.state)?;
    let body = match request.op.as_str() {
        "account" => put_account(&state, &request.account),
        "submit" => submit(&state, &request.submission),
        "publish" => publish(&state, &request.listing),
        "entitle" => entitle(&state, &request.entitlement),
        "callback" => callback(&state, &request.callback, &request.signed),
        "sync" => sync(&state, &request.platform, &request.posts, &request.signed),
        "restore" => restore(&state),
        "inventory" => inventory(&state),
        other => return Err(format!("unknown platform op {other}")),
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
        listings: map_of(root.get("listings"))?,
        entitlements: map_of(root.get("entitlements"))?,
        posts: map_of(root.get("posts"))?,
        callbacks: map_of(root.get("callbacks"))?,
        social_accounts: map_of(root.get("social_accounts"))?,
    })
}

fn map_of(value: Option<&Value>) -> Result<BTreeMap<String, Value>, String> {
    let Some(value) = value else {
        return Ok(BTreeMap::new());
    };
    let Some(object) = value.as_object() else {
        return Err("platform collection must be an object".into());
    };
    Ok(object.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
}

fn put_account(state: &PlatformState, account: &Value) -> Value {
    let Some(id) = account.get("id").and_then(Value::as_str) else {
        return refuse(state, "INVALID_ACCOUNT", "an account needs an id");
    };
    if account.get("banned").and_then(Value::as_bool) == Some(true) {
        return refuse(state, "BANNED", "this account is banned");
    }
    let mut next = state.clone();
    next.accounts.insert(id.to_string(), account.clone());
    ok(state_with(next), "ACCOUNT", json!({"id": id}))
}

fn submit(state: &PlatformState, submission: &Value) -> Value {
    let Some(owner) = submission.get("owner_id").and_then(Value::as_str) else {
        return refuse(state, "INVALID_SUBMISSION", "a submission needs an owner");
    };
    let Some(account) = state.accounts.get(owner) else {
        return refuse(state, "UNKNOWN_ACCOUNT", "sign in before submitting");
    };
    if account.get("email_verified") != Some(&json!(true)) {
        return refuse(state, "UNVERIFIED", "verify your email before submitting");
    }
    let kind = submission.get("kind").and_then(Value::as_str).unwrap_or("");
    if kind != "scenario" && kind != "ruleset" {
        return refuse(
            state,
            "INVALID_KIND",
            "only scenarios and rule sets can be submitted",
        );
    }
    let title = submission
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if title.is_empty() {
        return refuse(state, "INVALID_TITLE", "a title is required");
    }
    let hash = submission
        .get("sha256")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    if hash.len() != 64 || !hash.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return refuse(state, "INVALID_CHECKSUM", "missing package checksum");
    }
    let id = submission
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| digest_of(&format!("{owner}:{kind}:{title}:{hash}")));
    if let Some(existing) = state.submissions.get(&id) {
        return ok(state_value(state), "DUPLICATE", existing.clone());
    }
    let mut next = state.clone();
    let row = json!({
        "id": id,
        "owner_id": owner,
        "kind": kind,
        "item_id": submission.get("item_id").cloned().unwrap_or(json!("")),
        "title": title,
        "sha256": hash,
        "status": "pending",
        "version": 1,
    });
    next.submissions.insert(id.clone(), row.clone());
    ok(state_with(next), "SUBMITTED", row)
}

fn publish(state: &PlatformState, listing: &Value) -> Value {
    let Some(id) = listing.get("id").and_then(Value::as_str) else {
        return refuse(state, "INVALID_LISTING", "a listing needs an id");
    };
    let Some(submission) = state.submissions.get(id) else {
        return refuse(state, "UNKNOWN_SUBMISSION", "submission not found");
    };
    if listing.get("admin") != Some(&json!(true)) {
        return refuse(state, "DENIED", "admins only");
    }
    let mut next = state.clone();
    let row = json!({
        "id": id,
        "kind": submission.get("kind"),
        "item_id": submission.get("item_id"),
        "title": submission.get("title"),
        "owner_id": submission.get("owner_id"),
        "status": "approved",
        "sha256": submission.get("sha256"),
    });
    next.listings.insert(id.to_string(), row.clone());
    if let Some(submission) = next.submissions.get_mut(id) {
        submission["status"] = json!("approved");
    }
    ok(state_with(next), "PUBLISHED", row)
}

fn entitle(state: &PlatformState, entitlement: &Value) -> Value {
    let Some(account) = entitlement.get("account_id").and_then(Value::as_str) else {
        return refuse(
            state,
            "INVALID_ENTITLEMENT",
            "an entitlement needs an account",
        );
    };
    let Some(listing) = entitlement.get("listing_id").and_then(Value::as_str) else {
        return refuse(
            state,
            "INVALID_ENTITLEMENT",
            "an entitlement needs a listing",
        );
    };
    if !state.accounts.contains_key(account) {
        return refuse(state, "UNKNOWN_ACCOUNT", "account not found");
    }
    if !state.listings.contains_key(listing) {
        return refuse(state, "UNKNOWN_LISTING", "listing not found");
    }
    let key = format!("{account}:{listing}");
    if let Some(existing) = state.entitlements.get(&key) {
        return ok(state_value(state), "DUPLICATE", existing.clone());
    }
    let mut next = state.clone();
    let row = json!({"account_id": account, "listing_id": listing, "owned": true});
    next.entitlements.insert(key, row.clone());
    ok(state_with(next), "ENTITLED", row)
}

fn callback(state: &PlatformState, callback: &Value, signed: &Value) -> Value {
    if signed != &json!(true) {
        return refuse(
            state,
            "UNSIGNED",
            "a callback must keep the signed request contract",
        );
    }
    let Some(id) = callback.get("id").and_then(Value::as_str) else {
        return refuse(state, "INVALID_CALLBACK", "a callback needs an id");
    };
    if let Some(existing) = state.callbacks.get(id) {
        return ok(state_value(state), "DUPLICATE", existing.clone());
    }
    let mut next = state.clone();
    next.callbacks.insert(id.to_string(), callback.clone());
    ok(state_with(next), "CALLBACK", callback.clone())
}

fn sync(state: &PlatformState, platform: &Value, posts: &Value, signed: &Value) -> Value {
    if signed != &json!(true) {
        return refuse(
            state,
            "UNSIGNED",
            "social sync must keep the signed request contract",
        );
    }
    let platform = platform.as_str().unwrap_or("");
    if platform.is_empty() {
        return refuse(state, "INVALID_PLATFORM", "sync needs a platform");
    }
    let Some(posts) = posts.as_array() else {
        return refuse(
            state,
            "INVALID_POSTS",
            "sync needs the posts the provider returned",
        );
    };
    let mut next = state.clone();
    let mut stored = Vec::new();
    for post in posts {
        let Some(external) = post.get("external_id").and_then(Value::as_str) else {
            return refuse(state, "INVALID_POST", "a post needs an external id");
        };
        let key = format!("{platform}:{external}");
        next.posts.insert(key, post.clone());
        stored.push(post.clone());
    }
    next.social_accounts.insert(
        platform.to_string(),
        json!({"platform": platform, "last_error": "", "posts": stored.len()}),
    );
    ok(
        state_with(next),
        "SYNCED",
        json!({"platform": platform, "posts": stored.len()}),
    )
}

fn restore(state: &PlatformState) -> Value {
    ok(
        state_value(state),
        "RESTORED",
        json!({
            "listings": state.listings.len(),
            "entitlements": state.entitlements.len(),
            "posts": state.posts.len(),
        }),
    )
}

fn inventory(state: &PlatformState) -> Value {
    ok(
        state_value(state),
        "INVENTORY",
        json!({
            "shop": [
                "platform/functions/shop/index.mjs",
                "platform/functions/shop/checks.mjs",
                "platform/functions/shop/fingerprint-catalog.mjs"
            ],
            "socialsync": [
                "platform/functions/socialsync/index.mjs",
                "platform/functions/socialsync/sources.mjs"
            ],
            "owner": "core/src/platform.rs"
        }),
    )
}

fn refuse(state: &PlatformState, code: &str, message: &str) -> Value {
    json!({
        "ok": false,
        "code": code,
        "message": message,
        "state": state_value(state),
    })
}

fn ok(state: Value, code: &str, result: Value) -> Value {
    json!({
        "ok": true,
        "code": code,
        "result": result,
        "state": state,
    })
}

fn state_with(state: PlatformState) -> Value {
    state_value(&state)
}

fn state_value(state: &PlatformState) -> Value {
    json!({
        "accounts": state.accounts,
        "submissions": state.submissions,
        "listings": state.listings,
        "entitlements": state.entitlements,
        "posts": state.posts,
        "callbacks": state.callbacks,
        "social_accounts": state.social_accounts,
    })
}

fn digest_of(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[allow(dead_code)]
fn _keep_map() -> Map<String, Value> {
    Map::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(request: Value) -> Value {
        serde_json::from_str(&platform_service(&request.to_string()).unwrap()).unwrap()
    }

    fn seller() -> Value {
        call(json!({
            "op": "account",
            "account": {"id": "seller-1", "email_verified": true, "admin": false}
        }))
    }

    #[test]
    fn a_duplicate_callback_returns_the_stored_result() {
        let first = call(json!({
            "op": "callback",
            "signed": true,
            "callback": {"id": "pay-1", "listing_id": "list-1"}
        }));
        assert_eq!(first["code"], "CALLBACK");
        let again = call(json!({
            "op": "callback",
            "state": first["state"],
            "signed": true,
            "callback": {"id": "pay-1", "listing_id": "list-1"}
        }));
        assert_eq!(again["code"], "DUPLICATE");
        assert_eq!(again["result"]["id"], "pay-1");
        assert_eq!(again["state"]["callbacks"].as_object().unwrap().len(), 1);
    }

    #[test]
    fn a_rejected_request_writes_nothing() {
        let start = seller();
        let refused = call(json!({
            "op": "submit",
            "state": start["state"],
            "submission": {"owner_id": "seller-1", "kind": "scenario", "title": "", "sha256": "ab"}
        }));
        assert_eq!(refused["ok"], false);
        assert_eq!(refused["state"]["submissions"], json!({}));
        let unsigned = call(json!({
            "op": "callback",
            "signed": false,
            "callback": {"id": "pay-2"}
        }));
        assert_eq!(unsigned["code"], "UNSIGNED");
        assert_eq!(unsigned["state"]["callbacks"], json!({}));
    }

    #[test]
    fn restoration_keeps_listings_entitlements_and_posts() {
        let account = seller();
        let submitted = call(json!({
            "op": "submit",
            "state": account["state"],
            "submission": {
                "id": "sub-1",
                "owner_id": "seller-1",
                "kind": "ruleset",
                "item_id": "hearth-kit",
                "title": "Hearth kit",
                "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            }
        }));
        let published = call(json!({
            "op": "publish",
            "state": submitted["state"],
            "listing": {"id": "sub-1", "admin": true}
        }));
        let entitled = call(json!({
            "op": "entitle",
            "state": published["state"],
            "entitlement": {"account_id": "seller-1", "listing_id": "sub-1"}
        }));
        let synced = call(json!({
            "op": "sync",
            "state": entitled["state"],
            "signed": true,
            "platform": "bluesky",
            "posts": [{"external_id": "post-1", "text": "A table opened."}]
        }));
        let restored = call(json!({
            "op": "restore",
            "state": synced["state"]
        }));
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
