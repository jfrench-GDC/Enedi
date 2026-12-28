//! JSON API for the Node adapters. Same decisions as the in-process crate.

use crate::accounts::{
    decided_admin, is_admin_user, may_manage_accounts, may_read_review_queue, may_read_submission,
    require_platform_admin, require_verified_account,
};
use crate::auth::{
    decide_shop_caller, decide_social_caller, require_admin, require_verified_email, SellerProfile,
    ShopCaller,
};
use crate::jwt::ReportedVerifier;
use crate::memory::MemoryTokens;
use crate::shop::ai::SuppliedAiReviewer;
use crate::shop::checks::{
    ai_flags, clean_credits, clean_declarations, dhash, duplicate_flags, find_duplicates,
    fingerprint, hamming, parse_ai_reply, read_package, risk_of, seller_flags, sha256_hex,
    verify_package_bytes, AiNotes, DuplicateSource, Fingerprint, Flag, PackageFile, SellerRecord,
    AI_PROMPT,
};
use crate::shop::service::{
    ai_unavailable, ai_user_prompt, assemble_checks, cover_ids, decide_start, finish_response,
    finish_sibling_statuses, missing_upload, next_version, package_object_key,
    require_submission_id, require_submission_row, version_counts, CheckInputs, Submission,
    COVER_SIGN_SECONDS, DOWNLOAD_SIGN_SECONDS, UPLOAD_SIGN_SECONDS,
};
use crate::social::parse::{
    channel_id_from_page, parse_bluesky, parse_discord, parse_instagram, parse_tiktok, parse_x,
    parse_youtube,
};
use crate::social::sync::{
    advance_source, include_account, only_platform, sync_error_message, sync_fail_report,
    sync_ok_report, unauthorized_body, upsert_identity, Account, Env, FetchResponse, SourceStep,
    TokenStore,
};
use serde_json::{json, Value};

pub fn call(request: &Value) -> Value {
    let op = request.get("op").and_then(Value::as_str).unwrap_or("");
    let input = request.get("input").cloned().unwrap_or(json!({}));
    match dispatch(op, &input) {
        Ok(value) => json!({ "ok": true, "value": value }),
        Err(err) => err,
    }
}

pub fn call_json(text: &str) -> String {
    let request: Value = serde_json::from_str(text).unwrap_or(json!({}));
    call(&request).to_string()
}

