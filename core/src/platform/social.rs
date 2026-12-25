//! Social-sync parsers and fetch planning. Parsers match
//! `platform/functions/socialsync/sources.mjs`. Fetch uses injected test
//! providers. When `live` is set, `fetch` calls the same URLs those sources use.

use serde_json::{json, Value};

const LIMIT: usize = 20;

#[derive(Debug)]
pub struct SyncSkip(pub String);

fn clip(text: &str, n: usize) -> String {
    let s = text.trim();
    if s.chars().count() > n {
        let mut out: String = s.chars().take(n.saturating_sub(1)).collect();
        out.push('…');
        out
    } else {
        s.to_string()
    }
}

fn iso(value: &str) -> String {
    if let Some(stamp) = parse_iso(value) {
        return stamp;
    }
    now_iso()
}

fn now_iso() -> String {
    let ms = {
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0)
        }
        #[cfg(target_arch = "wasm32")]
        {
            0i64
        }
    };
    unix_iso_ms(ms)
}

fn parse_iso(value: &str) -> Option<String> {
    if value.is_empty() {
        return None;
    }
    if let Ok(number) = value.parse::<i64>() {
        let ms = if number > 10_000_000_000 {
            number
        } else {
            number * 1000
        };
        return Some(unix_iso_ms(ms));
    }
    let date = value.get(..10)?;
    let mut parts = date.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    let rest = value.get(10..).unwrap_or("");
    let rest = rest.strip_prefix('T').or_else(|| rest.strip_prefix(' '))?;
    let (time, offset_ms) = split_offset(rest)?;
    let mut time_parts = time.split(':');
    let hour: i64 = time_parts.next()?.parse().ok()?;
    let minute: i64 = time_parts.next().unwrap_or("0").parse().ok()?;
    let second_text = time_parts.next().unwrap_or("0");
    let (second, milli) = if let Some((whole, frac)) = second_text.split_once('.') {
        let mut frac = frac
            .chars()
            .filter(|c| c.is_ascii_digit())
            .collect::<String>();
        while frac.len() < 3 {
            frac.push('0');
        }
        (whole.parse::<i64>().ok()?, frac[..3].parse::<i64>().ok()?)
    } else {
        (second_text.parse::<i64>().ok()?, 0)
    };
    let days = days_from_civil(year, month, day);
    let ms = (((days * 24 + hour) * 60 + minute) * 60 + second) * 1000 + milli - offset_ms;
    Some(unix_iso_ms(ms))
}

fn split_offset(rest: &str) -> Option<(&str, i64)> {
    if let Some(time) = rest.strip_suffix('Z') {
        return Some((time, 0));
    }
    let at = rest.rfind(['+', '-']).filter(|at| *at > 0)?;
    let sign = if rest.as_bytes()[at] == b'+' { 1 } else { -1 };
    let zone = &rest[at + 1..];
    let digits: String = zone.chars().filter(|c| c.is_ascii_digit()).collect();
    let (hour, minute): (i64, i64) = if digits.len() >= 4 {
        (digits[..2].parse().ok()?, digits[2..4].parse().ok()?)
    } else if let Some((hour, minute)) = zone.split_once(':') {
        (hour.parse().ok()?, minute.parse().ok()?)
    } else {
        (zone.parse().ok()?, 0)
    };
    Some((&rest[..at], sign * (hour * 60 + minute) * 60 * 1000))
}

