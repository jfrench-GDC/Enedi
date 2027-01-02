//! News: platform posts, featured scenarios, new Shop releases, and our social
//! channels, read from the Enedi platform. Platform admins edit it in place.

use rune::{El, SurfaceFit, TextEdit, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, Field, Kit, SegmentedControl, Select, SelectAppearance, Switch,
    TextArea, TextInput,
};

use crate::model::Studio;
use crate::platform::{self, Table};
use crate::shell;

const READING_W: f32 = 760.0;
const BANNER_H: f32 = 190.0;
const THUMB: f32 = 72.0;

pub fn page(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> (El, El, El) {
    let p = &s.platform;
    let editing = p.editing && p.admin;
    let mut body = col()
        .w_full()
        .max_w(READING_W)
        .min_w(0.0)
        .gap(28.0)
        .child(header(s, k));

    if !p.note.is_empty() {
        body = body.child(note(k, &p.note).key("news-note"));
    }
    match p.feed.as_ref() {
        None if p.loading => {
            body = body.child(shell::prose(k, "Loading news…").key("news-loading"))
        }
        None => {
            body = body.child(
                col()
                    .w_full()
                    .gap(10.0)
                    .key("news-empty")
                    .child(shell::prose(
                        k,
                        "News appears here when Studio can reach Enedi.",
                    ))
                    .child(
                        row().child(
                            Button::new("Try again")
                                .variant(ButtonVariant::Outline)
                                .on_press(|s: &mut Studio| s.refresh_news(true))
                                .build(k)
                                .key("news-retry"),
                        ),
                    ),
            );
        }
        Some(feed) => {
            if editing {
                body = body.child(shell::prose(
                    k,
                    "Editing. Drafts and hidden items show only to platform admins.",
                ));
            } else if feed.is_empty() {
                body = body.child(shell::prose(k, "No news yet.").key("news-none"));
            }
            body = body
                .child(posts(s, k, feed, editing, layer))
                .child(featured(s, k, feed, editing, layer))
                .child(releases(s, k, feed, editing, layer))
                .child(social(s, k, feed, editing, layer));
            if editing {
                body = body.child(channels(s, k, feed));
            }
        }
    }
    if let Some(activity) = activity(s, k) {
        body = body.child(activity);
    }

    let page = col()
        .w_full()
        .min_w(0.0)
        .padding(24.0)
        .pb(48.0)
        .pl(shell::PAGE_INSET)
        .child(body);
    (col().w(0.0), shell::scrolling(page), col().w(0.0))
}

fn header(s: &Studio, k: &Kit) -> El {
    let p = &s.platform;
    // With nothing to show yet the page itself says it is loading, so the bar stays quiet.
    let status = if p.loading && p.feed.is_none() {
        String::new()
    } else if p.loading {
        "Checking for news…".to_string()
    } else if let Some(feed) = p.feed.as_ref() {
        format!(
            "Updated {}",
            platform::ago_secs(feed.fetched_at as i64, platform::now())
        )
    } else {
        String::new()
    };
    let mut bar = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .key("news-header")
        .child(
            text(status)
                .font(k.ty.small)
                .color(shell::quiet(k))
                .grow(1.0)
                .min_w(0.0)
                .key("news-updated"),
        )
        .child(
            Button::new("Refresh")
                .variant(ButtonVariant::Outline)
                .disabled(p.loading)
                .on_press(|s: &mut Studio| s.refresh_news(true))
                .build(k)
                .key("news-refresh"),
        );
    if p.admin {
        bar = bar.child(
            Button::new(if p.editing { "Done" } else { "Edit News" })
                .variant(if p.editing {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .help("Platform admins can post and curate News")
                .on_press(|s: &mut Studio| s.toggle_news_editing())
                .build(k)
                .key("news-edit"),
        );
    }
    bar
}

fn note(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(k.ty.small)
        .color(shell::status_color(k, value))
        .wrap()
        .w_full()
        .min_w(0.0)
}

fn section(k: &Kit, title: &str, key: &str, action: Option<El>) -> El {
    let mut head = row().w_full().gap(8.0).items_center().child(
        text(title.to_owned())
            .font(shell::serif(k, 20.0))
            .color(shell::strong(k))
            .grow(1.0)
            .min_w(0.0),
    );
    if let Some(action) = action {
        head = head.child(action);
    }
    col()
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .key(key.to_string())
        .child(head)
}

fn add_button(k: &Kit, label: &str, key: &str, on: impl Fn(&mut Studio) + 'static) -> El {
    Button::new(label.to_owned())
        .variant(ButtonVariant::Outline)
        .on_press(on)
        .build(k)
        .key(key.to_string())
}

fn card(k: &Kit) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(8.0)
        .radius(2.0)
        .fill(shell::plate(k))
        .border(1.0, shell::line(k))
}

/// A small label chip. Hugs its text.
fn chip(k: &Kit, value: &str) -> El {
    row()
        .padding(3.0)
        .pl(8.0)
        .pr(8.0)
        .radius(2.0)
        .border(1.0, shell::line(k))
        .fill(shell::plate(k))
        .shrink()
        .child(
            text(value.to_owned())
                .font(k.ty.small)
                .color(shell::strong(k)),
        )
}

fn meta(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(k.ty.small)
        .color(shell::quiet(k))
}

fn picture(url: &str, width: f32) -> Option<rune::Pixels> {
    platform::image_path(url).and_then(|path| crate::pictures::open_at(&path, width))
}

fn banner(pixels: &rune::Pixels) -> El {
    el().w_full().h(BANNER_H).radius(2.0).clip_soft(0.0).child(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .pixels_fit(pixels, SurfaceFit::Fill)
            .a11y_hidden(),
    )
}

fn thumb(pixels: &rune::Pixels) -> El {
    el().size(THUMB, THUMB).radius(2.0).clip_soft(0.0).child(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .pixels_fit(pixels, SurfaceFit::Fill)
            .a11y_hidden(),
    )
}

fn draft_chip(k: &Kit, published: bool, word: &str) -> Option<El> {
    (!published).then(|| chip(k, word))
}

// ---- Platform news ----------------------------------------------------------

fn posts(s: &Studio, k: &Kit, feed: &platform::Feed, editing: bool, layer: &mut Vec<El>) -> El {
    let p = &s.platform;
    let action =
        editing.then(|| add_button(k, "New post", "news-new-post", |s| s.news_new(Table::Posts)));
    let mut column = section(k, "Platform news", "news-posts", action);
    if editing && p.draft.is_open(Table::Posts) && p.draft.id.is_none() {
        column = column.child(editor(s, k, layer));
    }
    let shown: Vec<_> = feed
        .posts
        .iter()
        .filter(|post| editing || post.published)
        .collect();
    if shown.is_empty() && !(editing && p.draft.is_open(Table::Posts)) {
        return column.child(shell::prose(k, "Nothing posted yet."));
    }
    for post in shown {
        if editing
            && p.draft.is_open(Table::Posts)
            && p.draft.id.as_deref() == Some(post.id.as_str())
        {
            column = column.child(editor(s, k, layer));
            continue;
        }
        column = column.child(post_card(s, k, post, editing));
    }
    column
}

fn post_card(s: &Studio, k: &Kit, post: &platform::NewsPost, editing: bool) -> El {
    let open = s.platform.open_post.as_deref() == Some(post.id.as_str());
    let mut card = card(k).key(format!("news-post-{}", post.id));
    if let Some(pixels) = picture(&post.image_url, READING_W) {
        card = card.child(banner(&pixels));
    }
    let when = post
        .published_at
        .as_deref()
        .map(|at| platform::ago(at, platform::now()))
        .unwrap_or_default();
    let mut tags = row()
        .gap(6.0)
        .items_center()
        .child(chip(k, platform::kind_name(&post.kind)));
    if post.pinned {
        tags = tags.child(chip(k, "Pinned"));
    }
    if let Some(draft) = draft_chip(k, post.published, "Draft") {
        tags = tags.child(draft);
    }
    if !when.is_empty() {
        tags = tags.child(meta(k, &when));
    }
    card = card.child(tags).child(shell::stack_title(k, &post.title));
    if !post.summary.trim().is_empty() {
        card = card.child(shell::prose(k, &shell::reflow(post.summary.trim())));
    }
    if open && !post.body.trim().is_empty() {
        card = card.child(
            text(shell::reflow(post.body.trim()))
                .font(k.ty.body)
                .color(shell::strong(k))
                .wrap()
                .w_full()
                .min_w(0.0)
                .key(format!("news-post-body-{}", post.id)),
        );
    }
    let mut actions = row().gap(8.0).items_center();
    if !post.body.trim().is_empty() {
        let id = post.id.clone();
        actions = actions.child(
            Button::new(if open { "Show less" } else { "Read more" })
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut Studio| s.toggle_news_post(&id))
                .build(k)
                .key(format!("news-post-more-{}", post.id)),
        );
    }
    if !post.link_url.is_empty() {
        let url = post.link_url.clone();
        actions = actions.child(
            Button::new("Open link")
                .variant(ButtonVariant::Outline)
                .help(post.link_url.clone())
                .on_press(move |s: &mut Studio| s.open_news_link(&url))
                .build(k)
                .key(format!("news-post-link-{}", post.id)),
        );
    }
    if editing {
        actions = actions.children(admin_actions(
            s,
            k,
            Table::Posts,
            &post.id,
            post.published,
            "news-post",
        ));
    }
    card.child(actions)
}

/// Edit + publish toggle for one row in edit mode.
fn admin_actions(
    s: &Studio,
    k: &Kit,
    table: Table,
    id: &str,
    published: bool,
    prefix: &str,
) -> Vec<El> {
    let edit_id = id.to_string();
    let flip_id = id.to_string();
    let busy = s.platform.saving;
    vec![
        Button::new("Edit")
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut Studio| s.news_edit(table, &edit_id))
            .build(k)
            .key(format!("{prefix}-edit-{id}")),
        Button::new(if published { "Unpublish" } else { "Publish" })
            .variant(ButtonVariant::Ghost)
            .disabled(busy)
            .on_press(move |s: &mut Studio| s.news_set_published(table, &flip_id, !published))
            .build(k)
            .key(format!("{prefix}-publish-{id}")),
    ]
}