fn dispatch(op: &str, input: &Value) -> Result<Value, Value> {
    match op {
        "ping" => Ok(json!({ "pong": true })),
        "accounts.is_admin_user" => Ok(json!(is_admin_user(
            &str_field(input, "role"),
            input
                .get("banned")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        ))),
        "accounts.require_platform_admin" => require_platform_admin(
            &str_field(input, "role"),
            input
                .get("banned")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        )
        .map(|_| json!(true))
        .map_err(|e| http_err(e.status, &e.error)),
        "accounts.require_verified" => require_verified_account(
            input
                .get("email_verified")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        )
        .map(|_| json!(true))
        .map_err(|e| http_err(e.status, &e.error)),
        "accounts.may_manage_accounts" => Ok(json!(may_manage_accounts(
            &str_field(input, "role"),
            input
                .get("banned")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        ))),
        "accounts.may_read_review_queue" => Ok(json!(may_read_review_queue(
            &str_field(input, "role"),
            input
                .get("banned")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        ))),
        "accounts.may_read_submission" => Ok(json!(may_read_submission(
            &str_field(input, "caller_id"),
            &str_field(input, "owner_id"),
            &str_field(input, "role"),
            input
                .get("banned")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        ))),
        "shop.ai_prompt" => Ok(json!(AI_PROMPT)),
        "shop.sha256" => Ok(json!(sha256_hex(&b64(input, "bytes_b64")?))),
        "shop.clean_declarations" => clean_declarations(input.get("declarations").unwrap_or(input))
            .map(|d| serde_json::to_value(d).unwrap_or(Value::Null))
            .map_err(|e| rejected(&e.0)),
        "shop.clean_credits" => Ok(serde_json::to_value(clean_credits(
            input.get("credits").unwrap_or(input),
        ))
        .unwrap_or(Value::Null)),
        "shop.read_package" => {
            let bytes = b64(input, "bytes_b64")?;
            let kind = str_field(input, "kind");
            let item_id = str_field(input, "item_id");
            let pkg = read_package(&bytes, &kind, &item_id).map_err(|e| rejected(&e.0))?;
            Ok(json!({
                "files": pkg.files.iter().map(|f| json!({
                    "path": f.path,
                    "ext": f.ext,
                    "bytes": f.data.len(),
                })).collect::<Vec<_>>(),
                "cover": pkg.cover.as_ref().map(|c| json!({
                    "path": c.path,
                    "ext": c.ext,
                    "data_b64": b64_encode(&c.data),
                })),
            }))
        }
        "shop.fingerprint" => {
            let bytes = b64(input, "bytes_b64")?;
            let kind = str_field(input, "kind");
            let item_id = str_field(input, "item_id");
            let pkg = read_package(&bytes, &kind, &item_id).map_err(|e| rejected(&e.0))?;
            Ok(serde_json::to_value(fingerprint(&pkg)).unwrap_or(Value::Null))
        }
        "shop.fingerprint_files" => {
            let files = files_from_input(input)?;
            let pkg = crate::shop::checks::Package {
                manifest: json!({}),
                files,
                cover: None,
            };
            Ok(serde_json::to_value(fingerprint(&pkg)).unwrap_or(Value::Null))
        }
        "shop.dhash" => {
            let file = PackageFile {
                path: str_field(input, "path"),
                data: b64(input, "data_b64")?,
                ext: str_field(input, "ext"),
            };
            Ok(json!(dhash(&file)))
        }
        "shop.hamming" => Ok(json!(hamming(
            &str_field(input, "a"),
            &str_field(input, "b")
        ))),
        "shop.find_duplicates" => {
            let fp = fingerprint_from(input.get("fingerprint").unwrap_or(&Value::Null))?;
            let others = duplicate_sources(input.get("others").unwrap_or(&json!([])))?;
            Ok(serde_json::to_value(find_duplicates(&fp, &others)).unwrap_or(json!([])))
        }
        "shop.duplicate_flags" => {
            let dupes: Vec<crate::shop::checks::DuplicateHit> =
                serde_json::from_value(input.get("duplicates").cloned().unwrap_or(json!([])))
                    .unwrap_or_default();
            Ok(serde_json::to_value(duplicate_flags(&dupes)).unwrap_or(json!([])))
        }
        "shop.seller_flags" => {
            let seller = seller_record(input.get("seller").unwrap_or(input));
            let now_ms = input.get("now_ms").and_then(Value::as_i64).unwrap_or(0);
            let (days, flags) = seller_flags(&seller, now_ms);
            Ok(json!({ "days": days, "flags": flags }))
        }
        "shop.parse_ai_reply" => {
            let content = input.get("content").cloned().unwrap_or(Value::Null);
            parse_ai_reply(&content)
                .map(|n| serde_json::to_value(n).unwrap_or(Value::Null))
                .map_err(|e| rejected(&e.to_string()))
        }
        "shop.ai_flags" => {
            let ai = input.get("ai").cloned().unwrap_or(Value::Null);
            let notes: Option<AiNotes> = if ai.is_null() {
                None
            } else {
                serde_json::from_value(ai).ok()
            };
            let declarations = clean_declarations(input.get("declarations").unwrap_or(&json!({
                "owns_rights": true, "ai_use": "none", "credits_sources": true, "accepts_terms": true
            })))
            .unwrap_or(crate::shop::checks::Declarations {
                owns_rights: true,
                ai_use: "none".into(),
                ai_details: String::new(),
                sources: String::new(),
                credits_sources: true,
                accepts_terms: true,
            });
            Ok(serde_json::to_value(ai_flags(notes.as_ref(), &declarations)).unwrap_or(json!([])))
        }
        "shop.risk_of" => {
            let flags: Vec<Flag> =
                serde_json::from_value(input.get("flags").cloned().unwrap_or(json!([])))
                    .unwrap_or_default();
            Ok(json!(risk_of(&flags)))
        }
        "shop.verify_package_bytes" => {
            let bytes = b64(input, "bytes_b64")?;
            let expected_len = input.get("bytes").and_then(Value::as_u64).unwrap_or(0);
            let hash = str_field(input, "sha256");
            verify_package_bytes(&bytes, expected_len, &hash)
                .map(|_| json!(true))
                .map_err(|e| rejected(&e.0))
        }
        "shop.route" => {
            let method = str_field(input, "method");
            let path = str_field(input, "path");
            const ROUTES: &[&str] = &[
                "/submit/start",
                "/submit/finish",
                "/submit/withdraw",
                "/download",
                "/covers",
                "/admin/review",
                "/admin/recheck",
            ];
            if !ROUTES.contains(&path.as_str()) {
                return Err(http_err(404, "Not found."));
            }
            if method != "POST" {
                return Err(http_err(405, "POST only."));
            }
            Ok(json!({ "path": path }))
        }
        "shop.decide_caller" => {
            let authorization = str_field(input, "authorization");
            let jwks = input
                .get("jwks_configured")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let status = input
                .pointer("/jwt/status")
                .and_then(Value::as_str)
                .unwrap_or("invalid");
            let sub = input
                .pointer("/jwt/sub")
                .and_then(Value::as_str)
                .map(str::to_string);
            let verifier = ReportedVerifier::from_status(status, sub);
            let profile = seller_profile(input.get("profile"));
            decide_shop_caller(&authorization, jwks, &verifier, 0, |_| profile.clone())
                .map(|c| {
                    json!({
                        "id": c.id,
                        "name": c.profile.name,
                        "email_verified": c.profile.email_verified,
                        "created_at": c.profile.created_at,
                        "banned": c.profile.banned,
                        "admin": c.profile.admin,
                        "approved": c.profile.approved,
                        "rejected": c.profile.rejected,
                        "reports": c.profile.reports,
                    })
                })
                .map_err(|e| http_err(e.status, &e.error))
        }
        "shop.decide_start" => {
            let caller = shop_caller(input)?;
            decide_start(&caller, input.get("body").unwrap_or(&json!({})))
                .map(|plan| {
                    json!({
                        "kind": plan.kind,
                        "item_id": plan.item_id,
                        "title": plan.title,
                        "summary": plan.summary,
                        "bytes": plan.bytes,
                        "hash": plan.hash,
                        "declarations": plan.declarations,
                        "credits": plan.credits,
                    })
                })
                .map_err(|e| http_err(e.status, &e.error))
        }
        "shop.require_verified" => {
            let caller = shop_caller(input)?;
            require_verified_email(&caller)
                .map(|_| json!(true))
                .map_err(|e| http_err(e.status, &e.error))
        }
        "shop.require_admin" => {
            let caller = shop_caller(input)?;
            require_admin(&caller)
                .map(|_| json!(true))
                .map_err(|e| http_err(e.status, &e.error))
        }
        "shop.assemble_checks" => {
            let row = submission_from(input.get("row").unwrap_or(&json!({})))?;
            let bytes = b64(input, "package_b64")?;
            let catalog = duplicate_sources(input.get("catalog").unwrap_or(&json!([])))?;
            let peers = duplicate_sources(input.get("peers").unwrap_or(&json!([])))?;
            let same = same_package(input.get("same_package").unwrap_or(&json!([])));
            let seller = seller_record(input.get("seller").unwrap_or(&json!({})));
            let now_ms = input.get("now_ms").and_then(Value::as_i64).unwrap_or(0);
            let reviewer =
                SuppliedAiReviewer::from_adapter_value(input.get("ai").unwrap_or(&Value::Null));
            let record = assemble_checks(
                &row,
                &bytes,
                CheckInputs {
                    catalog: &catalog,
                    peers: &peers,
                    same_package: &same,
                    seller: &seller,
                    now_ms,
                    reviewer: &reviewer,
                },
            )
            .map_err(|e| http_err(422, &e.0))?;
            Ok(json!({
                "risk": record.risk,
                "cover_key": record.cover_key,
                "cover_ext": record.cover_ext,
                "cover_b64": b64_encode(&record.cover_bytes),
                "files": record.files,
                "flags": record.flags,
                "duplicates": record.duplicates,
                "ai": record.ai,
                "seller": record.seller,
                "fingerprint": record.fingerprint,
            }))
        }
        "shop.decide_finish_gate" => {
            let caller = shop_caller(input)?;
            let row = submission_from(input.get("row").unwrap_or(&json!({})))?;
            if row.owner_id != caller.id {
                return Err(http_err(403, "Not your submission."));
            }
            if row.status != "draft" {
                return Err(http_err(409, "This submission was already sent."));
            }
            Ok(json!(true))
        }
        "shop.decide_withdraw" => {
            let caller = shop_caller(input)?;
            let row = submission_from(input.get("row").unwrap_or(&json!({})))?;
            if row.owner_id != caller.id {
                return Err(http_err(403, "Not your submission."));
            }
            if !matches!(
                row.status.as_str(),
                "draft" | "pending" | "changes_requested" | "approved"
            ) {
                return Err(http_err(
                    409,
                    &format!(
                        "A {} submission can't be withdrawn.",
                        row.status.replace('_', " ")
                    ),
                ));
            }
            Ok(json!({ "id": row.id, "status": "withdrawn" }))
        }
        "shop.decide_download" => {
            let caller = shop_caller(input)?;
            let row = submission_from(input.get("row").unwrap_or(&json!({})))?;
            if row.status != "approved" && row.owner_id != caller.id && !caller.profile.admin {
                return Err(http_err(404, "Not available."));
            }
            Ok(json!({
                "id": row.id,
                "kind": row.kind,
                "item_id": row.item_id,
                "title": row.title,
                "version": row.version,
                "sha256": row.package_sha256,
                "bytes": row.package_bytes,
            }))
        }
        "shop.cover_visible" => {
            let caller = shop_caller(input)?;
            let row = submission_from(input.get("row").unwrap_or(&json!({})))?;
            Ok(json!(
                !row.cover_key.is_empty()
                    && (row.status == "approved"
                        || row.owner_id == caller.id
                        || caller.profile.admin)
            ))
        }
        "shop.decide_review" => {
            let caller = shop_caller(input)?;
            require_admin(&caller).map_err(|e| http_err(e.status, &e.error))?;
            let action = input
                .pointer("/body/action")
                .and_then(Value::as_str)
                .unwrap_or("");
            let note = input
                .pointer("/body/note")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .chars()
                .take(4000)
                .collect::<String>();
            let row = submission_from(input.get("row").unwrap_or(&json!({})))?;
            let (from, to, needs_note) = match action {
                "approve" => (
                    &["pending", "changes_requested", "rejected", "removed"][..],
                    "approved",
                    false,
                ),
                "request_changes" => (&["pending"][..], "changes_requested", true),
                "reject" => (&["pending", "changes_requested"][..], "rejected", true),
                "remove" => (&["approved"][..], "removed", true),
                _ => return Err(http_err(400, "Unknown review action.")),
            };
            if needs_note && note.chars().count() < 5 {
                return Err(http_err(400, "Write a note the seller will see."));
            }
            if !from.contains(&row.status.as_str()) {
                return Err(http_err(
                    409,
                    &format!(
                        "Can't {} a {} submission.",
                        action.replace('_', " "),
                        row.status.replace('_', " ")
                    ),
                ));
            }
            Ok(json!({
                "id": row.id,
                "status": to,
                "note": note,
                "supersede": to == "approved",
                "resolve_reports": to == "removed",
            }))
        }
        "shop.decide_recheck_gate" => {
            let caller = shop_caller(input)?;
            require_admin(&caller).map_err(|e| http_err(e.status, &e.error))?;
            let row = submission_from(input.get("row").unwrap_or(&json!({})))?;
            if row.status == "draft" {
                return Err(http_err(409, "Not submitted yet."));
            }
            Ok(json!(true))
        }
        "shop.submission_id_ok" => Ok(json!(crate::shop::service::submission_id_ok(&str_field(
            input, "id"
        )))),
        "shop.require_submission_id" => require_submission_id(&str_field(input, "id"))
            .map(|_| json!(true))
            .map_err(|e| http_err(e.status, &e.error)),
        "shop.require_submission_row" => {
            let row = match input.get("row") {
                Some(Value::Null) | None => None,
                Some(value) => Some(submission_from(value)?),
            };
            require_submission_row(row)
                .map(|found| serde_json::to_value(found).unwrap_or(Value::Null))
                .map_err(|e| http_err(e.status, &e.error))
        }
        "shop.version_counts" => Ok(json!(version_counts(&str_field(input, "status")))),
        "shop.next_version" => Ok(json!(next_version(
            input
                .get("max_version")
                .and_then(Value::as_i64)
                .unwrap_or(0)
        ))),
        "shop.package_key" => Ok(json!({
            "key": package_object_key(&str_field(input, "owner_id"), &str_field(input, "id")),
            "expires_in": UPLOAD_SIGN_SECONDS,
        })),
        "shop.download_sign" => Ok(json!({ "expires_in": DOWNLOAD_SIGN_SECONDS })),
        "shop.cover_sign" => Ok(json!({ "expires_in": COVER_SIGN_SECONDS })),
        "shop.cover_ids" => Ok(json!(cover_ids(input.get("ids").unwrap_or(&Value::Null)))),
        "shop.missing_upload" => Err(rejected(&missing_upload().0)),
        "shop.decide_install" => {
            crate::shop::packages::decide_install_json(input).map_err(|e| rejected(&e))
        }
        "shop.decide_library_rollback" => {
            crate::shop::packages::decide_library_rollback_json(input).map_err(|e| rejected(&e))
        }
        "shop.decide_publication" => {
            crate::shop::packages::decide_publication_json(input).map_err(|e| rejected(&e))
        }
        "shop.decide_campaign_pin" => {
            crate::shop::packages::decide_campaign_pin_json(input).map_err(|e| rejected(&e))
        }
        "shop.decide_campaign_upgrade" => {
            crate::shop::packages::decide_campaign_upgrade_json(input).map_err(|e| rejected(&e))
        }
        "shop.decide_campaign_rollback" => {
            crate::shop::packages::decide_campaign_rollback_json(input).map_err(|e| rejected(&e))
        }
        "shop.finish_plan" => {
            let id = str_field(input, "id");
            Ok(json!({
                "withdraw_sibling_statuses": finish_sibling_statuses(),
                "response": finish_response(&id),
            }))
        }
        "shop.ai_review_plan" => {
            let configured = input
                .get("configured")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !configured {
                return Ok(json!({ "skip": true, "unavailable": ai_unavailable() }));
            }
            let row = submission_from(input.get("row").unwrap_or(&json!({})))?;
            let fingerprint = fingerprint_from(input.get("fingerprint").unwrap_or(&Value::Null))?;
            Ok(json!({
                "skip": false,
                "system": AI_PROMPT,
                "user": ai_user_prompt(&row, &fingerprint),
            }))
        }
        "social.route" => {
            if str_field(input, "method") != "POST" {
                return Err(json!({ "ok": false, "status": 405, "error": "POST only" }));
            }
            Ok(json!(true))
        }
        "social.decide_caller" => {
            let trigger = input
                .get("trigger_invocation_id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let authorization = str_field(input, "authorization");
            let jwks = input
                .get("jwks_configured")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let status = input
                .pointer("/jwt/status")
                .and_then(Value::as_str)
                .unwrap_or("invalid");
            let sub = input
                .pointer("/jwt/sub")
                .and_then(Value::as_str)
                .map(str::to_string);
            let verifier = ReportedVerifier::from_status(status, sub.clone());
            let banned = input
                .get("banned")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let is_admin = decided_admin(
                input.get("role").and_then(Value::as_str),
                input
                    .get("is_admin")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                banned,
            );
            let auth =
                decide_social_caller(trigger, &authorization, jwks, &verifier, 0, |_| is_admin);
            match auth.caller {
                Some(crate::auth::SocialCaller::Schedule) => Ok(json!({ "caller": "schedule" })),
                Some(crate::auth::SocialCaller::Admin(id)) => {
                    Ok(json!({ "caller": format!("admin:{id}") }))
                }
                None => Err(json!({
                    "ok": false,
                    "status": 401,
                    "error": "unauthorized",
                    "reason": auth.reason.unwrap_or_else(|| "invalid token".into()),
                })),
            }
        }
        "social.parse_bluesky" => Ok(serde_json::to_value(parse_bluesky(
            input.get("json").unwrap_or(&Value::Null),
            &str_field(input, "handle"),
        ))
        .unwrap_or(json!([]))),
        "social.parse_youtube" => {
            Ok(serde_json::to_value(parse_youtube(&str_field(input, "xml"))).unwrap_or(json!([])))
        }
        "social.channel_id_from_page" => Ok(json!(channel_id_from_page(&str_field(input, "html")))),
        "social.parse_x" => Ok(serde_json::to_value(parse_x(
            input.get("json").unwrap_or(&Value::Null),
            &str_field(input, "handle"),
        ))
        .unwrap_or(json!([]))),
        "social.parse_discord" => Ok(serde_json::to_value(parse_discord(
            input.get("messages").unwrap_or(&Value::Null),
            &str_field(input, "guild_id"),
            &str_field(input, "channel_id"),
        ))
        .unwrap_or(json!([]))),
        "social.parse_instagram" => Ok(serde_json::to_value(parse_instagram(
            input.get("json").unwrap_or(&Value::Null),
        ))
        .unwrap_or(json!([]))),
        "social.parse_tiktok" => Ok(serde_json::to_value(parse_tiktok(
            input.get("json").unwrap_or(&Value::Null),
            &str_field(input, "handle"),
        ))
        .unwrap_or(json!([]))),
        "social.advance" => {
            let account = Account {
                platform: str_field(input, "platform"),
                handle: str_field(input, "handle"),
                source_id: str_field(input, "source_id"),
                enabled: true,
                last_error: String::new(),
            };
            let env = MapEnvJson(input.get("env").cloned().unwrap_or(json!({})));
            let mut tokens = MemoryTokens::default();
            if let Some(map) = input.get("tokens").and_then(Value::as_object) {
                for (key, row) in map {
                    let value = row
                        .get("value")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let updated = row
                        .get("updated_at_ms")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    tokens.set(key, &value, updated);
                }
            }
            let now_ms = input.get("now_ms").and_then(Value::as_i64).unwrap_or(0);
            let responses = responses_from(input.get("responses").unwrap_or(&json!([])));
            Ok(step_json(advance_source(
                &account, &env, &tokens, now_ms, &responses,
            )))
        }
        "social.upsert_identity" => upsert_identity(
            &str_field(input, "platform"),
            &str_field(input, "external_id"),
        )
        .map(|(platform, external_id)| json!({ "platform": platform, "external_id": external_id }))
        .map_err(|e| json!({ "ok": false, "error": e })),
        "social.only_platform" => Ok(json!({
            "only": only_platform(input.get("body").unwrap_or(input)),
        })),
        "social.include_account" => Ok(json!(include_account(
            input.get("only").and_then(Value::as_str),
            &str_field(input, "platform"),
        ))),
        "social.sync_error" => Ok(json!(sync_error_message(
            input.get("skip").and_then(Value::as_bool).unwrap_or(false),
            &str_field(input, "message"),
        ))),
        "social.sync_ok_report" => Ok(sync_ok_report(
            input.get("posts").and_then(Value::as_u64).unwrap_or(0) as usize,
        )),
        "social.sync_fail_report" => Ok(sync_fail_report(&str_field(input, "error"))),
        "social.unauthorized" => Ok(unauthorized_body(
            input
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("invalid token"),
        )),
        _ => Err(json!({ "ok": false, "error": format!("unknown op {op}") })),
    }
}

struct MapEnvJson(Value);

impl Env for MapEnvJson {
    fn get(&self, key: &str) -> Option<String> {
        self.0.get(key).and_then(Value::as_str).map(str::to_string)
    }
}

fn step_json(step: SourceStep) -> Value {
    match step {
        SourceStep::Fetch(req) => json!({
            "kind": "fetch",
            "request": {
                "method": req.method,
                "url": req.url,
                "headers": req.headers,
                "body": req.body,
            }
        }),
        SourceStep::Done {
            posts,
            tokens,
            source_id,
        } => json!({
            "kind": "done",
            "posts": posts,
            "tokens": tokens.iter().map(|t| json!({"key": t.key, "value": t.value})).collect::<Vec<_>>(),
            "source_id": source_id,
        }),
        SourceStep::Skip(message) => json!({ "kind": "skip", "message": message }),
        SourceStep::Fail(message) => json!({ "kind": "fail", "message": message }),
    }
}

fn responses_from(value: &Value) -> Vec<FetchResponse> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| FetchResponse {
            status: r.get("status").and_then(Value::as_u64).unwrap_or(0) as u16,
            body: r
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        })
        .collect()
}

