use enedi_platform::bridge::call;
use enedi_platform::shop::ai::{AiReviewInput, AiReviewer, FixedAiReviewer};
use enedi_platform::shop::checks::{AiNotes, Credits, Declarations, Fingerprint};
use serde_json::json;

#[test]
fn bridge_shop_declarations_and_jwt_reasons_match_http_contract() {
    let bad = call(&json!({
        "op": "shop.clean_declarations",
        "input": { "owns_rights": false, "ai_use": "none", "credits_sources": true, "accepts_terms": true }
    }));
    assert_eq!(bad["ok"], false);
    assert!(bad["error"].as_str().unwrap().contains("rights"));

    let missing = call(&json!({
        "op": "shop.decide_caller",
        "input": { "authorization": "", "jwks_configured": true, "jwt": { "status": "invalid" } }
    }));
    assert_eq!(missing["status"], 401);
    assert_eq!(missing["error"], "Sign in to use the store.");

    let expired = call(&json!({
        "op": "shop.decide_caller",
        "input": {
            "authorization": "Bearer expired.jwt.here",
            "jwks_configured": true,
            "jwt": { "status": "expired" }
        }
    }));
    assert_eq!(expired["error"], "Session expired.");

    let invalid = call(&json!({
        "op": "shop.decide_caller",
        "input": {
            "authorization": "Bearer not-a-jwt",
            "jwks_configured": true,
            "jwt": { "status": "invalid" }
        }
    }));
    assert_eq!(invalid["error"], "Invalid session.");
}

#[test]
fn bridge_social_parsers_and_auth_reasons() {
    let posts = call(&json!({
        "op": "social.parse_bluesky",
        "input": {
            "handle": "enedi.bsky.social",
            "json": {
                "feed": [{
                    "post": {
                        "uri": "at://did:plc:abc/app.bsky.feed.post/3kxyz",
                        "author": { "handle": "enedi.bsky.social", "displayName": "Enedi" },
                        "record": { "text": "Dicebound is live", "createdAt": "2026-12-01T10:00:00Z" }
                    }
                }]
            }
        }
    }));
    assert_eq!(posts["ok"], true);
    assert_eq!(
        posts["value"][0]["url"],
        "https://bsky.app/profile/enedi.bsky.social/post/3kxyz"
    );

    let denied = call(&json!({
        "op": "social.decide_caller",
        "input": {
            "authorization": "Bearer nope",
            "jwks_configured": true,
            "jwt": { "status": "invalid" },
            "is_admin": true
        }
    }));
    assert_eq!(denied["status"], 401);
    assert_eq!(denied["reason"], "invalid token");
}

#[test]
fn remaining_shop_and_social_adapter_decisions_stay_in_rust() {
    let missing_id = call(&json!({
        "op": "shop.require_submission_id",
        "input": { "id": "nope" }
    }));
    assert_eq!(missing_id["status"], 400);
    assert_eq!(missing_id["error"], "Missing submission id.");

    let missing_row = call(&json!({
        "op": "shop.require_submission_row",
        "input": { "row": null }
    }));
    assert_eq!(missing_row["status"], 404);
    assert_eq!(missing_row["error"], "Submission not found.");

    let counts = call(&json!({
        "op": "shop.version_counts",
        "input": { "status": "draft" }
    }));
    assert_eq!(counts["value"], false);
    let next = call(&json!({
        "op": "shop.next_version",
        "input": { "max_version": 2 }
    }));
    assert_eq!(next["value"], 3);

    let key = call(&json!({
        "op": "shop.package_key",
        "input": { "owner_id": "seller", "id": "00000000-0000-4000-8000-000000000001" }
    }));
    assert_eq!(
        key["value"]["key"],
        "submissions/seller/00000000-0000-4000-8000-000000000001/package.zip"
    );
    assert_eq!(key["value"]["expires_in"], 1800);

    let ids = call(&json!({
        "op": "shop.cover_ids",
        "input": { "ids": (0..120).map(|i| i.to_string()).collect::<Vec<_>>() }
    }));
    assert_eq!(ids["value"].as_array().unwrap().len(), 100);

    let missing_upload = call(&json!({ "op": "shop.missing_upload", "input": {} }));
    assert_eq!(missing_upload["ok"], false);
    assert!(missing_upload["error"]
        .as_str()
        .unwrap()
        .contains("did not arrive"));

    let finish = call(&json!({
        "op": "shop.finish_plan",
        "input": { "id": "00000000-0000-4000-8000-000000000001" }
    }));
    assert_eq!(finish["value"]["response"]["status"], "pending");
    assert_eq!(
        finish["value"]["withdraw_sibling_statuses"],
        json!(["draft", "pending", "changes_requested"])
    );

    let skipped_ai = call(&json!({
        "op": "shop.ai_review_plan",
        "input": { "configured": false }
    }));
    assert_eq!(skipped_ai["value"]["skip"], true);
    assert_eq!(
        skipped_ai["value"]["unavailable"]["error"],
        "No AI reviewer is configured."
    );

    let only = call(&json!({
        "op": "social.only_platform",
        "input": { "body": { "platform": "bluesky" } }
    }));
    assert_eq!(only["value"]["only"], "bluesky");
    let include = call(&json!({
        "op": "social.include_account",
        "input": { "only": "bluesky", "platform": "x" }
    }));
    assert_eq!(include["value"], false);

    let skip = call(&json!({
        "op": "social.sync_error",
        "input": { "skip": true, "message": "Add X_BEARER_TOKEN to the socialsync function." }
    }));
    assert_eq!(
        skip["value"],
        "Add X_BEARER_TOKEN to the socialsync function."
    );
    let fail = call(&json!({
        "op": "social.sync_error",
        "input": { "skip": false, "message": "timeout" }
    }));
    assert_eq!(fail["value"], "Sync failed: timeout");

    let unauthorized = call(&json!({
        "op": "social.unauthorized",
        "input": { "reason": "invalid token" }
    }));
    assert_eq!(
        unauthorized["value"],
        json!({ "error": "unauthorized", "reason": "invalid token" })
    );

    let empty_id = call(&json!({
        "op": "social.upsert_identity",
        "input": { "platform": "bluesky", "external_id": "" }
    }));
    assert_eq!(empty_id["ok"], false);
}