// ---- Featured scenarios -------------------------------------------------------

fn featured(s: &Studio, k: &Kit, feed: &platform::Feed, editing: bool, layer: &mut Vec<El>) -> El {
    let p = &s.platform;
    let action = editing.then(|| {
        add_button(k, "Feature a scenario", "news-new-featured", |s| {
            s.news_new(Table::Featured)
        })
    });
    let mut column = section(k, "Featured scenarios", "news-featured", action);
    if editing && p.draft.is_open(Table::Featured) {
        column = column.child(editor(s, k, layer));
    }
    let shown: Vec<_> = feed
        .featured
        .iter()
        .filter(|row| editing || row.published)
        .collect();
    if shown.is_empty() {
        if !(editing && p.draft.is_open(Table::Featured)) {
            column = column.child(shell::prose(k, "Nothing featured right now."));
        }
        return column;
    }
    let count = shown.len();
    let mut covers = Vec::new();
    for (index, row_) in shown.into_iter().enumerate() {
        let scene = s
            .scenarios
            .iter()
            .find(|scene| scene.id == row_.scenario_id);
        let pixels = picture(&row_.image_url, shell::COVER_CARD_W)
            .or_else(|| scene.and_then(|scene| crate::pictures::open_scenario_art(&scene.art)));
        let ruleset = s
            .books
            .iter()
            .find(|book| book.id == row_.ruleset)
            .map(|book| book.name.clone())
            .unwrap_or_else(|| row_.ruleset.clone());
        let foot = if row_.published {
            ruleset
        } else {
            format!("Draft · {ruleset}")
        };
        let id = row_.scenario_id.clone();
        let mut cover = col().w(shell::COVER_CARD_W).gap(8.0).child(
            shell::cover_with_art(k, &row_.title, &foot, false, pixels.as_ref())
                .on_press(move |s: &mut Studio| s.open_featured(&id))
                .help(if row_.blurb.is_empty() {
                    "Open in Play".to_string()
                } else {
                    row_.blurb.clone()
                })
                .key(format!("news-featured-{}", row_.id)),
        );
        if editing {
            let up = row_.id.clone();
            let down = row_.id.clone();
            let busy = p.saving;
            cover = cover
                .child(
                    row()
                        .gap(4.0)
                        .child(
                            Button::new("←")
                                .variant(ButtonVariant::Ghost)
                                .help("Show earlier")
                                .disabled(busy || index == 0)
                                .on_press(move |s: &mut Studio| s.news_move_featured(&up, -1))
                                .build(k)
                                .key(format!("news-featured-up-{}", row_.id)),
                        )
                        .child(
                            Button::new("→")
                                .variant(ButtonVariant::Ghost)
                                .help("Show later")
                                .disabled(busy || index + 1 == count)
                                .on_press(move |s: &mut Studio| s.news_move_featured(&down, 1))
                                .build(k)
                                .key(format!("news-featured-down-{}", row_.id)),
                        ),
                )
                .child(row().gap(4.0).children(admin_actions(
                    s,
                    k,
                    Table::Featured,
                    &row_.id,
                    row_.published,
                    "news-featured",
                )));
        }
        covers.push(cover);
    }
    column.child(shell::card_rows(s, covers, shell::COVER_CARD_W))
}