fn shop_caller(input: &Value) -> Result<ShopCaller, Value> {
    let id = str_field(input.get("caller").unwrap_or(input), "id");
    let profile = seller_profile(
        input
            .get("caller")
            .and_then(|c| c.get("profile"))
            .or_else(|| input.get("profile"))
            .or_else(|| input.get("caller")),
    )
    .ok_or_else(|| http_err(401, "Account not found."))?;
    Ok(ShopCaller { id, profile })
}

fn seller_profile(value: Option<&Value>) -> Option<SellerProfile> {
    let p = value?;
    if p.is_null() {
        return None;
    }
    Some(SellerProfile {
        name: p
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        email_verified: p
            .get("email_verified")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        created_at: p
            .get("created_at")
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_default(),
        banned: p.get("banned").and_then(Value::as_bool).unwrap_or(false),
        admin: decided_admin(
            p.get("role").and_then(Value::as_str),
            p.get("admin").and_then(Value::as_bool).unwrap_or(false),
            p.get("banned").and_then(Value::as_bool).unwrap_or(false),
        ),
        approved: p.get("approved").and_then(Value::as_i64).unwrap_or(0),
        rejected: p.get("rejected").and_then(Value::as_i64).unwrap_or(0),
        reports: p.get("reports").and_then(Value::as_i64).unwrap_or(0),
    })
}

