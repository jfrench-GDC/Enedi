//! Live HTTP for JWKS, social networks and AI review.
//!
//! Test providers still inject recorded feeds. When `live` is set, this module
//! fetches the same URLs the Node social-sync sources already use. Secrets stay
//! out of logs.

use std::time::Duration;

use serde_json::{json, Value};

use super::social::{
    channel_id_from_page, parse_bluesky, parse_discord, parse_instagram, parse_tiktok, parse_x,
    parse_youtube, SyncSkip,
};

const LIMIT: usize = 20;
const TIMEOUT: Duration = Duration::from_secs(15);

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(TIMEOUT)
        .user_agent("EnediSocialSync/1.0")
        .build()
}

fn host_of(url: &str) -> &str {
    url.split('/').nth(2).unwrap_or(url)
}

/// Transport errors from ureq include the request URL. Instagram puts the
/// long-lived token in that query string, and the message is stored in
/// `social_accounts.last_error`, which anonymous Data API roles can read.
fn transport_failed(url: &str, err: ureq::Error) -> String {
    let host = host_of(url);
    match err {
        ureq::Error::Transport(transport) => format!("{host}: {}", transport.kind()),
        other => format!("{host}: {}", other.to_string().replace(url, host)),
    }
}

pub fn get_json(url: &str, headers: &[(&str, &str)]) -> Result<Value, String> {
    let mut request = agent().get(url);
    for (name, value) in headers {
        request = request.set(name, value);
    }
    match request.call() {
        Ok(response) => {
            let text = response.into_string().map_err(|err| err.to_string())?;
            if text.is_empty() {
                Ok(json!({}))
            } else {
                serde_json::from_str(&text).map_err(|err| err.to_string())
            }
        }
        Err(ureq::Error::Status(code, response)) => {
            let host = host_of(url);
            let text = response.into_string().unwrap_or_default();
            Err(format!(
                "{host} {code}: {}",
                text.chars().take(200).collect::<String>()
            ))
        }
        Err(err) => Err(transport_failed(url, err)),
    }
}

pub fn get_text(url: &str) -> Result<String, String> {
    match agent().get(url).call() {
        Ok(response) => response.into_string().map_err(|err| err.to_string()),
        Err(ureq::Error::Status(code, _)) => {
            let host = host_of(url);
            Err(format!("{host} {code}"))
        }
        Err(err) => Err(transport_failed(url, err)),
    }
}

pub fn post_form(url: &str, body: &str) -> Result<Value, String> {
    match agent()
        .post(url)
        .set("content-type", "application/x-www-form-urlencoded")
        .send_string(body)
    {
        Ok(response) => {
            let text = response.into_string().map_err(|err| err.to_string())?;
            serde_json::from_str(&text).map_err(|err| err.to_string())
        }
        Err(ureq::Error::Status(code, response)) => {
            let text = response.into_string().unwrap_or_default();
            Err(format!(
                "{code}: {}",
                text.chars().take(200).collect::<String>()
            ))
        }
        Err(err) => Err(transport_failed(url, err)),
    }
}

pub fn post_json(url: &str, headers: &[(&str, &str)], body: &Value) -> Result<Value, String> {
    let mut request = agent().post(url).set("content-type", "application/json");
    for (name, value) in headers {
        request = request.set(name, value);
    }
    match request.send_string(&body.to_string()) {
        Ok(response) => {
            let text = response.into_string().map_err(|err| err.to_string())?;
            serde_json::from_str(&text).map_err(|err| err.to_string())
        }
        Err(ureq::Error::Status(code, response)) => {
            let text = response.into_string().unwrap_or_default();
            Err(format!(
                "{code}: {}",
                text.chars().take(200).collect::<String>()
            ))
        }
        Err(err) => Err(transport_failed(url, err)),
    }
}

/// The AI reviewer's answer, in the shape the shop's checks read. A failure is
/// kept as words for the moderator, since a review can go on without it.
pub fn ask_reviewer(base: &str, key: &str, model: &str, messages: &Value) -> Value {
    let url = format!("{}/v1/chat/completions", base.trim_end_matches('/'));
    let sent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(90))
        .build()
        .post(&url)
        .set("content-type", "application/json")
        .set("authorization", &format!("Bearer {key}"))
        .send_string(
            &json!({
                "model": model,
                "messages": messages,
                "response_format": {"type": "json_object"},
            })
            .to_string(),
        );
    let words = match sent {
        Ok(response) => response
            .into_string()
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .map(|reply| reply["choices"][0]["message"]["content"].clone())
            .ok_or_else(|| "The AI reviewer's answer could not be read.".to_string()),
        Err(ureq::Error::Status(code, _)) => Err(format!("The AI reviewer answered {code}.")),
        Err(err) => Err(transport_failed(&url, err)),
    };
    match words {
        Ok(reply) => json!({"model": model, "reply": reply}),
        Err(message) => json!({"error": message}),
    }
}

