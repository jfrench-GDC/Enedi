//! Postgres persistence for the shop and social-sync host.
//!
//! The Node functions already read and write these tables. The Rust host uses
//! the same schema when `DATABASE_URL` is set. Secrets stay out of logs.

use postgres::{Client, NoTls};
use serde_json::{json, Map, Value};

pub fn connect(url: &str) -> Result<Client, String> {
    Client::connect(url, NoTls).map_err(|err| err.to_string())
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
    let mut state = json!({});
    state["submissions"] = rows_by_id(client, "select * from shop_submissions", "id")?;
    state["checks"] = rows_by_id(client, "select * from shop_checks", "submission_id")?;
    state["reports"] = rows_by_id(client, "select * from shop_reports", "id")?;
    state["catalog"] = catalog(client)?;
    state["social_accounts"] = social_accounts(client)?;
    state["posts"] = posts(client)?;
    state["tokens"] = secrets(client)?;
    Ok(state)
}

fn rows_by_id(client: &mut Client, sql: &str, key: &str) -> Result<Value, String> {
    let rows = client.query(sql, &[]).map_err(|err| err.to_string())?;
    let mut out = Map::new();
    for row in rows {
        let value = row_json(&row);
        if let Some(id) = value.get(key).and_then(Value::as_str) {
            out.insert(id.to_string(), value);
        } else if let Some(id) = value.get(key) {
            out.insert(id.to_string().trim_matches('"').to_string(), value);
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
        out.insert(
            key,
            json!({
                "value": row.get::<_, String>("value"),
            }),
        );
    }
    Ok(Value::Object(out))
}

pub fn save_state(client: &mut Client, state: &Value) -> Result<(), String> {
    if let Some(submissions) = state.get("submissions").and_then(Value::as_object) {
        for (id, row) in submissions {
            upsert_submission(client, id, row)?;
        }
    }
    if let Some(posts) = state.get("posts").and_then(Value::as_object) {
        for post in posts.values() {
            upsert_post(client, post)?;
        }
    }
    if let Some(tokens) = state.get("tokens").and_then(Value::as_object) {
        for (key, token) in tokens {
            if let Some(value) = token.get("value").and_then(Value::as_str) {
                client
                    .execute(
                        "insert into platform_secrets (key, value) values ($1, $2)
                         on conflict (key) do update set value = excluded.value, updated_at = now()",
                        &[&key, &value],
                    )
                    .map_err(|err| err.to_string())?;
            }
        }
    }
    if let Some(accounts) = state.get("social_accounts").and_then(Value::as_object) {
        for (platform, account) in accounts {
            let source = account
                .get("source_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let error = account
                .get("last_error")
                .and_then(Value::as_str)
                .unwrap_or("");
            client
                .execute(
                    "update social_accounts set source_id = coalesce(nullif($2, ''), source_id),
                       last_error = $3, last_synced_at = now() where platform = $1",
                    &[&platform, &source, &error],
                )
                .map_err(|err| err.to_string())?;
        }
    }
    Ok(())
}

fn upsert_submission(client: &mut Client, id: &str, row: &Value) -> Result<(), String> {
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
    client
        .execute(
            "insert into shop_submissions (
                id, owner_id, owner_name, kind, item_id, title, summary, credits, declarations,
                version, status, risk, package_key, package_sha256, package_bytes, cover_key, files, review_note
             ) values (
                $1::uuid, $2, $3, $4, $5, $6, $7, $8, $9,
                $10, $11, $12, $13, $14, $15, $16, $17, $18
             )
             on conflict (id) do update set
                owner_id = excluded.owner_id, owner_name = excluded.owner_name, kind = excluded.kind,
                item_id = excluded.item_id, title = excluded.title, summary = excluded.summary,
                credits = excluded.credits, declarations = excluded.declarations, version = excluded.version,
                status = excluded.status, risk = excluded.risk, package_key = excluded.package_key,
                package_sha256 = excluded.package_sha256, package_bytes = excluded.package_bytes,
                cover_key = excluded.cover_key, files = excluded.files, review_note = excluded.review_note,
                updated_at = now()",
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
    let posted = post
        .get("posted_at")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");
    client
        .execute(
            "insert into social_posts (platform, external_id, author, text, url, media_url, posted_at)
             values ($1, $2, $3, $4, $5, $6, $7::timestamptz)
             on conflict (platform, external_id) do update set
               author = excluded.author, text = excluded.text, url = excluded.url,
               media_url = excluded.media_url, posted_at = excluded.posted_at, updated_at = now()",
            &[&platform, &external, &author, &text, &url, &media, &posted],
        )
        .map_err(|err| err.to_string())?;
    Ok(())
}

fn row_json(row: &postgres::Row) -> Value {
    let mut out = Map::new();
    for (i, column) in row.columns().iter().enumerate() {
        let name = column.name().to_string();
        let value = if let Ok(v) = row.try_get::<_, Option<String>>(i) {
            v.map(Value::String).unwrap_or(Value::Null)
        } else if let Ok(v) = row.try_get::<_, Option<bool>>(i) {
            v.map(Value::Bool).unwrap_or(Value::Null)
        } else if let Ok(v) = row.try_get::<_, Option<i32>>(i) {
            v.map(|n| json!(n)).unwrap_or(Value::Null)
        } else if let Ok(v) = row.try_get::<_, Option<i64>>(i) {
            v.map(|n| json!(n)).unwrap_or(Value::Null)
        } else if let Ok(v) = row.try_get::<_, Option<Value>>(i) {
            v.unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        out.insert(name, value);
    }
    Value::Object(out)
}