fn unix_iso_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let milli = ms.rem_euclid(1000);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let (year, month, day) = civil_from_days(days);
    let hour = tod / 3600;
    let min = (tod % 3600) / 60;
    let sec = tod % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}.{milli:03}Z")
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn unix_iso(secs: i64) -> String {
    // Tests compare exact ISO strings from fixtures; unix conversion is only
    // used for TikTok create_time seconds.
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

fn bare(handle: &str) -> String {
    handle.trim().trim_start_matches('@').to_string()
}

pub fn parse_bluesky(payload: &Value, handle: &str) -> Vec<Value> {
    payload
        .get("feed")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|item| item.get("reason").is_none())
        .filter_map(|item| {
            let post = item.get("post")?;
            let uri = post.get("uri").and_then(Value::as_str).unwrap_or("");
            if uri.is_empty() {
                return None;
            }
            let rkey = uri.rsplit('/').next().unwrap_or("");
            let author = post.get("author").cloned().unwrap_or(json!({}));
            let record = post.get("record").cloned().unwrap_or(json!({}));
            let embed = post.get("embed").cloned().unwrap_or(json!({}));
            let images = embed
                .get("images")
                .or_else(|| embed.get("media").and_then(|m| m.get("images")))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let thumb = images
                .first()
                .and_then(|img| img.get("thumb"))
                .and_then(Value::as_str)
                .or_else(|| {
                    embed
                        .get("external")
                        .and_then(|e| e.get("thumb"))
                        .and_then(Value::as_str)
                })
                .unwrap_or("");
            let handle_used = author
                .get("handle")
                .and_then(Value::as_str)
                .unwrap_or(handle);
            Some(json!({
                "external_id": uri,
                "author": author.get("displayName").and_then(Value::as_str)
                    .or_else(|| author.get("handle").and_then(Value::as_str))
                    .unwrap_or(handle),
                "text": clip(record.get("text").and_then(Value::as_str).unwrap_or(""), 2000),
                "url": format!("https://bsky.app/profile/{handle_used}/post/{rkey}"),
                "media_url": thumb,
                "posted_at": iso(record.get("createdAt").and_then(Value::as_str)
                    .or_else(|| post.get("indexedAt").and_then(Value::as_str))
                    .unwrap_or("")),
            }))
        })
        .collect()
}

fn xml_text(block: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let Some(start) = block.find(&open) else {
        return String::new();
    };
    let rest = &block[start..];
    let Some(gt) = rest.find('>') else {
        return String::new();
    };
    let after = &rest[gt + 1..];
    let Some(end) = after.find(&close) else {
        return String::new();
    };
    decode_xml(
        after[..end]
            .trim()
            .trim_start_matches("<![CDATA[")
            .trim_end_matches("]]>"),
    )
}

fn xml_attr(block: &str, tag: &str, attr: &str) -> String {
    let open = format!("<{tag}");
    let Some(start) = block.find(&open) else {
        return String::new();
    };
    let rest = &block[start..];
    let Some(gt) = rest.find('>') else {
        return String::new();
    };
    let tag_src = &rest[..gt];
    let needle = format!("{attr}=\"");
    let Some(at) = tag_src.find(&needle) else {
        return String::new();
    };
    let after = &tag_src[at + needle.len()..];
    let Some(end) = after.find('"') else {
        return String::new();
    };
    decode_xml(&after[..end])
}

fn decode_xml(s: &str) -> String {
    let named = s
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'");
    let mut out = String::new();
    let mut rest = named.as_str();
    while let Some(at) = rest.find("&#") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        if let Some(end) = after.find(';') {
            if after[..end].chars().all(|c| c.is_ascii_digit()) {
                if let Ok(code) = after[..end].parse::<u32>() {
                    if let Some(ch) = char::from_u32(code) {
                        out.push(ch);
                        rest = &after[end + 1..];
                        continue;
                    }
                }
            }
        }
        out.push_str("&#");
        rest = after;
    }
    out.push_str(rest);
    out.replace("&amp;", "&")
}

pub fn parse_youtube(xml: &str) -> Vec<Value> {
    let author = xml_text(xml.split("<entry>").next().unwrap_or(xml), "name");
    xml.split("<entry>")
        .skip(1)
        .take(LIMIT)
        .filter_map(|entry| {
            let id = xml_text(entry, "yt:videoId");
            if id.is_empty() {
                return None;
            }
            let title = xml_text(entry, "title");
            let description = xml_text(entry, "media:description");
            let text = if description.is_empty() {
                title.clone()
            } else {
                format!("{title}\n\n{description}")
            };
            let url = {
                let href = xml_attr(entry, "link", "href");
                if href.is_empty() {
                    format!("https://www.youtube.com/watch?v={id}")
                } else {
                    href
                }
            };
            Some(json!({
                "external_id": id,
                "author": author,
                "text": clip(&text, 600),
                "url": url,
                "media_url": xml_attr(entry, "media:thumbnail", "url"),
                "posted_at": iso(&xml_text(entry, "published")),
            }))
        })
        .collect()
}

pub fn channel_id_from_page(html: &str) -> String {
    for marker in [
        "https://www.youtube.com/channel/",
        "\"externalId\":\"",
        "\"channelId\":\"",
    ] {
        if let Some(at) = html.find(marker) {
            let rest = &html[at + marker.len()..];
            let id: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            if id.starts_with("UC") && id.len() >= 24 {
                return id.chars().take(24).collect();
            }
        }
    }
    String::new()
}

