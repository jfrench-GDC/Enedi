//! Postgres persistence for the shop and social-sync host.
//!
//! The Node functions already read and write these tables. The Rust host uses
//! the same schema when `DATABASE_URL` is set. Secrets stay out of logs.

use postgres::{Client, NoTls};
use serde_json::{json, Map, Value};
use uuid::Uuid;

const HOST_STATE_KEY: &str = "enedi_host_state";

pub fn tls_required(url: &str) -> bool {
    // Postgres defaults sslmode to prefer. A remote URL must offer a TLS
    // connector so the client can negotiate TLS and check certificates.
    // Local tests and Unix sockets pass sslmode=disable.
    !url.to_ascii_lowercase().contains("sslmode=disable")
}

pub fn connect(url: &str) -> Result<Client, String> {
    if tls_required(url) {
        let connector = native_tls::TlsConnector::builder()
            .build()
            .map_err(|err| err.to_string())?;
        let tls = postgres_native_tls::MakeTlsConnector::new(connector);
        Client::connect(url, tls).map_err(|err| err.to_string())
    } else {
        Client::connect(url, NoTls).map_err(|err| err.to_string())
    }
}

pub fn seller_profile(client: &mut Client, uid: &str) -> Result<Option<Value>, String> {
    let rows = client
        .query("select public.seller_profile($1) as p", &[&uid])
        .map_err(|err| err.to_string())?;
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let profile: Option<Value> = row.get("p");
    Ok(profile)
}

pub fn is_admin(client: &mut Client, uid: &str) -> Result<bool, String> {
    let rows = client
        .query("select public.is_admin_user($1) as admin", &[&uid])
        .map_err(|err| err.to_string())?;
    Ok(rows
        .first()
        .and_then(|row| row.get::<_, Option<bool>>("admin"))
        .unwrap_or(false))
}

pub fn load_state(client: &mut Client) -> Result<Value, String> {
    let mut state = load_snapshot(client)?.unwrap_or_else(|| json!({}));
    overlay_table(
        &mut state,
        "submissions",
        rows_by_id(client, "select * from shop_submissions", "id"),
    )?;
    overlay_table(
        &mut state,
        "checks",
        rows_by_id(client, "select * from shop_checks", "submission_id"),
    )?;
    overlay_table(
        &mut state,
        "reports",
        rows_by_id(client, "select * from shop_reports", "id"),
    )?;
    add_installs(client, &mut state)?;
    overlay_table(&mut state, "catalog", catalog(client))?;
    overlay_table(&mut state, "social_accounts", social_accounts(client))?;
    overlay_table(&mut state, "posts", posts(client))?;
    overlay_table(&mut state, "tokens", secrets(client))?;
    Ok(state)
}

/// Whoever installed a listing has it, whichever shop host they did it through.
fn add_installs(client: &mut Client, state: &mut Value) -> Result<(), String> {
    let rows = client
        .query(
            "select distinct actor_id, submission_id::text as id from shop_events
             where action = 'installed'",
            &[],
        )
        .map_err(|err| err.to_string())?;
    if !rows.is_empty() && !state["entitlements"].is_object() {
        state["entitlements"] = json!({});
    }
    for row in rows {
        let (account, id): (String, String) = (row.get("actor_id"), row.get("id"));
        let key = format!("{account}:{id}");
        if state["entitlements"].get(&key).is_none() {
            state["entitlements"][key] =
                json!({"account_id": account, "submission_id": id, "owned": true});
        }
    }
    Ok(())
}

fn overlay_table(
    state: &mut Value,
    key: &str,
    loaded: Result<Value, String>,
) -> Result<(), String> {
    let value = loaded?;
    if !state.is_object() {
        *state = json!({});
    }
    state[key] = value;
    Ok(())
}

fn load_reports(client: &mut Client) -> Result<Value, String> {
    rows_by_id(client, "select * from shop_reports", "id")
}

fn resolve_reports_for_removed_listings(state: &mut Value) {
    let Some(submissions) = state.get("submissions").and_then(Value::as_object).cloned() else {
        return;
    };
    let Some(reports) = state.get_mut("reports").and_then(Value::as_object_mut) else {
        return;
    };
    for report in reports.values_mut() {
        if report.get("status").and_then(Value::as_str) != Some("open") {
            continue;
        }
        let Some(submission_id) = report.get("submission_id").and_then(Value::as_str) else {
            continue;
        };
        let Some(submission) = submissions.get(submission_id) else {
            continue;
        };
        if submission.get("status").and_then(Value::as_str) != Some("removed") {
            continue;
        }
        report["status"] = json!("resolved");
        if report
            .get("resolution")
            .and_then(Value::as_str)
            .unwrap_or("")
            .is_empty()
        {
            report["resolution"] = submission.get("review_note").cloned().unwrap_or(json!(""));
        }
        if report
            .get("resolved_by")
            .and_then(Value::as_str)
            .unwrap_or("")
            .is_empty()
        {
            report["resolved_by"] = submission.get("reviewed_by").cloned().unwrap_or(json!(""));
        }
        if report
            .get("resolved_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .is_empty()
        {
            report["resolved_at"] = json!("now");
        }
    }
}

fn load_snapshot(client: &mut Client) -> Result<Option<Value>, String> {
    let rows = client
        .query(
            "select value from platform_secrets where key = $1",
            &[&HOST_STATE_KEY],
        )
        .map_err(|err| err.to_string())?;
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let raw: String = row.get("value");
    serde_json::from_str(&raw)
        .map(Some)
        .map_err(|err| err.to_string())
}

fn rows_by_id(client: &mut Client, sql: &str, key: &str) -> Result<Value, String> {
    let rows = client.query(sql, &[]).map_err(|err| err.to_string())?;
    let mut out = Map::new();
    for row in rows {
        let value = row_json(&row);
        if let Some(id) = value.get(key).and_then(Value::as_str) {
            out.insert(id.to_string(), value);
        } else if let Some(id) = value.get(key) {
            if !id.is_null() {
                out.insert(id.to_string().trim_matches('"').to_string(), value);
            }
        }
    }
    Ok(Value::Object(out))
}

fn catalog(client: &mut Client) -> Result<Value, String> {
    let rows = client
        .query(
            "select item_key as key, title, fingerprint from catalog_fingerprints",
            &[],
        )
        .map_err(|err| err.to_string())?;
    let mut out = Map::new();
    for row in rows {
        let key: String = row.get("key");
        out.insert(
            key.clone(),
            json!({
                "key": key,
                "title": row.get::<_, String>("title"),
                "fingerprint": row.get::<_, Value>("fingerprint"),
            }),
        );
    }
    Ok(Value::Object(out))
}

fn social_accounts(client: &mut Client) -> Result<Value, String> {
    let rows = client
        .query("select * from social_accounts", &[])
        .map_err(|err| err.to_string())?;
    let mut out = Map::new();
    for row in rows {
        let platform: String = row.get("platform");
        out.insert(platform, row_json(&row));
    }
    Ok(Value::Object(out))
}

fn posts(client: &mut Client) -> Result<Value, String> {
    let rows = client
        .query("select * from social_posts", &[])
        .map_err(|err| err.to_string())?;
    let mut out = Map::new();
    for row in rows {
        let platform: String = row.get("platform");
        let external: String = row.get("external_id");
        out.insert(format!("{platform}:{external}"), row_json(&row));
    }
    Ok(Value::Object(out))
}

fn secrets(client: &mut Client) -> Result<Value, String> {
    let rows = client
        .query("select key, value, updated_at from platform_secrets", &[])
        .map_err(|err| err.to_string())?;
    let mut out = Map::new();
    for row in rows {
        let key: String = row.get("key");
        if key == HOST_STATE_KEY {
            continue;
        }
        out.insert(
            key,
            json!({
                "value": row.get::<_, String>("value"),
            }),
        );
    }
    Ok(Value::Object(out))
}

/// The host's own collections, which have no table. The rest of the state is in
/// tables, so this snapshot leaves it out.
const SNAPSHOT_MAPS: [&str; 4] = ["objects", "entitlements", "installed", "receipts"];

/// Any number that no other user of this database locks.
const SAVE_LOCK: i64 = 0x656e_6564_6900;

/// Another host changed the same submission after this one read it.
pub const CHANGED_ELSEWHERE: &str = "This changed while it was being saved. Try again.";

/// Save what differs between `before`, the state this host read, and `after`.
/// Other hosts write to the same tables, so a row that only they know of stays.
pub fn save_state(client: &mut Client, before: &Value, after: &Value) -> Result<(), String> {
    client
        .batch_execute("begin")
        .map_err(|err| err.to_string())?;
    match save_state_in_transaction(client, before, after) {
        Ok(()) => client
            .batch_execute("commit")
            .map_err(|err| err.to_string()),
        Err(err) => {
            let _ = client.batch_execute("rollback");
            Err(err)
        }
    }
}

/// The rows of `after` that are new or different, and the ids that are gone.
fn changes<'a>(
    before: &'a Value,
    after: &'a Value,
    name: &str,
) -> (Vec<(&'a String, &'a Value)>, Vec<&'a String>) {
    let Some(rows) = after.get(name).and_then(Value::as_object) else {
        return (Vec::new(), Vec::new());
    };
    let known = before.get(name).and_then(Value::as_object);
    let changed = rows
        .iter()
        .filter(|(id, row)| known.and_then(|known| known.get(*id)) != Some(row))
        .collect();
    let gone = known
        .into_iter()
        .flat_map(Map::keys)
        .filter(|id| !rows.contains_key(*id))
        .collect();
    (changed, gone)
}

