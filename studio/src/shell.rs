//! Window chrome shared by the library, the scenario board, and the rules shelf.
//!
//! One theme: the player design system's TE-dark values. Components read a kit
//! derived from that ground, cream, and orange.

use rune::{Cx, El, Family, Icon, Pixels, SurfaceFit, TextStyle, col, el, icon, row, text};
use rune_kit::shell::{Sidebar, SidebarSection, SplitView, Toolbar};

use crate::icons;
use rune_kit::{
    Button, ButtonVariant, Field, Kit, PaletteFocus, PaletteSeed, SidebarRow, TextArea, TextInput,
};

use crate::model::{AssetKind, Studio, Surface};

/// The toolbar title's leading inset while the sidebar is open.
pub const PAGE_INSET: f32 = 12.0;

/// Zoom for an unscaled display. `prev` is the zoom already applied, `reported_scale` is
/// device pixels per view point (the window scale times that zoom), and `reported_size`
/// is the layout viewport. A 4K panel at scale 1 draws 14-point type at 14 pixels, which
/// is half the size it has on a retina display. Two times the zoom puts the desk back at
/// that size and keeps at least a desk-width layout.
pub fn ui_zoom(prev: f32, reported_scale: f32, reported_size: (f32, f32)) -> f32 {
    let prev = if prev.is_finite() && prev > 0.1 { prev } else { 1.0 };
    let scale = if reported_scale.is_finite() && reported_scale > 0.0 {
        reported_scale
    } else {
        1.0
    };
    let os = (scale / prev).clamp(0.5, 4.0);
    let width = reported_size.0.max(0.0) * prev;
    if !width.is_finite() || width < 100.0 || os >= 1.25 {
        return 1.0;
    }
    if width / 2.0 >= 1080.0 {
        return 2.0;
    }
    let fit = (width / 1080.0).clamp(1.0, 2.0);
    if fit < 1.2 { 1.0 } else { fit }
}

pub fn theme() -> Kit {
    Kit::from_palette_focus(
        PaletteSeed {
            bg: color("#0e0d0c"),
            fg: color("#f4ecdd"),
            accent: color("#ff5c00"),
        },
        PaletteFocus::Accent,
    )
}

pub fn frame(
    s: &Studio,
    cx: &mut Cx<Studio>,
    k: &Kit,
    sidebar: El,
    main: El,
    inspector: El,
) -> El {
    let page = row()
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .child(sidebar)
        .child(main.grow(1.0).min_h(0.0).min_w(0.0).clip_soft(0.0));
    let title = text(s.toolbar_title())
        .font(serif(k, 18.0))
        .color(color("#f4ecdd"))
        .min_w(0.0)
        .truncate_fade()
        .selection_enabled(false);
    let toolbar = Toolbar::new().leading(title).trailing(actions(s, k));
    let mut split = SplitView::new(page)
        .sidebar(&s.sidebar, |s: &mut Studio| &mut s.sidebar, system_nav(s, k))
        .toolbar(toolbar)
        .titlebar_inset(cx.titlebar_inset())
        .toolbar_in_panel()
        .flat_main(true)
        .frame_inset(0.0)
        .hide_sidebar_toggle()
        .reduced_motion(cx.is_reduced_motion());
    if !crate::desk::creating(s)
        && matches!(
            s.surface,
            Surface::Board
                | Surface::Rules
                | Surface::Play
                | Surface::Exchange
                | Surface::Home
                | Surface::Library
                | Surface::Desk
        )
    {
        split = split.inspector(&s.inspector, |s: &mut Studio| &mut s.inspector, inspector);
    }
    split.build(k)
}

