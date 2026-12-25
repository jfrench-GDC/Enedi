//! Shop service routes. Request and response shapes match
//! `platform/functions/shop/index.mjs`.

use serde_json::{json, Map, Value};

use super::checks::{
    ai_flags, clean_credits, clean_declarations, duplicate_flags, find_duplicates, fingerprint,
    parse_ai_reply, read_package, risk_of, seller_flags, Rejected, MAX_PACKAGE_BYTES,
};
use super::sign::{b64_decode, sha256_hex, sign_object_url, sign_object_url_for};
use super::{account_of, HttpError, PlatformState};

const KINDS: &[&str] = &["scenario", "ruleset"];

fn submission<'a>(state: &'a PlatformState, id: &str) -> Result<&'a Value, HttpError> {
    if id.len() != 36 || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err(HttpError::new(400, "Missing submission id."));
    }
    state
        .submissions
        .get(id)
        .ok_or_else(|| HttpError::new(404, "Submission not found."))
}

fn event(state: &mut PlatformState, id: &str, actor: &str, action: &str, note: &str) {
    state.events.push(json!({
        "submission_id": id,
        "actor_id": actor,
        "action": action,
        "note": note,
    }));
}

fn object_bytes(state: &PlatformState, key: &str) -> Option<Vec<u8>> {
    state
        .objects
        .get(key)
        .and_then(Value::as_str)
        .and_then(b64_decode)
}

