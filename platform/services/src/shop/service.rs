//! Shop route decisions with injectable stores. No Neon or S3.

use super::ai::{AiReviewInput, AiReviewer, UnavailableAiReviewer};
use super::checks::{
    ai_flags, clean_credits, clean_declarations, duplicate_flags, find_duplicates, fingerprint,
    read_package, risk_of, seller_flags, verify_package_bytes, AiNotes, Credits, Declarations,
    DuplicateHit, DuplicateSource, Fingerprint, Flag, Rejected, SellerRecord, MAX_PACKAGE_BYTES,
};
use crate::auth::{require_admin, require_verified_email, HttpReject, ShopCaller};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Submission {
    pub id: String,
    pub owner_id: String,
    pub owner_name: String,
    pub kind: String,
    pub item_id: String,
    pub title: String,
    pub summary: String,
    pub credits: Credits,
    pub declarations: Declarations,
    pub version: i64,
    pub status: String,
    pub risk: String,
    pub package_key: String,
    pub package_sha256: String,
    pub package_bytes: u64,
    pub cover_key: String,
    pub files: Value,
    pub review_note: String,
}

pub trait ShopStore {
    fn next_id(&mut self) -> String;
    fn insert(&mut self, row: Submission);
    fn get(&self, id: &str) -> Option<Submission>;
    fn update(&mut self, row: Submission);
    fn max_version(&self, owner_id: &str, kind: &str, item_id: &str) -> i64;
    fn withdraw_siblings(&mut self, owner_id: &str, kind: &str, item_id: &str, keep: &str);
    fn supersede_approved(&mut self, owner_id: &str, kind: &str, item_id: &str, keep: &str);
    fn catalog_fingerprints(&self) -> Vec<DuplicateSource>;
    fn peer_fingerprints(&self, owner_id: &str) -> Vec<DuplicateSource>;
    fn same_package(&self, sha256: &str, owner_id: &str) -> Vec<(String, String)>;
    fn save_checks(&mut self, submission_id: &str, fingerprint: Fingerprint, flags: Vec<Flag>);
    fn seller_record(&self, owner_id: &str) -> Option<SellerRecord>;
}

pub trait ObjectStore {
    fn get(&self, key: &str) -> Option<Vec<u8>>;
    fn put(&mut self, key: &str, bytes: Vec<u8>);
    fn sign_get(&self, key: &str) -> String;
    fn sign_put(&self, key: &str) -> String;
}

pub fn submission_id_ok(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
}

pub fn require_submission_id(id: &str) -> Result<(), HttpReject> {
    if submission_id_ok(id) {
        Ok(())
    } else {
        Err(HttpReject::new(400, "Missing submission id."))
    }
}

pub fn require_submission_row(row: Option<Submission>) -> Result<Submission, HttpReject> {
    row.ok_or_else(|| HttpReject::new(404, "Submission not found."))
}

pub fn package_object_key(owner_id: &str, submission_id: &str) -> String {
    format!("submissions/{owner_id}/{submission_id}/package.zip")
}

pub const UPLOAD_SIGN_SECONDS: u64 = 1800;
pub const DOWNLOAD_SIGN_SECONDS: u64 = 900;
pub const COVER_SIGN_SECONDS: u64 = 3600;

