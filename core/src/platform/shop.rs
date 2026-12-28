//! Shop service routes. Request and response shapes match
//! `platform/functions/shop/index.mjs`.

use serde_json::{json, Map, Value};

use super::checks::{
    ai_flags, clean_credits, clean_declarations, duplicate_flags, find_duplicates, fingerprint,
    parse_ai_reply, read_package, risk_of, seller_flags, Package, Rejected, MAX_PACKAGE_BYTES,
};
use crate::packages::{compile_note, dependencies, listing_key, Dependency};

use super::sign::{sha256_hex, sign_object_url, sign_object_url_for};
use super::social::unix_iso;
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

/// The approved submission of `need`'s listing, when it is new enough.
fn approved_listing<'a>(state: &'a PlatformState, need: &Dependency) -> Option<&'a Value> {
    state.submissions.values().find(|row| {
        row.get("status").and_then(Value::as_str) == Some("approved")
            && row
                .get("version")
                .and_then(Value::as_i64)
                .is_some_and(|version| version >= need.version)
            && key_of(row) == need.listing_key
    })
}

fn key_of(row: &Value) -> String {
    let text = |name: &str| row.get(name).and_then(Value::as_str).unwrap_or("");
    listing_key(text("owner_id"), text("kind"), text("item_id"))
}

/// Every listing a package needs, or a refusal naming the first one the Shop
/// does not offer.
fn needed_listings(state: &PlatformState, manifest: &Value) -> Result<Vec<Value>, HttpError> {
    let needs = dependencies(manifest).map_err(|message| HttpError::new(422, message))?;
    needs
        .iter()
        .map(|need| {
            let row = approved_listing(state, need).ok_or_else(|| {
                HttpError::new(
                    409,
                    format!(
                        "This needs {} version {} or later, which is not in the Shop.",
                        need.title, need.version
                    ),
                )
            })?;
            Ok(json!({
                "id": row.get("id"),
                "listing_key": need.listing_key,
                "kind": row.get("kind"),
                "item_id": row.get("item_id"),
                "title": row.get("title"),
                "version": row.get("version"),
            }))
        })
        .collect()
}