fn system_nav(s: &Studio, k: &Kit) -> El {
    let shop_rules = s.surface == Surface::Rules && !s.rules_mine;
    let my_rules = s.surface == Surface::Rules && s.rules_mine && s.book.is_none();
    let rule_editor = s.surface == Surface::Rules && s.rules_mine && s.book.is_some();
    Sidebar::new()
        .label("DungeonMaster")
        .child(nav_row(
            k,
            &icons::LANTERN,
            "Play",
            "nav-play",
            0,
            s.surface == Surface::Play || s.surface == Surface::Desk,
            |s, _| s.show_play(),
        ))
        .section(
            SidebarSection::new("Community")
                .collapsed(!s.community_open)
                .on_toggle(|s: &mut Studio, _| s.toggle_community())
                .row(nav_row(k, &icons::SEAL, "Activity", "nav-news", 0, s.surface == Surface::News, |s, _| {
                    s.show_news();
                }))
                .row(nav_row(
                    k,
                    &icons::CREST,
                    "Shop",
                    "open-exchange",
                    0,
                    s.surface == Surface::Exchange,
                    |s, _| s.show_exchange(),
                ))
                .row({
                    let count = s
                        .scenarios
                        .iter()
                        .filter(|scene| {
                            !scene.file.is_empty() && !s.scenario_archived(&scene.file)
                        })
                        .count()
                        .to_string();
                    SidebarRow::new("Scenarios")
                        .icon(&icons::MAP)
                        .depth(0)
                        .detail(count)
                        .selected(s.surface == Surface::Library)
                        .on_select(|s: &mut Studio, _| s.show_library())
                        .build(k)
                        .key("nav-scenarios")
                })
                .row({
                    let count = s
                        .books
                        .iter()
                        .filter(|book| book.runs && !s.book_archived(&book.id))
                        .count()
                        .to_string();
                    SidebarRow::new("Rule Sets")
                        .icon(&icons::TOME)
                        .depth(0)
                        .detail(count)
                        .selected(shop_rules)
                        .on_select(|s: &mut Studio, _| s.show_rules())
                        .build(k)
                        .key("nav-rules")
                })
                .row(nav_row(
                    k,
                    &icons::CHEST,
                    "Assets",
                    "shop-assets",
                    0,
                    s.surface == Surface::Assets && !s.assets_mine,
                    |s, _| {
                        let kind = s.asset;
                        s.show_assets(false, kind);
                    },
                )),
        )
        .section(
            SidebarSection::new("Your Stuff")
                .collapsed(!s.stuff_open)
                .on_toggle(|s: &mut Studio, _| s.toggle_stuff())
                .row(nav_row(
                    k,
                    &icons::QUILL,
                    "Custom Scenarios",
                    "nav-custom",
                    0,
                    s.surface == Surface::Custom,
                    |s, _| s.show_custom(),
                ))
                .row(nav_row(
                    k,
                    &icons::BLADE,
                    "Scenario Editor",
                    "nav-editor",
                    1,
                    s.surface == Surface::Board,
                    |s, _| s.open_board(),
                ))
                .row(nav_row(k, &icons::CHAINED_TOME, "Rules", "nav-my-rules", 0, my_rules, |s, _| {
                    s.show_my_rules();
                }))
                .row(nav_row(
                    k,
                    &icons::QUILL_SEAL,
                    "Rule Editor",
                    "rule-editor",
                    1,
                    rule_editor,
                    |s, _| s.show_rule_editor(),
                ))
                .row(nav_row(k, &icons::VAULT, "Asset Library", "nav-assets", 0, false, |s, _| {
                    s.show_assets(true, AssetKind::Shelf);
                }))
                .row(nav_row(
                    k,
                    &icons::CHEST,
                    "Assets",
                    "my-assets",
                    1,
                    s.surface == Surface::Assets && s.assets_mine,
                    |s, _| {
                        let kind = s.asset;
                        s.show_assets(true, kind);
                    },
                ))
                .row(nav_row(
                    k,
                    &icons::SCROLL,
                    "Docs",
                    "nav-docs",
                    1,
                    s.surface == Surface::Assets && s.assets_mine && s.asset == AssetKind::Docs,
                    |s, _| s.show_assets(true, AssetKind::Docs),
                )),
        )
        .footer({
            let mut row = SidebarRow::new("Account")
                .icon(&icons::GEAR)
                .selected(s.surface == Surface::Account)
                .on_select(|s: &mut Studio, _| s.show_account());
            let name = s.account.name.trim();
            if !name.is_empty() {
                row = row.detail(name.to_string());
            }
            row.build(k).key("nav-account")
        })
        .build(k)
        .w(280.0)
}

fn nav_row(
    k: &Kit,
    icon: &'static Icon,
    label: &str,
    key: &str,
    depth: u8,
    selected: bool,
    on_select: impl Fn(&mut Studio, &mut rune::Tx) + 'static,
) -> El {
    SidebarRow::new(label)
        .icon(icon)
        .depth(depth)
        .selected(selected)
        .on_select(on_select)
        .build(k)
        .key(key)
}