fn seller_record(value: &Value) -> SellerRecord {
    SellerRecord {
        created_at: value
            .get("created_at")
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_default(),
        approved: value.get("approved").and_then(Value::as_i64).unwrap_or(0),
        rejected: value.get("rejected").and_then(Value::as_i64).unwrap_or(0),
        reports: value.get("reports").and_then(Value::as_i64).unwrap_or(0),
    }
}

fn submission_from(value: &Value) -> Result<Submission, Value> {
    let declarations = value.get("declarations").cloned().unwrap_or(json!({}));
    let credits = value.get("credits").cloned().unwrap_or(json!({}));
    Ok(Submission {
        id: str_field(value, "id"),
        owner_id: str_field(value, "owner_id"),
        owner_name: str_field(value, "owner_name"),
        kind: str_field(value, "kind"),
        item_id: str_field(value, "item_id"),
        title: str_field(value, "title"),
        summary: str_field(value, "summary"),
        credits: serde_json::from_value(credits).unwrap_or(crate::shop::checks::Credits {
            designer: String::new(),
            author: String::new(),
            publisher: String::new(),
            developer: String::new(),
        }),
        declarations: serde_json::from_value(declarations).unwrap_or(
            crate::shop::checks::Declarations {
                owns_rights: false,
                ai_use: String::new(),
                ai_details: String::new(),
                sources: String::new(),
                credits_sources: false,
                accepts_terms: false,
            },
        ),
        version: value.get("version").and_then(Value::as_i64).unwrap_or(0),
        status: str_field(value, "status"),
        risk: str_field(value, "risk"),
        package_key: str_field(value, "package_key"),
        package_sha256: str_field(value, "package_sha256"),
        package_bytes: value
            .get("package_bytes")
            .and_then(Value::as_u64)
            .or_else(|| {
                value
                    .get("package_bytes")
                    .and_then(Value::as_i64)
                    .map(|n| n as u64)
            })
            .unwrap_or(0),
        cover_key: str_field(value, "cover_key"),
        files: value.get("files").cloned().unwrap_or(json!([])),
        review_note: str_field(value, "review_note"),
    })
}