// ---- Shop releases --------------------------------------------------------------

fn releases(s: &Studio, k: &Kit, feed: &platform::Feed, editing: bool, layer: &mut Vec<El>) -> El {
    let p = &s.platform;
    let action = editing.then(|| {
        add_button(k, "Add release", "news-new-release", |s| {
            s.news_new(Table::Releases)
        })
    });
    let mut column = section(k, "New in the Shop", "news-releases", action);
    if editing && p.draft.is_open(Table::Releases) && p.draft.id.is_none() {
        column = column.child(editor(s, k, layer));
    }
    let shown: Vec<_> = feed
        .releases
        .iter()
        .filter(|row| editing || row.published)
        .collect();
    if shown.is_empty() && !(editing && p.draft.is_open(Table::Releases)) {
        return column.child(shell::prose(k, "No new releases."));
    }
    for release in shown {
        if editing
            && p.draft.is_open(Table::Releases)
            && p.draft.id.as_deref() == Some(release.id.as_str())
        {
            column = column.child(editor(s, k, layer));
            continue;
        }
        let kind = release.item_kind.clone();
        let id = release.item_id.clone();
        let mut tags = row()
            .gap(6.0)
            .items_center()
            .child(chip(k, &capital(&release.item_kind)));
        if !release.price_label.is_empty() {
            tags = tags.child(chip(k, &release.price_label));
        }
        if let Some(draft) = draft_chip(k, release.published, "Draft") {
            tags = tags.child(draft);
        }
        tags = tags.child(meta(
            k,
            &platform::ago(&release.released_at, platform::now()),
        ));
        let mut words = col().grow(1.0).min_w(0.0).gap(6.0).child(tags).child(
            text(release.title.clone())
                .font(k.ty.body_medium)
                .color(shell::strong(k))
                .wrap()
                .w_full()
                .min_w(0.0),
        );
        if !release.blurb.is_empty() {
            words = words.child(shell::prose(k, &release.blurb));
        }
        let mut line = row().w_full().min_w(0.0).gap(14.0).items_start();
        if let Some(pixels) = picture(&release.image_url, THUMB) {
            line = line.child(thumb(&pixels));
        }
        let mut item = card(k)
            .key(format!("news-release-{}", release.id))
            .child(line.child(words))
            .child(
                row().gap(8.0).child(
                    Button::new("View in Shop")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut Studio| s.open_release(&kind, &id))
                        .build(k)
                        .key(format!("news-release-open-{}", release.id)),
                ),
            );
        if editing {
            item = item.child(row().gap(8.0).children(admin_actions(
                s,
                k,
                Table::Releases,
                &release.id,
                release.published,
                "news-release",
            )));
        }
        column = column.child(item);
    }
    column
}