pub fn name_field(k: &Kit, s: &Studio, label: &str) -> El {
    Field::new()
        .label(label)
        .control(
            TextInput::new(&s.name_edit)
                .label(label)
                .width(None)
                .on_edit(|s: &mut Studio| &mut s.name_edit)
                .on_change(|s: &mut Studio, _| s.write_name())
                .build(k),
        )
        .build(k)
}

pub fn body_field(k: &Kit, s: &Studio, label: &str) -> El {
    Field::new()
        .label(label)
        .control(
            TextArea::new(&s.body_edit)
                .label(label)
                .width(None)
                .rows(5)
                .on_edit(|s: &mut Studio| &mut s.body_edit)
                .on_change(|s: &mut Studio, _| s.write_body())
                .build(k),
        )
        .build(k)
}

/// A shelf cover. Grids wrap these to however many fit the width.
pub fn cover(k: &Kit, title: &str, foot: &str, on: bool) -> El {
    cover_with_art(k, title, foot, on, None)
}

/// A shelf cover that shows scenario art when present, otherwise a monogram plate.
pub fn cover_with_art(k: &Kit, title: &str, foot: &str, on: bool, pixels: Option<&Pixels>) -> El {
    let border = if on { "#ff5c00" } else { "#3a342c" };
    let fill = if on { "#2a1810" } else { "#1a1816" };
    let label = if foot.is_empty() {
        title.to_owned()
    } else {
        format!("{title}. {foot}")
    };
    col()
        .size(260.0, 380.0)
        .padding(16.0)
        .gap(8.0)
        .radius(2.0)
        .fill(color(fill))
        .border(if on { 2.0 } else { 1.0 }, color(border))
        .clip_soft(0.0)
        .label(label)
        .child(cover_plate(k, title, on, pixels))
        .child(
            text(title.to_owned())
                .font(cover_title(k))
                .color(cream())
                .wrap()
                .w_full()
                .min_w(0.0),
        )
        .child(
            text(foot.to_owned())
                .font(k.ty.small)
                .color(color("#a89b88"))
                .wrap()
                .w_full()
                .min_w(0.0),
        )
}

/// A cover with the picture filling the plate and the name along the bottom.
pub fn picture(k: &Kit, title: &str, foot: &str, pixels: Option<&Pixels>) -> El {
    let label = if foot.is_empty() {
        title.to_owned()
    } else {
        format!("{title}. {foot}")
    };
    let mut card = col()
        .size(260.0, 380.0)
        .radius(2.0)
        .fill(color("#1a1816"))
        .border(1.0, color("#3a342c"))
        .clip_soft(0.0)
        .label(label);
    if let Some(pixels) = pixels {
        card = card.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .pixels_fit(pixels, SurfaceFit::Fill)
                .a11y_hidden(),
        );
    } else {
        card = card.child(
            cover_placeholder(k, title, false)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
        );
    }
    card.child(
        col()
            .pin(Some(0.0), None, Some(0.0), Some(0.0))
            .padding(14.0)
            .gap(4.0)
            .min_w(0.0)
            .fill(color("#0e0d0c").alpha(0.78))
            .child(
                text(title.to_owned())
                    .font(cover_title(k))
                    .color(cream())
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            )
            .child(
                text(foot.to_owned())
                    .font(k.ty.small)
                    .color(color("#a89b88"))
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            ),
    )
}

fn cover_plate(k: &Kit, title: &str, on: bool, pixels: Option<&Pixels>) -> El {
    if let Some(pixels) = pixels {
        return el()
            .grow(1.0)
            .w_full()
            .min_h(180.0)
            .radius(2.0)
            .clip_soft(0.0)
            .a11y_hidden()
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .pixels_fit(pixels, SurfaceFit::Fill),
            );
    }
    cover_placeholder(k, title, on)
        .grow(1.0)
        .w_full()
        .min_h(180.0)
}

fn cover_placeholder(k: &Kit, title: &str, on: bool) -> El {
    let ground = if on { "#3a2218" } else { "#24201c" };
    let band = if on { "#4a2c1c" } else { "#2c2824" };
    col()
        .center()
        .gap(10.0)
        .radius(2.0)
        .fill(color(ground))
        .clip_soft(0.0)
        .a11y_hidden()
        .child(
            el().pin(Some(0.0), Some(0.0), None, None)
                .size(140.0, 90.0)
                .fill(color(band).alpha(0.55)),
        )
        .child(
            el().pin(None, None, Some(0.0), Some(0.0))
                .size(160.0, 70.0)
                .fill(color(band).alpha(0.35)),
        )
        .child(
            text(cover_initials(title))
                .font(TextStyle {
                    family: Family::Named("Georgia"),
                    size: 52.0,
                    weight: 650.0,
                    ..k.ty.body_medium
                })
                .color(color("#ff5c00").alpha(0.88)),
        )
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(
                    el().size(14.0, 14.0)
                        .child(icon(&icons::MAP, 14.0).color(color("#a89b88"))),
                )
                .child(
                    text("Cover art".to_owned())
                        .font(k.ty.small)
                        .color(color("#a89b88")),
                ),
        )
}