fn delete_rows(client: &mut Client, sql: &str, ids: Vec<&String>) -> Result<(), String> {
    if ids.is_empty() {
        return Ok(());
    }
    client
        .execute(sql, &[&ids])
        .map(|_| ())
        .map_err(|err| err.to_string())
}

fn save_state_in_transaction(
    client: &mut Client,
    before: &Value,
    after: &Value,
) -> Result<(), String> {
    client
        .execute("select pg_advisory_xact_lock($1)", &[&SAVE_LOCK])
        .map_err(|err| err.to_string())?;
    let (rows, gone) = changes(before, after, "submissions");
    for (id, row) in rows {
        upsert_submission(client, id, before["submissions"].get(id), row)?;
    }
    delete_rows(
        client,
        "delete from shop_submissions where id::text = any($1::text[])",
        gone,
    )?;
    let (rows, gone) = changes(before, after, "checks");
    for (id, row) in rows {
        upsert_check(client, id, row)?;
    }
    delete_rows(
        client,
        "delete from shop_checks where submission_id::text = any($1::text[])",
        gone,
    )?;
    insert_events(client, before, after)?;
    save_reports(client, before, after)?;
    let (rows, gone) = changes(before, after, "posts");
    for (_, post) in rows {
        upsert_post(client, post)?;
    }
    delete_rows(
        client,
        "delete from social_posts where (platform || ':' || external_id) = any($1::text[])",
        gone,
    )?;
    for (key, token) in changes(before, after, "tokens").0 {
        if key == HOST_STATE_KEY {
            continue;
        }
        if let Some(value) = token.get("value").and_then(Value::as_str) {
            put_secret(client, key, value)?;
        }
    }
    for (platform, account) in changes(before, after, "social_accounts").0 {
        let text = |name: &str| account.get(name).and_then(Value::as_str).unwrap_or("");
        client
            .execute(
                "update social_accounts set source_id = coalesce(nullif($2, ''), source_id),
                   last_error = $3,
                   last_synced_at = coalesce(nullif($4, '')::timestamptz, last_synced_at)
                 where platform = $1",
                &[
                    &platform,
                    &text("source_id"),
                    &text("last_error"),
                    &text("last_synced_at"),
                ],
            )
            .map_err(|err| err.to_string())?;
    }
    save_snapshot(client, before, after)
}

fn put_secret(client: &mut Client, key: &str, value: &str) -> Result<(), String> {
    client
        .execute(
            "insert into platform_secrets (key, value) values ($1, $2)
             on conflict (key) do update set value = excluded.value, updated_at = now()",
            &[&key, &value],
        )
        .map(|_| ())
        .map_err(|err| err.to_string())
}

/// Events are only ever added, so the new ones are those past the old count.
fn insert_events(client: &mut Client, before: &Value, after: &Value) -> Result<(), String> {
    let events = |state: &'_ Value| state.get("events").and_then(Value::as_array).cloned();
    let known = events(before).map_or(0, |rows| rows.len());
    for event in events(after).unwrap_or_default().iter().skip(known) {
        let text = |name: &str| event.get(name).and_then(Value::as_str).unwrap_or("");
        client
            .execute(
                "insert into shop_events (submission_id, actor_id, action, note)
                 values ($1::uuid, $2, $3, $4)",
                &[
                    &uuid_param(text("submission_id"))?,
                    &text("actor_id"),
                    &text("action"),
                    &text("note"),
                ],
            )
            .map_err(|err| err.to_string())?;
    }
    Ok(())
}

/// Players and admins write reports through the Data API, so the table is read
/// again here, and only this host's own changes are laid over it.
fn save_reports(client: &mut Client, before: &Value, after: &Value) -> Result<(), String> {
    let live = load_reports(client)?;
    let mut next = json!({ "reports": live, "submissions": after.get("submissions") });
    for (id, row) in changes(before, after, "reports").0 {
        next["reports"][id] = row.clone();
    }
    resolve_reports_for_removed_listings(&mut next);
    for (id, row) in changes(&json!({ "reports": live }), &next, "reports").0 {
        upsert_report(client, id, row)?;
    }
    Ok(())
}

