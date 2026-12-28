//! Request handlers that keep the deployed JSON shapes.
//!
//! Node still terminates HTTP for this slice. These handlers exist so tests
//! can prove status codes and bodies without rewiring Studio or serve.py.

use crate::auth::{decide_shop_caller, decide_social_caller, HttpReject, SellerProfile};
use crate::jwt::JwtVerifier;
use crate::shop::service::{
    covers, download, finish, recheck, review, start, withdraw, ObjectStore, ShopStore,
};
use crate::social::sync::{sync_all, AccountStore, Env, Fetcher, PostStore, TokenStore};
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct JsonResponse {
    pub status: u16,
    pub body: Value,
}

impl JsonResponse {
    fn error(status: u16, error: impl Into<String>) -> Self {
        Self {
            status,
            body: json!({ "error": error.into() }),
        }
    }
}

pub struct ShopRequest<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub authorization: &'a str,
    pub body: Value,
}

pub struct ShopRuntime<'a, S, O, P> {
    pub store: &'a mut S,
    pub objects: &'a mut O,
    pub jwks_configured: bool,
    pub verifier: &'a dyn JwtVerifier,
    pub now_unix: i64,
    pub now_ms: i64,
    pub profile: P,
}

pub fn handle_shop<S, O, P>(req: ShopRequest<'_>, runtime: ShopRuntime<'_, S, O, P>) -> JsonResponse
where
    S: ShopStore,
    O: ObjectStore,
    P: for<'a> FnOnce(&'a str) -> Option<SellerProfile>,
{
    const ROUTES: &[&str] = &[
        "/submit/start",
        "/submit/finish",
        "/submit/withdraw",
        "/download",
        "/covers",
        "/admin/review",
        "/admin/recheck",
    ];
    if !ROUTES.contains(&req.path) {
        return JsonResponse::error(404, "Not found.");
    }
    if req.method != "POST" {
        return JsonResponse::error(405, "POST only.");
    }
    let caller = match decide_shop_caller(
        req.authorization,
        runtime.jwks_configured,
        runtime.verifier,
        runtime.now_unix,
        runtime.profile,
    ) {
        Ok(caller) => caller,
        Err(HttpReject { status, error }) => return JsonResponse::error(status, error),
    };
    let result = match req.path {
        "/submit/start" => start(runtime.store, runtime.objects, &caller, &req.body),
        "/submit/finish" => finish(
            runtime.store,
            runtime.objects,
            &caller,
            &req.body,
            runtime.now_ms,
        ),
        "/submit/withdraw" => withdraw(runtime.store, &caller, &req.body),
        "/download" => download(runtime.store, runtime.objects, &caller, &req.body),
        "/covers" => covers(runtime.store, runtime.objects, &caller, &req.body),
        "/admin/review" => review(runtime.store, &caller, &req.body),
        "/admin/recheck" => recheck(
            runtime.store,
            runtime.objects,
            &caller,
            &req.body,
            runtime.now_ms,
        ),
        _ => unreachable!(),
    };
    match result {
        Ok(body) => JsonResponse { status: 200, body },
        Err(HttpReject { status, error }) => JsonResponse::error(status, error),
    }
}

pub struct SocialRequest<'a> {
    pub method: &'a str,
    pub trigger_invocation_id: Option<&'a str>,
    pub authorization: &'a str,
    pub body: Value,
}

pub struct SocialRuntime<'a, A> {
    pub accounts: &'a mut dyn AccountStore,
    pub posts: &'a mut dyn PostStore,
    pub tokens: &'a mut dyn TokenStore,
    pub fetch: &'a dyn Fetcher,
    pub env: &'a dyn Env,
    pub jwks_configured: bool,
    pub verifier: &'a dyn JwtVerifier,
    pub now_unix: i64,
    pub now_ms: i64,
    pub is_admin: A,
}

pub fn handle_social<A>(req: SocialRequest<'_>, runtime: SocialRuntime<'_, A>) -> JsonResponse
where
    A: for<'a> FnOnce(&'a str) -> bool,
{
    if req.method != "POST" {
        return JsonResponse {
            status: 405,
            body: json!({ "error": "POST only" }),
        };
    }
    let auth = decide_social_caller(
        req.trigger_invocation_id,
        req.authorization,
        runtime.jwks_configured,
        runtime.verifier,
        runtime.now_unix,
        runtime.is_admin,
    );
    if auth.caller.is_none() {
        return JsonResponse {
            status: 401,
            body: json!({
                "error": "unauthorized",
                "reason": auth.reason.unwrap_or_else(|| "invalid token".into()),
            }),
        };
    }
    let only = req.body.get("platform").and_then(Value::as_str);
    let report = sync_all(
        runtime.accounts,
        runtime.posts,
        runtime.tokens,
        runtime.fetch,
        runtime.env,
        only,
        runtime.now_ms,
    );
    JsonResponse {
        status: 200,
        body: json!({ "ok": true, "report": report }),
    }
}