pub fn cover_initials(title: &str) -> String {
    let letters: String = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect();
    if letters.is_empty() {
        "·".into()
    } else {
        letters.to_uppercase()
    }
}

/// Archive or restore, and delete. Delete asks for a second press in the model.
pub fn file_actions<A, D>(
    k: &Kit,
    s: &Studio,
    name: &str,
    archived: bool,
    archive_key: String,
    delete_key: String,
    pending_key: &str,
    on_archive: A,
    on_delete: D,
) -> El
where
    A: Fn(&mut Studio) + 'static,
    D: Fn(&mut Studio) + 'static,
{
    let archive_label = if archived { "Restore" } else { "Archive" };
    let confirming = s.pending_delete.as_deref() == Some(pending_key);
    let delete_label = if confirming { "Confirm delete" } else { "Delete" };
    row().gap(6.0).child(
        Button::new(archive_label)
            .variant(ButtonVariant::Outline)
            .on_press(on_archive)
            .build(k)
            .label(format!("{archive_label} {name}"))
            .help(if archived {
                "Returns this file to the active shelf"
            } else {
                "Moves this file to Archived"
            })
            .key(archive_key),
    ).child(
        Button::new(delete_label)
            .variant(if confirming {
                ButtonVariant::Submit
            } else {
                ButtonVariant::Outline
            })
            .on_press(on_delete)
            .build(k)
            .label(format!("{delete_label} {name}"))
            .help(if confirming {
                "Removes the file from this machine"
            } else {
                "Asks once more before deleting"
            })
            .key(delete_key),
    )
}

pub fn archived_pill(k: &Kit, on: bool) -> El {
    Button::new("Archived")
        .variant(if on {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        })
        .on_press(|s: &mut Studio| s.show_archived())
        .build(k)
        .key("view-archived")
}

/// Card plate width used by [`cover`] / [`picture`].
pub const COVER_CARD_W: f32 = 260.0;
/// Gap between cover cards in a shelf.
pub const COVER_GAP: f32 = 16.0;

/// How many cover cards fit across `width` without wrapping mid-card.
pub fn cover_columns(width: f32) -> usize {
    let width = width.max(COVER_CARD_W);
    ((width + COVER_GAP) / (COVER_CARD_W + COVER_GAP))
        .floor()
        .max(1.0) as usize
}

/// Lay covers out in as many columns as the measured shelf width allows.
///
/// Explicit rows (not flex-wrap) keep every card visible; wrapping used to clip
/// the shelf height to the first row.
pub fn cover_rows(s: &Studio, cards: Vec<El>) -> El {
    let cols = cover_columns(s.cover_shelf_w.get()).max(1);
    let mut column = col().w_full().gap(COVER_GAP).items_start().key("cover-shelf");
    let mut row_cards = Vec::new();
    for card in cards {
        row_cards.push(card);
        if row_cards.len() == cols {
            column = column.child(
                row()
                    .w_full()
                    .gap(COVER_GAP)
                    .items_start()
                    .children(std::mem::take(&mut row_cards)),
            );
        }
    }
    if !row_cards.is_empty() {
        column = column.child(
            row()
                .w_full()
                .gap(COVER_GAP)
                .items_start()
                .children(row_cards),
        );
    }
    column
}

fn cover_title(k: &Kit) -> TextStyle {
    TextStyle {
        family: Family::Named("Georgia"),
        size: 22.0,
        weight: 650.0,
        ..k.ty.body_medium
    }
}

pub fn scrolling(body: El) -> El {
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .clip_soft(0.0)
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .min_w(0.0)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(body),
        )
}

pub fn prose(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(k.ty.body)
        .color(color("#a89b88"))
        .wrap()
        .w_full()
        .min_w(0.0)
}

pub fn kicker(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(label_style(k))
        .color(color("#e0a33a"))
        .wrap()
        .w_full()
        .min_w(0.0)
}