fn save_snapshot(client: &mut Client, before: &Value, after: &Value) -> Result<(), String> {
    let stored = load_snapshot(client)?.unwrap_or_else(|| json!({}));
    let mut next = Map::new();
    for name in SNAPSHOT_MAPS {
        let mut rows = stored
            .get(name)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let (changed, gone) = changes(before, after, name);
        for (id, row) in changed {
            rows.insert(id.clone(), row.clone());
        }
        for id in gone {
            rows.remove(id);
        }
        next.insert(name.into(), Value::Object(rows));
    }
    let next = Value::Object(next);
    if next == stored {
        return Ok(());
    }
    put_secret(client, HOST_STATE_KEY, &next.to_string())
}

pub fn merge_loaded_state(live: &Value, loaded: &Value) -> Value {
    let mut next = if live.is_object() {
        live.clone()
    } else {
        json!({})
    };
    let Some(object) = loaded.as_object() else {
        return next;
    };
    for (key, value) in object {
        if key == "accounts" {
            if !next["accounts"].is_object() {
                next["accounts"] = json!({});
            }
            if let Some(accounts) = value.as_object() {
                for (id, account) in accounts {
                    next["accounts"][id] = account.clone();
                }
            }
            continue;
        }
        if value.is_null() {
            continue;
        }
        if let (Some(existing), Some(incoming)) =
            (next.get(key).and_then(Value::as_object), value.as_object())
        {
            if incoming.is_empty() && !existing.is_empty() {
                continue;
            }
        }
        next[key] = value.clone();
    }
    next
}

fn uuid_param(id: &str) -> Result<Uuid, String> {
    Uuid::parse_str(id).map_err(|err| err.to_string())
}

fn upsert_submission(
    client: &mut Client,
    id: &str,
    known: Option<&Value>,
    row: &Value,
) -> Result<(), String> {
    // A submission this host has not seen can only be a new draft.
    let status_before = known
        .and_then(|row| row.get("status"))
        .and_then(Value::as_str)
        .unwrap_or("draft");
    let id = uuid_param(id)?;
    let owner = row.get("owner_id").and_then(Value::as_str).unwrap_or("");
    let owner_name = row.get("owner_name").and_then(Value::as_str).unwrap_or("");
    let kind = row
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("scenario");
    let item_id = row.get("item_id").and_then(Value::as_str).unwrap_or("");
    let title = row.get("title").and_then(Value::as_str).unwrap_or("");
    let summary = row.get("summary").and_then(Value::as_str).unwrap_or("");
    let credits = row.get("credits").cloned().unwrap_or(json!({}));
    let declarations = row.get("declarations").cloned().unwrap_or(json!({}));
    let price = row.get("price_minor").and_then(Value::as_i64).unwrap_or(0) as i32;
    let currency = row
        .get("price_currency")
        .and_then(Value::as_str)
        .unwrap_or("USD");
    let version = row.get("version").and_then(Value::as_i64).unwrap_or(1) as i32;
    let status = row.get("status").and_then(Value::as_str).unwrap_or("draft");
    let risk = row.get("risk").and_then(Value::as_str).unwrap_or("");
    let package_key = row.get("package_key").and_then(Value::as_str).unwrap_or("");
    let sha = row
        .get("package_sha256")
        .and_then(Value::as_str)
        .unwrap_or("");
    let bytes = row
        .get("package_bytes")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let cover = row.get("cover_key").and_then(Value::as_str).unwrap_or("");
    let files = row.get("files").cloned().unwrap_or(json!([]));
    let note = row.get("review_note").and_then(Value::as_str).unwrap_or("");
    let text = |name: &str| row.get(name).and_then(Value::as_str).unwrap_or("");
    let saved = client
        .execute(
            "insert into shop_submissions (
                id, owner_id, owner_name, kind, item_id, title, summary, credits, declarations,
                version, status, risk, package_key, package_sha256, package_bytes, cover_key, files, review_note,
                reviewed_by, reviewed_at, submitted_at, approved_at, price_minor, price_currency
             ) values (
                $1::uuid, $2, $3, $4, $5, $6, $7, $8, $9,
                $10, $11, $12, $13, $14, $15, $16, $17, $18,
                nullif($19, ''), nullif($20, '')::timestamptz, nullif($21, '')::timestamptz,
                nullif($22, '')::timestamptz, $24, $25
             )
             on conflict (id) do update set
                owner_id = excluded.owner_id, owner_name = excluded.owner_name, kind = excluded.kind,
                item_id = excluded.item_id, title = excluded.title, summary = excluded.summary,
                credits = excluded.credits, declarations = excluded.declarations, version = excluded.version,
                status = excluded.status, risk = excluded.risk, package_key = excluded.package_key,
                package_sha256 = excluded.package_sha256, package_bytes = excluded.package_bytes,
                cover_key = excluded.cover_key, files = excluded.files, review_note = excluded.review_note,
                reviewed_by = excluded.reviewed_by, reviewed_at = excluded.reviewed_at,
                submitted_at = excluded.submitted_at, approved_at = excluded.approved_at,
                price_minor = excluded.price_minor, price_currency = excluded.price_currency, updated_at = now()
             where shop_submissions.status = $23",
            &[
                &id,
                &owner,
                &owner_name,
                &kind,
                &item_id,
                &title,
                &summary,
                &credits,
                &declarations,
                &version,
                &status,
                &risk,
                &package_key,
                &sha,
                &bytes,
                &cover,
                &files,
                &note,
                &text("reviewed_by"),
                &text("reviewed_at"),
                &text("submitted_at"),
                &text("approved_at"),
                &status_before,
                &price,
                &currency,
            ],
        )
        .map_err(|err| err.to_string())?;
    if saved == 0 {
        return Err(CHANGED_ELSEWHERE.into());
    }
    Ok(())
}

fn upsert_check(client: &mut Client, id: &str, row: &Value) -> Result<(), String> {
    let flags = row.get("flags").cloned().unwrap_or(json!([]));
    let duplicates = row.get("duplicates").cloned().unwrap_or(json!([]));
    let ai = row.get("ai").cloned().unwrap_or(json!({}));
    let seller = row.get("seller").cloned().unwrap_or(json!({}));
    let fingerprint = row.get("fingerprint").cloned().unwrap_or(json!({}));
    let submission = uuid_param(
        row.get("submission_id")
            .and_then(Value::as_str)
            .unwrap_or(id),
    )?;
    client
        .execute(
            "insert into shop_checks (submission_id, flags, duplicates, ai, seller, fingerprint)
             values ($1::uuid, $2, $3, $4, $5, $6)
             on conflict (submission_id) do update set
               flags = excluded.flags, duplicates = excluded.duplicates, ai = excluded.ai,
               seller = excluded.seller, fingerprint = excluded.fingerprint, ran_at = now()",
            &[&submission, &flags, &duplicates, &ai, &seller, &fingerprint],
        )
        .map_err(|err| err.to_string())?;
    Ok(())
}

