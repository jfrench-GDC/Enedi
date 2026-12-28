//! Pure social parsers. Port of `platform/functions/socialsync/sources.mjs`.

use crate::time::{iso, now_unix_ms};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PLATFORMS: &[&str] = &["x", "bluesky", "discord", "youtube", "instagram", "tiktok"];
pub const LIMIT: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Post {
    pub external_id: String,
    pub author: String,
    pub text: String,
    pub url: String,
    pub media_url: String,
    pub posted_at: String,
}

pub fn clip(text: &str, n: usize) -> String {
    let s = text.trim();
    if s.chars().count() > n {
        let kept: String = s.chars().take(n - 1).collect();
        format!("{kept}…")
    } else {
        s.to_string()
    }
}

fn clip_default(text: &str) -> String {
    clip(text, 2000)
}

pub fn parse_bluesky(json: &Value, handle: &str) -> Vec<Post> {
    let now = now_unix_ms();
    json.get("feed")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|item| item.get("reason").is_none())
        .filter_map(|item| {
            let post = item.get("post")?;
            let uri = post.get("uri").and_then(Value::as_str).unwrap_or("");
            if uri.is_empty() {
                return None;
            }
            let rkey = uri.rsplit('/').next().unwrap_or("");
            let author_handle = post
                .pointer("/author/handle")
                .and_then(Value::as_str)
                .unwrap_or(handle);
            let display = post
                .pointer("/author/displayName")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    post.pointer("/author/handle")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or(handle);
            let images = post
                .pointer("/embed/images")
                .or_else(|| post.pointer("/embed/media/images"))
                .and_then(Value::as_array);
            let thumb = images
                .and_then(|imgs| imgs.first())
                .and_then(|img| img.get("thumb"))
                .and_then(Value::as_str)
                .or_else(|| {
                    post.pointer("/embed/external/thumb")
                        .and_then(Value::as_str)
                })
                .unwrap_or("");
            let created = post
                .pointer("/record/createdAt")
                .and_then(Value::as_str)
                .or_else(|| post.get("indexedAt").and_then(Value::as_str))
                .unwrap_or("");
            Some(Post {
                external_id: uri.to_string(),
                author: display.to_string(),
                text: clip_default(
                    post.pointer("/record/text")
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                ),
                url: format!("https://bsky.app/profile/{author_handle}/post/{rkey}"),
                media_url: thumb.to_string(),
                posted_at: iso(created, now),
            })
        })
        .collect()
}

fn xml_text(block: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let Some(start) = block.find(&open) else {
        return String::new();
    };
    let after_open = &block[start..];
    let Some(gt) = after_open.find('>') else {
        return String::new();
    };
    let inner_start = start + gt + 1;
    let Some(end_rel) = block[inner_start..].find(&close) else {
        return String::new();
    };
    let inner = &block[inner_start..inner_start + end_rel];
    let inner = inner
        .strip_prefix("<![CDATA[")
        .and_then(|s| s.strip_suffix("]]>"))
        .unwrap_or(inner);
    decode_xml(inner)
}

fn xml_attr(block: &str, tag: &str, attr: &str) -> String {
    let open = format!("<{tag}");
    let Some(start) = block.find(&open) else {
        return String::new();
    };
    let after = &block[start..];
    let end = after.find('>').unwrap_or(after.len());
    let tag_src = &after[..end];
    let key = format!("{attr}=\"");
    let Some(attr_at) = tag_src.find(&key) else {
        return String::new();
    };
    let value_start = attr_at + key.len();
    let Some(value_end) = tag_src[value_start..].find('"') else {
        return String::new();
    };
    decode_xml(&tag_src[value_start..value_start + value_end])
}