fn capital(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

// ---- Social --------------------------------------------------------------------

fn social(s: &Studio, k: &Kit, feed: &platform::Feed, editing: bool, layer: &mut Vec<El>) -> El {
    let p = &s.platform;
    let action = editing.then(|| {
        row()
            .gap(8.0)
            .child(
                Button::new(if p.syncing { "Syncing…" } else { "Sync now" })
                    .variant(ButtonVariant::Ghost)
                    .disabled(p.syncing)
                    .help("Pull the latest posts from every channel that is on")
                    .on_press(|s: &mut Studio| s.sync_socials())
                    .build(k)
                    .key("news-sync"),
            )
            .child(add_button(k, "Add post", "news-new-social", |s| {
                s.news_new(Table::Social)
            }))
    });
    let mut column = section(k, "From our channels", "news-social", action);

    let follow: Vec<_> = feed
        .accounts
        .iter()
        .filter(|account| account.enabled)
        .filter_map(|account| platform::follow_url(account).map(|url| (account, url)))
        .collect();
    if !follow.is_empty() {
        let mut links = row().gap(8.0).items_center().child(meta(k, "Follow"));
        for (account, url) in follow {
            links = links.child(
                Button::new(platform::platform_name(&account.platform).to_string())
                    .variant(ButtonVariant::Outline)
                    .help(url.clone())
                    .on_press(move |s: &mut Studio| s.open_news_link(&url))
                    .build(k)
                    .key(format!("news-follow-{}", account.platform)),
            );
        }
        column = column.child(links);
    }

    if editing && p.draft.is_open(Table::Social) && p.draft.id.is_none() {
        column = column.child(editor(s, k, layer));
    }
    let shown: Vec<_> = feed
        .social
        .iter()
        .filter(|post| editing || post.published)
        .collect();
    if shown.is_empty() && !(editing && p.draft.is_open(Table::Social)) {
        return column.child(shell::prose(k, "Nothing from our channels yet."));
    }
    for post in shown {
        if editing
            && p.draft.is_open(Table::Social)
            && p.draft.id.as_deref() == Some(post.id.as_str())
        {
            column = column.child(editor(s, k, layer));
            continue;
        }
        let mut tags = row()
            .gap(6.0)
            .items_center()
            .child(chip(k, platform::platform_name(&post.platform)));
        if !post.author.is_empty() {
            tags = tags.child(meta(k, &post.author));
        }
        tags = tags.child(meta(k, &platform::ago(&post.posted_at, platform::now())));
        if let Some(hidden) = draft_chip(k, post.published, "Hidden") {
            tags = tags.child(hidden);
        }
        let mut lines = post
            .text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty());
        let headline = lines.next().unwrap_or_default().to_string();
        let rest = lines.collect::<Vec<_>>().join("\n");
        let mut words = col().grow(1.0).min_w(0.0).gap(6.0).child(tags).child(
            text(headline)
                .font(k.ty.body)
                .color(shell::strong(k))
                .wrap()
                .max_lines(3)
                .w_full()
                .min_w(0.0),
        );
        if !rest.is_empty() {
            words = words.child(
                text(rest)
                    .font(k.ty.small)
                    .color(shell::quiet(k))
                    .wrap()
                    .max_lines(4)
                    .w_full()
                    .min_w(0.0),
            );
        }
        if !post.url.is_empty() {
            let url = post.url.clone();
            words = words.child(
                row().child(
                    Button::new(format!(
                        "Open on {}",
                        platform::platform_name(&post.platform)
                    ))
                    .variant(ButtonVariant::Ghost)
                    .help(post.url.clone())
                    .on_press(move |s: &mut Studio| s.open_news_link(&url))
                    .build(k)
                    .key(format!("news-social-open-{}", post.id)),
                ),
            );
        }
        if editing {
            words = words.child(row().gap(8.0).children(admin_actions(
                s,
                k,
                Table::Social,
                &post.id,
                post.published,
                "news-social",
            )));
        }
        let mut line = row().w_full().min_w(0.0).gap(14.0).items_start();
        if let Some(pixels) = picture(&post.media_url, THUMB) {
            line = line.child(thumb(&pixels));
        }
        column = column.child(
            card(k)
                .key(format!("news-social-{}", post.id))
                .child(line.child(words)),
        );
    }
    column
}