fn fingerprint_from(value: &Value) -> Result<Fingerprint, Value> {
    let mut fp = value.clone();
    if let Some(obj) = fp.as_object_mut() {
        obj.entry("files").or_insert(json!([]));
        obj.entry("images").or_insert(json!([]));
        obj.entry("words").or_insert(json!(0));
        obj.entry("preview").or_insert(json!(""));
        if !obj.contains_key("minhash") {
            obj.insert("minhash".into(), Value::Null);
        }
    }
    serde_json::from_value(fp).map_err(|e| rejected(&e.to_string()))
}

fn duplicate_sources(value: &Value) -> Result<Vec<DuplicateSource>, Value> {
    let mut out = Vec::new();
    for item in value.as_array().into_iter().flatten() {
        let fingerprint = fingerprint_from(item.get("fingerprint").unwrap_or(&Value::Null))?;
        out.push(DuplicateSource {
            source: item
                .get("source")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            key: item
                .get("key")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            title: item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            fingerprint,
        });
    }
    Ok(out)
}

fn same_package(value: &Value) -> Vec<(String, String)> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            (
                r.get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                r.get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            )
        })
        .collect()
}

fn files_from_input(input: &Value) -> Result<Vec<PackageFile>, Value> {
    let mut files = Vec::new();
    for item in input
        .get("files")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        files.push(PackageFile {
            path: item
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            data: b64(item, "data_b64")?,
            ext: item
                .get("ext")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        });
    }
    Ok(files)
}