fn decode_xml(s: &str) -> String {
    let mut out = s
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'");
    while let Some(start) = out.find("&#") {
        let rest = &out[start + 2..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() || !rest[digits.len()..].starts_with(';') {
            break;
        }
        let n: u32 = digits.parse().unwrap_or(0);
        let ch = char::from_u32(n).unwrap_or('\u{FFFD}');
        out.replace_range(start..start + 2 + digits.len() + 1, &ch.to_string());
    }
    out.replace("&amp;", "&")
}

pub fn parse_youtube(xml: &str) -> Vec<Post> {
    let now = now_unix_ms();
    let head = xml.split("<entry>").next().unwrap_or(xml);
    let author = xml_text(head, "name");
    xml.split("<entry>")
        .skip(1)
        .take(LIMIT)
        .filter_map(|chunk| {
            let entry = chunk.split("</entry>").next().unwrap_or(chunk);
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
            let href = xml_attr(entry, "link", "href");
            Some(Post {
                external_id: id.clone(),
                author: author.clone(),
                text: clip(&text, 600),
                url: if href.is_empty() {
                    format!("https://www.youtube.com/watch?v={id}")
                } else {
                    href
                },
                media_url: xml_attr(entry, "media:thumbnail", "url"),
                posted_at: iso(&xml_text(entry, "published"), now),
            })
        })
        .collect()
}

pub fn channel_id_from_page(html: &str) -> String {
    for marker in [
        r#"<link rel="canonical" href="https://www.youtube.com/channel/"#,
        r#""externalId":""#,
        r#""channelId":""#,
    ] {
        if let Some(at) = html.find(marker) {
            let rest = &html[at + marker.len()..];
            if rest.starts_with("UC") {
                let id: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                    .collect();
                if id.len() == 24 {
                    return id;
                }
            }
        }
    }
    String::new()
}

pub fn parse_x(json: &Value, handle: &str) -> Vec<Post> {
    let now = now_unix_ms();
    json.get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|t| {
            let id = t.get("id").and_then(Value::as_str).unwrap_or("");
            Post {
                external_id: id.to_string(),
                author: handle.to_string(),
                text: clip_default(t.get("text").and_then(Value::as_str).unwrap_or("")),
                url: format!("https://x.com/{handle}/status/{id}"),
                media_url: String::new(),
                posted_at: iso(
                    t.get("created_at").and_then(Value::as_str).unwrap_or(""),
                    now,
                ),
            }
        })
        .collect()
}

pub fn parse_discord(messages: &Value, guild_id: &str, channel_id: &str) -> Vec<Post> {
    let now = now_unix_ms();
    messages
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| {
            let ty = m.get("type").and_then(Value::as_i64).unwrap_or(-1);
            ty == 0 || ty == 19
        })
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
            let id = m.get("id").and_then(Value::as_str).unwrap_or("");
            let image = m
                .get("attachments")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find(|a| {
                    a.get("content_type")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .starts_with("image/")
                })
                .and_then(|a| a.get("url").and_then(Value::as_str));
            let embed = m
                .get("embeds")
                .and_then(Value::as_array)
                .and_then(|a| a.first());
            let media = image
                .or_else(|| embed.and_then(|e| e.pointer("/image/url").and_then(Value::as_str)))
                .or_else(|| embed.and_then(|e| e.pointer("/thumbnail/url").and_then(Value::as_str)))
                .unwrap_or("");
            let author = m
                .pointer("/author/global_name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    m.pointer("/author/username")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or("Discord");
            let text = m
                .get("content")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| embed.and_then(|e| e.get("description").and_then(Value::as_str)))
                .or_else(|| embed.and_then(|e| e.get("title").and_then(Value::as_str)))
                .unwrap_or("");
            Post {
                external_id: id.to_string(),
                author: author.to_string(),
                text: clip_default(text),
                url: format!("https://discord.com/channels/{guild_id}/{channel_id}/{id}"),
                media_url: media.to_string(),
                posted_at: iso(
                    m.get("timestamp").and_then(Value::as_str).unwrap_or(""),
                    now,
                ),
            }
        })
        .collect()
}

pub fn parse_instagram(json: &Value) -> Vec<Post> {
    let now = now_unix_ms();
    json.get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|m| {
            let video = m.get("media_type").and_then(Value::as_str) == Some("VIDEO");
            let media = if video {
                m.get("thumbnail_url").and_then(Value::as_str).unwrap_or("")
            } else {
                m.get("media_url").and_then(Value::as_str).unwrap_or("")
            };
            Post {
                external_id: m
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                author: m
                    .get("username")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                text: clip_default(m.get("caption").and_then(Value::as_str).unwrap_or("")),
                url: m
                    .get("permalink")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                media_url: media.to_string(),
                posted_at: iso(
                    m.get("timestamp").and_then(Value::as_str).unwrap_or(""),
                    now,
                ),
            }
        })
        .collect()
}

pub fn parse_tiktok(json: &Value, handle: &str) -> Vec<Post> {
    let now = now_unix_ms();
    json.pointer("/data/videos")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|v| {
            let created = v.get("create_time").and_then(Value::as_i64).unwrap_or(0) * 1000;
            let title = v
                .get("title")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| v.get("video_description").and_then(Value::as_str))
                .unwrap_or("");
            Post {
                external_id: v
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                author: handle.to_string(),
                text: clip_default(title),
                url: v
                    .get("share_url")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                media_url: v
                    .get("cover_image_url")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                posted_at: if created == 0 {
                    iso("", now)
                } else {
                    crate::time::iso_from_unix_ms(created)
                },
            }
        })
        .collect()
}

pub fn bare(handle: &str) -> String {
    handle.trim().trim_start_matches('@').to_string()
}