pub fn cover_ids(ids: &Value) -> Vec<String> {
    ids.as_array()
        .map(|items| {
            items
                .iter()
                .take(100)
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => b.to_string(),
                    Value::Null => "null".into(),
                    other => other.to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn missing_upload() -> Rejected {
    Rejected::new("The package upload did not arrive. Try submitting again.")
}

pub fn finish_sibling_statuses() -> &'static [&'static str] {
    &["draft", "pending", "changes_requested"]
}

pub fn finish_response(id: &str) -> Value {
    json!({ "id": id, "status": "pending" })
}

pub fn version_counts(status: &str) -> bool {
    status != "draft"
}

pub fn next_version(max_version: i64) -> i64 {
    max_version.max(0) + 1
}

pub fn ai_unavailable() -> Value {
    json!({ "error": "No AI reviewer is configured." })
}

pub fn ai_user_prompt(row: &Submission, fingerprint: &crate::shop::checks::Fingerprint) -> String {
    [
        format!("Kind: {}", row.kind),
        format!("Title: {}", row.title),
        format!("Summary: {}", row.summary),
        format!(
            "Credits: {}",
            serde_json::to_string(&row.credits).unwrap_or_else(|_| "{}".into())
        ),
        format!(
            "Seller declarations: {}",
            serde_json::to_string(&row.declarations).unwrap_or_else(|_| "{}".into())
        ),
        format!(
            "Files: {} ({} images)",
            fingerprint.files.len(),
            fingerprint.images.len()
        ),
        "Content excerpt:".into(),
        fingerprint.preview.chars().take(12000).collect(),
    ]
    .join("\n")
}

pub struct StartPlan {
    pub kind: String,
    pub item_id: String,
    pub title: String,
    pub summary: String,
    pub bytes: u64,
    pub hash: String,
    pub declarations: Declarations,
    pub credits: Credits,
}

pub fn decide_start(caller: &ShopCaller, body: &Value) -> Result<StartPlan, HttpReject> {
    require_verified_email(caller)?;
    let kind = body.get("kind").map(value_string).unwrap_or_default();
    let item_id = body
        .get("item_id")
        .map(value_string)
        .unwrap_or_default()
        .trim()
        .to_string();
    let title = body
        .get("title")
        .map(value_string)
        .unwrap_or_default()
        .trim()
        .to_string();
    let bytes = body
        .get("package")
        .and_then(|p| p.get("bytes"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let hash = body
        .get("package")
        .and_then(|p| p.get("sha256"))
        .map(value_string)
        .unwrap_or_default()
        .to_ascii_lowercase();
    if kind != "scenario" && kind != "ruleset" {
        return Err(HttpReject::new(
            400,
            "Only scenarios and rule sets can be submitted.",
        ));
    }
    if item_id.is_empty() || title.is_empty() {
        return Err(HttpReject::new(400, "A title is required."));
    }
    if !(bytes > 0.0 && bytes <= MAX_PACKAGE_BYTES as f64) {
        return Err(HttpReject::new(400, "Packages must be under 100 MB."));
    }
    if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(HttpReject::new(400, "Missing package checksum."));
    }
    let declarations = clean_declarations(body.get("declarations").unwrap_or(&Value::Null))
        .map_err(|e| HttpReject::new(422, e.0))?;
    let credits = clean_credits(body.get("credits").unwrap_or(&json!({})));
    Ok(StartPlan {
        kind,
        item_id,
        title: title.chars().take(200).collect(),
        summary: body
            .get("summary")
            .map(value_string)
            .unwrap_or_default()
            .chars()
            .take(4000)
            .collect(),
        bytes: bytes as u64,
        hash,
        declarations,
        credits,
    })
}

fn value_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

pub fn start<S: ShopStore, O: ObjectStore>(
    store: &mut S,
    objects: &O,
    caller: &ShopCaller,
    body: &Value,
) -> Result<Value, HttpReject> {
    let plan = decide_start(caller, body)?;
    let version = store.max_version(&caller.id, &plan.kind, &plan.item_id) + 1;
    let id = store.next_id();
    let key = format!("submissions/{}/{id}/package.zip", caller.id);
    store.insert(Submission {
        id: id.clone(),
        owner_id: caller.id.clone(),
        owner_name: caller.profile.name.clone(),
        kind: plan.kind,
        item_id: plan.item_id,
        title: plan.title,
        summary: plan.summary,
        credits: plan.credits,
        declarations: plan.declarations,
        version,
        status: "draft".into(),
        risk: String::new(),
        package_key: key.clone(),
        package_sha256: plan.hash,
        package_bytes: plan.bytes,
        cover_key: String::new(),
        files: json!([]),
        review_note: String::new(),
    });
    Ok(json!({
        "id": id,
        "version": version,
        "upload_url": objects.sign_put(&key),
    }))
}

fn load_submission<S: ShopStore>(store: &S, id: &Value) -> Result<Submission, HttpReject> {
    let id = id.as_str().unwrap_or("");
    if !submission_id_ok(id) {
        return Err(HttpReject::new(400, "Missing submission id."));
    }
    store
        .get(id)
        .ok_or_else(|| HttpReject::new(404, "Submission not found."))
}

#[derive(Debug, Clone, Serialize)]
pub struct CheckRecord {
    pub risk: String,
    pub cover_key: String,
    pub cover_ext: String,
    pub cover_bytes: Vec<u8>,
    pub files: Value,
    pub flags: Vec<Flag>,
    pub duplicates: Vec<DuplicateHit>,
    pub ai: AiNotes,
    pub seller: Value,
    pub fingerprint: Fingerprint,
}

pub struct CheckInputs<'a> {
    pub catalog: &'a [DuplicateSource],
    pub peers: &'a [DuplicateSource],
    pub same_package: &'a [(String, String)],
    pub seller: &'a SellerRecord,
    pub now_ms: i64,
    pub reviewer: &'a dyn AiReviewer,
}

pub fn assemble_checks(
    row: &Submission,
    bytes: &[u8],
    inputs: CheckInputs<'_>,
) -> Result<CheckRecord, Rejected> {
    verify_package_bytes(bytes, row.package_bytes, &row.package_sha256)?;
    let pkg = read_package(bytes, &row.kind, &row.item_id)?;
    let fp = fingerprint(&pkg);
    let mut cover_key = String::new();
    let mut cover_ext = String::new();
    let mut cover_bytes = Vec::new();
    if let Some(cover) = &pkg.cover {
        cover_ext = cover.ext.clone();
        cover_bytes = cover.data.clone();
        cover_key = format!(
            "submissions/{}/{}/cover.{}",
            row.owner_id, row.id, cover.ext
        );
    }
    let mut others = inputs.catalog.to_vec();
    others.extend(inputs.peers.iter().cloned());
    let duplicates = find_duplicates(&fp, &others);
    let (days, seller_flag_list) = seller_flags(inputs.seller, inputs.now_ms);
    let ai = inputs.reviewer.review(&AiReviewInput {
        kind: &row.kind,
        title: &row.title,
        summary: &row.summary,
        credits: &row.credits,
        declarations: &row.declarations,
        fingerprint: &fp,
    });
    let mut flags = Vec::new();
    for (_id, title) in inputs.same_package {
        flags.push(Flag {
            level: "high".into(),
            code: "same_package".into(),
            message: format!("Byte-for-byte the same package as \"{title}\" from another seller."),
        });
    }
    flags.extend(duplicate_flags(&duplicates));
    flags.extend(ai_flags(Some(&ai), &row.declarations));
    flags.extend(seller_flag_list);
    if row.declarations.ai_use != "none" {
        flags.push(Flag {
            level: "info".into(),
            code: "declared_ai".into(),
            message: format!(
                "Seller declared AI use ({}): {}",
                row.declarations.ai_use, row.declarations.ai_details
            ),
        });
    }
    if fp.words < 150 {
        flags.push(Flag {
            level: "medium".into(),
            code: "thin_content".into(),
            message: format!("Only {} words of prose.", fp.words),
        });
    }
    let risk = risk_of(&flags).to_string();
    let files = json!(fp
        .files
        .iter()
        .map(|f| json!({"path": f.path, "bytes": f.bytes}))
        .collect::<Vec<_>>());
    Ok(CheckRecord {
        risk,
        cover_key,
        cover_ext,
        cover_bytes,
        files,
        flags,
        duplicates,
        ai,
        seller: json!({
            "created_at": inputs.seller.created_at,
            "approved": inputs.seller.approved,
            "rejected": inputs.seller.rejected,
            "reports": inputs.seller.reports,
            "days": days,
        }),
        fingerprint: fp,
    })
}

pub fn run_checks<S: ShopStore, O: ObjectStore>(
    store: &mut S,
    objects: &mut O,
    row: &Submission,
    now_ms: i64,
) -> Result<(String, String, Value), Rejected> {
    run_checks_with(store, objects, row, now_ms, &UnavailableAiReviewer)
}

pub fn run_checks_with<S: ShopStore, O: ObjectStore>(
    store: &mut S,
    objects: &mut O,
    row: &Submission,
    now_ms: i64,
    reviewer: &dyn AiReviewer,
) -> Result<(String, String, Value), Rejected> {
    let bytes = objects
        .get(&row.package_key)
        .ok_or_else(|| Rejected::new("The package upload did not arrive. Try submitting again."))?;
    let catalog = store.catalog_fingerprints();
    let peers = store.peer_fingerprints(&row.owner_id);
    let same = store.same_package(&row.package_sha256, &row.owner_id);
    let seller = store.seller_record(&row.owner_id).unwrap_or(SellerRecord {
        created_at: String::new(),
        approved: 0,
        rejected: 0,
        reports: 0,
    });
    let record = assemble_checks(
        row,
        &bytes,
        CheckInputs {
            catalog: &catalog,
            peers: &peers,
            same_package: &same,
            seller: &seller,
            now_ms,
            reviewer,
        },
    )?;
    if !record.cover_key.is_empty() {
        objects.put(&record.cover_key, record.cover_bytes.clone());
    }
    store.save_checks(&row.id, record.fingerprint.clone(), record.flags.clone());
    Ok((record.risk, record.cover_key, record.files))
}

pub fn finish<S: ShopStore, O: ObjectStore>(
    store: &mut S,
    objects: &mut O,
    caller: &ShopCaller,
    body: &Value,
    now_ms: i64,
) -> Result<Value, HttpReject> {
    let row = load_submission(store, body.get("id").unwrap_or(&Value::Null))?;
    if row.owner_id != caller.id {
        return Err(HttpReject::new(403, "Not your submission."));
    }
    if row.status != "draft" {
        return Err(HttpReject::new(409, "This submission was already sent."));
    }
    let (risk, cover_key, files) =
        run_checks_with(store, objects, &row, now_ms, &UnavailableAiReviewer)
            .map_err(|e| HttpReject::new(422, e.0))?;
    store.withdraw_siblings(&row.owner_id, &row.kind, &row.item_id, &row.id);
    let mut updated = row.clone();
    updated.status = "pending".into();
    updated.risk = risk;
    updated.cover_key = cover_key;
    updated.files = files;
    updated.review_note.clear();
    store.update(updated);
    Ok(json!({ "id": row.id, "status": "pending" }))
}

pub fn withdraw<S: ShopStore>(
    store: &mut S,
    caller: &ShopCaller,
    body: &Value,
) -> Result<Value, HttpReject> {
    let mut row = load_submission(store, body.get("id").unwrap_or(&Value::Null))?;
    if row.owner_id != caller.id {
        return Err(HttpReject::new(403, "Not your submission."));
    }
    if !matches!(
        row.status.as_str(),
        "draft" | "pending" | "changes_requested" | "approved"
    ) {
        return Err(HttpReject::new(
            409,
            format!(
                "A {} submission can't be withdrawn.",
                row.status.replace('_', " ")
            ),
        ));
    }
    row.status = "withdrawn".into();
    let id = row.id.clone();
    store.update(row);
    Ok(json!({ "id": id, "status": "withdrawn" }))
}

pub fn download<S: ShopStore, O: ObjectStore>(
    store: &S,
    objects: &O,
    caller: &ShopCaller,
    body: &Value,
) -> Result<Value, HttpReject> {
    let row = load_submission(store, body.get("id").unwrap_or(&Value::Null))?;
    if row.status != "approved" && row.owner_id != caller.id && !caller.profile.admin {
        return Err(HttpReject::new(404, "Not available."));
    }
    Ok(json!({
        "id": row.id,
        "kind": row.kind,
        "item_id": row.item_id,
        "title": row.title,
        "version": row.version,
        "sha256": row.package_sha256,
        "bytes": row.package_bytes,
        "url": objects.sign_get(&row.package_key),
    }))
}

struct Transition {
    from: &'static [&'static str],
    to: &'static str,
    note: bool,
}

fn transition(action: &str) -> Option<Transition> {
    Some(match action {
        "approve" => Transition {
            from: &["pending", "changes_requested", "rejected", "removed"],
            to: "approved",
            note: false,
        },
        "request_changes" => Transition {
            from: &["pending"],
            to: "changes_requested",
            note: true,
        },
        "reject" => Transition {
            from: &["pending", "changes_requested"],
            to: "rejected",
            note: true,
        },
        "remove" => Transition {
            from: &["approved"],
            to: "removed",
            note: true,
        },
        _ => return None,
    })
}

pub fn review<S: ShopStore>(
    store: &mut S,
    caller: &ShopCaller,
    body: &Value,
) -> Result<Value, HttpReject> {
    require_admin(caller)?;
    let action = body.get("action").and_then(Value::as_str).unwrap_or("");
    let Some(rule) = transition(action) else {
        return Err(HttpReject::new(400, "Unknown review action."));
    };
    let note = body
        .get("note")
        .map(value_string)
        .unwrap_or_default()
        .trim()
        .chars()
        .take(4000)
        .collect::<String>();
    if rule.note && note.chars().count() < 5 {
        return Err(HttpReject::new(400, "Write a note the seller will see."));
    }
    let mut row = load_submission(store, body.get("id").unwrap_or(&Value::Null))?;
    if !rule.from.contains(&row.status.as_str()) {
        return Err(HttpReject::new(
            409,
            format!(
                "Can't {} a {} submission.",
                action.replace('_', " "),
                row.status.replace('_', " ")
            ),
        ));
    }
    if rule.to == "approved" {
        store.supersede_approved(&row.owner_id, &row.kind, &row.item_id, &row.id);
    }
    row.status = rule.to.into();
    row.review_note = note;
    let id = row.id.clone();
    store.update(row);
    Ok(json!({ "id": id, "status": rule.to }))
}

pub fn recheck<S: ShopStore, O: ObjectStore>(
    store: &mut S,
    objects: &mut O,
    caller: &ShopCaller,
    body: &Value,
    now_ms: i64,
) -> Result<Value, HttpReject> {
    require_admin(caller)?;
    let mut row = load_submission(store, body.get("id").unwrap_or(&Value::Null))?;
    if row.status == "draft" {
        return Err(HttpReject::new(409, "Not submitted yet."));
    }
    let (risk, _cover, _files) =
        run_checks_with(store, objects, &row, now_ms, &UnavailableAiReviewer)
            .map_err(|e| HttpReject::new(422, e.0))?;
    row.risk = risk.clone();
    let id = row.id.clone();
    store.update(row);
    Ok(json!({ "id": id, "risk": risk }))
}

pub fn covers<S: ShopStore, O: ObjectStore>(
    store: &S,
    objects: &O,
    caller: &ShopCaller,
    body: &Value,
) -> Result<Value, HttpReject> {
    let ids: Vec<String> = body
        .get("ids")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .take(100)
                .map(|v| v.as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default();
    let mut out = HashMap::new();
    for id in ids {
        if let Some(row) = store.get(&id) {
            if !row.cover_key.is_empty()
                && (row.status == "approved" || row.owner_id == caller.id || caller.profile.admin)
            {
                out.insert(id, objects.sign_get(&row.cover_key));
            }
        }
    }
    Ok(json!({ "covers": out }))
}