fn upsert_report(client: &mut Client, id: &str, row: &Value) -> Result<(), String> {
    let submission = row
        .get("submission_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    if submission.is_empty() {
        return Ok(());
    }
    let id = uuid_param(id)?;
    let submission = uuid_param(submission)?;
    let reporter = row.get("reporter_id").and_then(Value::as_str).unwrap_or("");
    let reason = row.get("reason").and_then(Value::as_str).unwrap_or("other");
    let details = row.get("details").and_then(Value::as_str).unwrap_or("");
    let status = row.get("status").and_then(Value::as_str).unwrap_or("open");
    let resolution = row.get("resolution").and_then(Value::as_str).unwrap_or("");
    let resolved_by = row.get("resolved_by").and_then(Value::as_str).unwrap_or("");
    let resolved_at = row.get("resolved_at").and_then(Value::as_str).unwrap_or("");
    let resolved_at = if resolved_at.is_empty() || resolved_at == "now" {
        String::new()
    } else {
        timestamptz_literal(resolved_at)
    };
    client
        .execute(
            "insert into shop_reports (id, submission_id, reporter_id, reason, details, status, resolution, resolved_by, resolved_at)
             values ($1::uuid, $2::uuid, $3, $4, $5, $6, $7, nullif($8, ''),
               case when $6 in ('resolved', 'dismissed') then coalesce(nullif($9, '')::timestamptz, now()) else null end)
             on conflict (id) do update set
               status = excluded.status, resolution = excluded.resolution, details = excluded.details,
               resolved_by = excluded.resolved_by,
               resolved_at = case
                 when excluded.status not in ('resolved', 'dismissed') then null
                 when shop_reports.resolved_at is not null then shop_reports.resolved_at
                 else excluded.resolved_at
               end",
            &[
                &id,
                &submission,
                &reporter,
                &reason,
                &details,
                &status,
                &resolution,
                &resolved_by,
                &resolved_at,
            ],
        )
        .map_err(|err| err.to_string())?;
    Ok(())
}

fn upsert_post(client: &mut Client, post: &Value) -> Result<(), String> {
    let platform = post.get("platform").and_then(Value::as_str).unwrap_or("");
    let external = post
        .get("external_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    if platform.is_empty() || external.is_empty() {
        return Ok(());
    }
    let author = post.get("author").and_then(Value::as_str).unwrap_or("");
    let text = post.get("text").and_then(Value::as_str).unwrap_or("");
    let url = post.get("url").and_then(Value::as_str).unwrap_or("");
    let media = post.get("media_url").and_then(Value::as_str).unwrap_or("");
    let posted = timestamptz_literal(
        post.get("posted_at")
            .and_then(Value::as_str)
            .unwrap_or("1970-01-01T00:00:00Z"),
    );
    client
        .execute(
            "insert into social_posts (platform, external_id, author, text, url, media_url, posted_at)
             values ($1, $2, $3, $4, $5, $6, $7::text::timestamptz)
             on conflict (platform, external_id) do update set
               author = excluded.author, text = excluded.text, url = excluded.url,
               media_url = excluded.media_url, posted_at = excluded.posted_at, updated_at = now()",
            &[&platform, &external, &author, &text, &url, &media, &posted],
        )
        .map_err(|err| err.to_string())?;
    Ok(())
}

fn timestamptz_literal(value: &str) -> String {
    if value.chars().all(|ch| ch.is_ascii_digit()) {
        if let Ok(secs) = value.parse::<i64>() {
            return stamp_iso_secs(secs);
        }
    }
    value.to_string()
}

fn stamp_iso(stamp: std::time::SystemTime) -> String {
    let secs = stamp
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    stamp_iso_secs(secs)
}

fn stamp_iso_secs(secs: i64) -> String {
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let (year, month, day) = civil_from_days(days);
    let hour = tod / 3600;
    let min = (tod % 3600) / 60;
    let sec = tod % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}.000Z")
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m, d)
}