pub fn fetch_jwks(url: &str) -> Result<Value, String> {
    get_json(url, &[])
}

fn endpoint(providers: &Value, name: &str, fallback: &str) -> String {
    providers
        .get("endpoints")
        .and_then(|e| e.get(name))
        .and_then(Value::as_str)
        .unwrap_or(fallback)
        .to_string()
}

fn secret<'a>(providers: &'a Value, name: &str) -> &'a str {
    providers
        .get("secrets")
        .and_then(|s| s.get(name))
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn bare(handle: &str) -> String {
    handle.trim().trim_start_matches('@').to_string()
}

pub fn live_fetch(
    platform: &str,
    account: &Value,
    providers: &Value,
) -> Result<(Vec<Value>, Value), SyncSkip> {
    let handle = account.get("handle").and_then(Value::as_str).unwrap_or("");
    let source_id = account
        .get("source_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    match platform {
        "bluesky" => {
            let actor = if source_id.is_empty() {
                bare(handle)
            } else {
                source_id.to_string()
            };
            if actor.is_empty() {
                return Err(SyncSkip(
                    "Set the Bluesky handle (e.g. enedi.bsky.social).".into(),
                ));
            }
            let base = endpoint(
                providers,
                "bluesky",
                "https://public.api.bsky.app/xrpc/app.bsky.feed.getAuthorFeed",
            );
            let url = format!(
                "{base}?actor={}&limit={LIMIT}&filter=posts_no_replies",
                urlencoding(&actor)
            );
            let payload = get_json(&url, &[]).map_err(SyncSkip)?;
            Ok((parse_bluesky(&payload, &actor), json!({})))
        }
        "youtube" => {
            let mut learned = json!({});
            let channel = if source_id.is_empty() {
                let handle = bare(handle);
                if handle.is_empty() {
                    return Err(SyncSkip(
                        "Set the YouTube handle (e.g. @enedi) or channel id (UC…).".into(),
                    ));
                }
                let page = endpoint(
                    providers,
                    "youtube_page",
                    &format!("https://www.youtube.com/@{}", urlencoding(&handle)),
                );
                let html = get_text(&page).map_err(SyncSkip)?;
                let found = channel_id_from_page(&html);
                if found.is_empty() {
                    return Err(SyncSkip(format!(
                        "Could not find the channel id for @{handle}; paste the UC… id instead."
                    )));
                }
                learned = json!({"source_id": found.clone()});
                found
            } else {
                source_id.to_string()
            };
            let feed = endpoint(
                providers,
                "youtube",
                &format!("https://www.youtube.com/feeds/videos.xml?channel_id={channel}"),
            );
            let xml = get_text(&feed).map_err(SyncSkip)?;
            Ok((parse_youtube(&xml), learned))
        }
        "x" => {
            let token = secret(providers, "X_BEARER_TOKEN");
            if token.is_empty() {
                return Err(SyncSkip(
                    "Add X_BEARER_TOKEN to the socialsync function.".into(),
                ));
            }
            if bare(handle).is_empty() && source_id.is_empty() {
                return Err(SyncSkip("Set the X handle.".into()));
            }
            let auth = format!("Bearer {token}");
            let mut id = source_id.to_string();
            let mut learned = json!({});
            if id.is_empty() {
                let url = endpoint(
                    providers,
                    "x_user",
                    &format!(
                        "https://api.x.com/2/users/by/username/{}",
                        urlencoding(&bare(handle))
                    ),
                );
                let user = get_json(&url, &[("authorization", &auth)]).map_err(SyncSkip)?;
                id = user
                    .get("data")
                    .and_then(|d| d.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if id.is_empty() {
                    return Err(SyncSkip(format!("X user @{} not found.", bare(handle))));
                }
                learned = json!({"source_id": id.clone()});
            }
            let url = endpoint(
                providers,
                "x",
                &format!(
                    "https://api.x.com/2/users/{id}/tweets?max_results={LIMIT}&exclude=replies,retweets&tweet.fields=created_at"
                ),
            );
            let payload = get_json(&url, &[("authorization", &auth)]).map_err(SyncSkip)?;
            Ok((parse_x(&payload, &bare(handle)), learned))
        }
        "discord" => {
            let token = secret(providers, "DISCORD_BOT_TOKEN");
            if token.is_empty() {
                return Err(SyncSkip(
                    "Add DISCORD_BOT_TOKEN to the socialsync function.".into(),
                ));
            }
            if source_id.is_empty() {
                return Err(SyncSkip("Set the Discord channel id to mirror.".into()));
            }
            let auth = format!("Bot {token}");
            let meta_url = endpoint(
                providers,
                "discord_channel",
                &format!("https://discord.com/api/v10/channels/{source_id}"),
            );
            let messages_url = endpoint(
                providers,
                "discord",
                &format!("https://discord.com/api/v10/channels/{source_id}/messages?limit={LIMIT}"),
            );
            let meta = get_json(&meta_url, &[("authorization", &auth)]).map_err(SyncSkip)?;
            let messages =
                get_json(&messages_url, &[("authorization", &auth)]).map_err(SyncSkip)?;
            let guild = meta
                .get("guild_id")
                .and_then(Value::as_str)
                .unwrap_or("@me");
            Ok((parse_discord(&messages, guild, source_id), json!({})))
        }
        "instagram" => {
            let stored = providers
                .get("tokens")
                .and_then(|t| t.get("instagram_token"))
                .and_then(|t| t.get("value"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let mut token = if stored.is_empty() {
                secret(providers, "INSTAGRAM_TOKEN").to_string()
            } else {
                stored.to_string()
            };
            if token.is_empty() {
                return Err(SyncSkip(
                    "Add INSTAGRAM_TOKEN (long-lived) to the socialsync function.".into(),
                ));
            }
            let refresh = endpoint(
                providers,
                "instagram_refresh",
                &format!(
                    "https://graph.instagram.com/refresh_access_token?grant_type=ig_refresh_token&access_token={}",
                    urlencoding(&token)
                ),
            );
            if let Ok(fresh) = get_json(&refresh, &[]) {
                if let Some(next) = fresh.get("access_token").and_then(Value::as_str) {
                    token = next.to_string();
                }
            }
            let user = if source_id.is_empty() {
                "me"
            } else {
                source_id
            };
            let media = endpoint(
                providers,
                "instagram",
                &format!(
                    "https://graph.instagram.com/{user}/media?fields=id,caption,media_type,media_url,thumbnail_url,permalink,timestamp,username&limit={LIMIT}&access_token={}",
                    urlencoding(&token)
                ),
            );
            let payload = get_json(&media, &[]).map_err(SyncSkip)?;
            Ok((parse_instagram(&payload), json!({"instagram_token": token})))
        }
        "tiktok" => {
            let key = secret(providers, "TIKTOK_CLIENT_KEY");
            let client_secret = secret(providers, "TIKTOK_CLIENT_SECRET");
            let refresh = providers
                .get("tokens")
                .and_then(|t| t.get("tiktok_refresh_token"))
                .and_then(|t| t.get("value"))
                .and_then(Value::as_str)
                .or_else(|| {
                    let value = secret(providers, "TIKTOK_REFRESH_TOKEN");
                    (!value.is_empty()).then_some(value)
                })
                .unwrap_or("");
            if key.is_empty() || client_secret.is_empty() || refresh.is_empty() {
                return Err(SyncSkip(
                    "Add TIKTOK_CLIENT_KEY, TIKTOK_CLIENT_SECRET and TIKTOK_REFRESH_TOKEN to the socialsync function.".into(),
                ));
            }
            let token_url = endpoint(
                providers,
                "tiktok_token",
                "https://open.tiktokapis.com/v2/oauth/token/",
            );
            let grant = post_form(
                &token_url,
                &format!(
                    "client_key={}&client_secret={}&grant_type=refresh_token&refresh_token={}",
                    urlencoding(key),
                    urlencoding(client_secret),
                    urlencoding(refresh)
                ),
            )
            .map_err(SyncSkip)?;
            let access = grant
                .get("access_token")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    SyncSkip(format!(
                        "TikTok token refresh failed: {}",
                        grant
                            .get("error_description")
                            .or_else(|| grant.get("error"))
                            .and_then(Value::as_str)
                            .unwrap_or("no token")
                    ))
                })?;
            let mut learned = json!({});
            if let Some(next) = grant.get("refresh_token").and_then(Value::as_str) {
                if next != refresh {
                    learned["tiktok_refresh_token"] = json!(next);
                }
            }
            let list = endpoint(
                providers,
                "tiktok",
                "https://open.tiktokapis.com/v2/video/list/?fields=id,title,video_description,create_time,cover_image_url,share_url",
            );
            let auth = format!("Bearer {access}");
            let payload = post_json(
                &list,
                &[("authorization", &auth)],
                &json!({"max_count": LIMIT}),
            )
            .map_err(SyncSkip)?;
            Ok((parse_tiktok(&payload, &bare(handle)), learned))
        }
        other => Err(SyncSkip(format!("Unknown platform {other}."))),
    }
}

fn urlencoding(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_errors_omit_query_tokens() {
        let token = "ig-live-secret-token-do-not-leak";
        let url = format!("http://127.0.0.1:1/me/media?fields=id&access_token={token}");
        let err = get_json(&url, &[]).unwrap_err();
        assert!(!err.contains(token), "{err}");
        assert!(!err.contains("access_token="), "{err}");
        assert!(!err.contains(&url), "{err}");
    }
}