/// Whether this account has installed some version of the listing `row` is in.
fn owns_listing(state: &PlatformState, who: &Value, row: &Value) -> bool {
    let key = key_of(row);
    state.entitlements.values().any(|held| {
        held.get("account_id") == who.get("id")
            && held.get("owned") == Some(&json!(true))
            && held
                .get("submission_id")
                .and_then(Value::as_str)
                .and_then(|id| state.submissions.get(id))
                .is_some_and(|held| key_of(held) == key)
    })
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

fn uploaded_package(state: &PlatformState, row: &Value) -> Result<Package, HttpError> {
    let key = row.get("package_key").and_then(Value::as_str).unwrap_or("");
    let bytes = state.object(key).ok_or_else(|| {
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
    read_package(&bytes, kind, item_id).map_err(|Rejected(message)| HttpError::new(422, message))
}

const AI_PROMPT: &str = r#"You review community uploads for a tabletop RPG store. Sellers upload scenarios (adventures) or rule sets as YAML.
Your notes help a human moderator; you never decide alone. Watch for: copyrighted or trademarked settings, characters and rules text
(e.g. D&D, Warhammer, Call of Cthulhu, Pathfinder, Star Wars, Tolkien, published modules), content lifted from other works,
low-effort or incoherent AI-generated filler ("slop"), and broken or empty content. Original homages using generic fantasy tropes are fine.
Reply with JSON only: {"summary": string (2 sentences), "originality": "original"|"derivative"|"likely_copied"|"unclear",
"known_ip": string[] (protected names/works it uses), "ai_generated": "low"|"medium"|"high", "quality": 1-5,
"red_flags": string[] (short), "recommendation": "approve"|"review"|"reject"}"#;

/// The messages for the AI reviewer, once this caller may have the package checked.
pub fn ai_prompt(
    state: &PlatformState,
    who: &Value,
    route: &str,
    body: &Value,
) -> Result<Value, HttpError> {
    let row = submission(state, body.get("id").and_then(Value::as_str).unwrap_or(""))?;
    let draft = row.get("status").and_then(Value::as_str) == Some("draft");
    let allowed = match route {
        "/submit/finish" => draft && row.get("owner_id") == who.get("id"),
        "/admin/recheck" => !draft && who.get("admin") == Some(&json!(true)),
        _ => false,
    };
    if !allowed {
        return Err(HttpError::new(409, "There is nothing to check."));
    }
    let print = fingerprint(&uploaded_package(state, row)?);
    let count = |name: &str| print[name].as_array().map_or(0, Vec::len);
    let text = |name: &str| row.get(name).and_then(Value::as_str).unwrap_or("");
    let user = format!(
        "Kind: {}\nTitle: {}\nSummary: {}\nCredits: {}\nSeller declarations: {}\n\
         Files: {} ({} images)\nContent excerpt:\n{}",
        text("kind"),
        text("title"),
        text("summary"),
        row["credits"],
        row["declarations"],
        count("files"),
        count("images"),
        print["preview"].as_str().unwrap_or(""),
    );
    Ok(json!([
        {"role": "system", "content": AI_PROMPT},
        {"role": "user", "content": user},
    ]))
}

fn run_checks(
    state: &mut PlatformState,
    row: &Value,
    providers: &Value,
    now_ms: i64,
) -> Result<Value, HttpError> {
    let pkg = uploaded_package(state, row)?;
    needed_listings(state, &pkg.manifest)?;
    let fp = fingerprint(&pkg);
    let mut cover_key = String::new();
    if let Some(cover) = &pkg.cover {
        cover_key = format!(
            "submissions/{}/{}/cover.{}",
            row.get("owner_id").and_then(Value::as_str).unwrap_or(""),
            row.get("id").and_then(Value::as_str).unwrap_or(""),
            cover.ext
        );
        state.put_object(cover_key.clone(), &cover.data);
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
    if row.get("kind").and_then(Value::as_str) == Some("ruleset") {
        let main = pkg.manifest.get("main").and_then(Value::as_str);
        let note = pkg
            .files
            .iter()
            .find(|file| Some(file.path.as_str()) == main)
            .and_then(|file| std::str::from_utf8(&file.data).ok())
            .and_then(compile_note);
        if let Some(note) = note {
            flags.push(json!({
                "level": "medium",
                "code": "does_not_compile",
                "message": format!("Its procedures do not compile: {note}"),
            }));
        }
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
        current["submitted_at"] = json!(unix_iso(now_ms / 1000));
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
    // A newer version replaces the listing. Someone who has the older one can
    // still fetch it for a campaign that plays on it.
    let status = row.get("status").and_then(Value::as_str);
    let kept = status == Some("superseded") && owns_listing(state, who, row);
    if status != Some("approved") && !kept && owner != who_id && !admin {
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
    now: i64,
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
        current["reviewed_at"] = json!(unix_iso(now));
        if to == "approved" {
            current["approved_at"] = json!(unix_iso(now));
        }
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
    #[cfg(not(target_arch = "wasm32"))]
    if state.blobs.is_some() {
        // The host holds the bytes, and stores them once this allows it.
        return ensure_unsent(state, key).map(|()| state.clone());
    }
    let bytes = body.get("bytes_b64").and_then(Value::as_str).unwrap_or("");
    if key.is_empty() || bytes.is_empty() {
        return Err(HttpError::new(400, "The upload did not arrive."));
    }
    ensure_unsent(state, key)?;
    let mut next = state.clone();
    next.objects.insert(key.to_string(), json!(bytes));
    Ok(next)
}

/// Bytes can be replaced only while the submission that names them is a draft.
fn ensure_unsent(state: &PlatformState, key: &str) -> Result<(), HttpError> {
    for row in state.submissions.values() {
        let package_key = row.get("package_key").and_then(Value::as_str).unwrap_or("");
        let cover_key = row.get("cover_key").and_then(Value::as_str).unwrap_or("");
        if (package_key == key || (!cover_key.is_empty() && cover_key == key))
            && row.get("status").and_then(Value::as_str) != Some("draft")
        {
            return Err(HttpError::new(409, "This submission was already sent."));
        }
    }
    Ok(())
}

pub fn install(
    state: &PlatformState,
    who: &Value,
    body: &Value,
    secret: &[u8],
    now: i64,
) -> Result<(PlatformState, Value), HttpError> {
    let mut info = download(state, who, body, secret, now)?;
    let listing_key = body
        .get("listing_key")
        .and_then(Value::as_str)
        .unwrap_or_else(|| body.get("id").and_then(Value::as_str).unwrap_or(""));
    let previous = state.installed.get(listing_key).cloned();
    let url = info.get("url").and_then(Value::as_str).unwrap_or("");
    let key = super::sign::verify_object_url_for(secret, url, now, "GET")
        .map_err(|message| HttpError::new(403, message))?;
    let bytes = state
        .object(&key)
        .ok_or_else(|| HttpError::new(404, "Not available."))?;
    let text = |name: &str| {
        info.get(name)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let (expected, kind, item_id) = (text("sha256"), text("kind"), text("item_id"));
    if sha256_hex(&bytes) != expected {
        return Err(HttpError::new(
            422,
            "The download didn't match its checksum. Try again.",
        ));
    }
    let package = read_package(&bytes, &kind, &item_id).map_err(|_| {
        HttpError::new(
            422,
            if previous.is_some() {
                "It downloaded, but Studio couldn't open it. The previous edition stays installed."
            } else {
                "It downloaded, but Studio couldn't open it."
            },
        )
    })?;
    let needed = needed_listings(state, &package.manifest)?;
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
            "version": info.get("version"),
            "owned": true,
        }),
    );
    info["dependencies"] = json!(needed);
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
                "listing_key": key_of(row),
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