/// Admin-only: which channels sync, and how each last went.
fn channels(s: &Studio, k: &Kit, feed: &platform::Feed) -> El {
    let p = &s.platform;
    let mut column = section(k, "Channels", "news-channels", None).child(shell::prose(
        k,
        "Turn a channel on to pull its posts every hour. X, Discord, Instagram and TikTok also need their token on the socialsync function.",
    ));
    for (id, name) in platform::PLATFORMS {
        let account = feed.accounts.iter().find(|account| account.platform == id);
        if p.draft.is_open(Table::Accounts) && p.draft.platform == id && p.draft.id.is_some() {
            column = column.child(channel_editor(s, k, name));
            continue;
        }
        let Some(account) = account else { continue };
        let status = if !account.last_error.is_empty() {
            account.last_error.clone()
        } else if let Some(at) = account.last_synced_at.as_deref() {
            format!("Synced {}", platform::ago(at, platform::now()))
        } else if account.enabled {
            "Waiting for the first sync.".into()
        } else {
            "Off".into()
        };
        let handle = if account.handle.is_empty() {
            "No handle set".to_string()
        } else {
            account.handle.clone()
        };
        let enabled = account.enabled;
        let flip = id.to_string();
        let edit = id.to_string();
        column = column.child(
            card(k).key(format!("news-channel-{id}")).child(
                row()
                    .w_full()
                    .min_w(0.0)
                    .gap(12.0)
                    .items_center()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(4.0)
                            .child(
                                row()
                                    .gap(8.0)
                                    .items_center()
                                    .child(chip(k, name))
                                    .child(meta(k, &handle)),
                            )
                            .child(
                                text(status)
                                    .font(k.ty.small)
                                    .color(if account.last_error.is_empty() {
                                        shell::quiet(k)
                                    } else {
                                        shell::status_color(k, "Could not")
                                    })
                                    .wrap()
                                    .w_full()
                                    .min_w(0.0),
                            ),
                    )
                    .child(
                        Switch::new(enabled)
                            .label(format!("Sync {name}"))
                            .hide_label()
                            .on_toggle(move |s: &mut Studio| {
                                s.news_set_published(Table::Accounts, &flip, !enabled)
                            })
                            .build(k)
                            .key(format!("news-channel-on-{id}")),
                    )
                    .child(
                        Button::new("Edit")
                            .variant(ButtonVariant::Ghost)
                            .on_press(move |s: &mut Studio| s.news_edit(Table::Accounts, &edit))
                            .build(k)
                            .key(format!("news-channel-edit-{id}")),
                    ),
            ),
        );
    }
    column
}

fn channel_editor(s: &Studio, k: &Kit, name: &str) -> El {
    let draft = &s.platform.draft;
    let (_, hint) = platform::source_hint(&draft.platform);
    let mut form = card(k)
        .gap(12.0)
        .key("news-editor")
        .child(shell::kicker(k, &format!("{name} channel")))
        .child(field(
            k,
            "Handle",
            "Your handle, without @",
            &draft.handle,
            |s| &mut s.platform.draft.handle,
        ))
        .child(field(k, "Profile link", "https://…", &draft.link, |s| {
            &mut s.platform.draft.link
        }))
        .child(field(k, "Source id", hint, &draft.source, |s| {
            &mut s.platform.draft.source
        }))
        .child(
            Switch::new(draft.enabled)
                .label("Sync this channel")
                .on_toggle(|s: &mut Studio| s.platform.draft.enabled = !s.platform.draft.enabled)
                .build(k)
                .key("news-draft-enabled"),
        );
    if !draft.error.is_empty() {
        form = form.child(note(k, &draft.error).key("news-draft-error"));
    }
    form.child(editor_buttons(s, k, false))
}

// ---- Admin editor ----------------------------------------------------------------

fn field(
    k: &Kit,
    label: &str,
    placeholder: &str,
    edit: &TextEdit,
    on_edit: impl Fn(&mut Studio) -> &mut TextEdit + 'static,
) -> El {
    Field::new()
        .label(label)
        .control(
            TextInput::new(edit)
                .label(label)
                .placeholder(placeholder)
                .spellcheck(false)
                .width(None)
                .on_edit(on_edit)
                .on_change(|_: &mut Studio, _| {})
                .build(k)
                .w_full()
                .min_w(0.0),
        )
        .build(k)
}