pub fn parse_x(payload: &Value, handle: &str) -> Vec<Value> {
    payload
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|tweet| {
            let id = tweet.get("id").and_then(Value::as_str)?;
            Some(json!({
                "external_id": id,
                "author": handle,
                "text": clip(tweet.get("text").and_then(Value::as_str).unwrap_or(""), 2000),
                "url": format!("https://x.com/{handle}/status/{id}"),
                "media_url": "",
                "posted_at": iso(tweet.get("created_at").and_then(Value::as_str).unwrap_or("")),
            }))
        })
        .collect()
}

pub fn parse_discord(messages: &Value, guild_id: &str, channel_id: &str) -> Vec<Value> {
    messages
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|m| matches!(m.get("type").and_then(Value::as_i64), Some(0) | Some(19)))
        .filter(|m| {
            let content = m
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let attachments = m
                .get("attachments")
                .and_then(Value::as_array)
                .map(|a| !a.is_empty())
                .unwrap_or(false);
            let embeds = m
                .get("embeds")
                .and_then(Value::as_array)
                .map(|a| !a.is_empty())
                .unwrap_or(false);
            !content.is_empty() || attachments || embeds
        })
        .map(|m| {
            let image = m
                .get("attachments")
                .and_then(Value::as_array)
                .and_then(|items| {
                    items.iter().find(|a| {
                        a.get("content_type")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .starts_with("image/")
                    })
                })
                .and_then(|a| a.get("url"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let embed = m
                .get("embeds")
                .and_then(Value::as_array)
                .and_then(|e| e.first())
                .cloned()
                .unwrap_or(json!({}));
            let media = if !image.is_empty() {
                image.to_string()
            } else {
                embed
                    .get("image")
                    .and_then(|i| i.get("url"))
                    .and_then(Value::as_str)
                    .or_else(|| {
                        embed
                            .get("thumbnail")
                            .and_then(|i| i.get("url"))
                            .and_then(Value::as_str)
                    })
                    .unwrap_or("")
                    .to_string()
            };
            let author = m.get("author").cloned().unwrap_or(json!({}));
            let text = m.get("content").and_then(Value::as_str).unwrap_or("");
            let fallback = embed
                .get("description")
                .and_then(Value::as_str)
                .or_else(|| embed.get("title").and_then(Value::as_str))
                .unwrap_or("");
            json!({
                "external_id": m.get("id").and_then(Value::as_str).unwrap_or(""),
                "author": author.get("global_name").and_then(Value::as_str)
                    .or_else(|| author.get("username").and_then(Value::as_str))
                    .unwrap_or("Discord"),
                "text": clip(if text.is_empty() { fallback } else { text }, 2000),
                "url": format!(
                    "https://discord.com/channels/{guild_id}/{channel_id}/{}",
                    m.get("id").and_then(Value::as_str).unwrap_or("")
                ),
                "media_url": media,
                "posted_at": iso(m.get("timestamp").and_then(Value::as_str).unwrap_or("")),
            })
        })
        .collect()
}

pub fn parse_instagram(payload: &Value) -> Vec<Value> {
    payload
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let video = m.get("media_type").and_then(Value::as_str) == Some("VIDEO");
            json!({
                "external_id": m.get("id").and_then(Value::as_str).unwrap_or(""),
                "author": m.get("username").and_then(Value::as_str).unwrap_or(""),
                "text": clip(m.get("caption").and_then(Value::as_str).unwrap_or(""), 2000),
                "url": m.get("permalink").and_then(Value::as_str).unwrap_or(""),
                "media_url": if video {
                    m.get("thumbnail_url").and_then(Value::as_str).unwrap_or("")
                } else {
                    m.get("media_url").and_then(Value::as_str).unwrap_or("")
                },
                "posted_at": iso(m.get("timestamp").and_then(Value::as_str).unwrap_or("")),
            })
        })
        .collect()
}

