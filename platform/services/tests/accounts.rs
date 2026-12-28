use enedi_platform::accounts::{
    decided_admin, is_admin_user, may_manage_accounts, may_read_review_queue, may_read_submission,
    require_platform_admin, require_verified_account, role_includes_admin,
};
use enedi_platform::auth::{decide_shop_caller, require_admin, SellerProfile};
use enedi_platform::bridge::call;
use enedi_platform::jwt::Hs256Verifier;
use serde_json::json;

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

#[test]
fn rejected_non_admin_cannot_manage_accounts_or_the_review_queue() {
    assert!(!is_admin_user("user", false));
    assert!(!may_manage_accounts("user", false));
    assert!(!may_read_review_queue("user", false));
    let err = require_platform_admin("user", false).unwrap_err();
    assert_eq!(err.status, 403);
    assert_eq!(err.error, "Admins only.");
    assert!(!may_read_submission("seller-2", "seller-1", "user", false));
}

#[test]
fn banned_admin_loses_admin() {
    assert!(role_includes_admin("user, admin"));
    assert!(is_admin_user("user,admin", false));
    assert!(!is_admin_user("admin", true));
    assert!(!may_manage_accounts("admin", true));
    assert!(!may_read_review_queue("admin", true));
    let err = require_platform_admin("admin", true).unwrap_err();
    assert_eq!(err.error, "Admins only.");
    assert!(!decided_admin(Some("admin"), true, true));
    assert!(!may_read_submission("admin-1", "seller-1", "admin", true));
}

#[test]
fn verified_and_unverified_accounts_are_distinct() {
    require_verified_account(true).unwrap();
    let err = require_verified_account(false).unwrap_err();
    assert_eq!(err.status, 403);
    assert_eq!(
        err.error,
        "Verify your email before submitting to the store."
    );

    let verifier = Hs256Verifier::new(b"test-secret");
    let now = 1_800_000_000;
    let token = format!("Bearer {}", verifier.mint(Some("seller"), Some(now + 60)));
    let unverified = decide_shop_caller(&token, true, &verifier, now, |_| {
        Some(profile(false, false, false))
    })
    .unwrap();
    assert!(!unverified.profile.email_verified);
    enedi_platform::auth::require_verified_email(&unverified).unwrap_err();

    let verified = decide_shop_caller(&token, true, &verifier, now, |_| {
        Some(profile(false, true, false))
    })
    .unwrap();
    enedi_platform::auth::require_verified_email(&verified).unwrap();
}

#[test]
fn permitted_admin_path_reads_the_queue_and_another_sellers_listing() {
    require_platform_admin("admin", false).unwrap();
    assert!(may_manage_accounts("user, admin", false));
    assert!(may_read_review_queue("admin", false));
    assert!(may_read_submission("admin-1", "seller-1", "admin", false));
    assert!(may_read_submission("seller-1", "seller-1", "user", false));

    let verifier = Hs256Verifier::new(b"test-secret");
    let now = 1_800_000_000;
    let token = format!("Bearer {}", verifier.mint(Some("admin-1"), Some(now + 60)));
    let caller = decide_shop_caller(&token, true, &verifier, now, |_| {
        Some(profile(false, true, true))
    })
    .unwrap();
    require_admin(&caller).unwrap();
}

#[test]
fn bridge_decides_admin_from_role_and_banned_facts() {
    let denied = call(&json!({
        "op": "accounts.require_platform_admin",
        "input": { "role": "user", "banned": false }
    }));
    assert_eq!(denied["ok"], false);
    assert_eq!(denied["status"], 403);
    assert_eq!(denied["error"], "Admins only.");

    let banned = call(&json!({
        "op": "accounts.is_admin_user",
        "input": { "role": "admin", "banned": true }
    }));
    assert_eq!(banned["ok"], true);
    assert_eq!(banned["value"], false);

    let allowed = call(&json!({
        "op": "accounts.require_platform_admin",
        "input": { "role": "user,admin", "banned": false }
    }));
    assert_eq!(allowed["ok"], true);
    assert_eq!(allowed["value"], true);

    let unverified = call(&json!({
        "op": "accounts.require_verified",
        "input": { "email_verified": false }
    }));
    assert_eq!(unverified["status"], 403);

    let from_role = call(&json!({
        "op": "shop.decide_caller",
        "input": {
            "authorization": "Bearer reported.jwt",
            "jwks_configured": true,
            "jwt": { "status": "ok", "sub": "admin-1" },
            "profile": {
                "name": "Ada",
                "email_verified": true,
                "created_at": "2026-01-01T00:00:00Z",
                "banned": true,
                "role": "admin",
                "admin": true,
                "approved": 0,
                "rejected": 0,
                "reports": 0
            }
        }
    }));
    assert_eq!(from_role["status"], 403);
    assert_eq!(from_role["error"], "This account is banned.");

    let social = call(&json!({
        "op": "social.decide_caller",
        "input": {
            "authorization": "Bearer reported.jwt",
            "jwks_configured": true,
            "jwt": { "status": "ok", "sub": "admin-1" },
            "role": "admin",
            "banned": true,
            "is_admin": true
        }
    }));
    assert_eq!(social["status"], 401);
    assert_eq!(social["reason"], "not a platform admin");
}