fn area(
    k: &Kit,
    label: &str,
    edit: &TextEdit,
    rows: usize,
    on_edit: impl Fn(&mut Studio) -> &mut TextEdit + 'static,
) -> El {
    Field::new()
        .label(label)
        .control(
            TextArea::new(edit)
                .label(label)
                .width(None)
                .rows(rows)
                .on_edit(on_edit)
                .on_change(|_: &mut Studio, _| {})
                .build(k),
        )
        .build(k)
}

fn select(
    k: &Kit,
    layer: &mut Vec<El>,
    s: &Studio,
    menu: &str,
    label: &str,
    placeholder: &str,
    options: Vec<String>,
    current: Option<String>,
    choose: impl Fn(&mut Studio, usize) + Clone + 'static,
) -> El {
    let open = s.platform.draft.menu == menu;
    let toggle = menu.to_string();
    let close = menu.to_string();
    let lookup = options.clone();
    Select::new(menu, &options)
        .appearance(SelectAppearance::Field)
        .fill()
        .label(label)
        .placeholder(placeholder)
        .current(current.as_deref())
        .open(open)
        .on_toggle(move |s: &mut Studio| {
            let menu = &mut s.platform.draft.menu;
            if *menu == toggle {
                menu.clear()
            } else {
                *menu = toggle.clone()
            }
        })
        .on_close(move |s: &mut Studio| {
            if s.platform.draft.menu == close {
                s.platform.draft.menu.clear();
            }
        })
        .on_choose(move |s: &mut Studio, value: &str, _| {
            s.platform.draft.menu.clear();
            if let Some(index) = lookup.iter().position(|option| option == value) {
                choose(s, index);
            }
        })
        .build(k, layer)
}

/// Shop items a release can point at: scenarios and rulesets players can get.
pub fn release_items(s: &Studio) -> Vec<(String, String, String)> {
    let mut items: Vec<(String, String, String)> = s
        .scenarios
        .iter()
        .filter(|scene| s.in_shop_scenario(scene))
        .map(|scene| {
            (
                "scenario".to_string(),
                scene.id.clone(),
                scene.title.clone(),
            )
        })
        .collect();
    for offer in s.shop_offers() {
        if !items.iter().any(|(_, id, _)| *id == offer.id) {
            items.push(("scenario".into(), offer.id.clone(), offer.title.clone()));
        }
    }
    items.extend(
        s.books
            .iter()
            .filter(|book| s.in_shop_ruleset(book))
            .map(|book| ("ruleset".to_string(), book.id.clone(), book.name.clone())),
    );
    items
}

/// Scenarios that can be featured: what players can start or buy.
pub fn featurable(s: &Studio) -> Vec<(String, String)> {
    let mut scenes: Vec<(String, String)> = s
        .scenarios
        .iter()
        .filter(|scene| s.in_shop_scenario(scene))
        .map(|scene| (scene.id.clone(), scene.title.clone()))
        .collect();
    for offer in s.shop_offers() {
        if !scenes.iter().any(|(id, _)| *id == offer.id) {
            scenes.push((offer.id.clone(), offer.title.clone()));
        }
    }
    scenes
}