pub fn start(
    state: &PlatformState,
    who: &Value,
    body: &Value,
    secret: &[u8],
    now: i64,
) -> Result<(PlatformState, Value), HttpError> {
    if who.get("email_verified").and_then(Value::as_bool) != Some(true) {
        return Err(HttpError::new(
            403,
            "Verify your email before submitting to the store.",
        ));
    }
    let kind = body.get("kind").and_then(Value::as_str).unwrap_or("");
    let item_id = body
        .get("item_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let title = body
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let bytes = body
        .get("package")
        .and_then(|p| p.get("bytes"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let hash = body
        .get("package")
        .and_then(|p| p.get("sha256"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    if !KINDS.contains(&kind) {
        return Err(HttpError::new(
            400,
            "Only scenarios and rule sets can be submitted.",
        ));
    }
    if item_id.is_empty() || title.is_empty() {
        return Err(HttpError::new(400, "A title is required."));
    }
    if bytes == 0 || bytes > MAX_PACKAGE_BYTES {
        return Err(HttpError::new(400, "Packages must be under 100 MB."));
    }
    if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(HttpError::new(400, "Missing package checksum."));
    }
    let declarations = clean_declarations(body.get("declarations").unwrap_or(&json!({})))
        .map_err(|err| HttpError::new(422, err.0))?;
    let credits = clean_credits(body.get("credits").unwrap_or(&json!({})));
    let owner = who.get("id").and_then(Value::as_str).unwrap_or("");
    let version = state
        .submissions
        .values()
        .filter(|row| {
            row.get("owner_id").and_then(Value::as_str) == Some(owner)
                && row.get("kind").and_then(Value::as_str) == Some(kind)
                && row.get("item_id").and_then(Value::as_str) == Some(item_id)
                && row.get("status").and_then(Value::as_str) != Some("draft")
        })
        .filter_map(|row| row.get("version").and_then(Value::as_i64))
        .max()
        .unwrap_or(0)
        + 1;
    let generated = uuid_from(&format!("{owner}:{kind}:{item_id}:{version}:{hash}"));
    let requested = body
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty());
    let id = if let Some(requested) = requested {
        if requested.len() != 36 || !requested.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
            return Err(HttpError::new(400, "Missing submission id."));
        }
        match state.submissions.get(requested) {
            Some(existing) => {
                if existing.get("owner_id").and_then(Value::as_str) != Some(owner) {
                    return Err(HttpError::new(403, "Not your submission."));
                }
                if existing.get("status").and_then(Value::as_str) == Some("draft")
                    && existing.get("package_sha256").and_then(Value::as_str) == Some(hash.as_str())
                {
                    let key = existing
                        .get("package_key")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    return Ok((
                        state.clone(),
                        json!({
                            "id": requested,
                            "version": existing.get("version"),
                            "upload_url": sign_object_url_for(secret, key, now + 1800, "PUT"),
                        }),
                    ));
                }
                return Err(HttpError::new(409, "That submission cannot be replaced."));
            }
            None => {
                return Err(HttpError::new(404, "Submission not found."));
            }
        }
    } else {
        generated
    };
    let mut next = state.clone();
    let key = format!("submissions/{owner}/{id}/package.zip");
    next.submissions.insert(
        id.clone(),
        json!({
            "id": id,
            "owner_id": owner,
            "owner_name": who.get("name").and_then(Value::as_str).unwrap_or(""),
            "kind": kind,
            "item_id": item_id,
            "title": title.chars().take(200).collect::<String>(),
            "summary": body.get("summary").and_then(Value::as_str).unwrap_or("").chars().take(4000).collect::<String>(),
            "credits": credits,
            "declarations": declarations,
            "version": version,
            "status": "draft",
            "risk": "",
            "package_key": key,
            "package_sha256": hash,
            "package_bytes": bytes,
            "cover_key": "",
            "files": [],
            "review_note": "",
        }),
    );
    Ok((
        next,
        json!({
            "id": id,
            "version": version,
            "upload_url": sign_object_url_for(secret, &key, now + 1800, "PUT"),
        }),
    ))
}

fn uuid_from(seed: &str) -> String {
    let hex = sha256_hex(seed.as_bytes());
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

fn run_checks(
    state: &mut PlatformState,
    row: &Value,
    providers: &Value,
    now_ms: i64,
) -> Result<Value, HttpError> {
    let key = row.get("package_key").and_then(Value::as_str).unwrap_or("");
    let bytes = object_bytes(state, key).ok_or_else(|| {
        HttpError::new(
            422,
            "The package upload did not arrive. Try submitting again.",
        )
    })?;
    let expected_len = row
        .get("package_bytes")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let expected_hash = row
        .get("package_sha256")
        .and_then(Value::as_str)
        .unwrap_or("");
    if bytes.len() != expected_len || sha256_hex(&bytes) != expected_hash {
        return Err(HttpError::new(
            422,
            "The uploaded package does not match its checksum. Try submitting again.",
        ));
    }
    let kind = row.get("kind").and_then(Value::as_str).unwrap_or("");
    let item_id = row.get("item_id").and_then(Value::as_str).unwrap_or("");
    let pkg = read_package(&bytes, kind, item_id)
        .map_err(|Rejected(message)| HttpError::new(422, message))?;
    let fp = fingerprint(&pkg);
    let mut cover_key = String::new();
    if let Some(cover) = &pkg.cover {
        cover_key = format!(
            "submissions/{}/{}/cover.{}",
            row.get("owner_id").and_then(Value::as_str).unwrap_or(""),
            row.get("id").and_then(Value::as_str).unwrap_or(""),
            cover.ext
        );
        state.objects.insert(
            cover_key.clone(),
            json!(super::sign::b64_encode(&cover.data)),
        );
    }
    let mut others = Vec::new();
    for (key, item) in &state.catalog {
        others.push(json!({
            "source": "catalog",
            "key": key,
            "title": item.get("title"),
            "fingerprint": item.get("fingerprint"),
        }));
    }
    let owner = row.get("owner_id").and_then(Value::as_str).unwrap_or("");
    for other in state.submissions.values() {
        if other.get("owner_id").and_then(Value::as_str) == Some(owner) {
            continue;
        }
        let status = other.get("status").and_then(Value::as_str).unwrap_or("");
        if status == "draft" || status == "withdrawn" {
            continue;
        }
        if let Some(check) = other
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| state.checks.get(id))
        {
            others.push(json!({
                "source": "submission",
                "key": other.get("id"),
                "title": other.get("title"),
                "fingerprint": check.get("fingerprint"),
            }));
        }
    }
    let duplicates = find_duplicates(&fp, &others);
    let seller = account_of(state, owner).unwrap_or(json!({}));
    let seller_check = seller_flags(&seller, now_ms);
    let ai = providers
        .get("ai")
        .cloned()
        .unwrap_or(json!({"error": "No AI reviewer is configured."}));
    let ai = if let Some(reply) = ai.get("reply") {
        match parse_ai_reply(reply) {
            Ok(mut parsed) => {
                parsed["model"] = ai.get("model").cloned().unwrap_or(json!("test"));
                parsed
            }
            Err(err) => json!({"error": err}),
        }
    } else {
        ai
    };
    let mut flags = Vec::new();
    for other in state.submissions.values() {
        if other.get("package_sha256") == row.get("package_sha256")
            && other.get("owner_id").and_then(Value::as_str) != Some(owner)
            && other.get("status").and_then(Value::as_str) != Some("draft")
        {
            flags.push(json!({
                "level": "high",
                "code": "same_package",
                "message": format!(
                    "Byte-for-byte the same package as \"{}\" from another seller.",
                    other.get("title").and_then(Value::as_str).unwrap_or("")
                ),
            }));
        }
    }
    flags.extend(duplicate_flags(&duplicates));
    flags.extend(ai_flags(&ai, row.get("declarations").unwrap_or(&json!({}))));
    if let Some(seller_list) = seller_check.get("flags").and_then(Value::as_array) {
        flags.extend(seller_list.clone());
    }
    let declarations = row.get("declarations").cloned().unwrap_or(json!({}));
    if declarations.get("ai_use").and_then(Value::as_str) != Some("none") {
        flags.push(json!({
            "level": "info",
            "code": "declared_ai",
            "message": format!(
                "Seller declared AI use ({}): {}",
                declarations.get("ai_use").and_then(Value::as_str).unwrap_or(""),
                declarations.get("ai_details").and_then(Value::as_str).unwrap_or("")
            ),
        }));
    }
    if fp.get("words").and_then(Value::as_u64).unwrap_or(0) < 150 {
        flags.push(json!({
            "level": "medium",
            "code": "thin_content",
            "message": format!("Only {} words of prose.", fp.get("words").and_then(Value::as_u64).unwrap_or(0)),
        }));
    }
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut seller_row = seller;
    seller_row["days"] = seller_check.get("days").cloned().unwrap_or(json!(0));
    state.checks.insert(
        id,
        json!({
            "flags": flags,
            "duplicates": duplicates,
            "ai": ai,
            "seller": seller_row,
            "fingerprint": fp,
        }),
    );
    Ok(json!({
        "risk": risk_of(&flags),
        "coverKey": cover_key,
        "files": fp.get("files").and_then(Value::as_array).cloned().unwrap_or_default().into_iter().map(|f| json!({
            "path": f.get("path"),
            "bytes": f.get("bytes"),
        })).collect::<Vec<_>>(),
    }))
}

pub fn finish(
    state: &PlatformState,
    who: &Value,
    body: &Value,
    providers: &Value,
    now_ms: i64,
) -> Result<(PlatformState, Value), HttpError> {
    let id = body.get("id").and_then(Value::as_str).unwrap_or("");
    let row = submission(state, id)?.clone();
    if row.get("owner_id") != who.get("id") {
        return Err(HttpError::new(403, "Not your submission."));
    }
    if row.get("status").and_then(Value::as_str) != Some("draft") {
        if let Some(stored) = state.receipts.get(&format!("finish:{id}")) {
            return Ok((state.clone(), stored.clone()));
        }
        return Err(HttpError::new(409, "This submission was already sent."));
    }
    let mut next = state.clone();
    let result = run_checks(&mut next, &row, providers, now_ms)?;
    let owner = row.get("owner_id").and_then(Value::as_str).unwrap_or("");
    let kind = row.get("kind").and_then(Value::as_str).unwrap_or("");
    let item_id = row.get("item_id").and_then(Value::as_str).unwrap_or("");
    for other in next.submissions.values_mut() {
        if other.get("owner_id").and_then(Value::as_str) == Some(owner)
            && other.get("kind").and_then(Value::as_str) == Some(kind)
            && other.get("item_id").and_then(Value::as_str) == Some(item_id)
            && other.get("id").and_then(Value::as_str) != Some(id)
            && matches!(
                other.get("status").and_then(Value::as_str),
                Some("draft" | "pending" | "changes_requested")
            )
        {
            other["status"] = json!("withdrawn");
        }
    }
    if let Some(current) = next.submissions.get_mut(id) {
        current["status"] = json!("pending");
        current["risk"] = result.get("risk").cloned().unwrap_or(json!("low"));
        current["cover_key"] = result.get("coverKey").cloned().unwrap_or(json!(""));
        current["files"] = result.get("files").cloned().unwrap_or(json!([]));
        current["review_note"] = json!("");
    }
    event(
        &mut next,
        id,
        who.get("id").and_then(Value::as_str).unwrap_or(""),
        "submitted",
        &format!(
            "v{}",
            row.get("version").and_then(Value::as_i64).unwrap_or(1)
        ),
    );
    let reply = json!({"id": id, "status": "pending"});
    next.receipts.insert(format!("finish:{id}"), reply.clone());
    Ok((next, reply))
}

pub fn withdraw(
    state: &PlatformState,
    who: &Value,
    body: &Value,
) -> Result<(PlatformState, Value), HttpError> {
    let id = body.get("id").and_then(Value::as_str).unwrap_or("");
    let row = submission(state, id)?;
    if row.get("owner_id") != who.get("id") {
        return Err(HttpError::new(403, "Not your submission."));
    }
    let status = row.get("status").and_then(Value::as_str).unwrap_or("");
    if !matches!(
        status,
        "draft" | "pending" | "changes_requested" | "approved"
    ) {
        return Err(HttpError::new(
            409,
            format!(
                "A {} submission can't be withdrawn.",
                status.replace('_', " ")
            ),
        ));
    }
    let mut next = state.clone();
    if let Some(current) = next.submissions.get_mut(id) {
        current["status"] = json!("withdrawn");
    }
    event(
        &mut next,
        id,
        who.get("id").and_then(Value::as_str).unwrap_or(""),
        "withdrawn",
        "",
    );
    Ok((next, json!({"id": id, "status": "withdrawn"})))
}

pub fn download(
    state: &PlatformState,
    who: &Value,
    body: &Value,
    secret: &[u8],
    now: i64,
) -> Result<Value, HttpError> {
    let id = body.get("id").and_then(Value::as_str).unwrap_or("");
    let row = submission(state, id)?;
    let owner = row.get("owner_id").and_then(Value::as_str);
    let who_id = who.get("id").and_then(Value::as_str);
    let admin = who.get("admin").and_then(Value::as_bool) == Some(true);
    if row.get("status").and_then(Value::as_str) != Some("approved") && owner != who_id && !admin {
        return Err(HttpError::new(404, "Not available."));
    }
    let key = row.get("package_key").and_then(Value::as_str).unwrap_or("");
    Ok(json!({
        "id": row.get("id"),
        "kind": row.get("kind"),
        "item_id": row.get("item_id"),
        "title": row.get("title"),
        "version": row.get("version"),
        "sha256": row.get("package_sha256"),
        "bytes": row.get("package_bytes"),
        "url": sign_object_url(secret, key, now + 900),
    }))
}

pub fn covers(
    state: &PlatformState,
    who: &Value,
    body: &Value,
    secret: &[u8],
    now: i64,
) -> Result<Value, HttpError> {
    let ids = body
        .get("ids")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut covers = Map::new();
    let who_id = who.get("id").and_then(Value::as_str);
    let admin = who.get("admin").and_then(Value::as_bool) == Some(true);
    for id in ids.into_iter().take(100) {
        let Some(id) = id.as_str() else { continue };
        let Some(row) = state.submissions.get(id) else {
            continue;
        };
        let cover = row.get("cover_key").and_then(Value::as_str).unwrap_or("");
        if cover.is_empty() {
            continue;
        }
        let visible = row.get("status").and_then(Value::as_str) == Some("approved")
            || row.get("owner_id").and_then(Value::as_str) == who_id
            || admin;
        if visible {
            covers.insert(
                id.to_string(),
                json!(sign_object_url(secret, cover, now + 3600)),
            );
        }
    }
    Ok(json!({ "covers": covers }))
}

pub fn review(
    state: &PlatformState,
    who: &Value,
    body: &Value,
) -> Result<(PlatformState, Value), HttpError> {
    if who.get("admin").and_then(Value::as_bool) != Some(true) {
        return Err(HttpError::new(403, "Admins only."));
    }
    let action = body.get("action").and_then(Value::as_str).unwrap_or("");
    let (from, to, needs_note) = match action {
        "approve" => (
            &["pending", "changes_requested", "rejected", "removed"][..],
            "approved",
            false,
        ),
        "request_changes" => (&["pending"][..], "changes_requested", true),
        "reject" => (&["pending", "changes_requested"][..], "rejected", true),
        "remove" => (&["approved"][..], "removed", true),
        _ => return Err(HttpError::new(400, "Unknown review action.")),
    };
    let note = body
        .get("note")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .take(4000)
        .collect::<String>();
    if needs_note && note.len() < 5 {
        return Err(HttpError::new(400, "Write a note the seller will see."));
    }
    let id = body.get("id").and_then(Value::as_str).unwrap_or("");
    let row = submission(state, id)?.clone();
    let status = row.get("status").and_then(Value::as_str).unwrap_or("");
    if !from.contains(&status) {
        return Err(HttpError::new(
            409,
            format!(
                "Can't {} a {} submission.",
                action.replace('_', " "),
                status.replace('_', " ")
            ),
        ));
    }
    let mut next = state.clone();
    if to == "approved" {
        let owner = row.get("owner_id").and_then(Value::as_str);
        let kind = row.get("kind").and_then(Value::as_str);
        let item_id = row.get("item_id").and_then(Value::as_str);
        for other in next.submissions.values_mut() {
            if other.get("owner_id").and_then(Value::as_str) == owner
                && other.get("kind").and_then(Value::as_str) == kind
                && other.get("item_id").and_then(Value::as_str) == item_id
                && other.get("id").and_then(Value::as_str) != Some(id)
                && other.get("status").and_then(Value::as_str) == Some("approved")
            {
                other["status"] = json!("superseded");
            }
        }
    }
    if let Some(current) = next.submissions.get_mut(id) {
        current["status"] = json!(to);
        current["review_note"] = json!(note);
        current["reviewed_by"] = who.get("id").cloned().unwrap_or(json!(""));
    }
    if to == "removed" {
        for report in next.reports.values_mut() {
            if report.get("submission_id").and_then(Value::as_str) == Some(id)
                && report.get("status").and_then(Value::as_str) == Some("open")
            {
                report["status"] = json!("resolved");
                report["resolution"] = json!(note);
                report["resolved_by"] = who.get("id").cloned().unwrap_or(json!(""));
            }
        }
    }
    event(
        &mut next,
        id,
        who.get("id").and_then(Value::as_str).unwrap_or(""),
        action,
        &note,
    );
    Ok((next, json!({"id": id, "status": to})))
}

pub fn recheck(
    state: &PlatformState,
    who: &Value,
    body: &Value,
    providers: &Value,
    now_ms: i64,
) -> Result<(PlatformState, Value), HttpError> {
    if who.get("admin").and_then(Value::as_bool) != Some(true) {
        return Err(HttpError::new(403, "Admins only."));
    }
    let id = body.get("id").and_then(Value::as_str).unwrap_or("");
    let row = submission(state, id)?.clone();
    if row.get("status").and_then(Value::as_str) == Some("draft") {
        return Err(HttpError::new(409, "Not submitted yet."));
    }
    let mut next = state.clone();
    let result = run_checks(&mut next, &row, providers, now_ms)?;
    if let Some(current) = next.submissions.get_mut(id) {
        current["risk"] = result.get("risk").cloned().unwrap_or(json!("low"));
    }
    event(
        &mut next,
        id,
        who.get("id").and_then(Value::as_str).unwrap_or(""),
        "rechecked",
        result.get("risk").and_then(Value::as_str).unwrap_or(""),
    );
    Ok((next, json!({"id": id, "risk": result.get("risk")})))
}

pub fn put_object(state: &PlatformState, body: &Value) -> Result<PlatformState, HttpError> {
    let key = body.get("key").and_then(Value::as_str).unwrap_or("");
    let bytes = body.get("bytes_b64").and_then(Value::as_str).unwrap_or("");
    if key.is_empty() || bytes.is_empty() {
        return Err(HttpError::new(400, "The upload did not arrive."));
    }
    for row in state.submissions.values() {
        let package_key = row.get("package_key").and_then(Value::as_str).unwrap_or("");
        let cover_key = row.get("cover_key").and_then(Value::as_str).unwrap_or("");
        if (package_key == key || (!cover_key.is_empty() && cover_key == key))
            && row.get("status").and_then(Value::as_str) != Some("draft")
        {
            return Err(HttpError::new(409, "This submission was already sent."));
        }
    }
    let mut next = state.clone();
    next.objects.insert(key.to_string(), json!(bytes));
    Ok(next)
}

pub fn install(
    state: &PlatformState,
    who: &Value,
    body: &Value,
    secret: &[u8],
    now: i64,
) -> Result<(PlatformState, Value), HttpError> {
    let info = download(state, who, body, secret, now)?;
    let listing_key = body
        .get("listing_key")
        .and_then(Value::as_str)
        .unwrap_or_else(|| body.get("id").and_then(Value::as_str).unwrap_or(""));
    let previous = state.installed.get(listing_key).cloned();
    let url = info.get("url").and_then(Value::as_str).unwrap_or("");
    let key = super::sign::verify_object_url_for(secret, url, now, "GET")
        .map_err(|message| HttpError::new(403, message))?;
    let bytes = object_bytes(state, &key).ok_or_else(|| HttpError::new(404, "Not available."))?;
    let expected = info.get("sha256").and_then(Value::as_str).unwrap_or("");
    if sha256_hex(&bytes) != expected {
        return Err(HttpError::new(
            422,
            "The download didn't match its checksum. Try again.",
        ));
    }
    let kind = info.get("kind").and_then(Value::as_str).unwrap_or("");
    let item_id = info.get("item_id").and_then(Value::as_str).unwrap_or("");
    if read_package(&bytes, kind, item_id).is_err() {
        if previous.is_some() {
            return Err(HttpError::new(
                422,
                "It downloaded, but Studio couldn't open it. The previous edition stays installed.",
            ));
        }
        return Err(HttpError::new(
            422,
            "It downloaded, but Studio couldn't open it.",
        ));
    }
    let mut next = state.clone();
    next.installed.insert(
        listing_key.to_string(),
        json!({
            "listing_key": listing_key,
            "submission_id": info.get("id"),
            "version": info.get("version"),
            "sha256": expected,
            "kind": kind,
            "item_id": item_id,
        }),
    );
    next.entitlements.insert(
        format!(
            "{}:{listing_key}",
            who.get("id").and_then(Value::as_str).unwrap_or("")
        ),
        json!({
            "account_id": who.get("id"),
            "listing_key": listing_key,
            "submission_id": info.get("id"),
            "owned": true,
        }),
    );
    Ok((next, info))
}

pub fn player_view(state: &PlatformState) -> Value {
    let listings: Vec<Value> = state
        .submissions
        .values()
        .filter(|row| row.get("status").and_then(Value::as_str) == Some("approved"))
        .map(|row| {
            json!({
                "id": row.get("id"),
                "kind": row.get("kind"),
                "item_id": row.get("item_id"),
                "title": row.get("title"),
                "summary": row.get("summary"),
                "credits": row.get("credits"),
                "version": row.get("version"),
                "owner_name": row.get("owner_name"),
                "package_bytes": row.get("package_bytes"),
                "package_sha256": row.get("package_sha256"),
                "has_cover": !row.get("cover_key").and_then(Value::as_str).unwrap_or("").is_empty(),
            })
        })
        .collect();
    json!({
        "listings": listings,
        "posts": state.posts.values().cloned().collect::<Vec<_>>(),
    })
}