/// Kicker for toolbars and other rows. The block `kicker` is `w_full` and will
/// shove later siblings (zoom +, Fit, Check/Save) out of the band.
pub fn kicker_inline(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(label_style(k))
        .color(color("#e0a33a"))
}

pub fn stack_title(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(serif(k, 18.0))
        .color(color("#f4ecdd"))
        .wrap()
        .w_full()
        .min_w(0.0)
}

pub fn ink() -> rune::Color {
    color("#1a1410")
}

pub fn cream() -> rune::Color {
    color("#f4ecdd")
}

fn serif(k: &Kit, size: f32) -> TextStyle {
    TextStyle {
        family: Family::Named("Georgia"),
        size,
        weight: 650.0,
        ..k.ty.body_medium
    }
}

fn actions(s: &Studio, k: &Kit) -> El {
    let document = matches!(s.surface, Surface::Board | Surface::Rules);
    let archive = matches!(
        s.surface,
        Surface::Library | Surface::Custom | Surface::Rules
    ) || (s.surface == Surface::Assets && s.assets_mine);
    // Trailing must stay compact: `kicker` is `w_full` and blew this band across the
    // main pane into the inspector, burying Check/Save under the RHSP title.
    let mut band = row()
        .gap(8.0)
        .center_y()
        .shrink()
        .min_w(0.0)
        .clip_soft(0.0)
        .key("document-actions");
    if s.dirty && document {
        band = band.child(
            text("Unsaved".to_owned())
                .font(label_style(k))
                .color(color("#e0a33a"))
                .min_w(0.0)
                .truncate_fade()
                .key("toolbar-unsaved"),
        );
    }
    if document && !s.status.is_empty() {
        let summary = toolbar_status(&s.status);
        if !summary.is_empty() {
            // Prefer room for Check/Save over a long status; full text stays in the inspector.
            let status_cap = if s.dirty { 140.0 } else { 220.0 };
            band = band.child(
                text(summary)
                    .font(k.ty.small)
                    .color(status_color(&s.status))
                    .max_w(status_cap)
                    .min_w(0.0)
                    .truncate_fade()
                    .help(s.status.clone())
                    .key("toolbar-status"),
            );
        }
    }
    if s.surface == Surface::Desk {
        let open = s.editor_open;
        return band.child(
            Button::new("Edit")
                .variant(if open { ButtonVariant::Submit } else { ButtonVariant::Outline })
                .on_press(|s: &mut Studio| s.open_editor())
                .build(k)
                .key("edit-mode"),
        );
    }
    if archive {
        band = band.child(archived_pill(k, s.archived_view));
    }
    if !document {
        return band;
    }
    band.child(
        Button::new("Check")
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut Studio| s.check())
            .build(k)
            .key("check"),
    )
    .child(
        Button::new("Save")
            .variant(ButtonVariant::Submit)
            .on_press(|s: &mut Studio| s.save())
            .build(k)
            .key("save"),
    )
}

/// Short toolbar line for save/check notes. Full detail stays in `status` (inspector / hover).
pub fn toolbar_status(status: &str) -> String {
    let status = status.trim();
    if status.is_empty() {
        return String::new();
    }
    let (head, warnings) = status
        .split_once("\n\nWarnings:")
        .or_else(|| status.split_once(" Warnings:"))
        .map(|(head, rest)| (head.trim(), Some(rest.trim())))
        .unwrap_or((status, None));
    // Audio preview chatter stays in the inspector / asset card, not the toolbar.
    if head.starts_with("Playing ") || head.starts_with("Stopped") {
        return String::new();
    }
    let head = if let Some(rest) = head.strip_prefix("Saved revision ") {
        let rev = rest.split(['.', ' ']).next().unwrap_or(rest);
        format!("Saved · {rev}")
    } else if head.starts_with("Check ")
        || head.contains(" places.")
        || head.contains("Starting place")
        || head.contains("Names and doors")
        || head.starts_with("Draft field types")
        || head.starts_with("Engine draft is valid")
        || head.starts_with("Rules profile saved")
    {
        if head.to_ascii_lowercase().contains("warning") {
            // Keep the warning path below.
            if head.len() > 40 {
                format!("{}…", head.chars().take(39).collect::<String>())
            } else {
                head.to_string()
            }
        } else if head.starts_with("Rules profile saved") {
            "Saved".into()
        } else {
            "Check complete".into()
        }
    } else if head.len() > 40 {
        format!("{}…", head.chars().take(39).collect::<String>())
    } else {
        head.to_string()
    };
    match warnings {
        Some(rest) if !rest.is_empty() => {
            let count = rest
                .lines()
                .map(str::trim)
                .filter(|line| line.starts_with('•') || line.starts_with("warning:"))
                .count()
                .max(rest.matches("warning:").count())
                .max(1);
            format!(
                "{head} · {count} warning{}",
                if count == 1 { "" } else { "s" }
            )
        }
        _ => head,
    }
}