fn editor(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let draft = &s.platform.draft;
    let Some(table) = draft.table else {
        return col();
    };
    let heading = if draft.id.is_some() {
        format!("Edit {}", table.noun().to_lowercase())
    } else {
        format!("New {}", table.noun().to_lowercase())
    };
    let mut form = card(k)
        .gap(12.0)
        .key("news-editor")
        .child(shell::kicker(k, &heading));
    match table {
        Table::Posts => {
            let kinds: Vec<&str> = platform::KINDS.iter().map(|(_, name)| *name).collect();
            let at = platform::KINDS.iter().position(|(id, _)| *id == draft.kind);
            form = form
                .child(
                    SegmentedControl::new(&kinds, at)
                        .label("Kind")
                        .width(None)
                        .on_pick(|s: &mut Studio, i, _| {
                            if let Some((id, _)) = platform::KINDS.get(i) {
                                s.platform.draft.kind = id.to_string();
                            }
                        })
                        .build(k)
                        .key("news-draft-kind"),
                )
                .child(field(k, "Title", "Headline", &draft.title, |s| {
                    &mut s.platform.draft.title
                }))
                .child(area(k, "Summary", &draft.summary, 2, |s| {
                    &mut s.platform.draft.summary
                }))
                .child(area(k, "Body", &draft.body, 7, |s| {
                    &mut s.platform.draft.body
                }))
                .child(field(
                    k,
                    "Image",
                    "https://… (optional)",
                    &draft.image,
                    |s| &mut s.platform.draft.image,
                ))
                .child(field(
                    k,
                    "Link",
                    "https://… (optional)",
                    &draft.link,
                    |s| &mut s.platform.draft.link,
                ))
                .child(
                    row()
                        .gap(24.0)
                        .child(
                            Switch::new(draft.pinned)
                                .label("Pinned")
                                .on_toggle(|s: &mut Studio| {
                                    s.platform.draft.pinned = !s.platform.draft.pinned
                                })
                                .build(k)
                                .key("news-draft-pinned"),
                        )
                        .child(publish_switch(k, draft.published)),
                );
        }
        Table::Releases => {
            let items = release_items(s);
            let labels: Vec<String> = items
                .iter()
                .map(|(kind, _, title)| format!("{} · {title}", capital(kind)))
                .collect();
            let current = draft.item.as_ref().and_then(|(kind, id)| {
                items
                    .iter()
                    .position(|(k2, i2, _)| k2 == kind && i2 == id)
                    .map(|at| labels[at].clone())
                    .or_else(|| Some(format!("{} · {id} (not in this build)", capital(kind))))
            });
            let picks = items.clone();
            form = form
                .child(select(
                    k,
                    layer,
                    s,
                    "news-draft-item",
                    "Shop item",
                    "Choose what was released",
                    labels,
                    current,
                    move |s, at| {
                        if let Some((kind, id, title)) = picks.get(at) {
                            s.news_pick_item(kind, id, title);
                        }
                    },
                ))
                .child(field(
                    k,
                    "Title",
                    "As it should read on News",
                    &draft.title,
                    |s| &mut s.platform.draft.title,
                ))
                .child(area(k, "Blurb", &draft.summary, 3, |s| {
                    &mut s.platform.draft.summary
                }))
                .child(field(
                    k,
                    "Price",
                    "e.g. Free, $4.99, Included",
                    &draft.price,
                    |s| &mut s.platform.draft.price,
                ))
                .child(field(
                    k,
                    "Image",
                    "https://… (optional)",
                    &draft.image,
                    |s| &mut s.platform.draft.image,
                ))
                .child(publish_switch(k, draft.published));
        }
        Table::Featured => {
            let scenes = featurable(s);
            let labels: Vec<String> = scenes.iter().map(|(_, title)| title.clone()).collect();
            let current = scenes
                .iter()
                .find(|(id, _)| *id == draft.scenario_id)
                .map(|(_, title)| title.clone())
                .or_else(|| {
                    (!draft.scenario_id.is_empty())
                        .then(|| format!("{} (not in this build)", draft.scenario_id))
                });
            let picks = scenes.clone();
            form = form
                .child(select(
                    k,
                    layer,
                    s,
                    "news-draft-scenario",
                    "Scenario",
                    "Choose a scenario",
                    labels,
                    current,
                    move |s, at| {
                        if let Some((id, _)) = picks.get(at) {
                            s.news_pick_scenario(id);
                        }
                    },
                ))
                .child(field(k, "Title", "Shown on the cover", &draft.title, |s| {
                    &mut s.platform.draft.title
                }))
                .child(area(k, "Blurb", &draft.summary, 3, |s| {
                    &mut s.platform.draft.summary
                }))
                .child(field(
                    k,
                    "Cover image",
                    "https://… (optional; else the scenario's art)",
                    &draft.image,
                    |s| &mut s.platform.draft.image,
                ))
                .child(publish_switch(k, draft.published));
        }
        Table::Social => {
            if draft.manual {
                let names: Vec<String> = platform::PLATFORMS
                    .iter()
                    .map(|(_, name)| name.to_string())
                    .collect();
                let current = Some(platform::platform_name(&draft.platform).to_string());
                form = form
                    .child(select(
                        k,
                        layer,
                        s,
                        "news-draft-platform",
                        "Channel",
                        "Choose a channel",
                        names,
                        current,
                        |s, at| {
                            if let Some((id, _)) = platform::PLATFORMS.get(at) {
                                s.platform.draft.platform = id.to_string();
                            }
                        },
                    ))
                    .child(field(k, "Author", "Who posted it", &draft.author, |s| {
                        &mut s.platform.draft.author
                    }))
                    .child(area(k, "Post", &draft.body, 4, |s| {
                        &mut s.platform.draft.body
                    }))
                    .child(field(
                        k,
                        "Link",
                        "https://… the post itself",
                        &draft.link,
                        |s| &mut s.platform.draft.link,
                    ))
                    .child(field(
                        k,
                        "Image",
                        "https://… (optional)",
                        &draft.image,
                        |s| &mut s.platform.draft.image,
                    ));
            } else {
                form = form.child(shell::prose(
                    k,
                    "This post was synced from the channel. Hide it here, or delete it; the next sync brings back deleted posts that are still live.",
                ));
            }
            form = form.child(publish_switch(k, draft.published));
        }
        Table::Accounts => return channel_editor(s, k, platform::platform_name(&draft.platform)),
    }
    if !draft.error.is_empty() {
        form = form.child(note(k, &draft.error).key("news-draft-error"));
    }
    form.child(editor_buttons(s, k, draft.id.is_some()))
}

