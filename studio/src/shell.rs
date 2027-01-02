//! Window chrome shared by the library, the scenario board, and the rules shelf.
//!
//! One theme: the folk palette from `site/index.html` (ink `#181511`, bone
//! `#F5E8D0`, red `#851F1B`). Headlines are IM FELL English, labels are IM FELL
//! English SC, and body type is Alegreya. The app sits on ink; bone is the type.

use rune::{
    Cx, El, Family, Icon, Pixels, SurfaceFit, TextEdit, TextStyle, col, el, icon, row, text,
};
use rune_kit::shell::{SidebarSection, SplitView, Toolbar};

use crate::icons;
use rune_kit::{
    Button, ButtonVariant, ControlSize, Field, IconButton, IconButtonVariant, Kit, PaletteFocus,
    PaletteSeed, Radius, SidebarRow, TextArea, TextInput, glyphs,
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
    let prev = if prev.is_finite() && prev > 0.1 {
        prev
    } else {
        1.0
    };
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

/// Display-fit zoom times the user's ⌘+/⌘− preference. Same clamp a page zoom allows.
pub fn applied_ui_zoom(auto: f32, user: f32) -> f32 {
    let auto = if auto.is_finite() && auto > 0.0 {
        auto
    } else {
        1.0
    };
    let user = if user.is_finite() && user > 0.0 {
        user
    } else {
        1.0
    };
    (auto * user).clamp(0.25, 5.0)
}

/// Step factor for ⌘= / ⌘−, matching common page-zoom increments.
pub const UI_ZOOM_STEP: f32 = 1.1;
pub const UI_ZOOM_USER_MIN: f32 = 0.5;
pub const UI_ZOOM_USER_MAX: f32 = 3.0;

/// Nudge a user zoom preference one step larger (`direction > 0`) or smaller.
pub fn nudge_user_zoom(user: f32, direction: i8) -> f32 {
    let user = if user.is_finite() && user > 0.0 {
        user
    } else {
        1.0
    };
    let next = if direction >= 0 {
        user * UI_ZOOM_STEP
    } else {
        user / UI_ZOOM_STEP
    };
    ((next * 100.0).round() / 100.0).clamp(UI_ZOOM_USER_MIN, UI_ZOOM_USER_MAX)
}

/// The same Kit drawn for a bone page: dark ink on paper, the red for the active mark.
/// Pass it to anything that sits on paper and its buttons, fields and tabs follow.
pub fn paper_kit() -> Kit {
    let mut kit = Kit::from_palette_focus(
        PaletteSeed {
            bg: crate::paper::paper(),
            fg: crate::paper::ink(),
            accent: brass(),
        },
        PaletteFocus::Accent,
    );
    kit.radius = Radius {
        xs: 0.0,
        sm: 0.0,
        md: 0.0,
        lg: 2.0,
        xl: 2.0,
    };
    flat(kit)
}

/// Solid buttons are one flat colour, as printed ink is. The kit's own sheen and drop shadow
/// read as smudges on paper.
fn flat(mut kit: Kit) -> Kit {
    kit.c.submit_highlight = kit.c.submit_highlight.alpha(0.0);
    kit.elevation.button_contrast.clear();
    kit
}

pub fn theme() -> Kit {
    let mut kit = Kit::from_palette_focus(
        PaletteSeed {
            bg: ink(),
            fg: bone(),
            accent: brass(),
        },
        PaletteFocus::Accent,
    );
    // Square cuts, matching the site's frames. A little radius only on the largest plates.
    kit.radius = Radius {
        xs: 0.0,
        sm: 0.0,
        md: 0.0,
        lg: 2.0,
        xl: 2.0,
    };
    flat(kit)
}

/// Drawn, branded tips (not AppKit). Snappy show; bone on ink-deep plate.
pub fn help_look(k: &Kit) -> rune::HelpLook {
    rune_kit::TooltipStyle::from_kit(k, rune_kit::TooltipAppearance::Compact)
        .fill(ink_deep())
        .ink(bone())
        .border(1.0, bone().alpha(0.14))
        .radius(4.0)
        .help_look()
        .delay(0.18)
        .skip_delay(0.08)
}

/// Narrower than this, Studio shows one pane at a time.
pub const PHONE_W: f32 = 720.0;

/// A side panel shows only when there is something in it: a record, a listing, a step.
fn has_inspector(s: &Studio) -> bool {
    use crate::model::DesignTool;
    match s.surface {
        Surface::Rules if s.book.is_none() => {
            !s.rules_mine && (s.shop_pick.is_some() || s.platform.store.pick.is_some())
        }
        Surface::Rules => match s.design_tool() {
            Some(DesignTool::Overview) => false,
            Some(DesignTool::Engine) => {
                crate::procedure_ui::pane(s) != "procedures" || crate::procedure_ui::inspects(s)
            }
            _ => true,
        },
        Surface::Exchange => s.shop_pick.is_some(),
        Surface::Board => s.shows_board_inspector() && !crate::board::about(s),
        Surface::Library => crate::library::inspects(s),
        Surface::Play | Surface::Home | Surface::Desk | Surface::Review => true,
        _ => false,
    }
}

pub fn frame(s: &Studio, cx: &mut Cx<Studio>, k: &Kit, sidebar: El, main: El, inspector: El) -> El {
    let phone = cx.window_size().0 < PHONE_W;
    s.phone.set(phone);
    let attach_inspector = has_inspector(s);
    let (main, inspector) = if phone && attach_inspector && s.phone_side {
        (inspector, None)
    } else if phone {
        (main, None)
    } else {
        (main, attach_inspector.then_some(inspector))
    };
    let mut page = row().w_full().h_full().min_h(0.0).min_w(0.0);
    if !phone {
        page = page.child(sidebar);
    }
    let mut trailing = actions(s, k);
    let paper = matches!(
        s.surface,
        Surface::News
            | Surface::Play
            | Surface::Custom
            | Surface::Assets
            | Surface::PackImport
            | Surface::Account
            | Surface::Users
    );
    // On a phone the side panel can take the page's place, and it is drawn for ink.
    let side_as_page = phone && attach_inspector && s.phone_side;
    let main = if paper && !side_as_page {
        main.fill(crate::paper::paper())
    } else {
        main
    };
    let main = main.grow(1.0).min_h(0.0).min_w(0.0).clip_soft(0.0);
    let page = if phone && matches!(s.surface, Surface::Board | Surface::Rules) {
        // A document has more actions than a phone's toolbar holds, so they get their own lines.
        let lines = trailing.w_full().wrap().px(12.0).py(6.0);
        trailing = row();
        page.child(
            col()
                .w_full()
                .h_full()
                .min_h(0.0)
                .min_w(0.0)
                .child(lines)
                .child(main),
        )
    } else {
        page.child(main)
    };
    let scenario = in_scenario(s);
    let crumb = if scenario {
        s.open_scenario()
            .map(|scene| (scene.title.clone(), crate::board::page_name(s).to_string()))
    } else {
        s.ruleset_crumb()
    };
    let title = match crumb {
        Some((ruleset, page)) => {
            let mut trail = row().gap(8.0).center_y().min_w(0.0);
            if let Some(label) = crate::find::back_label(s) {
                trail = trail.child(
                    Button::new("‹")
                        .variant(ButtonVariant::Outline)
                        .help(format!("Back to {label}"))
                        .on_press(|studio: &mut Studio| crate::find::back(studio))
                        .build(k)
                        .key("find-back"),
                );
            }
            let slash = || {
                text("/".to_owned())
                    .font(sans(k, 16.0))
                    .color(muted().alpha(0.6))
                    .selection_enabled(false)
                    .a11y_hidden()
            };
            trail = trail
                .child(
                    text(if scenario { "Scenarios" } else { "Rulesets" }.to_owned())
                        .font(sans(k, 16.0))
                        .color(muted())
                        .selection_enabled(false)
                        .role("button")
                        .focusable(true)
                        .press_on_return()
                        .on_press(move |s: &mut Studio| {
                            if scenario {
                                s.show_custom();
                            } else {
                                s.show_my_rules();
                            }
                        })
                        .key("toolbar-back"),
                )
                .child(slash());
            // The menu beside the bar names the ruleset. On a phone that menu is folded.
            if phone || !s.sidebar.is_open() {
                trail = trail
                    .child(
                        text(ruleset)
                            .font(sans(k, 16.0))
                            .color(muted())
                            .min_w(0.0)
                            .truncate_fade()
                            .selection_enabled(false),
                    )
                    .child(slash());
            }
            trail.child(
                text(page)
                    .font(serif(k, 21.0))
                    .color(bone())
                    .min_w(0.0)
                    .truncate_fade()
                    .selection_enabled(false)
                    .key("toolbar-page"),
            )
        }
        None => text(s.toolbar_title())
            .font(serif(k, 18.0))
            .color(bone())
            .min_w(0.0)
            .truncate_fade()
            .selection_enabled(false),
    };
    if phone && attach_inspector {
        let (label, help) = if s.phone_side {
            ("Story", "Back to the main pane")
        } else {
            ("Details", "Show the side panel")
        };
        trailing = row().gap(8.0).center_y().shrink().child(trailing).child(
            Button::new(label)
                .variant(ButtonVariant::Outline)
                .help(help)
                .on_press(|s: &mut Studio| s.phone_side = !s.phone_side)
                .build(k)
                .key("phone-side"),
        );
    }
    let toolbar = Toolbar::new().leading(title).trailing(trailing);
    // The bar has one width. The open ruleset's menu adds its own beside it.
    let width = if in_project(s) && cx.window_size().0 < NARROW_W {
        RAIL_W + PROJECT_NARROW_W
    } else if in_project(s) {
        RAIL_W + PROJECT_W
    } else {
        RAIL_W
    };
    let mut nav = rune_kit::shell::PaneState::new(width).range(width, width);
    nav.set_open(s.sidebar.is_open());
    // At the table and on a phone the navigation starts folded, so its toggle stays in reach.
    let toggle = s.surface == Surface::Desk || phone;
    let lift = Lift {
        bar: !toggle && cx.titlebar_inset() == 0.0,
        menu: !toggle,
    };
    let mut split = SplitView::new(page)
        .sidebar(
            &nav,
            |s: &mut Studio| &mut s.sidebar,
            system_nav(s, k, lift),
        )
        .toolbar(toolbar)
        .titlebar_inset(cx.titlebar_inset())
        .flat_main(true)
        .frame_inset(0.0)
        .reduced_motion(cx.is_reduced_motion());
    // A rule editor has a persistent inspector. Let the document toolbar
    // span it so a narrow step list cannot push Save into the inspector.
    if !scenario && (s.surface != Surface::Rules || s.book.is_none()) {
        split = split.toolbar_in_panel();
    }
    if !toggle {
        split = split.hide_sidebar_toggle();
    }
    if let Some(inspector) = inspector {
        split = split.inspector(&s.inspector, |s: &mut Studio| &mut s.inspector, inspector);
    }
    split.build(k)
}

/// The bar that never changes: the same places, in the same order, on every page.
pub const RAIL_W: f32 = 84.0;
/// The open ruleset's own menu, beside the bar.
pub const PROJECT_W: f32 = 212.0;
/// The same menu in a window narrower than `NARROW_W`, where the page needs the room.
const PROJECT_NARROW_W: f32 = 176.0;
const NARROW_W: f32 = 1100.0;

/// A ruleset or a scenario is open, so its pages are listed beside the bar.
pub fn in_project(s: &Studio) -> bool {
    (s.book.is_some() && matches!(s.surface, Surface::Rules | Surface::Desk)) || in_scenario(s)
}

/// A scenario is open on its board.
pub fn in_scenario(s: &Studio) -> bool {
    s.surface == Surface::Board && s.open_scenario().is_some()
}

/// Which parts of the navigation start level with the page title. A Mac window keeps its
/// three buttons above the bar; the open project's menu stands clear of them.
#[derive(Clone, Copy)]
struct Lift {
    bar: bool,
    menu: bool,
}

/// `content` from the top of the window when `lift`, otherwise from under the title row.
fn from_top(content: El, lift: bool) -> El {
    let top = if lift {
        -rune_kit::shell::TOOLBAR_HEIGHT
    } else {
        0.0
    };
    col()
        .h_full()
        .min_h(0.0)
        .child(content.pin(Some(0.0), Some(top), Some(0.0), Some(0.0)))
}

fn system_nav(s: &Studio, k: &Kit, lift: Lift) -> El {
    let nav = row().key("sidebar").w_full().h_full().min_h(0.0);
    let nav = nav.child(from_top(app_rail(s, k), lift.bar).w(RAIL_W).shrink());
    if !in_project(s) {
        return nav;
    }
    let menu = if in_scenario(s) {
        scenario_nav(s, k)
    } else {
        project_nav(s, k)
    };
    nav.child(
        from_top(menu, lift.menu)
            .grow(1.0)
            .min_w(0.0)
            .border_sides([0.0, 0.0, 0.0, 1.0], k.c.border_muted),
    )
}

/// Play, what you make, and the store. Account stays at the foot.
fn app_rail(s: &Studio, k: &Kit) -> El {
    let shop = matches!(s.surface, Surface::Exchange | Surface::Library)
        || (s.surface == Surface::Rules && !s.rules_mine)
        || (s.surface == Surface::Assets && !s.assets_mine);
    let mut places = col()
        .key("rail-places")
        .role("list")
        .label("Enedi")
        .w_full()
        .gap(4.0)
        .items_center()
        .child(rail_row(
            k,
            &icons::LANTERN,
            if s.desk.is_some() { "Playing" } else { "Play" },
            "nav-play",
            s.surface == Surface::Play || (s.surface == Surface::Desk && !in_project(s)),
            |s| s.show_play(),
        ))
        .child(rail_row(
            k,
            &icons::JOURNAL_SCENARIO,
            "Scenarios",
            "nav-custom",
            matches!(
                s.surface,
                Surface::Custom | Surface::Board | Surface::PackImport
            ),
            |s| s.show_custom(),
        ))
        .child(rail_row(
            k,
            &icons::TOME,
            "Rulesets",
            "nav-my-rules",
            (s.surface == Surface::Rules && s.rules_mine)
                || (s.surface == Surface::Desk && in_project(s)),
            |s| s.show_my_rules(),
        ))
        .child(rail_row(
            k,
            &icons::VAULT,
            "Assets",
            "nav-assets",
            s.surface == Surface::Assets && s.assets_mine,
            |s| s.show_assets(true, AssetKind::Shelf),
        ))
        .child(rail_row(
            k,
            &icons::CREST,
            "Shop",
            "open-exchange",
            shop,
            |s| s.show_library(),
        ))
        .child(rail_row(
            k,
            &icons::SEAL,
            "News",
            "nav-news",
            s.surface == Surface::News,
            |s| s.show_news(),
        ));
    if s.platform.admin {
        let pending = s.platform.store.pending_count() + s.platform.store.open_reports();
        places = places
            .child(
                el().w(40.0)
                    .h(1.0)
                    .fill(k.c.border_muted)
                    .a11y_hidden()
                    .key("nav-divider-admin"),
            )
            .child(rail_row(
                k,
                &icons::RAIL_YOU,
                "Users",
                "nav-users",
                s.surface == Surface::Users,
                |s| s.show_users(),
            ))
            .child(rail_row(
                k,
                &icons::QUILL_SEAL,
                &if pending > 0 {
                    format!("Review {pending}")
                } else {
                    "Review".to_owned()
                },
                "nav-review",
                s.surface == Surface::Review,
                |s| s.show_review(),
            ));
    }
    col()
        .key("app-rail")
        .min_h(0.0)
        .items_center()
        .child(
            icon(&icons::ENEDI, 32.0)
                .color(bone())
                .center()
                .size(72.0, rune_kit::shell::TOOLBAR_HEIGHT)
                .label("Enedi Engine, home")
                .role("button")
                .on_press(|s: &mut Studio| s.show_home())
                .key("enedi-sidebar-brand"),
        )
        .child(
            col()
                .key("sidebar-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .pt(6.0)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(places),
        )
        .child(col().w_full().items_center().py(8.0).child(rail_row(
            k,
            &icons::GEAR,
            "Account",
            "nav-account",
            s.surface == Surface::Account,
            |s| s.show_account(),
        )))
}

/// One place on the bar: its mark over its name, so neither has to be guessed.
fn rail_row(
    k: &Kit,
    mark: &'static Icon,
    label: &str,
    key: &str,
    on: bool,
    go: impl Fn(&mut Studio) + 'static,
) -> El {
    let ink = if on { bone() } else { muted() };
    let place = col()
        .size(72.0, 54.0)
        .center()
        .gap(4.0)
        .radius(2.0)
        .fill(if on {
            brass()
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(if on { brass() } else { ink_raise() })
        .child(icon(mark, 20.0).color(ink).a11y_hidden())
        .child(
            text(label.to_owned())
                .font(sans(k, 13.0))
                .color(ink)
                .selection_enabled(false),
        )
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .press_on_return()
        .on_press(move |s: &mut Studio| go(s))
        .key(key.to_owned());
    if on {
        place.current(rune::Current::Page)
    } else {
        place
    }
}

/// The open ruleset: its name, then its pages in four groups.
fn project_nav(s: &Studio, k: &Kit) -> El {
    use crate::model::DesignTool;
    const GROUPS: &[(&str, &[DesignTool])] = &[
        (
            "Ruleset",
            &[
                DesignTool::Overview,
                DesignTool::Book,
                DesignTool::Engine,
                DesignTool::Values,
            ],
        ),
        (
            "Design",
            &[
                DesignTool::Characters,
                DesignTool::Kit,
                DesignTool::World,
                DesignTool::Table,
            ],
        ),
        ("GM material", &[DesignTool::Scenario, DesignTool::GmDesk]),
        ("Verification", &[DesignTool::TryIt, DesignTool::Review]),
    ];
    // Each design row is its own Tab stop. The kit Sidebar is one stop that
    // lands on the selected row, which left Engine values off the Engine page.
    let mut list = col()
        .key("sidebar-list")
        .role("list")
        .label("Ruleset pages")
        .w_full()
        .px(8.0)
        .pb(8.0);
    for (title, tools) in GROUPS {
        let mut section = SidebarSection::new(*title).key(format!("rail-group-{title}"));
        for tool in *tools {
            section = section.row(design_row(s, k, *tool));
        }
        list = list.child(section.build(k));
    }
    let name = s
        .open_book_doc()
        .map(|book| book.name.clone())
        .unwrap_or_default();
    open_menu(
        k,
        &name,
        "Change ruleset",
        "Open this page on another ruleset",
        "design-change",
        |s| s.change_design_ruleset(),
        list,
    )
}

/// The open scenario: its name, its pages, then what is on the page in view.
fn scenario_nav(s: &Studio, k: &Kit) -> El {
    use crate::model::Section;
    let Some(scene) = s.open_scenario() else {
        return col();
    };
    let about = crate::board::about(s);
    let mut pages = SidebarSection::new("Scenario").key("scenario-pages").row(
        SidebarRow::new("About")
            .icon(&icons::JOURNAL_SCENARIO)
            .selected(about)
            .on_select(|s: &mut Studio, _| s.edit_scenario())
            .build(k)
            .key("edit-scenario")
            .press_on_return(),
    );
    for (section, name) in crate::board::PAGES {
        let index = section.index();
        let (mark, count) = match section {
            Section::Locations => (&icons::MAP, scene.places.len()),
            Section::People => (&icons::RAIL_YOU, scene.people.len()),
            Section::Items => (
                &icons::CHEST,
                scene.items.iter().filter(|item| !item.is_gear()).count(),
            ),
            Section::Weapons => (
                &icons::VAULT,
                scene.items.iter().filter(|item| item.is_gear()).count(),
            ),
            Section::Flow => (
                &icons::JOURNAL_EVIDENCE,
                scene.facts.len() + scene.aims.len(),
            ),
            Section::Sheets => (&icons::SCROLL, scene.sheets.len()),
            Section::Rules => (&icons::GEAR, 0),
            Section::Stats => (&icons::OUTCOMES, 0),
        };
        let mut row = SidebarRow::new(*name)
            .icon(mark)
            .selected(!about && s.section == *section)
            .on_select(move |s: &mut Studio, _| s.set_section(index));
        if count > 0 {
            row = row.detail(count.to_string());
        }
        pages = pages.row(
            row.build(k)
                .key(format!("section-{index}"))
                .press_on_return(),
        );
    }
    let mut list = col()
        .key("sidebar-list")
        .role("list")
        .label("Scenario pages")
        .w_full()
        .px(8.0)
        .pb(8.0)
        .child(pages.build(k));
    if !about {
        list = list.children(crate::board::outline(s, k));
    }
    open_menu(
        k,
        &scene.title,
        "Change scenario",
        "Open another scenario",
        "scenario-change",
        |s| s.show_custom(),
        list,
    )
}

/// The menu beside the bar: the name of what is open, then its list.
fn open_menu(
    k: &Kit,
    name: &str,
    change: &str,
    help: &'static str,
    key: &str,
    on_change: impl Fn(&mut Studio) + 'static,
    list: El,
) -> El {
    col()
        .key("project-nav")
        .min_h(0.0)
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .h(rune_kit::shell::TOOLBAR_HEIGHT)
                .px(16.0)
                .gap(6.0)
                .center_y()
                .hover_fill(ink_raise())
                .child(
                    text(name.to_owned())
                        .font(serif(k, 20.0))
                        .color(bone())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate_fade()
                        .selection_enabled(false),
                )
                .child(
                    icon(k.glyph.triangle_down, 12.0)
                        .color(muted())
                        .a11y_hidden(),
                )
                .role("button")
                .label(format!("{name}. {change}"))
                .help(help)
                .focusable(true)
                .press_on_return()
                .on_press(move |s: &mut Studio| on_change(s))
                .key(key.to_owned()),
        )
        .child(
            col()
                .key("project-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        )
}

fn design_row(s: &Studio, k: &Kit, tool: crate::model::DesignTool) -> El {
    use crate::model::DesignTool;
    let active = s.design_tool();
    let on = if tool == DesignTool::GmDesk {
        active == Some(tool)
            || (s.surface == Surface::Desk && s.desk_face == crate::model::DeskFace::Gm)
    } else {
        active == Some(tool)
    };
    let mut row = SidebarRow::new(tool.label())
        .icon(ruleset_icon(tool))
        .selected(on)
        .on_select(move |studio: &mut Studio, _| studio.show_design(tool));
    if let Some(count) = s.design_count(tool) {
        row = row.detail(count.to_string());
    }
    row.build(k).key(tool.key()).press_on_return()
}

fn ruleset_icon(tool: crate::model::DesignTool) -> &'static Icon {
    use crate::model::DesignTool;
    match tool {
        DesignTool::Overview => &icons::MAP,
        DesignTool::Engine => &icons::GEAR,
        DesignTool::Values => &icons::OUTCOMES,
        DesignTool::Characters => &icons::RAIL_YOU,
        DesignTool::Kit => &icons::CHEST,
        DesignTool::World => &icons::DOOR,
        DesignTool::Table => &icons::SCROLL,
        DesignTool::Book => &icons::CHAINED_TOME,
        DesignTool::Scenario => &icons::JOURNAL_SCENARIO,
        DesignTool::TryIt => &icons::LANTERN,
        DesignTool::Review => &icons::QUILL_SEAL,
        DesignTool::GmDesk => &icons::LANTERN,
    }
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
        .key("entry-title")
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

/// A question over the page: a paper card with its own title, body and buttons.
pub fn dialog(
    key: &str,
    title: &str,
    window: (f32, f32),
    body: El,
    footer: El,
    on_close: impl Fn(&mut Studio) + Clone + 'static,
) -> El {
    let k = &paper_kit();
    let outside = on_close.clone();
    el().key(format!("{key}-scrim"))
        .absolute(0.0, 0.0)
        .w(window.0)
        .h(window.1)
        .fill(ink_deep().alpha(0.72))
        .center()
        .on_press(move |s: &mut Studio| outside(s))
        .child(
            col()
                .key(key.to_owned())
                .w((window.0 - 32.0).min(560.0))
                .max_h((window.1 - 64.0).max(240.0))
                .min_h(0.0)
                .fill(crate::paper::paper())
                .radius(2.0)
                .clip_soft(0.0)
                .on_press(|_: &mut Studio| {})
                .modal(false, move |s: &mut Studio| on_close(s))
                .role("dialog")
                .label(title.to_owned())
                .child(
                    text(title.to_owned())
                        .font(serif(k, 28.0))
                        .color(crate::paper::ink())
                        .px(28.0)
                        .pt(24.0)
                        .pb(12.0),
                )
                .child(
                    col()
                        .w_full()
                        .max_h((window.1 - 220.0).max(160.0))
                        .scroll(rune::ScrollSpec {
                            stick_bottom: false,
                        })
                        .px(28.0)
                        .child(body),
                )
                .child(
                    row()
                        .w_full()
                        .justify_end()
                        .gap(8.0)
                        .px(28.0)
                        .py(18.0)
                        .child(footer),
                ),
        )
}

/// The shop's three shelves. The same control sits at the top of each.
pub fn shop_sections(s: &Studio, k: &Kit) -> El {
    let on = match s.surface {
        Surface::Library => 0,
        Surface::Rules => 1,
        _ => 2,
    };
    rune_kit::SegmentedControl::new(&["Scenarios", "Rulesets", "Assets"], Some(on))
        .label("Shop section")
        .fit()
        .on_pick(|s: &mut Studio, i, _| match i {
            0 => s.show_shop(crate::model::ShopSection::Scenarios),
            1 => s.show_shop(crate::model::ShopSection::Rules),
            _ => s.show_shop(crate::model::ShopSection::Assets),
        })
        .build(k)
        .key("shop-section")
}

/// A shelf cover. Grids wrap these to however many fit the width.
pub fn cover(k: &Kit, title: &str, foot: &str, on: bool) -> El {
    cover_with_art(k, title, foot, on, None)
}

/// A shelf cover that shows scenario art when present, otherwise a monogram plate.
pub fn cover_with_art(k: &Kit, title: &str, foot: &str, on: bool, pixels: Option<&Pixels>) -> El {
    let (border, fill, name, note) = match (k.dark, on) {
        (true, true) => (brass(), ink_raise(), bone(), muted()),
        (true, false) => (ink_raise(), ink_deep(), bone(), muted()),
        (false, _) => (
            if on {
                brass()
            } else {
                crate::paper::ink().alpha(0.22)
            },
            color("#FBF3E4"),
            crate::paper::ink(),
            color("#5C5348"),
        ),
    };
    let label = if foot.is_empty() {
        title.to_owned()
    } else {
        format!("{title}. {foot}")
    };
    col()
        .size(COVER_CARD_W, COVER_CARD_H)
        .padding(10.0)
        .gap(5.0)
        .radius(2.0)
        .fill(fill)
        .border(if on { 2.0 } else { 1.0 }, border)
        .clip_soft(0.0)
        .label(label)
        .child(cover_plate(k, title, on, pixels))
        .child(
            text(title.to_owned())
                .font(cover_title(k))
                .color(name)
                .wrap()
                .w_full()
                .min_w(0.0),
        )
        .child(
            text(foot.to_owned())
                .font(k.ty.small)
                .color(note)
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
        .size(COVER_CARD_W, COVER_CARD_H)
        .radius(2.0)
        .fill(color("#121A24"))
        .border(1.0, color("#243447"))
        .clip_soft(0.0)
        .label(label);
    if let Some(pixels) = pixels {
        card = card.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .pixels_fit(pixels, SurfaceFit::Fill)
                .a11y_hidden(),
        );
    } else {
        card = card.child(cover_placeholder(k, title, false).pin(
            Some(0.0),
            Some(0.0),
            Some(0.0),
            Some(0.0),
        ));
    }
    card.child(
        col()
            .pin(Some(0.0), None, Some(0.0), Some(0.0))
            .padding(8.0)
            .gap(3.0)
            .min_w(0.0)
            .fill(color("#1B2838").alpha(0.78))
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
                    .color(color("#C4B7A4"))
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
            .min_h(108.0)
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
        .min_h(108.0)
}

fn cover_placeholder(k: &Kit, title: &str, on: bool) -> El {
    let ground = if on { "#243447" } else { "#1B2838" };
    let band = if on { "#2E4055" } else { "#243447" };
    col()
        .center()
        .gap(6.0)
        .radius(2.0)
        .fill(color(ground))
        .clip_soft(0.0)
        .a11y_hidden()
        .child(
            el().pin(Some(0.0), Some(0.0), None, None)
                .size(84.0, 54.0)
                .fill(color(band).alpha(0.55)),
        )
        .child(
            el().pin(None, None, Some(0.0), Some(0.0))
                .size(96.0, 42.0)
                .fill(color(band).alpha(0.35)),
        )
        .child(
            text(cover_initials(title))
                .font(serif(k, 40.0))
                .color(bone()),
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

/// Square icon control with hover tooltip. Prefer this over labeled Outline buttons for
/// inspector / toolbar row actions (move, remove, promote, add).
pub fn icon_action(
    k: &Kit,
    mark: &'static Icon,
    tip: impl Into<String>,
    key: impl Into<String>,
    on_press: impl Fn(&mut Studio) + 'static,
) -> El {
    icon_action_variant(
        k,
        mark,
        tip,
        key,
        IconButtonVariant::Neutral,
        false,
        on_press,
    )
}

/// Like [`icon_action`], but greyed out when `disabled`.
pub fn icon_action_gated(
    k: &Kit,
    mark: &'static Icon,
    tip: impl Into<String>,
    key: impl Into<String>,
    disabled: bool,
    on_press: impl Fn(&mut Studio) + 'static,
) -> El {
    icon_action_variant(
        k,
        mark,
        tip,
        key,
        IconButtonVariant::Neutral,
        disabled,
        on_press,
    )
}

/// Quieter icon action for inline list removes (trigger / layer / beat rows).
pub fn icon_action_ghost(
    k: &Kit,
    mark: &'static Icon,
    tip: impl Into<String>,
    key: impl Into<String>,
    on_press: impl Fn(&mut Studio) + 'static,
) -> El {
    icon_action_variant(k, mark, tip, key, IconButtonVariant::Ghost, false, on_press)
}

fn icon_action_variant(
    k: &Kit,
    mark: &'static Icon,
    tip: impl Into<String>,
    key: impl Into<String>,
    variant: IconButtonVariant,
    disabled: bool,
    on_press: impl Fn(&mut Studio) + 'static,
) -> El {
    let tip = tip.into();
    IconButton::new(mark)
        .variant(variant)
        .control_size(ControlSize::Regular)
        .disabled(disabled)
        .label(tip.clone())
        .help(tip)
        .on_press(on_press)
        .build(k)
        .key(key)
}

/// Kit plus mark for stamp / add-row actions.
pub fn plus_mark() -> &'static Icon {
    &glyphs::PLUS
}

/// Kit minus mark for zoom-out and similar.
pub fn minus_mark() -> &'static Icon {
    &glyphs::MINUS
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
    let confirming = s.pending_delete.as_deref() == Some(pending_key);
    let delete_tip = if confirming {
        format!("Confirm delete {name}")
    } else {
        format!("Delete {name}")
    };
    let archive_tip = if archived {
        format!("Restore {name}")
    } else {
        format!("Archive {name}")
    };
    row()
        .gap(6.0)
        .child(icon_action(
            k,
            if archived {
                &icons::CHEST
            } else {
                &icons::VAULT
            },
            archive_tip,
            archive_key,
            on_archive,
        ))
        .child(if confirming {
            Button::new("Confirm delete")
                .variant(ButtonVariant::Submit)
                .help(format!("Removes {name} from this machine"))
                .on_press(on_delete)
                .build(k)
                .label(format!("Confirm delete {name}"))
                .key(delete_key)
        } else {
            icon_action(k, &icons::TRASH, delete_tip, delete_key, on_delete)
        })
}

pub fn archived_pill(k: &Kit, on: bool) -> El {
    Button::new("Archived")
        .variant(if on {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        })
        .help(if on {
            "Showing archived files"
        } else {
            "Show archived files"
        })
        .on_press(|s: &mut Studio| s.show_archived())
        .build(k)
        .key("view-archived")
}

/// Card plate width used by [`cover`] / [`picture`].
pub const COVER_CARD_W: f32 = 156.0;
/// Card plate height used by [`cover`] / [`picture`].
pub const COVER_CARD_H: f32 = 228.0;
/// Gap between cover cards in a shelf.
pub const COVER_GAP: f32 = 10.0;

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
    card_rows(s, cards, COVER_CARD_W).key("cover-shelf")
}

/// [`cover_rows`] for cards of another width, such as audio cards. Not measured.
pub fn card_rows(s: &Studio, cards: Vec<El>, card_w: f32) -> El {
    let width = s.cover_shelf_w.get().max(card_w);
    let cols = (((width + COVER_GAP) / (card_w + COVER_GAP)).floor() as usize).max(1);
    let mut column = col().w_full().gap(COVER_GAP).items_start();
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
    serif(k, 14.0)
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

/// Joins hard-wrapped lines (YAML block text) into flowing sentences. Blank lines
/// and list items keep their breaks. Same char count as the input, so typed
/// prefixes measured on the raw text still line up.
pub fn reflow(value: &str) -> String {
    let lines: Vec<&str> = value.split('\n').collect();
    let listed = |line: &str| {
        let line = line.trim_start();
        line.starts_with("- ")
            || line.starts_with("* ")
            || line.starts_with("• ")
            || line
                .split_once(". ")
                .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    };
    let mut out = String::with_capacity(value.len());
    for (index, line) in lines.iter().enumerate() {
        out.push_str(line);
        if let Some(next) = lines.get(index + 1) {
            let joins = !line.trim().is_empty() && !next.trim().is_empty() && !listed(next);
            out.push(if joins { ' ' } else { '\n' });
        }
    }
    out
}

pub fn prose(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(k.ty.body)
        .color(if k.dark {
            muted()
        } else {
            crate::paper::soft()
        })
        .wrap()
        .w_full()
        .min_w(0.0)
}

pub fn kicker(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(label_style(k))
        .color(if k.dark { dark_kicker() } else { brass() })
        .wrap()
        .w_full()
        .min_w(0.0)
}

/// Sidebar identity. Stone ink and the ENEDI capitals are the same height, then centered.
/// Kicker for toolbars and other rows. The block `kicker` is `w_full` and will
/// shove later siblings (zoom +, Fit, Check/Save) out of the band.
pub fn kicker_inline(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(label_style(k))
        .color(if k.dark { dark_kicker() } else { brass() })
}

pub fn stack_title(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(serif(k, 18.0))
        .color(if k.dark { bone() } else { crate::paper::ink() })
        .wrap()
        .w_full()
        .min_w(0.0)
}

/// Shop inspector row: owned → disabled In library; else Add to Cart + Buy.
pub fn shop_purchase_actions(
    k: &Kit,
    owned: bool,
    in_cart: bool,
    item_id: &str,
    title: &str,
    cart_id: &str,
    on_buy: impl Fn(&mut Studio) + 'static,
) -> El {
    let cart_key = cart_id.to_string();
    let cart_title = title.to_string();
    let mut row = row().gap(8.0).w_full().min_w(0.0);
    if owned {
        row = row.child(
            Button::new("In library")
                .variant(ButtonVariant::Outline)
                .disabled(true)
                .help("Already in your library")
                .on_press(|_: &mut Studio| {})
                .build(k)
                .key(format!("shop-owned-{item_id}")),
        );
    } else {
        row = row
            .child(
                Button::new(if in_cart { "In cart" } else { "Add to Cart" })
                    .variant(if in_cart {
                        ButtonVariant::Submit
                    } else {
                        ButtonVariant::Outline
                    })
                    .on_press(move |s: &mut Studio| {
                        s.toggle_shop_cart(&cart_key, &cart_title);
                    })
                    .build(k)
                    .key(format!("shop-cart-{item_id}")),
            )
            .child(
                Button::new("Buy")
                    .variant(ButtonVariant::Submit)
                    .on_press(on_buy)
                    .build(k)
                    .key(format!("shop-buy-{item_id}")),
            );
    }
    row
}

/// Ownership blurb for items not yet owned. Owned state is the In library button.
pub fn shop_library_line(k: &Kit, owned: bool) -> El {
    if owned {
        return col().key("shop-library-line");
    }
    prose(k, "Not in your library yet.").key("shop-library-line")
}

/// Catalog lock banner with Make a copy.
pub fn ownership_lock_banner(
    k: &Kit,
    kind: &str,
    copy_id: &str,
    on_copy: impl Fn(&mut Studio) + 'static,
) -> El {
    col()
        .gap(8.0)
        .w_full()
        .min_w(0.0)
        .key(format!("ownership-lock-{copy_id}"))
        .child(prose(k, &format!("Catalog {kind} — make a copy to edit.")))
        .child(
            Button::new("Make a copy")
                .variant(ButtonVariant::Submit)
                .help("Create an editable copy that keeps the original designer")
                .on_press(on_copy)
                .build(k)
                .key(format!("ownership-copy-{copy_id}")),
        )
}

/// Editable credit roles for authoring. Role label + separate value field.
/// Draft keys must be seeded as `{prefix}-credit-{role}` before build.
pub fn credit_editor(
    k: &Kit,
    s: &Studio,
    key_prefix: &str,
    on_change: impl Fn(&mut Studio, &str, String) + Clone + 'static,
) -> El {
    let mut column = col()
        .gap(8.0)
        .w_full()
        .min_w(0.0)
        .key(format!("{key_prefix}-credit-editor"));
    for (role, label) in [
        ("designer", "Designer"),
        ("author", "Author"),
        ("publisher", "Publisher"),
        ("developer", "Developer"),
    ] {
        let draft_key = format!("{key_prefix}-credit-{role}");
        let Some(edit) = s.drafts.get(&draft_key) else {
            continue;
        };
        let change = on_change.clone();
        let role_key = role.to_string();
        let prefix = key_prefix.to_string();
        column = column.child(
            Field::new()
                .label(label)
                .control(
                    TextInput::new(edit)
                        .label(label)
                        .width(None)
                        .on_edit({
                            let draft_key = draft_key.clone();
                            move |s: &mut Studio| {
                                s.drafts
                                    .entry(draft_key.clone())
                                    .or_insert_with(|| TextEdit::new(""))
                            }
                        })
                        .on_change({
                            let role = role_key.clone();
                            let draft_key = draft_key.clone();
                            let change = change.clone();
                            move |s: &mut Studio, _| {
                                let text = s
                                    .drafts
                                    .get(&draft_key)
                                    .map(|e| e.text.clone())
                                    .unwrap_or_default();
                                change(s, &role, text);
                            }
                        })
                        .build(k)
                        .key(format!("{prefix}-credit-{role}")),
                )
                .build(k),
        );
    }
    column
}

/// Attribution for shop inspectors: role label + separate value chip per field.
///
/// Do not jam role and name into one chip. The value chip is the future filter target.
pub fn shop_credit_pills(k: &Kit, credit: &crate::model::Credits) -> El {
    let roles = credit.roles();
    if roles.is_empty() {
        return col().key("shop-credit");
    }
    let mut column = col()
        .gap(8.0)
        .w_full()
        .min_w(0.0)
        .items_start()
        .key("shop-credit");
    for (index, (role, name)) in roles.into_iter().enumerate() {
        column = column.child(
            col()
                .gap(4.0)
                .items_start()
                .shrink()
                .key(format!("shop-credit-row-{index}"))
                .child(kicker(k, role))
                .child(shop_credit_value(k, role, name, index)),
        );
    }
    column
}

fn shop_credit_value(k: &Kit, role: &str, name: &str, index: usize) -> El {
    // Value only — hug the text; do not stretch to the inspector width.
    row()
        .padding(6.0)
        .pl(8.0)
        .pr(8.0)
        .radius(2.0)
        .border(1.0, ink_raise())
        .fill(ink_deep())
        .shrink()
        .key(format!("shop-credit-value-{index}-{role}"))
        .child(text(name.to_owned()).font(k.ty.small).color(bone()))
}

/// Site `--ink`
pub fn ink() -> rune::Color {
    color("#181511")
}

/// A fine border that suits the surface the Kit is drawn for.
pub fn edge(k: &Kit) -> rune::Color {
    if k.dark {
        cream().alpha(0.10)
    } else {
        crate::paper::ink().alpha(0.18)
    }
}

/// Type at full strength on the ground the Kit is drawn for.
pub fn strong(k: &Kit) -> rune::Color {
    if k.dark { bone() } else { crate::paper::ink() }
}

/// Secondary type on the same ground.
pub fn quiet(k: &Kit) -> rune::Color {
    if k.dark {
        muted()
    } else {
        crate::paper::soft()
    }
}

/// A card that sits on the page.
pub fn plate(k: &Kit) -> rune::Color {
    if k.dark { ink_deep() } else { bone_2() }
}

/// The edge of such a card, and an empty track.
pub fn line(k: &Kit) -> rune::Color {
    if k.dark {
        ink_raise()
    } else {
        crate::paper::ink().alpha(0.22)
    }
}

/// The page itself.
pub fn ground(k: &Kit) -> rune::Color {
    if k.dark { ink() } else { crate::paper::paper() }
}

/// A step under ink, for plates that sit on the page.
pub fn ink_deep() -> rune::Color {
    color("#100E0C")
}

/// A step above ink, for borders and raised dark plates.
pub fn ink_raise() -> rune::Color {
    color("#2A2622")
}

/// Site `--bone`
pub fn bone() -> rune::Color {
    color("#F5E8D0")
}

/// A lighter bone, for a card sitting on bone.
pub fn bone_2() -> rune::Color {
    color("#FBF3E4")
}

/// Site red. The name stays `brass` so existing call sites keep one accent.
pub fn brass() -> rune::Color {
    color("#851F1B")
}

/// Kickers on ink. Oxblood text on ink is below 4.5:1.
pub fn dark_kicker() -> rune::Color {
    color("#C4AA88")
}

/// Secondary type on an ink plate.
pub fn muted() -> rune::Color {
    color("#C9BBA8")
}

/// Alias — prefer [`bone`] for new call sites.
pub fn cream() -> rune::Color {
    bone()
}

/// Site headlines. IM FELL English has one weight; heavier requests faux-bold.
pub fn serif(k: &Kit, size: f32) -> TextStyle {
    TextStyle {
        family: Family::Named("IM FELL English"),
        size,
        weight: 400.0,
        tracking: 0.0,
        ..k.ty.body_medium
    }
}

/// Site body.
pub fn sans(k: &Kit, size: f32) -> TextStyle {
    TextStyle {
        family: Family::Named("Alegreya"),
        size,
        weight: 400.0,
        ..k.ty.body
    }
}

/// Site labels. The small-caps face draws the capitals; do not also uppercase the string.
pub fn small_caps(k: &Kit, size: f32) -> TextStyle {
    TextStyle {
        family: Family::Named("IM FELL English SC"),
        size,
        weight: 400.0,
        tracking: 0.04 * size,
        ..k.ty.body
    }
}

/// What the last action said. A refused save on a rules page shows here too.
fn toolbar_note(s: &Studio, k: &Kit) -> Option<El> {
    let status = current_status(s);
    let summary = toolbar_status(status);
    if summary.is_empty() {
        return None;
    }
    // Prefer room for Check/Save over a long status; full text stays in the inspector.
    let status_cap = if s.dirty { 140.0 } else { 220.0 };
    Some(
        text(summary)
            .font(k.ty.small)
            .color(status_color(k, status))
            .max_w(status_cap)
            .min_w(0.0)
            .truncate_fade()
            .help(status.to_owned())
            .key("toolbar-status"),
    )
}

/// Toolbar for an open ruleset: status, Find, Undo, Redo, Save, Try It.
fn workbench_actions(s: &Studio, k: &Kit) -> El {
    let mut band = row()
        .gap(8.0)
        .center_y()
        .shrink()
        .min_w(0.0)
        .clip_soft(0.0)
        .key("document-actions");
    band = band.children(toolbar_note(s, k)).child(
        text(if s.dirty { "Unsaved" } else { "Saved" }.to_owned())
            .font(label_style(k))
            .color(muted())
            .shrink()
            .key("toolbar-unsaved"),
    );
    if crate::find::available(s) {
        band = band.child(
            Button::new("Find")
                .variant(ButtonVariant::Outline)
                .help("Search this ruleset (press /)")
                .on_press(|studio: &mut Studio| crate::find::open(studio))
                .build(k)
                .key("find"),
        );
    }
    band = band
        .child(
            Button::new("Undo")
                .variant(ButtonVariant::Outline)
                .help("Undo the last edit in this ruleset")
                .on_press(|studio: &mut Studio| studio.undo_authoring())
                .build(k)
                .key("toolbar-undo"),
        )
        .child(
            Button::new("Redo")
                .variant(ButtonVariant::Outline)
                .help("Redo the edit just undone")
                .on_press(|studio: &mut Studio| studio.redo_book())
                .build(k)
                .key("toolbar-redo"),
        );
    let locked = s.open_book_doc().is_some_and(|book| book.built_in) && !s.catalog_owner();
    if locked {
        let copy_id = s.book.clone().unwrap_or_default();
        band = band.child(
            Button::new("Make a copy")
                .variant(ButtonVariant::Submit)
                .help("Create an editable copy that keeps the original designer")
                .on_press(move |studio: &mut Studio| studio.duplicate_ruleset(&copy_id))
                .build(k)
                .key("ownership-copy-toolbar"),
        );
    } else {
        band = band.child(
            Button::new("Save")
                .variant(ButtonVariant::Submit)
                .help("Write the draft to disk")
                .on_press(|studio: &mut Studio| studio.save())
                .build(k)
                .key("save")
                .press_on_return(),
        );
    }
    band.child(crate::paper::command(
        k,
        "Try It",
        "toolbar-try",
        true,
        false,
        |studio| {
            studio.show_try_it();
        },
    ))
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
    if s.surface == Surface::Rules && s.book.is_some() {
        return workbench_actions(s, k);
    }
    if s.dirty && document {
        band = band.child(
            text("Unsaved".to_owned())
                .font(label_style(k))
                .color(color("#C6A15A"))
                .min_w(0.0)
                .truncate_fade()
                .key("toolbar-unsaved"),
        );
    }
    if document {
        band = band.children(toolbar_note(s, k));
    }
    if let Some(label) = crate::find::back_label(s).filter(|_| {
        s.surface == Surface::Board || (s.surface == Surface::Rules && s.book.is_none())
    }) {
        let searched = s.find_return.is_some();
        band = band.child(
            Button::new("Back")
                .variant(ButtonVariant::Outline)
                .help(if searched {
                    format!("Back to {label}, where you searched from")
                } else {
                    format!("Back to {label}")
                })
                .on_press(|s: &mut Studio| crate::find::back(s))
                .build(k)
                .key("find-back"),
        );
    }
    if crate::find::available(s) {
        band = band.child(
            Button::new("Find")
                .variant(ButtonVariant::Outline)
                .help("Search this ruleset (press /)")
                .on_press(|s: &mut Studio| crate::find::open(s))
                .build(k)
                .key("find"),
        );
    }
    if s.surface == Surface::Desk {
        let open = s.editor_open;
        return band.child(
            Button::new("Edit scenario")
                .variant(if open {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .help(if open {
                    "Close the scenario editor"
                } else {
                    "Open the scenario editor"
                })
                .on_press(|s: &mut Studio| s.open_editor())
                .build(k)
                .key("edit-mode"),
        );
    }
    if s.surface == Surface::Custom && !s.archived_view {
        band = band.child(
            Button::new("Import")
                .variant(ButtonVariant::Outline)
                .help("Make a scenario from a PDF or a folder")
                .on_press(|s: &mut Studio| s.show_pack_import())
                .build(k)
                .key("nav-pack-import"),
        );
    }
    if archive && s.book.is_none() {
        band = band.child(archived_pill(k, s.archived_view));
    }
    if s.surface == Surface::Custom && !s.archived_view {
        band = band.child(crate::paper::command(
            k,
            "New scenario",
            "new-scenario",
            true,
            false,
            |s| s.ask_new_scenario(),
        ));
    }
    if s.surface == Surface::Rules && s.rules_mine && !s.archived_view {
        band = band.child(crate::paper::command(
            k,
            "New ruleset",
            "new-ruleset-open",
            true,
            false,
            |s| s.ask_new_ruleset(),
        ));
    }
    // Check and Save belong to an open document. A shelf has none.
    if s.surface != Surface::Board {
        return band;
    }
    // A catalog scenario is locked for everyone except the signed-in builder, who owns it.
    let locked = s.open_scenario().is_some_and(|scene| scene.built_in) && !s.catalog_owner();
    let play = crate::paper::command(k, "Play", "board-play", true, false, |s| s.play_board());
    if locked {
        let copy_id = s.scenario.clone().unwrap_or_default();
        return band
            .child(
                Button::new("Make a copy")
                    .variant(ButtonVariant::Submit)
                    .help("Create an editable copy that keeps the original designer")
                    .on_press(move |s: &mut Studio| s.duplicate_scenario(&copy_id))
                    .build(k)
                    .key("ownership-copy-toolbar"),
            )
            .child(play);
    }
    let band = band
        .child(
            Button::new("Undo")
                .variant(ButtonVariant::Outline)
                .help("Undo the last change to this scenario")
                .disabled(!s.can_undo_board())
                .on_press(|s: &mut Studio| s.undo_board())
                .build(k)
                .key("board-undo"),
        )
        .child(
            Button::new("Redo")
                .variant(ButtonVariant::Outline)
                .help("Redo the change just undone")
                .disabled(!s.can_redo_board())
                .on_press(|s: &mut Studio| s.redo_board())
                .build(k)
                .key("board-redo"),
        );
    let band = band.child(
        Button::new("Check")
            .variant(ButtonVariant::Outline)
            .help("Validate this draft")
            .on_press(|s: &mut Studio| s.check())
            .build(k)
            .key("check"),
    );
    band.child(
        Button::new("Save")
            .variant(ButtonVariant::Submit)
            .help("Write the draft to disk")
            .on_press(|s: &mut Studio| s.save())
            .build(k)
            .key("save")
            .press_on_return(),
    )
    .child(play)
}

/// Pending "New campaign?" confirm — toast + Play button label, never sticky chrome.
pub fn is_campaign_confirm(status: &str) -> bool {
    status.trim().starts_with("Start a new campaign?")
}

/// One-shot feedback that becomes the flash pill, not page status.
pub fn is_flash_status(status: &str) -> bool {
    let status = status.trim();
    is_campaign_confirm(status)
        || status.ends_with(" is deleted.")
        || status.ends_with(" is archived.")
        || status.ends_with(" is back on the shelf.")
        || status.ends_with(" is back in the library.")
        || status.ends_with(" is still in the library.")
        || status.ends_with(" is in the library.")
        || status.ends_with(" unlisted.")
        || status.ends_with(" listed.")
        || status.ends_with(" is on the table.")
        || status.starts_with("Playing ")
        || status.starts_with("Stopped")
        || status.starts_with("Copied ")
        || status.starts_with("Stored ")
        || status.starts_with("Added ")
        || status.starts_with("Tab ")
        || status.starts_with("Puzzle step ")
        || status.starts_with("Keep at least one")
        || status.starts_with("Too many custom")
        || status.starts_with("Linked ")
        || status.starts_with("Moved onto ")
        || status.starts_with("Board view ")
        || status.starts_with("Starting place is ")
        || status.starts_with("Ending place is ")
        || status.starts_with("Connect from ")
        || status.starts_with("Built-in ")
        || status.starts_with("Layout ")
        || status == "Already added."
        || status == "Not on the shelf."
        || status == "Connected as a guest."
        || status == "Disconnected from the table."
        || status == "Added. Save the ruleset."
}

/// Fade curve for the flash pill: in → hold → out.
pub const FLASH_FADE_IN: f32 = 0.18;
pub const FLASH_HOLD: f32 = 1.85;
pub const FLASH_FADE_OUT: f32 = 0.45;

pub fn flash_opacity(at: web_time::Instant) -> f32 {
    let t = at.elapsed().as_secs_f32();
    if t < FLASH_FADE_IN {
        (t / FLASH_FADE_IN).clamp(0.0, 1.0)
    } else if t < FLASH_FADE_IN + FLASH_HOLD {
        1.0
    } else if t < FLASH_FADE_IN + FLASH_HOLD + FLASH_FADE_OUT {
        let out = t - FLASH_FADE_IN - FLASH_HOLD;
        (1.0 - out / FLASH_FADE_OUT).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Status text for a page body. Flash notes ride the top-center pill instead.
pub fn visible_status(_surface: crate::model::Surface, status: &str) -> &str {
    if status.is_empty() || is_flash_status(status) {
        return "";
    }
    status
}

/// How far the pill sits above the window's foot: clear of a message box or a bar of buttons.
pub const FLASH_FOOT: f32 = 88.0;

/// A quiet note low in the window, where it covers no title, toolbar or message box.
pub fn flash_pill(s: &Studio, k: &Kit, window_w: f32) -> Option<El> {
    // Prefer the timed flash; fall back to pending flash status for the click frame
    // before poll promotes it.
    let (message, opacity, seq) = if let Some(flash) = s.flash.as_ref() {
        let opacity = flash_opacity(flash.at);
        if opacity <= 0.01 {
            return None;
        }
        (flash.text.as_str(), opacity, flash.seq)
    } else if is_flash_status(&s.status) {
        (s.status.as_str(), 1.0, 0)
    } else {
        return None;
    };
    let max_w = (window_w - 160.0).clamp(200.0, 340.0);
    // Same plate language as inspector buttons / HelpLook: cream on ink, hairline, 4px.
    let note = row()
        .key(format!("flash-pill-{seq}"))
        .px(10.0)
        .py(6.0)
        .items_center()
        .radius(4.0)
        .fill(ink_raise())
        .border(1.0, bone().alpha(0.28))
        .opacity(opacity)
        .role("status")
        .child(
            text(message.to_string())
                .font(k.ty.small)
                .color(cream())
                .wrap()
                .max_w(max_w - 20.0)
                .min_w(0.0),
        );
    Some(
        row()
            .key("flash-banner")
            // Low on the window, above any bar along its foot, so no title or toolbar is covered.
            .pin(Some(0.0), None, Some(0.0), Some(FLASH_FOOT))
            .justify_center()
            .inert()
            .child(note),
    )
}

/// What the last action said, unless an edit since then has made it untrue.
pub fn current_status(s: &Studio) -> &str {
    let saved = s.status.starts_with("Saved revision")
        || s.status.starts_with("Scenario is already up to date");
    if s.dirty && saved { "" } else { &s.status }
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
    // Audio / archive chatter stays on the page that produced it, not the toolbar.
    if is_flash_status(head) {
        return String::new();
    }
    // Said once in the pill. "Unsaved" stays beside Save until it is kept.
    if head == "Editable copy created." {
        return String::new();
    }
    // A Try It dump belongs on the procedure, not in the toolbar.
    if head.starts_with("outputs ") || head.starts_with("status ") {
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
pub fn status_color(k: &Kit, status: &str) -> rune::Color {
    let lower = status.to_ascii_lowercase();
    if lower.contains("not written")
        || lower.contains("could not")
        || lower.contains("cannot")
        || lower.contains("can't")
        || lower.contains("error")
        || lower.contains("failed")
        || lower.contains("did not")
        || lower.contains("table stopped")
        || lower.contains("not reachable")
        || lower.contains("press delete")
        || lower.contains("press again")
        || lower.contains("invalid")
        || lower.contains("wait for")
        || lower.contains("make a copy")
        || lower.starts_with("pick ")
        || lower.starts_with("choose ")
        || lower.contains("not found")
        || lower.contains("no scenario file")
        || lower.contains("has no scenario file")
    {
        if k.dark { color("#c44a3a") } else { brass() }
    } else if lower.contains("warning") || lower.contains("unsaved") || lower.contains("hides") {
        color("#C6A15A")
    } else if lower.contains("saved")
        || lower.contains("complete")
        || lower.contains("created")
        || lower.contains("valid")
        || lower.contains("ready")
        || lower.contains("up to date")
        || lower.starts_with("check ok")
    {
        if k.dark {
            color("#3d7a52")
        } else {
            color("#146b30")
        }
    } else {
        quiet(k)
    }
}

fn label_style(k: &Kit) -> TextStyle {
    small_caps(k, k.ty.small.size)
}

/// Older call sites still name the navy and gold hexes. Map them onto the folk palette
/// so a plate painted `#1B2838` becomes ink and a `#C6A15A` mark becomes the red.
fn folk_hex(hex: &str) -> &str {
    let body = hex.trim().trim_start_matches('#');
    if body.eq_ignore_ascii_case("1B2838") || body.eq_ignore_ascii_case("16202c") {
        "#181511"
    } else if body.eq_ignore_ascii_case("121A24") || body.eq_ignore_ascii_case("0c0a08") {
        "#100E0C"
    } else if body.eq_ignore_ascii_case("243447") || body.eq_ignore_ascii_case("1c2836") {
        "#2A2622"
    } else if body.eq_ignore_ascii_case("2E4055") {
        "#3A342C"
    } else if body.eq_ignore_ascii_case("E8DCC8") {
        "#F5E8D0"
    } else if body.eq_ignore_ascii_case("F4EBDD") {
        "#FBF3E4"
    } else if body.eq_ignore_ascii_case("C6A15A")
        || body.eq_ignore_ascii_case("8A6A2E")
        || body.eq_ignore_ascii_case("E4C878")
    {
        "#851F1B"
    } else if body.eq_ignore_ascii_case("F6E2A8") {
        "#E8C8C4"
    } else if body.eq_ignore_ascii_case("5A4010") || body.eq_ignore_ascii_case("1a0a00") {
        // These were the inks for text on gold. Gold is now the red, so the ink is bone.
        "#F5E8D0"
    } else if body.eq_ignore_ascii_case("C4B7A4")
        || body.eq_ignore_ascii_case("B8B0A0")
        || body.eq_ignore_ascii_case("BBB0A0")
    {
        "#C9BBA8"
    } else {
        hex
    }
}

pub fn color(hex: &str) -> rune::Color {
    match rune::color::hex(folk_hex(hex)) {
        Some(color) => color,
        None => rune::oklch(0.2, 0.01, 50.0),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        COVER_CARD_W, COVER_GAP, applied_ui_zoom, cover_columns, cover_initials, flash_opacity,
        is_campaign_confirm, is_flash_status, nudge_user_zoom, toolbar_status, ui_zoom,
        visible_status,
    };

    #[test]
    fn cover_initials_take_the_first_letters_of_title_words() {
        assert_eq!(cover_initials("Ember Hollow"), "EH");
        assert_eq!(cover_initials("The Haunting"), "TH");
        assert_eq!(cover_initials("   "), "·");
    }

    #[test]
    fn an_edit_clears_the_last_saves_message() {
        let mut s = super::Studio::sample();
        for said in [
            "Saved revision abcdef12.",
            "Scenario is already up to date.",
        ] {
            s.status = said.into();
            s.dirty = false;
            assert_eq!(super::current_status(&s), said);
            s.dirty = true;
            assert_eq!(super::current_status(&s), "");
        }
        s.status = "Not written. The file changed.".into();
        assert_eq!(super::current_status(&s), "Not written. The file changed.");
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
        assert_eq!(toolbar_status("join-table.png is deleted."), "");
        assert!(is_flash_status("join-table.png is deleted."));
        let confirm = "Start a new campaign? The one you have is backed up first.";
        assert!(is_campaign_confirm(confirm));
        assert!(is_flash_status(confirm));
        assert_eq!(toolbar_status(confirm), "");
        assert_eq!(visible_status(crate::model::Surface::Play, confirm), "");
        assert_eq!(visible_status(crate::model::Surface::Custom, confirm), "");
        assert_eq!(visible_status(crate::model::Surface::Rules, confirm), "");
        assert_eq!(
            visible_status(crate::model::Surface::Home, "join-table.png is deleted."),
            ""
        );
        assert_eq!(
            visible_status(crate::model::Surface::Assets, "join-table.png is deleted."),
            ""
        );
        assert!(is_flash_status("Added Card struggle."));
        assert_eq!(
            visible_status(crate::model::Surface::Assets, "Added Card struggle."),
            ""
        );
        assert!((flash_opacity(web_time::Instant::now()) - 0.0).abs() < 0.05);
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
        assert_eq!(
            cover_columns(1_200.0),
            ((1_200.0 + COVER_GAP) / (COVER_CARD_W + COVER_GAP)).floor() as usize
        );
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
        assert_eq!(
            ui_zoom(zoom, 1.0 * zoom, (1600.0 / zoom, 1000.0 / zoom)),
            zoom
        );
    }

    #[test]
    fn user_zoom_multiplies_the_display_fit() {
        assert_eq!(applied_ui_zoom(2.0, 1.1), 2.2);
        assert_eq!(applied_ui_zoom(1.0, 1.0), 1.0);
        assert!((nudge_user_zoom(1.0, 1) - 1.1).abs() < 0.001);
        assert!((nudge_user_zoom(1.1, -1) - 1.0).abs() < 0.001);
        assert_eq!(nudge_user_zoom(0.5, -1), 0.5);
        assert_eq!(nudge_user_zoom(3.0, 1), 3.0);
    }
}