#[test]
fn package_install_pin_upgrade_and_rollback_stay_in_rust() {
    let refused = call(&json!({
        "op": "shop.decide_install",
        "input": {
            "manifest": {
                "kind": "scenario",
                "item_id": "fog-chapel",
                "main": "fog.yaml",
                "ruleset": "harbour",
                "dependencies": [{ "kind": "ruleset", "item_id": "harbour", "version": 2 }]
            },
            "sha256": "abc",
            "available": []
        }
    }));
    assert_eq!(refused["ok"], false);
    assert!(refused["error"].as_str().unwrap().contains("harbour"));

    let allowed = call(&json!({
        "op": "shop.decide_install",
        "input": {
            "manifest": {
                "kind": "scenario",
                "item_id": "fog-chapel",
                "main": "fog.yaml",
                "ruleset": "harbour"
            },
            "sha256": "abc",
            "available": [{ "kind": "ruleset", "item_id": "harbour", "version": 0, "catalog": true }]
        }
    }));
    assert_eq!(allowed["ok"], true);
    assert_eq!(allowed["value"]["item_id"], "fog-chapel");

    let published = call(&json!({
        "op": "shop.decide_publication",
        "input": { "approved_versions": [1, 3, 2] }
    }));
    assert_eq!(published["value"]["version"], 3);

    let pin = call(&json!({
        "op": "shop.decide_campaign_pin",
        "input": {
            "campaign_id": "camp-1",
            "scenario": {
                "listing_key": "scenario:fog-chapel",
                "kind": "scenario",
                "item_id": "fog-chapel",
                "version": 2,
                "sha256": "s2"
            },
            "ruleset": {
                "listing_key": "ruleset:harbour",
                "kind": "ruleset",
                "item_id": "harbour",
                "version": 2,
                "sha256": "r2"
            }
        }
    }));
    assert_eq!(pin["ok"], true);
    assert_eq!(pin["value"]["scenario"]["version"], 2);

    let silent = call(&json!({
        "op": "shop.decide_campaign_upgrade",
        "input": {
            "current": pin["value"],
            "scenario": {
                "listing_key": "scenario:fog-chapel",
                "kind": "scenario",
                "item_id": "fog-chapel",
                "version": 3,
                "sha256": "s3"
            },
            "ruleset": {
                "listing_key": "ruleset:harbour",
                "kind": "ruleset",
                "item_id": "harbour",
                "version": 2,
                "sha256": "r2"
            },
            "available": [{ "kind": "ruleset", "item_id": "harbour", "version": 2, "catalog": false }],
            "manifest": {
                "kind": "scenario",
                "item_id": "fog-chapel",
                "main": "fog.yaml",
                "version": 3,
                "ruleset": "harbour"
            },
            "intentional": false
        }
    }));
    assert_eq!(silent["ok"], false);
    assert!(silent["error"].as_str().unwrap().contains("choose"));

    let rolled = call(&json!({
        "op": "shop.decide_library_rollback",
        "input": {
            "current": {
                "listing_key": "scenario:fog-chapel",
                "kind": "scenario",
                "item_id": "fog-chapel",
                "version": 3,
                "sha256": "s3"
            },
            "previous": {
                "listing_key": "scenario:fog-chapel",
                "kind": "scenario",
                "item_id": "fog-chapel",
                "version": 2,
                "sha256": "s2"
            }
        }
    }));
    assert_eq!(rolled["value"]["version"], 2);
}

#[test]
fn fixed_ai_reviewer_does_not_need_a_live_gateway() {
    let notes = AiNotes {
        originality: Some("likely_copied".into()),
        known_ip: Some(vec!["Warhammer".into()]),
        ai_generated: Some("high".into()),
        quality: Some(1.0),
        red_flags: Some(vec!["Rules text pasted".into()]),
        recommendation: Some("reject".into()),
        summary: Some("x".into()),
        error: None,
    };
    let reviewer = FixedAiReviewer {
        notes: notes.clone(),
    };
    let got = reviewer.review(&AiReviewInput {
        kind: "scenario",
        title: "Fog",
        summary: "",
        credits: &Credits {
            designer: String::new(),
            author: String::new(),
            publisher: String::new(),
            developer: String::new(),
        },
        declarations: &Declarations {
            owns_rights: true,
            ai_use: "none".into(),
            ai_details: String::new(),
            sources: String::new(),
            credits_sources: true,
            accepts_terms: true,
        },
        fingerprint: &Fingerprint {
            files: Vec::new(),
            images: Vec::new(),
            minhash: None,
            words: 0,
            preview: String::new(),
        },
    });
    assert_eq!(got.originality.as_deref(), Some("likely_copied"));
}