fn publish_switch(k: &Kit, published: bool) -> El {
    Switch::new(published)
        .label("Published")
        .on_toggle(|s: &mut Studio| s.platform.draft.published = !s.platform.draft.published)
        .build(k)
        .key("news-draft-published")
}

fn editor_buttons(s: &Studio, k: &Kit, deletable: bool) -> El {
    let p = &s.platform;
    let mut buttons = row()
        .gap(8.0)
        .items_center()
        .child(
            Button::new(if p.saving { "Saving…" } else { "Save" })
                .variant(ButtonVariant::Submit)
                .disabled(p.saving)
                .on_press(|s: &mut Studio| s.news_save())
                .build(k)
                .key("news-save"),
        )
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut Studio| s.news_cancel())
                .build(k)
                .key("news-cancel"),
        );
    if deletable {
        buttons = buttons.child(el().grow(1.0)).child(
            Button::new(if p.draft.confirm_delete {
                "Confirm delete"
            } else {
                "Delete"
            })
            .variant(ButtonVariant::Danger)
            .disabled(p.saving)
            .on_press(|s: &mut Studio| s.news_delete())
            .build(k)
            .key("news-delete"),
        );
    }
    buttons
}

// ---- Your activity (open table, Shop listings) ---------------------------------------

fn activity(s: &Studio, k: &Kit) -> Option<El> {
    let mut sent: Vec<&crate::store::Submission> = Vec::new();
    for row in &s.platform.store.mine {
        if row.status == "draft" || row.status == "withdrawn" || row.status == "superseded" {
            continue;
        }
        if !sent
            .iter()
            .any(|seen| seen.kind == row.kind && seen.item_id == row.item_id)
        {
            if let Some(latest) = s.platform.store.latest_mine(&row.kind, &row.item_id) {
                sent.push(latest);
            }
        }
    }
    if s.desk.is_none() && sent.is_empty() {
        return None;
    }
    let mut column = section(k, "Your activity", "news-activity", None);
    if let Some(desk) = &s.desk {
        let title = s
            .scenarios
            .iter()
            .find(|scene| scene.id == desk.scenario_id)
            .map(|scene| scene.title.clone())
            .unwrap_or_else(|| {
                if desk.is_guest() {
                    "Guest table".into()
                } else {
                    desk.scenario_id.clone()
                }
            });
        let line = if desk.is_guest() {
            format!("{title} (guest)")
        } else {
            title
        };
        column = column.child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(
                    shell::prose(k, &format!("Table open: {line}"))
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    Button::new("Open table")
                        .variant(ButtonVariant::Submit)
                        .on_press(|s: &mut Studio| s.reveal_desk())
                        .build(k)
                        .key("activity-open-table"),
                ),
        );
    }
    for sub in sent {
        let (kind, item_id) = (sub.kind.clone(), sub.item_id.clone());
        let mut line = col().grow(1.0).min_w(0.0).gap(2.0).child(shell::prose(
            k,
            &format!("{}: {}", sub.title, sub.status_label()),
        ));
        if !sub.review_note.trim().is_empty() && sub.status != "approved" {
            line = line.child(
                text(format!("Reviewer: {}", sub.review_note.trim()))
                    .font(k.ty.small)
                    .color(shell::quiet(k))
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            );
        }
        column = column.child(
            row().w_full().gap(10.0).items_center().child(line).child(
                Button::new("Details")
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut Studio| {
                        if kind == "scenario" {
                            s.open_submit_scenario(&item_id);
                        } else {
                            s.open_submit_ruleset(&item_id);
                        }
                    })
                    .build(k)
                    .key(format!("activity-submission-{}", sub.id)),
            ),
        );
    }
    Some(column)
}

// ---- Account: Enedi sign-in -----------------------------------------------------------

pub fn account_section(s: &Studio, k: &Kit) -> El {
    let p = &s.platform;
    let mut column = col()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .key("enedi-account")
        .child(shell::kicker(k, "Enedi account"));
    if let Some(session) = &p.session {
        let who = if session.name.is_empty() {
            session.email.clone()
        } else {
            format!("{} · {}", session.name, session.email)
        };
        column = column.child(shell::prose(k, &format!("Signed in as {who}")));
        if p.admin {
            column = column.child(row().items_start().child(chip(k, "Platform admin")));
        }
        column = column
            .child(
                text(format!("Account id {}", session.user_id))
                    .font(k.ty.small)
                    .color(shell::quiet(k))
                    .selection_enabled(true)
                    .key("enedi-account-id"),
            )
            .child(
                row().gap(8.0).child(
                    Button::new("Sign out")
                        .variant(ButtonVariant::Outline)
                        .on_press(|s: &mut Studio| s.platform_sign_out())
                        .build(k)
                        .key("enedi-sign-out"),
                ),
            );
        if !p.account_note.is_empty() {
            column = column.child(note(k, &p.account_note).key("enedi-account-note"));
        }
    } else {
        column = column.child(col().w(520.0).child(crate::login::form(s, k)));
    }
    column
}