fn str_field(input: &Value, key: &str) -> String {
    input
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn b64(input: &Value, key: &str) -> Result<Vec<u8>, Value> {
    let text = input.get(key).and_then(Value::as_str).unwrap_or("");
    b64_decode(text).ok_or_else(|| rejected("Invalid package encoding."))
}

fn rejected(message: &str) -> Value {
    json!({ "ok": false, "rejected": message, "status": 422, "error": message })
}

fn http_err(status: u16, error: &str) -> Value {
    json!({ "ok": false, "status": status, "error": error })
}

const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | bytes[i + 2] as u32;
        out.push(B64[((n >> 18) & 63) as usize] as char);
        out.push(B64[((n >> 12) & 63) as usize] as char);
        out.push(B64[((n >> 6) & 63) as usize] as char);
        out.push(B64[(n & 63) as usize] as char);
        i += 3;
    }
    match bytes.len() - i {
        1 => {
            let n = (bytes[i] as u32) << 16;
            out.push(B64[((n >> 18) & 63) as usize] as char);
            out.push(B64[((n >> 12) & 63) as usize] as char);
            out.push('=');
            out.push('=');
        }
        2 => {
            let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8);
            out.push(B64[((n >> 18) & 63) as usize] as char);
            out.push(B64[((n >> 12) & 63) as usize] as char);
            out.push(B64[((n >> 6) & 63) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

pub fn b64_decode(text: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            b'=' => Some(0),
            _ => None,
        }
    }
    let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !clean.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < clean.len() {
        let a = val(clean[i])?;
        let b = val(clean[i + 1])?;
        let c = val(clean[i + 2])?;
        let d = val(clean[i + 3])?;
        out.push((a << 2) | (b >> 4));
        if clean[i + 2] != b'=' {
            out.push((b << 4) | (c >> 2));
        }
        if clean[i + 3] != b'=' {
            out.push((c << 6) | d);
        }
        i += 4;
    }
    Some(out)
}