pub fn row_json(row: &postgres::Row) -> Value {
    let mut out = Map::new();
    for (i, column) in row.columns().iter().enumerate() {
        let name = column.name().to_string();
        let value = if let Ok(v) = row.try_get::<_, Option<String>>(i) {
            v.map(Value::String).unwrap_or(Value::Null)
        } else if let Ok(v) = row.try_get::<_, Option<uuid::Uuid>>(i) {
            v.map(|id| Value::String(id.to_string()))
                .unwrap_or(Value::Null)
        } else if let Ok(v) = row.try_get::<_, Option<bool>>(i) {
            v.map(Value::Bool).unwrap_or(Value::Null)
        } else if let Ok(v) = row.try_get::<_, Option<i32>>(i) {
            v.map(|n| json!(n)).unwrap_or(Value::Null)
        } else if let Ok(v) = row.try_get::<_, Option<i64>>(i) {
            v.map(|n| json!(n)).unwrap_or(Value::Null)
        } else if let Ok(v) = row.try_get::<_, Option<Value>>(i) {
            v.unwrap_or(Value::Null)
        } else if let Ok(v) = row.try_get::<_, Option<std::time::SystemTime>>(i) {
            v.map(|stamp| Value::String(stamp_iso(stamp)))
                .unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        out.insert(name, value);
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neon_urls_require_tls() {
        assert!(tls_required(
            "postgresql://enedi:secret@ep-example.neon.tech/neondb"
        ));
        assert!(tls_required(
            "postgresql://enedi:secret@db.example/neondb?sslmode=require"
        ));
        assert!(!tls_required(
            "postgresql://ubuntu@localhost/postgres?sslmode=disable"
        ));
        assert!(tls_required("postgresql://enedi:secret@db.example/neondb"));
        assert!(tls_required(
            "postgresql://enedi:secret@db.example/neondb?sslmode=prefer"
        ));
    }

    #[test]
    fn a_local_url_without_sslmode_still_connects() {
        let Some((url, _)) = crate::platform::test_database::open("neon") else {
            return;
        };
        let url = url.replace("&sslmode=disable", "");
        connect(&url).expect("a local Postgres URL must still connect when TLS is preferred");
    }

    #[test]
    fn a_partial_database_snapshot_does_not_drop_live_keys() {
        let live = json!({
            "entitlements": {"buyer-1:fog-chapel": {"item": "fog-chapel"}},
            "installed": {"fog-chapel": {"sha256": "abc"}},
            "receipts": {"tick-1": {"ok": true}},
            "objects": {"cover.png": "YQ=="},
            "checks": {"sub-1": {"flags": []}},
            "reports": {"rep-1": {"status": "open"}},
            "accounts": {"seller-1": {"admin": false}}
        });
        let loaded = json!({
            "submissions": {},
            "posts": {},
            "tokens": {},
            "social_accounts": {},
            "accounts": {"seller-1": {"admin": true, "name": "Ada"}}
        });
        let merged = merge_loaded_state(&live, &loaded);
        assert_eq!(
            merged["entitlements"]["buyer-1:fog-chapel"]["item"],
            "fog-chapel"
        );
        assert_eq!(merged["installed"]["fog-chapel"]["sha256"], "abc");
        assert_eq!(merged["receipts"]["tick-1"]["ok"], true);
        assert_eq!(merged["objects"]["cover.png"], "YQ==");
        assert_eq!(merged["checks"]["sub-1"]["flags"], json!([]));
        assert_eq!(merged["reports"]["rep-1"]["status"], "open");
        assert_eq!(merged["accounts"]["seller-1"]["admin"], true);
    }

    #[test]
    fn uuid_columns_reload_as_text() {
        let Some(mut client) = local_client() else {
            return;
        };
        client
            .batch_execute(
                "create temp table uuid_probe (id uuid primary key, title text);
                 insert into uuid_probe (id, title)
                 values ('aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee', 'Fog chapel');",
            )
            .expect("uuid probe table");
        let rows = client
            .query("select * from uuid_probe", &[])
            .expect("uuid probe rows");
        let value = row_json(&rows[0]);
        assert_eq!(value["id"], "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee");
        assert_eq!(value["title"], "Fog chapel");
    }

    fn local_client() -> Option<Client> {
        Some(crate::platform::test_database::open("neon")?.1)
    }

    fn db_guard() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|err| err.into_inner())
    }

    #[test]
    fn a_snapshot_query_error_is_not_an_empty_store() {
        let Some(mut client) = local_client() else {
            return;
        };
        client.batch_execute("begin").expect("begin");
        let _ = client.batch_execute("select 1/0");
        let loaded = load_snapshot(&mut client);
        let _ = client.batch_execute("rollback");
        assert!(
            loaded.is_err(),
            "a failed snapshot query must not look like a missing snapshot: {loaded:?}"
        );
    }

    #[test]
    fn a_rolled_back_save_does_not_reload_a_rejected_submission() {
        let _guard = db_guard();
        let Some(mut client) = local_client() else {
            return;
        };
        client
            .batch_execute(
                "create table if not exists shop_submissions (
                    id uuid primary key,
                    owner_id text not null,
                    owner_name text not null default '',
                    kind text not null,
                    item_id text not null,
                    title text not null,
                    summary text not null default '',
                    credits jsonb not null default '{}',
                    declarations jsonb not null default '{}',
                    version integer not null default 1,
                    status text not null default 'draft',
                    risk text not null default '',
                    package_key text not null default '',
                    package_sha256 text not null default '',
                    package_bytes bigint not null default 0,
                    cover_key text not null default '',
                    files jsonb not null default '[]',
                    review_note text not null default '',
                    updated_at timestamptz not null default now()
                 );
                 create table if not exists shop_checks (
                    submission_id uuid primary key,
                    flags jsonb not null default '[]',
                    duplicates jsonb not null default '[]',
                    ai jsonb not null default '{}',
                    seller jsonb not null default '{}',
                    fingerprint jsonb not null default '{}',
                    ran_at timestamptz not null default now()
                 );
                 create table if not exists shop_reports (
                    id uuid primary key,
                    submission_id uuid,
                    reporter_id text,
                    reason text,
                    details text,
                    status text,
                    resolution text,
                    resolved_by text,
                    resolved_at timestamptz
                 );
                 create table if not exists social_posts (
                    id uuid primary key default gen_random_uuid(),
                    platform text not null,
                    external_id text not null,
                    author text not null default '',
                    text text not null default '',
                    url text not null default '',
                    media_url text not null default '',
                    posted_at timestamptz not null default now(),
                    updated_at timestamptz not null default now(),
                    unique (platform, external_id)
                 );
                 create table if not exists platform_secrets (
                    key text primary key,
                    value text not null,
                    updated_at timestamptz not null default now()
                 );
                 create table if not exists social_accounts (
                    platform text primary key,
                    source_id text,
                    last_error text,
                    last_synced_at timestamptz
                 );
                 create table if not exists catalog_fingerprints (
                    item_key text primary key,
                    title text,
                    fingerprint jsonb
                 );
                 alter table shop_submissions add column if not exists price_minor integer not null default 0;
                 alter table shop_submissions add column if not exists price_currency text not null default 'USD';
                 alter table shop_submissions add column if not exists reviewed_by text;
                 alter table shop_submissions add column if not exists reviewed_at timestamptz;
                 alter table shop_submissions add column if not exists submitted_at timestamptz;
                 alter table shop_submissions add column if not exists approved_at timestamptz;
                 create table if not exists shop_events (
                    id bigint generated always as identity primary key,
                    submission_id uuid not null,
                    actor_id text not null default '',
                    action text not null,
                    note text not null default ''
                 );
                 alter table shop_reports add column if not exists resolved_by text;
                 alter table shop_reports add column if not exists resolved_at timestamptz;",
            )
            .expect("shop tables");
        client
            .batch_execute(
                "delete from shop_submissions where id = 'aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee';
                 delete from social_posts where platform = 'discord' and external_id = 'rejected';",
            )
            .expect("clear leftover rejected rows");
        let previous = load_state(&mut client).unwrap_or_else(|_| {
            json!({
                "submissions": {},
                "checks": {},
                "reports": {},
                "posts": {},
                "tokens": {},
                "social_accounts": {}
            })
        });
        let mut rejected = previous.clone();
        if !rejected["submissions"].is_object() {
            rejected["submissions"] = json!({});
        }
        if !rejected["posts"].is_object() {
            rejected["posts"] = json!({});
        }
        rejected["submissions"]["aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"] = json!({
            "owner_id": "seller-1",
            "owner_name": "Ada",
            "kind": "scenario",
            "item_id": "fog-chapel",
            "title": "Fog chapel",
            "status": "draft"
        });
        rejected["posts"]["discord:rejected"] = json!({
            "platform": "discord",
            "external_id": "rejected",
            "text": "no"
        });
        save_state(&mut client, &previous, &rejected).expect("partial save");
        save_state(&mut client, &rejected, &previous).expect("rollback save");
        let loaded = load_state(&mut client).expect("reload");
        assert!(
            loaded["submissions"]
                .get("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee")
                .is_none(),
            "a rejected submission must not return on the next load: {loaded}"
        );
        assert!(
            loaded["posts"].get("discord:rejected").is_none(),
            "a rejected post must not return on the next load: {loaded}"
        );
        let _ = client.batch_execute(
            "delete from shop_submissions where id = 'aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee';
             delete from social_posts where platform = 'discord' and external_id = 'rejected';",
        );
    }

    fn ensure_shop_tables(client: &mut Client) {
        client
            .batch_execute(
                "create table if not exists shop_submissions (
                    id uuid primary key,
                    owner_id text not null,
                    owner_name text not null default '',
                    kind text not null,
                    item_id text not null,
                    title text not null,
                    summary text not null default '',
                    credits jsonb not null default '{}',
                    declarations jsonb not null default '{}',
                    version integer not null default 1,
                    status text not null default 'draft',
                    risk text not null default '',
                    package_key text not null default '',
                    package_sha256 text not null default '',
                    package_bytes bigint not null default 0,
                    cover_key text not null default '',
                    files jsonb not null default '[]',
                    review_note text not null default '',
                    updated_at timestamptz not null default now()
                 );
                 create table if not exists shop_checks (
                    submission_id uuid primary key,
                    flags jsonb not null default '[]',
                    duplicates jsonb not null default '[]',
                    ai jsonb not null default '{}',
                    seller jsonb not null default '{}',
                    fingerprint jsonb not null default '{}',
                    ran_at timestamptz not null default now()
                 );
                 create table if not exists shop_reports (
                    id uuid primary key,
                    submission_id uuid,
                    reporter_id text,
                    reason text,
                    details text,
                    status text,
                    resolution text,
                    resolved_by text,
                    resolved_at timestamptz
                 );
                 create table if not exists social_posts (
                    id uuid primary key default gen_random_uuid(),
                    platform text not null,
                    external_id text not null,
                    author text not null default '',
                    text text not null default '',
                    url text not null default '',
                    media_url text not null default '',
                    posted_at timestamptz not null default now(),
                    updated_at timestamptz not null default now(),
                    unique (platform, external_id)
                 );
                 create table if not exists platform_secrets (
                    key text primary key,
                    value text not null,
                    updated_at timestamptz not null default now()
                 );
                 create table if not exists social_accounts (
                    platform text primary key,
                    source_id text,
                    last_error text,
                    last_synced_at timestamptz
                 );
                 create table if not exists catalog_fingerprints (
                    item_key text primary key,
                    title text,
                    fingerprint jsonb
                 );",
            )
            .expect("shop tables");
        client
            .batch_execute(
                "alter table shop_submissions add column if not exists price_minor integer not null default 0;
                 alter table shop_submissions add column if not exists price_currency text not null default 'USD';
                 alter table shop_submissions add column if not exists reviewed_by text;
                 alter table shop_submissions add column if not exists reviewed_at timestamptz;
                 alter table shop_submissions add column if not exists submitted_at timestamptz;
                 alter table shop_submissions add column if not exists approved_at timestamptz;
                 create table if not exists shop_events (
                    id bigint generated always as identity primary key,
                    submission_id uuid not null,
                    actor_id text not null default '',
                    action text not null,
                    note text not null default ''
                 );
                 alter table shop_reports add column if not exists resolved_by text;
                 alter table shop_reports add column if not exists resolved_at timestamptz;",
            )
            .expect("report audit columns");
    }

    #[test]
    fn a_player_report_survives_the_next_host_save() {
        let _guard = db_guard();
        let Some(mut client) = local_client() else {
            return;
        };
        ensure_shop_tables(&mut client);
        client
            .batch_execute(
                "delete from shop_reports where id = 'bbbbbbbb-cccc-dddd-eeee-ffffffffffff';
                 delete from shop_submissions where id = 'aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee';
                 insert into shop_submissions (id, owner_id, kind, item_id, title, status)
                 values ('aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee', 'seller-1', 'scenario', 'fog-chapel', 'Fog chapel', 'approved');
                 insert into shop_reports (id, submission_id, reporter_id, reason, details, status, resolution)
                 values ('bbbbbbbb-cccc-dddd-eeee-ffffffffffff', 'aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee', 'player-1', 'other', 'spam', 'open', '');",
            )
            .expect("player report");
        let before = load_state(&mut client).expect("load before stale save");
        let mut stale = before.clone();
        stale["reports"] = json!({});
        save_state(&mut client, &before, &stale).expect("host save");
        let rows = client
            .query(
                "select id::text as id from shop_reports where id = 'bbbbbbbb-cccc-dddd-eeee-ffffffffffff'",
                &[],
            )
            .expect("report row");
        let loaded = load_state(&mut client).expect("reload");
        let _ = client.batch_execute(
            "delete from shop_reports where id = 'bbbbbbbb-cccc-dddd-eeee-ffffffffffff';
             delete from shop_submissions where id = 'aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee';",
        );
        assert!(
            !rows.is_empty(),
            "a player report inserted through the Data API must survive the next host save"
        );
        assert!(
            loaded["reports"]
                .get("bbbbbbbb-cccc-dddd-eeee-ffffffffffff")
                .is_some(),
            "the next load must still see the player report: {loaded}"
        );
    }

    #[test]
    fn removing_a_listing_resolves_a_report_the_host_never_loaded() {
        let _guard = db_guard();
        let Some(mut client) = local_client() else {
            return;
        };
        ensure_shop_tables(&mut client);
        client
            .batch_execute(
                "delete from shop_reports where id = 'dddddddd-eeee-ffff-0000-111111111111';
                 delete from shop_submissions where id = 'cccccccc-dddd-eeee-ffff-000000000002';
                 insert into shop_submissions (id, owner_id, kind, item_id, title, status)
                 values ('cccccccc-dddd-eeee-ffff-000000000002', 'seller-1', 'scenario', 'fog-chapel', 'Fog chapel', 'approved');
                 insert into shop_reports (id, submission_id, reporter_id, reason, details, status, resolution)
                 values ('dddddddd-eeee-ffff-0000-111111111111', 'cccccccc-dddd-eeee-ffff-000000000002', 'player-1', 'other', 'spam', 'open', '');",
            )
            .expect("unseen report");
        let before = load_state(&mut client).expect("load before removal");
        let mut stale = before.clone();
        stale["reports"] = json!({});
        stale["submissions"]["cccccccc-dddd-eeee-ffff-000000000002"]["status"] = json!("removed");
        stale["submissions"]["cccccccc-dddd-eeee-ffff-000000000002"]["review_note"] =
            json!("Taken down.");
        stale["submissions"]["cccccccc-dddd-eeee-ffff-000000000002"]["reviewed_by"] =
            json!("admin-1");
        save_state(&mut client, &before, &stale).expect("remove listing");
        let rows = client
            .query(
                "select status, resolution, resolved_by, resolved_at is not null as has_resolved_at
                 from shop_reports where id = 'dddddddd-eeee-ffff-0000-111111111111'",
                &[],
            )
            .expect("report row");
        let loaded = load_state(&mut client).expect("reload");
        let _ = client.batch_execute(
            "delete from shop_reports where id = 'dddddddd-eeee-ffff-0000-111111111111';
             delete from shop_submissions where id = 'cccccccc-dddd-eeee-ffff-000000000002';",
        );
        assert_eq!(rows.len(), 1, "the unseen report must stay in the table");
        let status: String = rows[0].get("status");
        let resolution: String = rows[0].get("resolution");
        let resolved_by: Option<String> = rows[0].get("resolved_by");
        let has_resolved_at: bool = rows[0].get("has_resolved_at");
        assert_eq!(
            status, "resolved",
            "listing removal must resolve a report filed after the last load"
        );
        assert_eq!(resolution, "Taken down.");
        assert_eq!(resolved_by.as_deref(), Some("admin-1"));
        assert!(
            has_resolved_at,
            "listing removal must persist resolved_at on a report the host never loaded"
        );
        assert_eq!(
            loaded["reports"]["dddddddd-eeee-ffff-0000-111111111111"]["status"],
            "resolved"
        );
        assert_eq!(
            loaded["reports"]["dddddddd-eeee-ffff-0000-111111111111"]["resolved_by"],
            "admin-1"
        );
        assert!(
            loaded["reports"]["dddddddd-eeee-ffff-0000-111111111111"]["resolved_at"]
                .as_str()
                .is_some_and(|value| !value.is_empty()),
            "reload must keep the resolution time: {loaded}"
        );
    }

    #[test]
    fn a_failed_removal_does_not_leave_an_unseen_report_resolved() {
        let _guard = db_guard();
        let Some(mut client) = local_client() else {
            return;
        };
        ensure_shop_tables(&mut client);
        client
            .batch_execute(
                "delete from shop_reports where id = 'eeeeeeee-ffff-0000-1111-222222222222';
                 delete from shop_submissions where id = 'cccccccc-dddd-eeee-ffff-000000000003';
                 insert into shop_submissions (id, owner_id, kind, item_id, title, status)
                 values ('cccccccc-dddd-eeee-ffff-000000000003', 'seller-1', 'scenario', 'fog-chapel', 'Fog chapel', 'approved');
                 insert into shop_reports (id, submission_id, reporter_id, reason, details, status, resolution)
                 values ('eeeeeeee-ffff-0000-1111-222222222222', 'cccccccc-dddd-eeee-ffff-000000000003', 'player-1', 'other', 'spam', 'open', '');",
            )
            .expect("unseen report");
        let previous = load_state(&mut client).expect("previous state");
        let mut removal = previous.clone();
        removal["reports"] = json!({});
        removal["submissions"]["cccccccc-dddd-eeee-ffff-000000000003"]["status"] = json!("removed");
        removal["submissions"]["cccccccc-dddd-eeee-ffff-000000000003"]["review_note"] =
            json!("Taken down.");
        removal["submissions"]["cccccccc-dddd-eeee-ffff-000000000003"]["reviewed_by"] =
            json!("admin-1");
        client
            .batch_execute("alter table platform_secrets rename to platform_secrets_hidden")
            .expect("hide snapshot table");
        let saved = save_state(&mut client, &previous, &removal);
        let _ =
            client.batch_execute("alter table platform_secrets_hidden rename to platform_secrets");
        let rolled = save_state(&mut client, &previous, &previous);
        let listing = client
            .query(
                "select status from shop_submissions where id = 'cccccccc-dddd-eeee-ffff-000000000003'",
                &[],
            )
            .expect("listing row");
        let report = client
            .query(
                "select status from shop_reports where id = 'eeeeeeee-ffff-0000-1111-222222222222'",
                &[],
            )
            .expect("report row");
        let _ = client.batch_execute(
            "delete from shop_reports where id = 'eeeeeeee-ffff-0000-1111-222222222222';
             delete from shop_submissions where id = 'cccccccc-dddd-eeee-ffff-000000000003';",
        );
        assert!(
            saved.is_err(),
            "hiding the snapshot table must fail the removal save: {saved:?}"
        );
        assert!(
            rolled.is_ok(),
            "rollback save must restore the previous snapshot: {rolled:?}"
        );
        let listing_status: String = listing[0].get("status");
        let report_status: String = report[0].get("status");
        assert_eq!(listing_status, "approved");
        assert_eq!(
            report_status, "open",
            "a failed removal must not leave an unseen report resolved"
        );
    }

    #[test]
    fn a_later_save_keeps_the_first_resolution_time() {
        let _guard = db_guard();
        let Some(mut client) = local_client() else {
            return;
        };
        ensure_shop_tables(&mut client);
        client
            .batch_execute(
                "delete from shop_reports where id = 'ffffffff-0000-1111-2222-333333333333';
                 delete from shop_submissions where id = 'cccccccc-dddd-eeee-ffff-000000000004';
                 insert into shop_submissions (id, owner_id, kind, item_id, title, status)
                 values ('cccccccc-dddd-eeee-ffff-000000000004', 'seller-1', 'scenario', 'fog-chapel', 'Fog chapel', 'removed');
                 insert into shop_reports (id, submission_id, reporter_id, reason, details, status, resolution)
                 values ('ffffffff-0000-1111-2222-333333333333', 'cccccccc-dddd-eeee-ffff-000000000004', 'player-1', 'other', 'spam', 'open', '');",
            )
            .expect("open report");
        let before = load_state(&mut client).expect("load before removal");
        let mut removal = before.clone();
        removal["reports"]["ffffffff-0000-1111-2222-333333333333"]["status"] = json!("resolved");
        removal["reports"]["ffffffff-0000-1111-2222-333333333333"]["resolution"] =
            json!("Taken down.");
        removal["reports"]["ffffffff-0000-1111-2222-333333333333"]["resolved_by"] =
            json!("admin-1");
        removal["reports"]["ffffffff-0000-1111-2222-333333333333"]
            .as_object_mut()
            .unwrap()
            .remove("resolved_at");
        save_state(&mut client, &before, &removal).expect("first resolution save");
        let first = client
            .query(
                "select resolved_at::text as resolved_at from shop_reports where id = 'ffffffff-0000-1111-2222-333333333333'",
                &[],
            )
            .expect("first resolution time");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        save_state(&mut client, &before, &removal).expect("later save without resolved_at");
        let later = client
            .query(
                "select resolved_at::text as resolved_at from shop_reports where id = 'ffffffff-0000-1111-2222-333333333333'",
                &[],
            )
            .expect("later resolution time");
        let _ = client.batch_execute(
            "delete from shop_reports where id = 'ffffffff-0000-1111-2222-333333333333';
             delete from shop_submissions where id = 'cccccccc-dddd-eeee-ffff-000000000004';",
        );
        let first_at: String = first[0].get("resolved_at");
        let later_at: String = later[0].get("resolved_at");
        assert!(
            !first_at.is_empty(),
            "the first resolution save must store resolved_at"
        );
        assert_eq!(
            later_at, first_at,
            "a later save must keep the first resolution time"
        );
    }

    #[test]
    fn a_failed_table_read_is_not_an_empty_shop() {
        let _guard = db_guard();
        let Some(mut client) = local_client() else {
            return;
        };
        ensure_shop_tables(&mut client);
        client
            .batch_execute(
                "insert into shop_submissions (id, owner_id, kind, item_id, title, status)
                 values ('cccccccc-dddd-eeee-ffff-000000000001', 'seller-1', 'scenario', 'fog-chapel', 'Fog chapel', 'draft')
                 on conflict (id) do nothing;",
            )
            .expect("live submission");
        client.batch_execute("begin").expect("begin");
        client
            .batch_execute("alter table shop_submissions rename to shop_submissions_hidden")
            .expect("hide submissions");
        let loaded = load_state(&mut client);
        let _ = client.batch_execute("rollback");
        let still = client
            .query(
                "select id::text as id from shop_submissions where id = 'cccccccc-dddd-eeee-ffff-000000000001'",
                &[],
            )
            .expect("submission row");
        let empty_previous = json!({});
        save_state(&mut client, &json!({}), &empty_previous).expect("save without table maps");
        let after_empty = client
            .query(
                "select id::text as id from shop_submissions where id = 'cccccccc-dddd-eeee-ffff-000000000001'",
                &[],
            )
            .expect("submission after empty save");
        let _ = client.batch_execute(
            "delete from shop_submissions where id = 'cccccccc-dddd-eeee-ffff-000000000001';",
        );
        assert!(
            loaded.is_err(),
            "a failed submissions query must not look like an empty shop: {loaded:?}"
        );
        assert!(
            !still.is_empty(),
            "hiding the table for the failed read must not drop the live row"
        );
        assert!(
            !after_empty.is_empty(),
            "a save whose previous maps were never loaded must not delete live submissions"
        );
    }

    #[test]
    fn timestamp_columns_reload_as_iso() {
        let Some(mut client) = local_client() else {
            return;
        };
        client
            .batch_execute(
                "create temp table ts_probe (posted_at timestamptz);
                 insert into ts_probe (posted_at) values ('2026-11-30T12:00:00Z');",
            )
            .expect("timestamp probe table");
        let rows = client
            .query("select * from ts_probe", &[])
            .expect("timestamp probe rows");
        let value = row_json(&rows[0]);
        let posted = value["posted_at"].as_str().unwrap_or("");
        assert!(
            posted.starts_with("2026-11-30T12:00:00"),
            "reloaded posted_at must stay an ISO timestamp, got {posted}"
        );
        assert!(
            posted.ends_with('Z') || posted.contains('+') || posted.contains("-00"),
            "{posted}"
        );
        assert!(
            posted.parse::<u64>().is_err(),
            "epoch seconds are not a timestamptz literal: {posted}"
        );
    }

    fn draft(owner: &str) -> Value {
        json!({"owner_id": owner, "kind": "scenario", "item_id": "x", "title": "X", "status": "draft"})
    }

    #[test]
    fn an_install_recorded_by_the_other_shop_host_counts_here() {
        let _guard = db_guard();
        let Some(mut client) = local_client() else {
            return;
        };
        let id = "20000000-0000-0000-0000-000000000001";
        client
            .batch_execute(&format!(
                "insert into shop_submissions (id, owner_id, kind, item_id, title, status)
                 values ('{id}', 'seller-3', 'ruleset', 'tide', 'Tide', 'superseded');
                 insert into shop_events (submission_id, actor_id, action)
                 values ('{id}', 'buyer-3', 'installed')"
            ))
            .unwrap();
        let state = load_state(&mut client).unwrap();
        client
            .batch_execute(&format!("delete from shop_submissions where id = '{id}'"))
            .unwrap();
        let held = &state["entitlements"][format!("buyer-3:{id}")];
        assert_eq!(held["owned"], true, "{state}");
        assert_eq!(held["submission_id"], id);
    }

    #[test]
    fn two_hosts_keep_each_others_rows_and_do_not_undo_each_other() {
        let _guard = db_guard();
        let Some(mut client) = local_client() else {
            return;
        };
        ensure_shop_tables(&mut client);
        let (one, two) = (
            "10000000-0000-0000-0000-000000000001",
            "10000000-0000-0000-0000-000000000002",
        );
        let clear = format!(
            "delete from shop_events where submission_id in ('{one}', '{two}');
             delete from shop_submissions where id in ('{one}', '{two}')"
        );
        client.batch_execute(&clear).unwrap();
        let start = load_state(&mut client).unwrap();

        let mut second = start.clone();
        second["submissions"][two] = draft("seller-2");
        second["receipts"]["second"] = json!({"ok": true});
        save_state(&mut client, &start, &second).unwrap();
        // The first host has not read the second one's work.
        let mut first = start.clone();
        first["submissions"][one] = draft("seller-1");
        first["receipts"]["first"] = json!({"ok": true});
        first["events"] = json!([{"submission_id": one, "actor_id": "seller-1", "action": "submitted", "note": "v1"}]);
        save_state(&mut client, &start, &first).unwrap();
        let both = load_state(&mut client).unwrap();

        let set = |status: &str| {
            let mut next = both.clone();
            next["submissions"][one]["status"] = json!(status);
            next
        };
        let mut withdrawn = set("withdrawn");
        withdrawn["submissions"][one]["submitted_at"] = json!("2026-12-28T10:00:00.000Z");
        let done = save_state(&mut client, &both, &withdrawn);
        let late = save_state(&mut client, &both, &set("pending"));
        let end = load_state(&mut client).unwrap();
        let events: i64 = client
            .query_one(
                &format!("select count(*) from shop_events where submission_id = '{one}'"),
                &[],
            )
            .unwrap()
            .get(0);
        client.batch_execute(&clear).unwrap();

        assert!(both["submissions"].get(two).is_some(), "{both}");
        assert_eq!(both["receipts"]["first"]["ok"], true);
        assert_eq!(both["receipts"]["second"]["ok"], true);
        assert_eq!(done, Ok(()));
        assert_eq!(late, Err(CHANGED_ELSEWHERE.to_string()));
        assert_eq!(end["submissions"][one]["status"], "withdrawn");
        assert_eq!(
            end["submissions"][one]["submitted_at"],
            "2026-12-28T10:00:00.000Z"
        );
        assert_eq!(events, 1);
    }
}