/// Green for quiet success; amber when warnings rode along; warm red for failures.
pub fn status_color(status: &str) -> rune::Color {
    let lower = status.to_ascii_lowercase();
    if lower.contains("not written")
        || lower.contains("could not")
        || lower.contains("failed")
        || lower.contains("press delete")
        || lower.contains("press again")
        || lower.contains("invalid")
        || lower.contains("wait for")
        || lower.starts_with("pick ")
        || lower.contains("no scenario file")
        || lower.contains("only in this window")
    {
        color("#c44a3a")
    } else if lower.contains("warning") {
        color("#e0a33a")
    } else {
        color("#3d7a52")
    }
}

fn label_style(k: &Kit) -> TextStyle {
    TextStyle {
        weight: 650.0,
        tracking: 0.12,
        ..k.ty.small
    }
}

pub fn color(hex: &str) -> rune::Color {
    match rune::color::hex(hex) {
        Some(color) => color,
        None => rune::oklch(0.2, 0.01, 50.0),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        COVER_CARD_W, COVER_GAP, cover_columns, cover_initials, toolbar_status, ui_zoom,
    };

    #[test]
    fn cover_initials_take_the_first_letters_of_title_words() {
        assert_eq!(cover_initials("Ember Hollow"), "EH");
        assert_eq!(cover_initials("The Haunting"), "TH");
        assert_eq!(cover_initials("   "), "·");
    }

    #[test]
    fn toolbar_status_summarizes_save_warnings() {
        let full = "Saved revision abcdef12. Start a new campaign to rebuild from the saved scenario.\n\nWarnings:\n• warning: Loose Plank is at The Warehouse\n• warning: The Harbour Inn has 3 things\n";
        assert_eq!(toolbar_status(full), "Saved · abcdef12 · 2 warnings");
        assert_eq!(
            toolbar_status("Saved revision deadbeef. Live scenario: cafe."),
            "Saved · deadbeef"
        );
        assert_eq!(toolbar_status("Playing abbey-wind.mp3."), "");
        assert_eq!(toolbar_status("Stopped."), "");
        assert_eq!(toolbar_status("Stopped playing."), "");
        assert_eq!(
            toolbar_status(
                "Ember Hollow: 4 places. Starting place is The Square. Names and doors line up."
            ),
            "Check complete"
        );
    }

    #[test]
    fn cover_columns_fill_the_measured_shelf_width() {
        assert_eq!(cover_columns(COVER_CARD_W), 1);
        assert_eq!(cover_columns(COVER_CARD_W * 2.0 + COVER_GAP), 2);
        assert_eq!(cover_columns(COVER_CARD_W * 3.0 + COVER_GAP * 2.0), 3);
        assert_eq!(cover_columns(1_200.0), 4);
    }

    #[test]
    fn a_4k_window_at_scale_one_draws_at_twice_the_size() {
        assert_eq!(ui_zoom(1.0, 1.0, (3840.0, 2160.0)), 2.0);
        assert_eq!(ui_zoom(2.0, 2.0, (1920.0, 1080.0)), 2.0);
    }

    #[test]
    fn a_retina_window_stays_at_its_own_scale() {
        assert_eq!(ui_zoom(1.0, 2.0, (1512.0, 982.0)), 1.0);
        assert_eq!(ui_zoom(1.0, 2.0, (1200.0, 760.0)), 1.0);
    }

    #[test]
    fn a_small_unscaled_window_keeps_a_desk_width_layout() {
        assert_eq!(ui_zoom(1.0, 1.0, (1200.0, 760.0)), 1.0);
        let zoom = ui_zoom(1.0, 1.0, (1600.0, 1000.0));
        assert!((zoom - 1600.0 / 1080.0).abs() < 0.001);
        assert_eq!(ui_zoom(zoom, 1.0 * zoom, (1600.0 / zoom, 1000.0 / zoom)), zoom);
    }
}
