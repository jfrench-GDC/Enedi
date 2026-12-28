use enedi_platform::memory::MapFetcher;
use enedi_platform::memory::MemoryTokens;
use enedi_platform::social::parse::{
    channel_id_from_page, parse_bluesky, parse_discord, parse_instagram, parse_tiktok, parse_x,
    parse_youtube,
};
use enedi_platform::social::sync::{fetch_platform, Account, MapEnv};
use serde_json::json;
use std::collections::HashMap;

#[test]
fn bluesky_keeps_own_posts_drops_reposts_links_to_the_post() {
    let posts = parse_bluesky(
        &json!({
            "feed": [
                {
                    "post": {
                        "uri": "at://did:plc:abc/app.bsky.feed.post/3kxyz",
                        "author": { "handle": "enedi.bsky.social", "displayName": "Enedi" },
                        "record": { "text": "Dicebound is live", "createdAt": "2026-12-01T10:00:00Z" },
                        "embed": { "images": [{ "thumb": "https://cdn.bsky.app/t.jpg" }] }
                    }
                },
                { "post": { "uri": "at://other/app.bsky.feed.post/1", "record": { "text": "x" } }, "reason": { "$type": "repost" } }
            ]
        }),
        "enedi.bsky.social",
    );
    assert_eq!(posts.len(), 1);
    assert_eq!(
        posts[0].url,
        "https://bsky.app/profile/enedi.bsky.social/post/3kxyz"
    );
    assert_eq!(posts[0].media_url, "https://cdn.bsky.app/t.jpg");
    assert_eq!(posts[0].author, "Enedi");
    assert_eq!(posts[0].posted_at, "2026-12-01T10:00:00.000Z");
}

#[test]
fn youtube_rss_entries_become_posts_with_thumbnails_and_decoded_titles() {
    let xml = r#"<?xml version="1.0"?><feed><author><name>Enedi</name></author>
    <entry><yt:videoId>abc123</yt:videoId><title>Dice &amp; Doom</title>
    <link rel="alternate" href="https://www.youtube.com/watch?v=abc123"/>
    <published>2026-11-30T12:00:00+00:00</published>
    <media:group><media:thumbnail url="https://i.ytimg.com/vi/abc123/hq.jpg" width="480"/>
    <media:description>Session zero</media:description></media:group></entry></feed>"#;
    let posts = parse_youtube(xml);
    let p = &posts[0];
    assert_eq!(p.external_id, "abc123");
    assert_eq!(p.author, "Enedi");
    assert_eq!(p.text, "Dice & Doom\n\nSession zero");
    assert_eq!(p.media_url, "https://i.ytimg.com/vi/abc123/hq.jpg");
    assert_eq!(p.url, "https://www.youtube.com/watch?v=abc123");
}

#[test]
fn youtube_channel_id_is_found_on_a_handle_page() {
    let html =
        r#"<link rel="canonical" href="https://www.youtube.com/channel/UCabcdefghijklmnopqrstuv">"#;
    assert_eq!(channel_id_from_page(html), "UCabcdefghijklmnopqrstuv");
    assert_eq!(channel_id_from_page("<html></html>"), "");
}

#[test]
fn x_tweets_link_to_the_status() {
    let posts = parse_x(
        &json!({ "data": [{ "id": "42", "text": "hi", "created_at": "2026-12-02T00:00:00Z" }] }),
        "enedi",
    );
    assert_eq!(posts[0].url, "https://x.com/enedi/status/42");
}

#[test]
fn discord_skips_system_messages_and_links_into_the_guild_channel() {
    let posts = parse_discord(
        &json!([
            { "id": "1", "type": 0, "content": "Patch notes", "author": { "username": "justin" }, "timestamp": "2026-12-03T00:00:00Z",
              "attachments": [{ "url": "https://cdn.discordapp.com/a.png", "content_type": "image/png" }] },
            { "id": "2", "type": 7, "content": "joined" },
            { "id": "3", "type": 0, "content": "   ", "attachments": [], "embeds": [] }
        ]),
        "G",
        "C",
    );
    assert_eq!(
        posts
            .iter()
            .map(|p| p.external_id.as_str())
            .collect::<Vec<_>>(),
        vec!["1"]
    );
    assert_eq!(posts[0].url, "https://discord.com/channels/G/C/1");
    assert_eq!(posts[0].media_url, "https://cdn.discordapp.com/a.png");
}

#[test]
fn instagram_uses_the_thumbnail_for_videos() {
    let posts = parse_instagram(&json!({
        "data": [
            { "id": "a", "caption": "pic", "media_type": "IMAGE", "media_url": "https://ig/a.jpg", "permalink": "https://instagram.com/p/a", "timestamp": "2026-12-04T00:00:00+0000" },
            { "id": "b", "media_type": "VIDEO", "media_url": "https://ig/b.mp4", "thumbnail_url": "https://ig/b.jpg", "permalink": "https://instagram.com/p/b", "timestamp": "2026-12-04T00:00:00+0000" }
        ]
    }));
    assert_eq!(posts[0].media_url, "https://ig/a.jpg");
    assert_eq!(posts[1].media_url, "https://ig/b.jpg");
}

#[test]
fn tiktok_converts_unix_seconds() {
    let posts = parse_tiktok(
        &json!({ "data": { "videos": [{ "id": "v", "title": "Roll", "create_time": 1764547200, "share_url": "https://tiktok.com/v", "cover_image_url": "https://c" }] } }),
        "enedi",
    );
    assert_eq!(posts[0].posted_at, "2025-12-01T00:00:00.000Z");
}

#[test]
fn token_gated_platforms_skip_with_an_actionable_message_when_unconfigured() {
    let account = Account {
        platform: "x".into(),
        handle: "enedi".into(),
        source_id: String::new(),
        enabled: true,
        last_error: String::new(),
    };
    let fetch = MapFetcher::new();
    let env = MapEnv(HashMap::new());
    let mut tokens = MemoryTokens::default();
    let mut remember = HashMap::new();
    for platform in ["x", "discord", "instagram", "tiktok"] {
        let mut row = account.clone();
        row.platform = platform.into();
        let err = fetch_platform(&row, &fetch, &env, &mut tokens, &mut remember, 0).unwrap_err();
        let message = err.message();
        assert!(
            message.contains("Add") || message.contains("Set"),
            "{platform}: {message}"
        );
    }
    let mut bluesky = account.clone();
    bluesky.platform = "bluesky".into();
    bluesky.handle.clear();
    let err = fetch_platform(&bluesky, &fetch, &env, &mut tokens, &mut remember, 0).unwrap_err();
    assert!(err.message().contains("Bluesky"));
}