pub fn parse_tiktok(payload: &Value, handle: &str) -> Vec<Value> {
    payload
        .get("data")
        .and_then(|d| d.get("videos"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|v| {
            let created = v.get("create_time").and_then(Value::as_i64).unwrap_or(0);
            json!({
                "external_id": v.get("id").and_then(Value::as_str).unwrap_or(""),
                "author": handle,
                "text": clip(
                    v.get("title").and_then(Value::as_str)
                        .or_else(|| v.get("video_description").and_then(Value::as_str))
                        .unwrap_or(""),
                    2000
                ),
                "url": v.get("share_url").and_then(Value::as_str).unwrap_or(""),
                "media_url": v.get("cover_image_url").and_then(Value::as_str).unwrap_or(""),
                "posted_at": unix_iso(created),
            })
        })
        .collect()
}

pub fn fetch_posts(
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
    let secrets = providers.get("secrets").cloned().unwrap_or(json!({}));
    let feeds = providers.get("feeds").cloned().unwrap_or(json!({}));
    #[cfg(not(target_arch = "wasm32"))]
    if providers.get("live").and_then(Value::as_bool) == Some(true) {
        return super::fetch::live_fetch(platform, account, providers);
    }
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
            let payload = feeds.get("bluesky").cloned().unwrap_or(json!({"feed": []}));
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
                let html = feeds
                    .get("youtube_page")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let found = channel_id_from_page(html);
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
            let xml = feeds.get("youtube").and_then(Value::as_str).unwrap_or("");
            let _ = channel;
            Ok((parse_youtube(xml), learned))
        }
        "x" => {
            if secrets
                .get("X_BEARER_TOKEN")
                .and_then(Value::as_str)
                .unwrap_or("")
                .is_empty()
            {
                return Err(SyncSkip(
                    "Add X_BEARER_TOKEN to the socialsync function.".into(),
                ));
            }
            if bare(handle).is_empty() && source_id.is_empty() {
                return Err(SyncSkip("Set the X handle.".into()));
            }
            let payload = feeds.get("x").cloned().unwrap_or(json!({"data": []}));
            Ok((parse_x(&payload, &bare(handle)), json!({})))
        }
        "discord" => {
            if secrets
                .get("DISCORD_BOT_TOKEN")
                .and_then(Value::as_str)
                .unwrap_or("")
                .is_empty()
            {
                return Err(SyncSkip(
                    "Add DISCORD_BOT_TOKEN to the socialsync function.".into(),
                ));
            }
            if source_id.is_empty() {
                return Err(SyncSkip("Set the Discord channel id to mirror.".into()));
            }
            let messages = feeds.get("discord").cloned().unwrap_or(json!([]));
            let guild = feeds
                .get("discord_guild")
                .and_then(Value::as_str)
                .unwrap_or("@me");
            Ok((parse_discord(&messages, guild, source_id), json!({})))
        }
        "instagram" => {
            let token = providers
                .get("tokens")
                .and_then(|t| t.get("instagram_token"))
                .and_then(|t| t.get("value"))
                .and_then(Value::as_str)
                .or_else(|| secrets.get("INSTAGRAM_TOKEN").and_then(Value::as_str))
                .unwrap_or("");
            if token.is_empty() {
                return Err(SyncSkip(
                    "Add INSTAGRAM_TOKEN (long-lived) to the socialsync function.".into(),
                ));
            }
            let payload = feeds
                .get("instagram")
                .cloned()
                .unwrap_or(json!({"data": []}));
            Ok((parse_instagram(&payload), json!({})))
        }
        "tiktok" => {
            let key = secrets
                .get("TIKTOK_CLIENT_KEY")
                .and_then(Value::as_str)
                .unwrap_or("");
            let secret = secrets
                .get("TIKTOK_CLIENT_SECRET")
                .and_then(Value::as_str)
                .unwrap_or("");
            let refresh = providers
                .get("tokens")
                .and_then(|t| t.get("tiktok_refresh_token"))
                .and_then(|t| t.get("value"))
                .and_then(Value::as_str)
                .or_else(|| secrets.get("TIKTOK_REFRESH_TOKEN").and_then(Value::as_str))
                .unwrap_or("");
            if key.is_empty() || secret.is_empty() || refresh.is_empty() {
                return Err(SyncSkip(
                    "Add TIKTOK_CLIENT_KEY, TIKTOK_CLIENT_SECRET and TIKTOK_REFRESH_TOKEN to the socialsync function.".into(),
                ));
            }
            let payload = feeds
                .get("tiktok")
                .cloned()
                .unwrap_or(json!({"data": {"videos": []}}));
            Ok((parse_tiktok(&payload, &bare(handle)), json!({})))
        }
        other => Err(SyncSkip(format!("Unknown platform {other}."))),
    }
}
