//! Enedi Studio. Home, play, authoring, the exchange, and the live desks.
//!
//! `cargo run` opens the window. `cargo test` drives it headless.
//! `-- --snap home.png --scene home` renders one surface to a PNG.

// The Windows app opens its own window and no console beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod account;
mod answer_clock;
mod assets;
mod audio;
#[cfg(not(target_arch = "wasm32"))]
mod backups;
mod board;
mod cards;
mod catalog;
mod chargen;
mod checks;
mod commands;
mod community;
mod compiler_status;
mod creation_check;
mod creation_editor;
mod demo;
mod design;
mod desk;
mod dice;
mod drawing;
mod enemy_attacks;
mod engine_values;
mod exchange;
mod find;
mod gm;
mod google;
mod handover;
mod hold;
mod home;
mod icons;
mod inspect;
mod invite_qr;
#[cfg(not(feature = "native"))]
#[path = "web/keyring.rs"]
mod keyring;
mod kit_controls;
mod library;
mod linked_panel;
mod listings;
mod login;
mod model;
mod money;
#[cfg(feature = "native")]
mod native_platform;
#[cfg(not(target_arch = "wasm32"))]
mod native_table;
mod net;
mod news;
mod odds;
#[cfg(target_arch = "wasm32")]
mod pack_browser;
mod pack_import;
mod pages;
mod paper;
mod parts;
mod pickers;
mod picking;
mod pictures;
mod pinned_checks;
mod platform;
mod play;
#[cfg(not(target_arch = "wasm32"))]
mod problems;
mod procedure_ui;
mod pushing;
#[cfg(feature = "native")]
mod recording;
#[cfg(not(feature = "native"))]
#[path = "recording_web.rs"]
mod recording;
mod review;
mod rules;
mod rules_catalog;
mod scenario_author;
mod scenario_exchange;
mod score_sheet;
mod sheet_parts;
mod shelf_files;
mod shell;
mod stats;
mod stats_jobs;
mod store;
mod story_lines;
mod table;
mod table_board;
#[cfg(not(feature = "native"))]
#[path = "web/ureq.rs"]
mod ureq;
mod users;
#[cfg(feature = "native")]
mod voice;
#[cfg(not(feature = "native"))]
#[path = "web/voice.rs"]
mod voice;
mod wave;
mod welcome;
mod world_edit;
mod written_down;

use model::Studio;
use rune::{AppSpec, Chrome, Cx, El, KeyEvent, Keybind, Tx};

fn view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    let auto = shell::ui_zoom(s.ui_zoom.get(), cx.env().scale, cx.window_size());
    // The workbench is measured in the same pixels as the HTML: a 1250-wide column and
    // 17–44px type. The 4K desk zoom doubles those, so the column fills the paper and the
    // type looks twice the size of the workbench.
    let workbench = match s.surface {
        model::Surface::Rules => s.rules_mine || s.book.is_some(),
        model::Surface::Desk => s.book.is_some(),
        _ => false,
    };
    let zoom = shell::applied_ui_zoom(if workbench { 1.0 } else { auto }, s.ui_zoom_user);
    s.ui_zoom.set(zoom);
    // Prefer the measured shelf; otherwise seed from the window so the first
    // paint does not lock to a single column while the inspector is open.
    if let Some([w, _]) = cx.layout_size("cover-shelf") {
        if w > 1.0 && (w - s.cover_shelf_w.get()).abs() > 0.5 {
            s.cover_shelf_w.set(w);
        }
    } else {
        let window_w = cx.window_size().0;
        if window_w > 400.0 {
            let seeded = (window_w * 0.55).clamp(shell::COVER_CARD_W, 1400.0);
            if (seeded - s.cover_shelf_w.get()).abs() > 40.0 {
                s.cover_shelf_w.set(seeded);
            }
        }
    }
    cx.zoom(zoom);
    let k = shell::theme();
    // The bar, the toolbar and the side panel are ink. The page between them is paper.
    let page = shell::paper_kit();
    cx.help_look(shell::help_look(&k));
    let mut layer = Vec::new();
    let (sidebar, main, inspector) = match s.surface {
        model::Surface::Home => home::panes(s, &k),
        model::Surface::Play => play::panes(s, &k, &page),
        model::Surface::Exchange => exchange::panes(s, &k),
        model::Surface::Library => library::panes(s, &k),
        model::Surface::Board => board::panes(s, &k, &mut layer),
        model::Surface::Rules => rules::panes(s, &k, &mut layer),
        model::Surface::News => news::page(s, &page, &mut layer),
        model::Surface::Custom => pages::custom(s, &page),
        model::Surface::Assets => pages::assets(s, &page),
        model::Surface::PackImport => pack_import::page(s, &page, &mut layer),
        model::Surface::Account => account::page(s, &page, &mut layer),
        model::Surface::Desk => desk::panes(s, &k, &mut layer),
        model::Surface::Users => users::page(s, &page),
        model::Surface::Review => review::page(s, &k, &mut layer),
    };
    if let Some(roll) = desk::roll_modal(s, &k, cx.window_size()) {
        layer.push(roll);
    }
    if let Some(gate) = login::screen(s, &k, cx.window_size()) {
        layer.push(gate);
    } else if let Some(sheet) = welcome::sheet(s, &k, cx.window_size()) {
        layer.push(sheet);
    }
    if let Some(sheet) = rules::new_ruleset(s, cx.window_size()) {
        layer.push(sheet);
    }
    if let Some(sheet) = board::question(s, cx.window_size()) {
        layer.push(sheet);
    }
    let mut menus = Vec::new();
    if let Some(sheet) = community::submit_sheet(s, &k, cx.window_size(), &mut menus) {
        layer.push(sheet);
        layer.append(&mut menus);
    }
    if let Some(sheet) = community::report_sheet(s, &k, cx.window_size()) {
        layer.push(sheet);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(sheet) = backups::panel(s, &k, cx.window_size()) {
        layer.push(sheet);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(sheet) = problems::panel(s, cx.window_size()) {
        layer.push(sheet);
    }
    if let Some(panel) = find::overlay(s, &k, cx.window_size()) {
        layer.push(panel);
    }
    if let Some(pill) = shell::flash_pill(s, &k, cx.window_size().0) {
        layer.push(pill);
    }
    rune::el()
        .w_full()
        .h_full()
        .child(shell::frame(s, cx, &k, sidebar, main, inspector))
        .children(layer)
        .on_layout_tx(|s: &mut Studio, size, tx: &mut Tx| {
            // The navigation would take over half of a phone, so it folds on arrival there.
            let phone = s.phone.get();
            if phone && !s.phone_folded {
                s.sidebar.set_open(false);
            }
            s.phone_folded = phone;
            // A browser owns its window: asking for a size there only stretches the page
            // below its bottom edge.
            if cfg!(any(test, target_arch = "wasm32")) || s.display_fit {
                return;
            }
            s.display_fit = true;
            let width = size[2];
            let height = size[3];
            if tx.scale() < 1.25 && width < 1400.0 && height < 900.0 {
                tx.resize_window_instant((1600.0, 1000.0));
                tx.center_window();
            }
        })
}

fn on_key(s: &mut Studio, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // Standard interface zoom: ⌘=/⌘+ larger, ⌘− smaller, ⌘0 reset (Ctrl on Windows/Linux).
    use std::sync::LazyLock;
    static ZOOM_IN: LazyLock<Keybind> = LazyLock::new(|| Keybind::new("mod+=, mod++"));
    static ZOOM_OUT: LazyLock<Keybind> = LazyLock::new(|| Keybind::new("mod+-"));
    static ZOOM_RESET: LazyLock<Keybind> = LazyLock::new(|| Keybind::new("mod+0"));
    static DICTATE: LazyLock<Keybind> = LazyLock::new(|| Keybind::new("shift+mod+d"));
    if ZOOM_IN.matches_tx(ev, tx) {
        s.nudge_ui_zoom(1);
        return true;
    }
    if ZOOM_OUT.matches_tx(ev, tx) {
        s.nudge_ui_zoom(-1);
        return true;
    }
    if ZOOM_RESET.matches_tx(ev, tx) {
        s.reset_ui_zoom();
        return true;
    }
    if DICTATE.matches_tx(ev, tx)
        && s.surface == model::Surface::Desk
        && !s.editor_open
        && s.desk.is_some()
        && s.desk_transcription.is_none()
    {
        s.toggle_recording();
        return true;
    }
    if matches!(&ev.key, rune::Key::Escape)
        && s.surface == model::Surface::Desk
        && (s.desk_recording.is_some() || s.desk_transcription.is_some())
    {
        s.cancel_recording();
        return true;
    }
    if matches!(&ev.key, rune::Key::Escape) && s.starting_table.is_some() {
        crate::table::cancel_start();
        s.starting_table = None;
        s.status = "The table start was cancelled.".into();
        return true;
    }
    if matches!(&ev.key, rune::Key::Escape) && (s.ask_replay || s.new_scenario.is_some()) {
        s.ask_replay = false;
        s.new_scenario = None;
        return true;
    }
    // While a place is being named, undo belongs to its name field.
    if s.surface == model::Surface::Board && ev.is_command('z') && s.board_draft.is_none() {
        if ev.mods.shift {
            s.redo_board();
        } else {
            s.undo_board();
        }
        return true;
    }
    if matches!(&ev.key, rune::Key::Escape) && s.asks_new_ruleset() {
        s.new_ruleset = false;
        return true;
    }
    #[cfg(not(target_arch = "wasm32"))]
    if matches!(&ev.key, rune::Key::Escape) && s.backups.is_some() {
        s.close_backups();
        return true;
    }
    if find::on_key(s, ev, tx) || find::on_slash(s, ev, tx) {
        return true;
    }
    if rune_kit::shell::is_sidebar_toggle(ev) {
        s.sidebar.toggle();
        return true;
    }
    if ev.is_command('i') && ev.mods.alt {
        s.inspector.toggle();
        return true;
    }
    if s.surface == model::Surface::Board {
        use rune::Key;
        match &ev.key {
            Key::Escape => return s.board_escape(),
            Key::Delete | Key::Backspace if s.graph_edge.is_some() && s.board_draft.is_none() => {
                s.disconnect_graph_edge();
                return true;
            }
            Key::Text(ch)
                if ch.eq_ignore_ascii_case("n")
                    && !ev.mods.alt
                    && !ev.mods.ctrl
                    && !ev.mods.cmd
                    && !ev.mods.shift
                    && s.board_draft.is_none()
                    && s.section == model::Section::Locations =>
            {
                s.stamp_place_at_center();
                return true;
            }
            _ => {}
        }
    }
    false
}

fn hold_unsaved(s: &mut Studio) -> bool {
    if !s.has_unsaved() || s.confirm_quit {
        return false;
    }
    s.confirm_quit = true;
    s.status = "You have unsaved changes. Save them, or close again to discard.".into();
    true
}

fn on_close_request(s: &mut Studio, _tx: &mut Tx) -> rune::CloseResponse {
    if hold_unsaved(s) {
        rune::CloseResponse::Defer
    } else {
        rune::CloseResponse::Close
    }
}

fn on_quit_request(s: &mut Studio, _tx: &mut Tx) -> rune::QuitResponse {
    if hold_unsaved(s) {
        rune::QuitResponse::Defer
    } else {
        rune::QuitResponse::Quit
    }
}

fn poll(s: &mut Studio, _time: f64, tx: &mut Tx) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    problems::watch(&s.status);
    let flashed = s.promote_flash_status();
    let started = s.take_started_table() | s.check_host();
    let welcomed = s.take_welcome_check();
    if s.welcome
        .as_ref()
        .is_some_and(|w| matches!(w.local, welcome::Local::Checking(_)))
    {
        tx.wake_after(std::time::Duration::from_millis(200));
    }
    if s.starting_table.is_some() {
        tx.wake_after(std::time::Duration::from_millis(150));
    }
    if s.confirm_quit && !s.has_unsaved() {
        s.confirm_quit = false;
    }
    s.note_status_page();
    if matches!(s.surface, model::Surface::Library | model::Surface::Rules) {
        s.refresh_rates();
        tx.wake_after(std::time::Duration::from_secs(600));
    }
    if s.surface == model::Surface::Account && account::voice_checking() {
        tx.wake_after(std::time::Duration::from_millis(250));
    }
    let flash_alive = s.tick_flash();
    if flash_alive {
        tx.wake_after(std::time::Duration::from_millis(32));
    }
    if s.tick_scene_bed_fades() {
        tx.wake_after(std::time::Duration::from_millis(32));
    }
    s.follow_preview();
    let playing = s.is_previewing();
    if playing {
        tx.wake_after(std::time::Duration::from_millis(32));
    }
    let mut desk = false;
    if s.surface == model::Surface::Desk {
        desk = s.take_desk_note();
        if s.take_editor_note() {
            desk = true;
        }
        if s.editor_open {
            s.seed_editor_fields();
        }
        if crate::desk::advance_typewriter(s) {
            tx.wake_after(std::time::Duration::from_millis(32));
            desk = true;
        }
        let due = s
            .desk_at
            .is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(2));
        // A covered screen keeps no view, so its absence is no reason to ask again.
        let missing = s.table_state.is_none() && s.hand.to.is_none();
        if (missing || due) && s.refresh_desk() {
            s.desk_at = Some(web_time::Instant::now());
        }
        s.ensure_theater_tumble();
        if s.tick_dice_sfx() {
            tx.wake_after(std::time::Duration::from_millis(16));
            desk = true;
        }
        let dice_spinning = s
            .dice_until
            .is_some_and(|until| web_time::Instant::now() < until)
            || s.theater_dice_until
                .is_some_and(|until| web_time::Instant::now() < until);
        if dice_spinning {
            tx.wake_after(std::time::Duration::from_millis(16));
            desk = true;
        } else if crate::table::busy() || s.table_state.is_none() {
            tx.wake_after(std::time::Duration::from_millis(200));
        } else if crate::answer_clock::runs(s) {
            tx.wake_after(std::time::Duration::from_millis(250));
            desk = true;
        } else {
            tx.wake_after(std::time::Duration::from_secs(2));
        }
    }
    let models = s.take_model_discovery();
    if s.model_discovery.is_some() {
        tx.wake_after(std::time::Duration::from_millis(100));
    }
    let news = s.take_platform();
    if s.platform.busy() {
        tx.wake_after(std::time::Duration::from_millis(100));
    }
    let uploaded = s.take_uploads();
    if !s.uploads.is_empty() {
        tx.wake_after(std::time::Duration::from_millis(60));
    }
    let voice = s.take_transcription();
    let recording = s.poll_recording();
    if s.desk_transcription.is_some() || s.desk_recording.is_some() {
        tx.wake_after(std::time::Duration::from_millis(100));
    }
    let (checking, check_pending) = crate::chargen::poll(s);
    if check_pending {
        tx.wake_after(std::time::Duration::from_millis(60));
    }
    let stats = crate::stats::poll(s);
    let world = s.world_test_poll();
    playing
        || world
        || uploaded
        || desk
        || checking
        || models
        || news
        || stats
        || voice
        || recording
        || flashed
        || started
        || welcomed
        || flash_alive
        || crate::wave::take_fresh()
}

#[cfg(not(target_arch = "wasm32"))]
fn start_state() -> Studio {
    Studio::sample()
}

/// A join link already authenticated the page. The Studio account overlay stays off.
fn skip_join_account_gate(s: &mut Studio) {
    s.welcome = None;
    s.platform.gate = false;
}

/// In the browser, Studio opens at the desk of the table that served the page
/// (`/gm` opens the GM face), and at the library, the board or the rules for
/// the host's own pages. A join link is enough to play: the table token
/// already authenticated this page, so the Studio account gate stays off.
/// The first-run sheet is skipped: it picks the GM for tables this computer
/// starts, and the page's table already has the GM its host chose.
#[cfg(target_arch = "wasm32")]
fn start_state() -> Studio {
    let mut s = Studio::sample();
    skip_join_account_gate(&mut s);
    let mut desk = crate::table::page();
    let gm = desk.is_gm_page();
    let running = crate::table::running_file().and_then(|file| {
        s.scenarios
            .iter()
            .find(|scene| scene.file == file)
            .map(|scene| scene.id.clone())
    });
    if let Some(id) = running {
        desk.scenario_id = id.clone();
        s.table.scenario = Some(id);
    }
    // Play may have stashed a scenario switch that needs the GM cookie.
    if gm {
        if let Some((file, id, fresh)) = crate::net::take_pending_switch() {
            let title = s
                .scenarios
                .iter()
                .find(|scene| scene.id == id)
                .map(|scene| scene.title.clone())
                .unwrap_or_else(|| id.clone());
            match desk.switch(&file, &id, fresh) {
                Ok(()) => {
                    s.table.scenario = Some(id);
                    s.status = format!("{title} is on the table.");
                }
                Err(err) => s.status = err,
            }
        }
    }
    s.table.company = Some(model::Company::Group);
    s.desk = Some(desk);
    s.show_desk(if gm {
        model::DeskFace::Gm
    } else {
        model::DeskFace::Player
    });
    match crate::net::page_path().as_str() {
        "/app" | "/studio" => s.show_library(),
        "/rules" => s.show_rules_book_or_shelf(),
        "/edit" => {
            if s.table.scenario.is_some() {
                s.scenario = s.table.scenario.clone();
            }
            s.open_board();
        }
        _ => {}
    }
    s
}

/// The window draws to its edges, with the Mac's three buttons over the bar.
const CHROME: Chrome = Chrome {
    full_size_content: true,
    traffic_lights: Some((16.0, 25.0)),
    drag_regions: true,
};

fn main() {
    #[cfg(not(target_arch = "wasm32"))]
    problems::start();
    crate::hold::seed_content();
    let chrome = CHROME;
    rune::App::new(AppSpec {
        scenes: &[
            ("home", |s: &mut Studio| s.show_home()),
            ("play", |s: &mut Studio| s.show_play()),
            ("library", |s: &mut Studio| s.show_library()),
            ("board", |s: &mut Studio| s.open_board()),
            ("rules", |s: &mut Studio| s.show_rules()),
            ("book", |s: &mut Studio| s.open_rules_book("ember-lite")),
            ("exchange", |s: &mut Studio| s.show_exchange()),
            ("login", demo::login),
            ("users", demo::users),
            ("review", demo::review),
            ("community", demo::community),
            ("submit", demo::submit),
            ("cards", demo::cards),
            ("cards-item", demo::cards_item),
            ("cards-edit", demo::cards_edit),
            ("cards-art", demo::cards_art),
            ("fight", demo::fight),
            ("chargen", demo::chargen),
            ("chargen-build", demo::chargen_build),
            ("characters", demo::characters),
            ("characters-build", demo::characters_build),
            ("fight-journal", demo::fight_journal),
            ("gm", demo::gm),
            ("gm-foe", demo::gm_foe),
            ("gm-place", demo::gm_place),
            ("gm-table", demo::gm_table),
            ("gm-battle", demo::gm_battle),
            ("gm-notes", demo::gm_notes),
            ("gm-tables", demo::gm_tables),
            ("gm-sound", demo::gm_sound),
            ("gm-show", demo::gm_show),
            ("gm-player", demo::gm_player),
        ],
        // Folk faces from the site, plus Unifraktur for omen flourishes.
        fonts: &[
            include_bytes!("../assets/fonts/IMFeENrm28P.ttf"),
            include_bytes!("../assets/fonts/IMFeENsc28P.ttf"),
            include_bytes!("../assets/fonts/Alegreya-Regular.ttf"),
            include_bytes!("../assets/fonts/Alegreya-Medium.ttf"),
            include_bytes!("../assets/fonts/UnifrakturMaguntia-Book.ttf"),
        ],
        families: ("Alegreya", "ui-monospace"),
        on_key: Some(on_key),
        setup: Some(|s, wake| {
            #[cfg(not(target_arch = "wasm32"))]
            s.ask_about_crash();
            s.stats_jobs.wake = Some(wake.clone());
            s.world_light.set_waker(wake.clone());
            crate::wave::set_waker(wake.clone());
            crate::pictures::set_waker(wake);
        }),
        poll: Some(poll),
        ..AppSpec::new("Enedi", (1440.0, 900.0), start_state, view)
    })
    .chrome(chrome)
    .on_close_request(on_close_request)
    .on_quit_request(on_quit_request)
    .run();
    #[cfg(not(target_arch = "wasm32"))]
    {
        enedi_core::measure::finish();
        problems::finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    mod creation_editor;
    mod play_rules;
    mod seated;
    mod short_routes;
    mod start_from;
    mod step_editor;
    mod walk;

    fn studio() -> Runtime<Studio> {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(Studio::sample(), view, (1200.0, 760.0), env);
        rt.frame(0.0);
        rt
    }

    fn click(rt: &mut Runtime<Studio>, key: &str) {
        click_view(rt, key, 1200.0, 760.0);
    }

    fn click_view(rt: &mut Runtime<Studio>, key: &str, width: f32, height: f32) {
        rt.set_wheel_glide(false);
        if rt.find(key).is_none() {
            // A page opened through `rt.state` has not been drawn yet.
            rt.invalidate();
            rt.frame(1.0 / 60.0);
        }
        // The open ruleset's menu sits beside the bar.
        let menu = if rt.find("project-nav").is_some() {
            shell::RAIL_W + shell::PROJECT_W
        } else {
            shell::RAIL_W
        };
        // Opening a ruleset slides its menu in. Until it has, its rows are cut off.
        for _ in 0..90 {
            match rt.presented("sidebar-pane") {
                Some(([_, _, w, _], _)) if w > 1.0 && (w - menu).abs() > 1.0 => {
                    rt.frame(1.0 / 60.0);
                }
                _ => break,
            }
        }
        let right = width - 8.0;
        let bottom = height - 8.0;
        let mut nudges = 0;
        for _ in 0..40 {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            if (8.0..right).contains(&x) && (8.0..bottom).contains(&y) {
                // Scrolled under a header or a dialog's buttons, it is in the window and still
                // out of reach.
                let name = key.rsplit('/').next().unwrap_or(key);
                let covered = rt
                    .element_at(x, y)
                    .is_some_and(|hit| !hit.path().split('/').any(|part| part == name));
                if covered && nudges < 12 {
                    nudges += 1;
                    let dy = if y > height / 2.0 { -90.0 } else { 90.0 };
                    let at = if x < menu {
                        x
                    } else {
                        x.clamp(360.0, width - 340.0)
                    };
                    rt.wheel(at, 420.0, dy);
                    rt.frame(1.0 / 60.0);
                    continue;
                }
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.frame(1.0 / 60.0);
                return;
            }
            let dy = if y >= bottom { -480.0 } else { 480.0 };
            // A row in the sidebar scrolls the sidebar; anything else scrolls the page.
            let at = if x < menu {
                x
            } else {
                x.clamp(360.0, width - 340.0)
            };
            rt.wheel(at, 420.0, dy);
            rt.frame(1.0 / 60.0);
        }
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        panic!("{key} stayed off screen at {x},{y}");
    }

    fn fully_inside(rt: &Runtime<Studio>, key: &str, width: f32, height: f32) {
        let ([x, y, w, h], _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("{key} was not drawn"));
        assert!(
            x >= 0.0 && y >= 0.0 && x + w <= width + 0.5 && y + h <= height + 0.5,
            "{key} draws at {x},{y} {w}x{h}, outside {width}x{height}"
        );
        assert!(w > 1.0 && h > 1.0, "{key} has no drawn size");
    }

    /// The ruleset nav runs past the account row. Wheel the sidebar until `key` sits above it.
    fn scroll_sidebar(rt: &mut Runtime<Studio>, key: &str) {
        for _ in 0..12 {
            let Some((x, y)) = rt.find(key) else { return };
            let account_y = rt.find("nav-account").map(|(_, y)| y).unwrap_or(700.0);
            if y + 18.0 < account_y && (8.0..account_y).contains(&y) {
                return;
            }
            rt.wheel(x.clamp(40.0, 200.0), 420.0, -360.0);
            rt.frame(1.0 / 60.0);
        }
    }

    fn settle(rt: &mut Runtime<Studio>) {
        for _ in 0..90 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn sample_feed() -> platform::Feed {
        use platform::*;
        Feed {
            posts: vec![
                NewsPost {
                    id: "p1".into(),
                    kind: "update".into(),
                    title: "Dicebound 1.1".into(),
                    summary: "Faster dice.".into(),
                    body: "Every die now rolls in the tray.".into(),
                    link_url: "https://enedi.app/notes".into(),
                    pinned: true,
                    published: true,
                    published_at: Some("2026-12-09T10:00:00+00:00".into()),
                    ..NewsPost::default()
                },
                NewsPost {
                    id: "p2".into(),
                    kind: "news".into(),
                    title: "Unannounced".into(),
                    ..NewsPost::default()
                },
            ],
            releases: vec![ShopRelease {
                id: "r1".into(),
                item_kind: "scenario".into(),
                item_id: "ember-hollow".into(),
                title: "Ember Hollow".into(),
                price_label: "Free".into(),
                published: true,
                released_at: "2026-12-08T10:00:00+00:00".into(),
                ..ShopRelease::default()
            }],
            featured: vec![Featured {
                id: "f1".into(),
                scenario_id: "ember-hollow".into(),
                title: "Ember Hollow".into(),
                ruleset: "ember-lite".into(),
                published: true,
                ..Featured::default()
            }],
            accounts: vec![
                SocialAccount {
                    platform: "bluesky".into(),
                    handle: "enedi.bsky.social".into(),
                    profile_url: "https://bsky.app/profile/enedi.bsky.social".into(),
                    enabled: true,
                    ..SocialAccount::default()
                },
                SocialAccount {
                    platform: "x".into(),
                    last_error: "Add X_BEARER_TOKEN to the socialsync function.".into(),
                    ..SocialAccount::default()
                },
            ],
            social: vec![
                SocialPost {
                    id: "s1".into(),
                    platform: "bluesky".into(),
                    text: "Session zero tonight".into(),
                    url: "https://bsky.app/profile/enedi.bsky.social/post/1".into(),
                    posted_at: "2026-12-09T20:00:00+00:00".into(),
                    published: true,
                    ..SocialPost::default()
                },
                SocialPost {
                    id: "s2".into(),
                    platform: "youtube".into(),
                    text: "Hidden clip".into(),
                    ..SocialPost::default()
                },
            ],
            catalog: Vec::new(),
            fetched_at: platform::now(),
        }
    }

    fn admin_session() -> platform::Session {
        platform::Session {
            cookie: "__Secure-neon-auth.session_token=t".into(),
            user_id: "user-1".into(),
            email: "justin@example.com".into(),
            name: "Justin".into(),
            role: "admin".into(),
            banned: false,
            email_verified: true,
        }
    }

    #[test]
    fn news_shows_what_is_published_and_opens_it() {
        let mut rt = studio();
        click(&mut rt, "nav-news");
        assert_eq!(rt.state.surface, model::Surface::News);
        assert_eq!(rt.state.toolbar_title(), "News");
        assert!(rt.find("news-loading").is_some(), "the first visit fetches");
        rt.state.take_feed_for_test(sample_feed(), false, None);
        rt.invalidate();
        rt.frame(0.0);
        for key in [
            "news-post-p1",
            "news-featured-f1",
            "news-release-r1",
            "news-social-s1",
            "news-follow-bluesky",
        ] {
            assert!(rt.find(key).is_some(), "{key} shows");
        }
        for key in [
            "news-post-p2",
            "news-social-s2",
            "news-edit",
            "news-channels",
            "news-new-post",
        ] {
            assert!(rt.find(key).is_none(), "{key} is for admins");
        }
        assert!(rt.find("news-post-body-p1").is_none());
        click(&mut rt, "news-post-more-p1");
        assert!(rt.find("news-post-body-p1").is_some());
        click(&mut rt, "news-post-link-p1");
        assert_eq!(
            rt.state.platform.opened.as_deref(),
            Some("https://enedi.app/notes")
        );
        click(&mut rt, "news-featured-f1");
        assert_eq!(rt.state.surface, model::Surface::Play);
        assert_eq!(rt.state.table.scenario.as_deref(), Some("ember-hollow"));
        click(&mut rt, "nav-news");
        click(&mut rt, "news-release-open-r1");
        assert_eq!(rt.state.surface, model::Surface::Library);
        assert_eq!(rt.state.scenario.as_deref(), Some("ember-hollow"));
    }

    #[test]
    fn platform_admins_edit_news_in_place() {
        let mut rt = studio();
        click(&mut rt, "nav-news");
        rt.state
            .take_feed_for_test(sample_feed(), true, Some(admin_session()));
        rt.invalidate();
        rt.frame(0.0);
        click(&mut rt, "news-edit");
        settle(&mut rt);
        assert!(rt.state.platform.editing);
        for key in [
            "news-post-p2",
            "news-social-s2",
            "news-channels",
            "news-channel-x",
            "news-sync",
        ] {
            assert!(rt.find(key).is_some(), "{key} shows while editing");
        }

        click(&mut rt, "news-new-post");
        assert!(rt.find("news-editor").is_some());
        settle(&mut rt);
        click(&mut rt, "news-save");
        assert_eq!(rt.state.platform.draft.error, "Give it a title.");
        assert!(rt.find("news-draft-error").is_some());
        click(&mut rt, "news-cancel");
        settle(&mut rt);
        assert!(rt.find("news-editor").is_none());

        click(&mut rt, "news-post-edit-p1");
        settle(&mut rt);
        assert_eq!(rt.state.platform.draft.title.text, "Dicebound 1.1");
        assert!(rt.state.platform.draft.pinned && rt.state.platform.draft.published);
        assert!(
            rt.find("news-post-p1").is_none(),
            "the editor stands in for the card"
        );
        click(&mut rt, "news-delete");
        settle(&mut rt);
        assert!(rt.state.platform.draft.confirm_delete);
        click(&mut rt, "news-cancel");
        settle(&mut rt);

        click(&mut rt, "news-new-release");
        settle(&mut rt);
        click(&mut rt, "news-draft-item-trigger");
        assert!(
            rt.find("news-draft-item-content").is_some(),
            "releases pick a Shop item from a menu"
        );
        click(&mut rt, "news-draft-item-trigger");
        assert!(
            news::release_items(&rt.state)
                .iter()
                .any(|(kind, id, _)| kind == "ruleset" && id == "dicebound")
        );
        rt.state
            .news_pick_item("scenario", "ember-hollow", "Ember Hollow");
        assert_eq!(rt.state.platform.draft.title.text, "Ember Hollow");
        assert_eq!(
            rt.state.platform.draft.row().unwrap()["item_id"],
            "ember-hollow"
        );
        click(&mut rt, "news-cancel");
        settle(&mut rt);

        click(&mut rt, "news-new-featured");
        settle(&mut rt);
        click(&mut rt, "news-draft-scenario-trigger");
        assert!(
            rt.find("news-draft-scenario-content").is_some(),
            "the scenario menu opens beside its field"
        );
        click(&mut rt, "news-draft-scenario-trigger");
        assert!(rt.find("news-draft-scenario-content").is_none());
        rt.state.news_pick_scenario("ember-hollow");
        assert_eq!(rt.state.platform.draft.ruleset, "ember-lite");
        assert_eq!(rt.state.platform.draft.rank, 1);
        click(&mut rt, "news-cancel");
        settle(&mut rt);

        click(&mut rt, "news-channel-edit-bluesky");
        settle(&mut rt);
        assert!(rt.find("news-editor").is_some());
        assert_eq!(rt.state.platform.draft.handle.text, "enedi.bsky.social");
        click(&mut rt, "news-cancel");
        settle(&mut rt);

        click(&mut rt, "news-edit");
        settle(&mut rt);
        assert!(!rt.state.platform.editing);
        assert!(rt.find("news-post-p2").is_none());
    }

    #[test]
    fn the_account_page_signs_in_to_enedi() {
        let mut rt = studio();
        rt.state.show_account();
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("enedi-sign-in").is_some());
        assert!(rt.find("enedi-sign-out").is_none());
        click(&mut rt, "enedi-sign-in");
        assert_eq!(rt.state.platform.account_note, "Enter your email.");
        rt.state.platform.email = rune::TextEdit::new("justin@example.com");
        rt.state.platform.password = rune::TextEdit::new("short");
        click(&mut rt, "enedi-sign-in");
        assert_eq!(
            rt.state.platform.account_note,
            "Passwords are at least 8 characters."
        );
        rt.state.account.name = "Mira".into();
        rt.state.set_auth_step(platform::AuthStep::Create);
        assert_eq!(
            rt.state.platform.name.text, "Mira",
            "the table name seeds the account name"
        );
        rt.state.platform.name = rune::TextEdit::new("");
        rt.state.platform.password = rune::TextEdit::new("long enough");
        click(&mut rt, "enedi-sign-in");
        assert_eq!(
            rt.state.platform.account_note,
            "Enter the name to show on your account."
        );

        rt.state.platform.session = Some(admin_session());
        rt.state.platform.admin = true;
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("enedi-sign-out").is_some());
        assert!(rt.find("enedi-account-id").is_some());
        click(&mut rt, "enedi-sign-out");
        assert!(rt.state.platform.session.is_none());
        assert!(!rt.state.platform.admin);
    }

    #[test]
    fn the_submit_sheet_keeps_what_is_typed_in_every_box() {
        let mut rt = studio();
        demo::submit(&mut rt.state);
        rt.invalidate();
        rt.frame(0.0);
        for key in ["submit-title", "submit-summary", "submit-credit-designer"] {
            click(&mut rt, key);
            type_into(&mut rt, "Zq");
        }
        let draft = rt.state.platform.store.submit.as_ref().unwrap();
        for text in [&draft.title.text, &draft.summary.text, &draft.designer.text] {
            assert!(text.contains("Zq"), "{text}");
        }
    }

    #[test]
    fn a_saved_admin_sign_in_shows_store_review_before_news_is_opened() {
        let mut banned = admin_session();
        banned.banned = true;
        let mut player = admin_session();
        player.role = "user".into();
        for (session, shown) in [
            (Some(admin_session()), true),
            (Some(player), false),
            (Some(banned), false),
            (None, false),
        ] {
            let mut rt = studio();
            rt.state.platform = platform::Platform::restored(session.clone());
            rt.state.show_play();
            rt.invalidate();
            rt.frame(0.0);
            assert_eq!(rt.find("nav-review").is_some(), shown, "{session:?}");
            if shown {
                click(&mut rt, "nav-review");
                assert_eq!(rt.state.surface, model::Surface::Review);
            }
        }
    }

    #[test]
    fn studio_opens_on_the_sign_in_screen_and_lands_on_news() {
        let mut rt = studio();
        rt.state.platform.gate = true;
        rt.state.show_play();
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("login-screen").is_some(),
            "nothing is usable until someone signs in"
        );
        assert!(rt.find("login-google").is_some());
        click(&mut rt, "enedi-sign-in");
        assert_eq!(rt.state.platform.account_note, "Enter your email.");

        click(&mut rt, "login-create");
        assert_eq!(rt.state.platform.step, platform::AuthStep::Create);
        click(&mut rt, "login-signin");
        click(&mut rt, "login-code");
        assert_eq!(rt.state.platform.step, platform::AuthStep::Code);
        click(&mut rt, "login-back");
        click(&mut rt, "login-forgot");
        assert_eq!(rt.state.platform.step, platform::AuthStep::Forgot);
        click(&mut rt, "login-back");

        rt.state.platform.email = rune::TextEdit::new("new@example.com");
        rt.state.take_auth_for_test(None, true);
        rt.invalidate();
        rt.frame(0.0);
        assert_eq!(
            rt.state.platform.step,
            platform::AuthStep::Verify,
            "unverified accounts confirm by code"
        );
        assert!(rt.find("login-code").is_none() && rt.find("login-resend").is_some());
        rt.state.platform.code = rune::TextEdit::new("12");
        click(&mut rt, "enedi-sign-in");
        assert!(
            rt.state.platform.account_note.contains("6-digit"),
            "{}",
            rt.state.platform.account_note
        );

        let mut player = admin_session();
        player.role = "user".into();
        rt.state.take_auth_for_test(Some(player), false);
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("login-screen").is_none());
        assert_eq!(rt.state.surface, model::Surface::News);
        assert!(!rt.state.platform.admin);
        assert!(
            rt.find("nav-users").is_none(),
            "the admin section is for admins only"
        );

        rt.state.platform_sign_out();
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("login-screen").is_some(),
            "signing out returns to the sign-in screen"
        );
    }

    #[test]
    fn a_join_link_desk_does_not_open_the_sign_in_overlay() {
        let mut rt = studio();
        rt.state.platform.gate = true;
        rt.state.show_play();
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("login-screen").is_some(),
            "desktop Studio still opens on the account gate"
        );
        skip_join_account_gate(&mut rt.state);
        rt.state.show_desk(model::DeskFace::Player);
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("login-screen").is_none(),
            "a join link is enough to play; the account overlay stays off"
        );
        assert!(
            !rt.state.platform.gated(),
            "the join-link desk is not waiting for a Studio account"
        );
    }

    fn submission(id: &str, status: &str, risk: &str) -> store::Submission {
        store::Submission {
            id: id.into(),
            owner_id: "seller-1".into(),
            owner_name: "Mira".into(),
            kind: "scenario".into(),
            item_id: "fog-chapel".into(),
            title: format!("Fog Chapel {id}"),
            summary: "A chapel in the fog.".into(),
            credits: model::Credits {
                designer: "Mira".into(),
                ..model::Credits::default()
            },
            declarations: serde_json::json!({ "owns_rights": true, "ai_use": "assisted", "ai_details": "Cover sketch", "sources": "" }),
            version: 1,
            status: status.into(),
            risk: risk.into(),
            package_bytes: 2048,
            files: serde_json::json!([{ "path": "fog-chapel.yaml", "bytes": 2048 }]),
            submitted_at: Some("2026-12-10T10:00:00+00:00".into()),
            created_at: "2026-12-10T10:00:00+00:00".into(),
            ..store::Submission::default()
        }
    }

    #[test]
    fn store_review_lists_what_was_already_in_the_shop() {
        let mut rt = studio();
        rt.state.take_auth_for_test(Some(admin_session()), false);
        rt.state.seed_store(
            Vec::new(),
            Vec::new(),
            vec![submission("c", "approved", "low")],
            Vec::new(),
        );
        for scene in &mut rt.state.scenarios {
            scene.built_in = scene.id == "ember-hollow";
        }
        let custom = rt
            .state
            .scenarios
            .iter()
            .find(|scene| !scene.built_in && !scene.file.is_empty())
            .map(|scene| scene.id.clone())
            .expect("a custom scenario");
        rt.invalidate();
        rt.frame(0.0);
        click(&mut rt, "nav-review");
        settle(&mut rt);
        assert!(
            rt.find("review-catalog").is_none(),
            "built-in work never waits for review"
        );

        click(&mut rt, "review-tab-in-the-shop");
        settle(&mut rt);
        let sold = rt.find("review-c").expect("the seller's approved item");
        let built_in = rt.find("review-catalog").expect("the built-in items");
        assert!(sold.1 < built_in.1, "sellers' work comes first");

        let items = rt.state.shop_catalog();
        for item in &items {
            let key = format!("review-catalog-{}-{}", item.kind, item.id);
            assert!(
                rt.find(&key).is_some(),
                "{key} is in the Shop but not listed"
            );
        }
        assert!(
            rt.find(&format!("review-catalog-scenario-{custom}"))
                .is_none(),
            "your own work reaches the Shop only through review"
        );
        let shelved = rt
            .state
            .scenarios
            .iter()
            .filter(|scene| rt.state.in_shop_scenario(scene))
            .count()
            + rt.state
                .books
                .iter()
                .filter(|book| rt.state.in_shop_ruleset(book))
                .count();
        assert!(shelved > 0, "the app ships with a catalog");
        assert_eq!(
            items.len(),
            shelved + 2,
            "with Vestry Lamp and Card struggle"
        );

        let scene = "ember-hollow";
        click(&mut rt, &format!("review-catalog-scenario-{scene}"));
        settle(&mut rt);
        assert!(rt.find("review-catalog-detail").is_some());
        assert!(
            rt.find("review-approve").is_none() && rt.find("review-remove").is_none(),
            "there is nothing to decide on a built-in item"
        );
        click(&mut rt, "review-c");
        settle(&mut rt);
        assert!(rt.find("review-catalog-detail").is_none());
        assert!(rt.find("review-remove").is_some());

        click(&mut rt, &format!("review-catalog-scenario-{scene}"));
        settle(&mut rt);
        click(&mut rt, "review-catalog-open");
        settle(&mut rt);
        assert_eq!(rt.state.surface, model::Surface::Library);
        assert_eq!(rt.state.scenario.as_deref(), Some(scene));
    }

    /// Draw what a test changed directly in the state.
    fn repaint(rt: &mut Runtime<Studio>) {
        rt.invalidate();
        settle(rt);
    }

    /// The Shop as an admin left it: The Haunting with `row`'s changes.
    fn shop_with(row: listings::CatalogRow) -> Runtime<Studio> {
        let mut rt = studio();
        for scene in &mut rt.state.scenarios {
            scene.built_in = scene.id == "the-haunting";
        }
        rt.state.take_auth_for_test(Some(admin_session()), false);
        rt.state.platform.feed = Some(platform::Feed {
            catalog: vec![listings::CatalogRow {
                kind: "scenario".into(),
                item_id: "the-haunting".into(),
                ..row
            }],
            ..platform::Feed::default()
        });
        rt.state
            .seed_store(Vec::new(), Vec::new(), Vec::new(), Vec::new());
        rt.invalidate();
        rt.frame(0.0);
        rt
    }

    #[test]
    fn a_hidden_scenario_leaves_the_shop_and_still_plays() {
        let mut rt = shop_with(listings::CatalogRow {
            hidden: true,
            ..Default::default()
        });
        rt.state.show_library();
        repaint(&mut rt);
        assert!(rt.find("scenario-the-haunting").is_none(), "off the shelf");
        assert!(rt.find("scenario-vestry-lamp").is_some(), "the rest stays");
        assert!(
            rt.find("shop-open-play").is_none(),
            "its Shop panel closes too"
        );
        rt.state.show_shop(model::ShopSection::Scenarios);
        repaint(&mut rt);
        assert!(rt.find("scenario-the-haunting").is_none());
        assert!(
            !news::featurable(&rt.state)
                .iter()
                .any(|(id, _)| id == "the-haunting")
        );

        rt.state.show_play();
        repaint(&mut rt);
        assert!(
            rt.find("play-card-the-haunting").is_some(),
            "Play never asks what the Shop shows"
        );
        rt.state.pick_table_scenario("the-haunting");
        repaint(&mut rt);
        assert_eq!(rt.state.table.scenario.as_deref(), Some("the-haunting"));

        rt.state.show_review();
        rt.state.set_review_tab(store::ReviewTab::Approved);
        repaint(&mut rt);
        click(&mut rt, "review-catalog-scenario-the-haunting");
        repaint(&mut rt);
        assert!(rt.find("review-catalog-hide").is_some(), "it can come back");
        assert!(rt.find("review-catalog-open").is_none());

        rt.state.platform.feed.as_mut().unwrap().catalog.clear();
        rt.state.show_library();
        repaint(&mut rt);
        assert!(
            rt.find("scenario-the-haunting").is_some(),
            "back on the shelf"
        );
    }

    #[test]
    fn a_hidden_rule_set_leaves_the_shop_and_keeps_its_pages() {
        let mut rt = shop_with(listings::CatalogRow::default());
        let book = rt
            .state
            .books
            .iter()
            .find(|book| rt.state.in_shop_ruleset(book))
            .map(|book| book.id.clone())
            .expect("a shipped rule set");
        rt.state.platform.feed.as_mut().unwrap().catalog = vec![
            listings::CatalogRow {
                kind: "ruleset".into(),
                item_id: book.clone(),
                hidden: true,
                ..Default::default()
            },
            listings::CatalogRow {
                kind: "ruleset".into(),
                item_id: "card-struggle".into(),
                hidden: true,
                ..Default::default()
            },
        ];
        rt.state.show_rules();
        repaint(&mut rt);
        assert!(rt.find(&format!("book-{book}")).is_none());
        assert!(rt.find("book-card-struggle").is_none());
        rt.state.show_my_rules();
        repaint(&mut rt);
        assert!(rt.find(&format!("book-{book}")).is_some());
        rt.state.open_rules_book(&book);
        repaint(&mut rt);
        assert_eq!(rt.state.book.as_deref(), Some(book.as_str()));
    }

    #[test]
    fn an_edited_listing_changes_the_shop_and_not_the_game() {
        let mut rt = shop_with(listings::CatalogRow {
            title: Some("The Last Ember".into()),
            summary: Some("New words for the shelf.".into()),
            price_minor: Some(450),
            price_currency: Some("GBP".into()),
            ..Default::default()
        });
        let scene = rt
            .state
            .scenarios
            .iter()
            .find(|scene| scene.id == "the-haunting")
            .cloned()
            .expect("The Haunting");
        let listed = rt.state.listed_scenario(&scene);
        assert_eq!(listed.title, "The Last Ember");
        assert_eq!(listed.description, "New words for the shelf.");
        assert_eq!(
            listed.credit, scene.credit,
            "untouched parts follow the game"
        );
        assert_ne!(scene.title, "The Last Ember");

        rt.state.show_library();
        rt.state.pick_shop_scenario("the-haunting");
        repaint(&mut rt);
        assert!(rt.find("shop-price").is_some(), "the Shop shows its price");

        rt.state.show_review();
        rt.state.pick_review_catalog("scenario:the-haunting");
        repaint(&mut rt);
        click(&mut rt, "review-edit");
        repaint(&mut rt);
        let draft = rt
            .state
            .platform
            .store
            .editing
            .as_ref()
            .expect("the editor");
        assert_eq!(draft.title.text, "The Last Ember");
        assert_eq!(draft.price.text, "4.50");
        assert_eq!(draft.currency.code, "GBP");
        assert!(rt.find("listing-price").is_some());
        rt.state.restore_own_listing();
        let own = rt.state.own_catalog_item("scenario", "the-haunting");
        let draft = rt.state.platform.store.editing.as_ref().unwrap();
        let (_, body) = draft.request(own.as_ref(), None);
        assert!(body["new_title"].is_null() && body["new_summary"].is_null());
        assert!(body["new_price_minor"].is_null(), "free, like the game");

        rt.state.take_listing_picture(&shelf_files::Incoming {
            name: "notes.txt".into(),
            bytes: b"not a picture".to_vec(),
        });
        let draft = rt.state.platform.store.editing.as_ref().unwrap();
        assert!(!draft.error.is_empty());
        assert_eq!(draft.picture, listings::Picture::Own);
        rt.state.take_listing_picture(&shelf_files::Incoming {
            name: "cover.png".into(),
            bytes: b"\x89PNG and the rest".to_vec(),
        });
        repaint(&mut rt);
        assert!(rt.find("listing-picture-own").is_some());
        click(&mut rt, "review-tab-to-review");
        assert!(rt.state.platform.store.editing.is_none());
    }

    #[test]
    fn an_admin_can_edit_a_sellers_listing() {
        let mut rt = shop_with(listings::CatalogRow::default());
        rt.state.seed_store(
            Vec::new(),
            Vec::new(),
            vec![
                submission("c", "approved", "low"),
                submission("p", "pending", "low"),
            ],
            Vec::new(),
        );
        rt.state.show_review();
        rt.state.pick_review("p");
        repaint(&mut rt);
        assert!(rt.find("review-edit").is_none(), "not in the Shop yet");
        rt.state.pick_review("c");
        repaint(&mut rt);
        click(&mut rt, "review-edit");
        repaint(&mut rt);
        let draft = rt
            .state
            .platform
            .store
            .editing
            .as_ref()
            .expect("the editor");
        assert_eq!(draft.target, listings::Target::Seller("c".into()));
        assert_eq!(draft.title.text, "Fog Chapel c");
        assert!(rt.find("listing-restore").is_none());
    }

    #[test]
    fn admins_see_users_and_review_the_store() {
        let mut rt = studio();
        rt.state.take_auth_for_test(Some(admin_session()), false);
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.state.platform.admin,
            "the admin role comes from the account"
        );
        click(&mut rt, "nav-users");
        assert_eq!(rt.state.surface, model::Surface::Users);
        assert_eq!(rt.state.toolbar_title(), "Users");

        rt.state.seed_store(
            Vec::new(),
            Vec::new(),
            vec![
                submission("a", "pending", "high"),
                submission("b", "pending", "low"),
                submission("c", "approved", "low"),
            ],
            vec![store::Report {
                id: "r1".into(),
                submission_id: "c".into(),
                reason: "copyright".into(),
                details: "Lifted from a published module.".into(),
                status: "open".into(),
                created_at: "2026-12-10T11:00:00+00:00".into(),
                ..store::Report::default()
            }],
        );
        click(&mut rt, "nav-review");
        assert_eq!(rt.state.surface, model::Surface::Review);
        assert_eq!(rt.state.toolbar_title(), "Store review");
        let high = rt.find("review-a").expect("high-risk submission listed");
        let low = rt.find("review-b").expect("low-risk submission listed");
        assert!(high.1 < low.1, "riskiest first");
        assert!(
            rt.find("review-c").is_none(),
            "approved work sits under its own tab"
        );

        click(&mut rt, "review-a");
        settle(&mut rt);
        assert!(rt.find("review-detail").is_some());
        assert!(rt.find("review-approve").is_some() && rt.find("review-reject").is_some());
        click(&mut rt, "review-reject");
        assert!(
            rt.state.platform.store.review_message.contains("note"),
            "rejecting needs a note for the seller"
        );
        rt.state.platform.store.review_note =
            rune::TextEdit::new("This copies a published module.");
        click(&mut rt, "review-reject");
        settle(&mut rt);
        assert_eq!(
            rt.state.platform.store.confirm.as_deref(),
            Some("reject"),
            "rejecting asks first"
        );
        click(&mut rt, "review-cancel");
        settle(&mut rt);
        assert!(rt.state.platform.store.confirm.is_none());

        click(&mut rt, "review-tab-reports");
        settle(&mut rt);
        assert!(rt.find("report-r1").is_some());
        click(&mut rt, "report-open-r1");
        settle(&mut rt);
        assert_eq!(rt.state.platform.store.review_pick.as_deref(), Some("c"));
        assert_eq!(
            rt.state.platform.store.review_tab,
            store::ReviewTab::Approved
        );
        assert!(
            rt.find("review-remove").is_some(),
            "approved work can be taken down"
        );
        assert!(rt.find("report-resolve-r1").is_some());
    }

    #[test]
    fn community_work_shows_in_the_shop_and_can_be_reported() {
        let mut rt = studio();
        let mut player = admin_session();
        player.role = String::new();
        rt.state.take_auth_for_test(Some(player), false);
        rt.state.seed_store(
            vec![store::Listing {
                id: "l1".into(),
                kind: "scenario".into(),
                item_id: "fog-chapel".into(),
                title: "Fog Chapel".into(),
                summary: "A chapel in the fog.".into(),
                credits: model::Credits {
                    designer: "Mira".into(),
                    ..model::Credits::default()
                },
                version: 2,
                owner_name: "Mira".into(),
                package_bytes: 4096,
                listing_key: "k1".into(),
                ..store::Listing::default()
            }],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        rt.state.show_library();
        rt.invalidate();
        rt.frame(0.0);
        click(&mut rt, "community-card-l1");
        assert!(rt.find("community-inspector").is_some());
        assert!(
            rt.find("shop-credit-value-0-Designer").is_some(),
            "credits keep role and name apart"
        );
        assert!(rt.find("community-seller").is_some());
        assert!(rt.find("community-add").is_some());
        click(&mut rt, "community-report");
        assert!(rt.find("report-sheet").is_some());
        click(&mut rt, "report-send");
        assert_eq!(
            rt.state.platform.store.report.as_ref().unwrap().error,
            "Choose what's wrong."
        );
        click(&mut rt, "report-reason-5");
        click(&mut rt, "report-send");
        assert_eq!(
            rt.state.platform.store.report.as_ref().unwrap().error,
            "Tell us what's wrong."
        );
        click(&mut rt, "report-close");
        assert!(rt.find("report-sheet").is_none());

        rt.state.platform.store.installed.push(store::Installed {
            listing_key: "k1".into(),
            version: 1,
            kind: "scenario".into(),
            ..store::Installed::default()
        });
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("community-update").is_some(),
            "a newer approved version offers an update"
        );

        let store = &mut rt.state.platform.store;
        store.installed[0].version = 2;
        store.kept.insert("k1".into(), vec![1]);
        store.pins.insert(
            "k1".into(),
            enedi_core::packages::Pin {
                scenario: enedi_core::packages::Edition {
                    listing_key: "k1".into(),
                    version: 1,
                    ..Default::default()
                },
                dependencies: Vec::new(),
            },
        );
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("community-update").is_none());
        assert!(rt.find("community-roll-back-1").is_some());
        assert!(
            rt.find("community-upgrade-campaign").is_some(),
            "a campaign on an earlier version can be moved on purpose"
        );
        rt.state.platform.store.pins.clear();
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("community-upgrade-campaign").is_none());
    }

    #[test]
    fn command_zoom_keys_resize_the_interface() {
        use rune::{Key, Mods};
        let mut rt = studio();
        rt.on_key = Some(on_key);
        let press = |rt: &mut Runtime<Studio>, key: Key, shift: bool| {
            rt.key(KeyEvent {
                key,
                mods: Mods {
                    cmd: true,
                    shift,
                    ..Mods::default()
                },
            });
            rt.frame(0.0);
        };
        assert_eq!(rt.state.ui_zoom_user, 1.0);
        press(&mut rt, Key::Command('='), false);
        assert!((rt.state.ui_zoom_user - 1.1).abs() < 0.001);
        press(&mut rt, Key::Command('+'), true);
        assert!((rt.state.ui_zoom_user - 1.21).abs() < 0.001);
        press(&mut rt, Key::Command('-'), false);
        assert!((rt.state.ui_zoom_user - 1.1).abs() < 0.001);
        press(&mut rt, Key::Command('0'), false);
        assert_eq!(rt.state.ui_zoom_user, 1.0);
    }

    #[test]
    fn the_library_opens_the_board_on_the_starting_place() {
        let mut rt = studio();
        rt.state.hold.scenarios.clear();
        click(&mut rt, "nav-custom");
        click(&mut rt, "custom-ember-hollow");
        assert_eq!(rt.state.surface, model::Surface::Board);
        assert!(
            rt.find("place-the-square").is_some(),
            "the square is on the outline"
        );
        click(&mut rt, "place-the-hollow");
        assert_eq!(
            rt.state.selection,
            model::Selection::Place("the-hollow".into())
        );
    }

    #[test]
    fn first_run_falls_back_to_offline_and_opens_dicebound() {
        let mut rt = studio();
        let (send, result) = std::sync::mpsc::channel();
        rt.state.welcome = Some(welcome::Welcome {
            local: welcome::Local::Checking(result),
            chosen: false,
        });
        send.send(Err("Could not connect to Ollama.".into()))
            .unwrap();
        assert!(rt.state.take_welcome_check());
        assert_eq!(rt.state.account.home, account::ModelHome::Offline);
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("welcome").is_some());
        click(&mut rt, "welcome-start");
        assert!(rt.state.welcome.is_none());
        assert_eq!(rt.state.surface, model::Surface::Play);
        let picked = rt.state.table.scenario.clone().unwrap();
        let scene = rt
            .state
            .scenarios
            .iter()
            .find(|scene| scene.id == picked)
            .unwrap();
        assert_eq!(scene.ruleset, "dicebound");
    }

    #[test]
    fn first_run_keeps_local_when_the_narrator_is_installed() {
        let mut s = Studio::sample();
        assert_eq!(s.narrator.text, "");
        let narrator = "qwen3:8b".to_string();
        s.decider = rune::TextEdit::new("not-installed:1b");
        let (send, result) = std::sync::mpsc::channel();
        s.welcome = Some(welcome::Welcome {
            local: welcome::Local::Checking(result),
            chosen: false,
        });
        send.send(Ok(vec![narrator])).unwrap();
        assert!(s.take_welcome_check());
        assert_eq!(s.account.home, account::ModelHome::Local);
        assert_eq!(s.account.launch().provider, "ollama");
    }

    #[test]
    fn a_status_stays_on_the_page_that_raised_it() {
        let mut s = Studio::sample();
        s.surface = model::Surface::Board;
        s.status = "Could not check the board.".into();
        assert_eq!(s.page_status(), "Could not check the board.");
        s.note_status_page();
        s.enter_surface(model::Surface::PackImport);
        assert_eq!(s.page_status(), "");
        s.enter_surface(model::Surface::Board);
        assert_eq!(s.page_status(), "Could not check the board.");
        s.enter_surface(model::Surface::Account);
        s.status = "Saved.".into();
        assert_eq!(s.page_status(), "Saved.");
    }

    #[test]
    fn switching_scenarios_with_unsaved_edits_asks_first() {
        let mut s = Studio::sample();
        let ids: Vec<String> = s
            .scenarios
            .iter()
            .take(2)
            .map(|scene| scene.id.clone())
            .collect();
        s.open_scenario_board(&ids[0]);
        s.dirty = true;
        s.open_scenario_board(&ids[1]);
        assert_eq!(s.scenario.as_deref(), Some(ids[0].as_str()));
        assert!(s.status.contains("unsaved changes"));
        assert!(hold_unsaved(&mut s));
        assert!(!hold_unsaved(&mut s));
        s.open_scenario_board(&ids[1]);
        assert_eq!(s.scenario.as_deref(), Some(ids[1].as_str()));
        assert!(!s.dirty);
    }

    #[test]
    fn a_catalog_board_offers_a_copy_instead_of_save() {
        let mut rt = studio();
        rt.state.hold.scenarios.clear();
        for scene in &mut rt.state.scenarios {
            if scene.id == "ember-hollow" {
                scene.built_in = true;
            }
        }
        click(&mut rt, "nav-custom");
        assert!(rt.find("delete-scenario-ember-hollow").is_none());
        assert!(rt.find("custom-copy-ember-hollow").is_some());
        click(&mut rt, "custom-ember-hollow");
        assert!(rt.find("ownership-copy-toolbar").is_some());
        assert!(rt.find("save").is_none());
        assert!(rt.find("ownership-lock-ember-hollow").is_some());
    }

    #[test]
    fn check_names_the_starting_place_and_save_does_not_write() {
        let mut rt = studio();
        rt.state.hold.scenarios.clear();
        click(&mut rt, "nav-custom");
        click(&mut rt, "custom-ember-hollow");
        rt.frame(0.5);
        click(&mut rt, "check");
        assert!(
            rt.state.status.contains("Starting place is The Square"),
            "{}",
            rt.state.status
        );
        click(&mut rt, "save");
        assert!(
            rt.state.status.starts_with("Not written."),
            "{}",
            rt.state.status
        );
    }

    #[test]
    fn archiving_a_scenario_hides_it_until_the_archived_shelf() {
        let mut rt = studio();
        // Don't inherit the developer's on-disk archive index.
        rt.state.hold.scenarios.clear();
        rt.state.archived_view = false;
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("play-card-ember-hollow").is_some());
        let file = rt
            .state
            .scenarios
            .iter()
            .find(|scene| scene.id == "ember-hollow")
            .unwrap()
            .file
            .clone();
        rt.state.hold.scenarios.insert(file);
        rt.invalidate();
        rt.frame(0.2);
        assert!(rt.find("play-card-ember-hollow").is_none());
        click(&mut rt, "nav-custom");
        rt.state.archived_view = true;
        rt.invalidate();
        rt.frame(0.4);
        assert!(rt.find("custom-ember-hollow").is_some());
        assert!(rt.find("archive-scenario-ember-hollow").is_some());
        assert!(rt.find("delete-scenario-ember-hollow").is_some());
    }

    #[test]
    fn the_rule_editor_lists_the_original_rulesets() {
        let mut rt = studio();
        click(&mut rt, "nav-my-rules");
        assert_eq!(rt.state.surface, model::Surface::Rules);
        for id in [
            "ember-lite",
            "dicebound",
            "coc7",
            "fate",
            "amber",
            "deathtodice",
        ] {
            assert!(rt.find(&format!("book-{id}")).is_some(), "missing {id}");
        }
    }

    #[test]
    fn the_shelf_opens_the_ember_lite_book() {
        let mut rt = studio();
        click(&mut rt, "nav-my-rules");
        assert_eq!(rt.state.surface, model::Surface::Rules);
        click(&mut rt, "book-ember-lite");
        assert_eq!(rt.state.book.as_deref(), Some("ember-lite"));
        click(&mut rt, "nav-design-book");
        click(&mut rt, "nav-design-book");
        assert!(rt.find("chapter-resolution").is_some());
        click(&mut rt, "chapter-sheet");
        assert_eq!(rt.state.chapter, "sheet");
        assert!(rt.find("entry-sheet").is_some());
    }

    #[test]
    fn the_bar_stays_the_same_and_a_ruleset_adds_its_own_menu() {
        use model::DesignTool;
        const BAR: [&str; 7] = [
            "nav-play",
            "nav-custom",
            "nav-my-rules",
            "nav-assets",
            "open-exchange",
            "nav-news",
            "nav-account",
        ];
        let mut rt = studio();
        let bar = |rt: &Runtime<Studio>| BAR.map(|key| rt.find(key).expect(key));
        let before = bar(&rt);
        // With no ruleset open nothing lists the pages a ruleset has.
        for tool in DesignTool::ORDER {
            assert!(rt.find(tool.key()).is_none(), "{} is listed", tool.label());
        }
        click(&mut rt, "nav-my-rules");
        assert_eq!(rt.state.surface, model::Surface::Rules);
        assert_eq!(rt.state.book, None);
        assert_eq!(bar(&rt), before);
        // The shelf offers nothing to check or save, and keeps no empty panel beside it.
        for key in ["check", "save", "new-ruleset", "inspector"] {
            assert!(rt.find(key).is_none(), "{key} is on the shelf");
        }
        click(&mut rt, "book-dicebound");
        settle(&mut rt);
        assert_eq!(rt.state.book.as_deref(), Some("dicebound"));
        assert_eq!(rt.state.design_tool(), Some(DesignTool::Overview));
        assert_eq!(bar(&rt), before, "opening a ruleset moved the bar");
        for tool in DesignTool::ORDER {
            assert!(
                rt.find(tool.key()).is_some(),
                "the menu lacks {}",
                tool.label()
            );
        }
        for key in ["screens", "engine", "world", "kit"] {
            assert!(
                rt.find(key).is_none(),
                "{key} is a sidebar tool now, not a book row"
            );
        }
        // Another tool keeps the same ruleset.
        click(&mut rt, "nav-design-table");
        assert!(rt.state.screens && !rt.state.kit);
        assert_eq!(rt.state.book.as_deref(), Some("dicebound"));
        click(&mut rt, "nav-design-engine");
        assert!(rt.state.engine && !rt.state.screens);
        // The ruleset's name goes back to the shelf, and the next one opens on the same tool.
        click(&mut rt, "design-change");
        assert_eq!(rt.state.book, None);
        assert_eq!(rt.state.design_tool(), Some(DesignTool::Engine));
        click(&mut rt, "book-ember-lite");
        assert_eq!(rt.state.book.as_deref(), Some("ember-lite"));
        assert!(rt.state.engine);
        // Rulesets always means the shelf.
        click(&mut rt, "nav-my-rules");
        assert_eq!(rt.state.book, None);
        assert!(rt.find("book-ember-lite").is_some());
        assert_eq!(rt.state.design_pick, None);
    }

    #[test]
    fn a_ruleset_you_have_opens_on_its_overview_among_your_rulesets() {
        let mut s = Studio::sample();
        s.open_release("ruleset", "dicebound");
        assert!(s.rules_mine);
        assert_eq!(s.design_tool(), Some(model::DesignTool::Overview));
    }

    #[test]
    fn new_ruleset_is_a_question_over_the_shelf() {
        let mut rt = studio();
        rt.on_key = Some(on_key);
        click(&mut rt, "nav-my-rules");
        settle(&mut rt);
        assert!(rt.find("write-ruleset").is_none());
        click(&mut rt, "new-ruleset-open");
        settle(&mut rt);
        fully_inside(&rt, "write-ruleset", 1200.0, 760.0);
        // No name yet: the question stays, and says what is missing.
        click(&mut rt, "write-ruleset");
        assert!(rt.find("new-ruleset-problem").is_some());
        assert_eq!(rt.state.book, None);
        rt.key(KeyEvent {
            key: rune::Key::Escape,
            mods: Default::default(),
        });
        settle(&mut rt);
        assert!(rt.find("write-ruleset").is_none());
        assert!(rt.find("book-dicebound").is_some());
        // Leaving the page closes it too.
        click(&mut rt, "new-ruleset-tile");
        settle(&mut rt);
        assert!(rt.find("write-ruleset").is_some());
        rt.state.show_play();
        rt.state.show_my_rules();
        rt.invalidate();
        settle(&mut rt);
        assert!(rt.find("write-ruleset").is_none());
    }

    #[test]
    fn design_nav_opens_the_ruleset_map() {
        use model::DesignTool;
        let mut rt = studio();
        click(&mut rt, "nav-my-rules");
        click(&mut rt, "book-dicebound");
        for tool in [
            DesignTool::Overview,
            DesignTool::Engine,
            DesignTool::Values,
            DesignTool::Characters,
            DesignTool::Kit,
            DesignTool::World,
            DesignTool::Table,
            DesignTool::Book,
            DesignTool::Scenario,
            DesignTool::TryIt,
            DesignTool::Review,
        ] {
            assert!(
                rt.find(tool.key()).is_some(),
                "sidebar lacks {}",
                tool.label()
            );
        }
        assert!(rt.state.overview);
        assert_eq!(rt.state.design_tool(), Some(DesignTool::Overview));
        assert!(rt.find("overview-map").is_some());
        click(&mut rt, "nav-design-values");
        assert!(rt.state.engine && !rt.state.overview);
        assert_eq!(rt.state.design_tool(), Some(DesignTool::Values));
        click(&mut rt, "nav-design-engine");
        assert_eq!(rt.state.design_tool(), Some(DesignTool::Engine));
        click(&mut rt, "nav-design-characters");
        assert!(rt.state.screens);
        assert_eq!(rt.state.design_tool(), Some(DesignTool::Characters));
        scroll_sidebar(&mut rt, "nav-design-book");
        click(&mut rt, "nav-design-book");
        assert_eq!(rt.state.design_tool(), Some(DesignTool::Book));
        assert!(rt.find("book-tab-entry").is_some());
        assert!(rt.find("book-tab-authority").is_some());
        let chapter = rt.state.chapter.clone();
        assert!(!chapter.is_empty());
        assert!(rt.find(&format!("chapter-{chapter}")).is_some());
        scroll_sidebar(&mut rt, "nav-design-review");
        click(&mut rt, "nav-design-review");
        assert_eq!(rt.state.design_tool(), Some(DesignTool::Review));
        assert!(rt.find("rules-review").is_some());
        scroll_sidebar(&mut rt, "nav-design-scenario");
        click(&mut rt, "nav-design-scenario");
        assert_eq!(rt.state.design_tool(), Some(DesignTool::Scenario));
        assert!(rt.find("rules-scenarios").is_some());
        scroll_sidebar(&mut rt, "nav-design-try");
        click(&mut rt, "nav-design-try");
        assert!(rt.state.engine);
        assert_eq!(rt.state.design_tool(), Some(DesignTool::TryIt));
    }

    #[test]
    fn the_world_screen_edits_with_typed_controls() {
        let mut rt = studio();
        click(&mut rt, "nav-my-rules");
        click(&mut rt, "book-dicebound");
        click(&mut rt, "nav-design-world");
        // A catalog ruleset shows the world read-only.
        assert!(rt.find("world-climates").is_some());
        assert!(rt.find("world-climate-weather-fog").is_none());
        click(&mut rt, "design-change");
        rt.state.duplicate_ruleset("dicebound");
        click(&mut rt, "nav-design-world");
        settle(&mut rt);
        for (family, key) in [
            ("climates", "world-climate-weather-fog"),
            ("climates", "world-climate-remove-fog"),
            ("statuses", "world-statuses-chip-0"),
            (
                "trigger_kinds",
                "world-trigger_kinds-status_tick-param-status",
            ),
            ("clock_types", "world-clock_types-place-attach-place"),
        ] {
            click(&mut rt, &format!("world-family-{family}"));
            settle(&mut rt);
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        // No JSON boxes.
        for section in ["climates", "surfaces", "trigger_kinds", "clock_ops"] {
            assert!(rt.find(&format!("world-{section}-json")).is_none());
        }
        click(&mut rt, "world-family-statuses");
        settle(&mut rt);
        let before = rt.state.world_list("statuses").len();
        click(&mut rt, "world-statuses-chip-0");
        assert_eq!(rt.state.world_list("statuses").len(), before - 1);
        click(&mut rt, "world-family-climates");
        settle(&mut rt);
        click(&mut rt, "world-climate-weather-fog");
        let weather = rt.state.open_book_doc().unwrap().world["climates"]["fog"]
            .get("weather")
            .cloned();
        assert!(
            weather.is_none(),
            "fog started as weather; the switch turned it off"
        );
        click(&mut rt, "world-climate-remove-fog");
        assert!(
            rt.state.open_book_doc().unwrap().world["climates"]
                .get("fog")
                .is_none()
        );
    }

    #[test]
    fn the_world_test_panel_asks_the_engine_and_keeps_its_inputs() {
        let mut rt = studio();
        click(&mut rt, "nav-my-rules");
        click(&mut rt, "book-dicebound");
        click(&mut rt, "nav-design-world");
        settle(&mut rt);
        // The nine families are one switch; Climates is first and carries the test panel.
        assert!(rt.find("world-family-climates").is_some());
        assert!(rt.find("world-test").is_some());
        click(&mut rt, "world-climate-row-darkness");
        click(&mut rt, "world-test-weather-fog");
        rt.state.world_test_settle();
        let reading = rt
            .state
            .world_test_reading()
            .expect("a reading")
            .expect("the engine answered");
        // Fog over darkness is pitch black: the engine says so, Studio does not compute it.
        assert_eq!(reading["level"], "pitch");
        assert_eq!(reading["raw"]["vision"], 2);
        assert_eq!(reading["effective"]["vision"], 3);
        click(&mut rt, "world-test-held-2");
        rt.state.world_test_settle();
        rt.invalidate();
        let lit = rt.state.world_test_reading().unwrap().unwrap();
        assert_eq!(lit["level"], "fog");
        settle(&mut rt);
        assert!(
            rt.find("world-test-part-2").is_some(),
            "the held light is a line of the sum"
        );
        // Leave for another page and come back: the family and the test survive.
        // The tablist is on screen; the harness does not always deliver a press to it.
        rt.state
            .set_draft(crate::world_edit::WORLD_FAMILY, "surfaces");
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.world_family(), "surfaces");
        click(&mut rt, "nav-design-overview");
        click(&mut rt, "nav-design-world");
        settle(&mut rt);
        assert_eq!(rt.state.world_family(), "surfaces");
        assert_eq!(
            rt.state.world_test(),
            ("darkness".to_string(), "fog".to_string(), 2)
        );
        // Testing never touches the ruleset.
        assert!(rt.state.open_book_doc().unwrap().built_in);
    }

    #[test]
    fn fog_and_the_dock_lantern_survive_the_slipway_beat() {
        let _older = crate::hold::older_games();
        let mut rt = studio();
        click(&mut rt, "nav-my-rules");
        click(&mut rt, "book-dicebound");
        click(&mut rt, "nav-design-world");
        settle(&mut rt);
        let slipway_climate = rt
            .state
            .scenarios
            .iter()
            .find(|scene| scene.id == "minster-requiem")
            .and_then(|scene| scene.places.iter().find(|place| place.id == "the-dock"))
            .map(|place| place.climate.clone())
            .unwrap_or_default();
        assert_eq!(slipway_climate, "lit", "the Slipway's own climate is lit");
        let authored_vision = rt.state.world_view()["climates"]["fog"]["vision"].clone();
        click(&mut rt, "world-climate-row-fog");
        click(&mut rt, "world-test-item-lantern");
        rt.state.world_test_settle();
        rt.invalidate();
        settle(&mut rt);
        assert_eq!(rt.state.world_test(), ("fog".into(), String::new(), 2));
        assert_eq!(rt.state.world_test_item(), "lantern");
        assert!(
            rt.find("world-climate-row-fog").is_some(),
            "Fog stays the selected row"
        );
        assert!(
            rt.find("world-climate-row-fog-name").is_some(),
            "the Fog label stays on that row"
        );
        assert!(rt.find("world-test-item-lantern").is_some());
        let before = rt
            .state
            .world_test_reading()
            .expect("a reading")
            .expect("the engine answered");
        let raw = before
            .pointer("/raw/vision")
            .and_then(|value| value.as_i64())
            .unwrap_or(-1);
        let effective = before
            .pointer("/effective/vision")
            .and_then(|value| value.as_i64())
            .unwrap_or(-1);
        let level = before
            .get("level")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        assert!(
            rt.find(&format!("world-test-raw-vision-{raw}")).is_some(),
            "raw vision is labeled apart from the played value"
        );
        assert!(
            rt.find(&format!("world-test-effective-vision-{effective}"))
                .is_some()
        );
        click(&mut rt, "world-beat-minster-requiem-the-dock-3");
        settle(&mut rt);
        assert!(
            rt.find("world-beat-schedule-lit").is_some(),
            "the original schedule stays lit"
        );
        assert!(
            rt.find("world-beat-override-fog").is_some(),
            "the fourth beat is the fog override"
        );
        assert!(
            rt.find("world-beat-trigger-4").is_some(),
            "it fires after round 4"
        );
        assert!(rt.find("world-beat-step-3").is_some());
        assert!(rt.find("world-beat-held-lantern").is_some());
        assert!(rt.find(&format!("world-beat-raw-vision-{raw}")).is_some());
        assert!(
            rt.find(&format!("world-beat-effective-vision-{effective}"))
                .is_some()
        );
        assert!(rt.find(&format!("world-beat-level-{level}")).is_some());
        assert!(
            rt.find("world-climate-row-fog").is_none(),
            "the beat replaces the climate list"
        );
        click(&mut rt, "find-back");
        rt.state.world_test_settle();
        settle(&mut rt);
        assert_eq!(rt.state.world_test(), ("fog".into(), String::new(), 2));
        assert_eq!(rt.state.world_test_item(), "lantern");
        assert!(rt.find("world-climate-row-fog").is_some());
        assert!(rt.find("world-climate-row-fog-name").is_some());
        assert!(rt.find("world-test-item-lantern").is_some());
        assert!(rt.find("world-beat").is_none(), "Back leaves the beat");
        assert!(
            rt.find(&format!("world-test-raw-vision-{raw}")).is_some(),
            "the raw value survives the trip"
        );
        assert!(
            rt.find(&format!("world-test-effective-vision-{effective}"))
                .is_some()
        );
        let after = rt
            .state
            .world_test_reading()
            .expect("a reading")
            .expect("the engine answered");
        assert_eq!(after.get("raw"), before.get("raw"));
        assert_eq!(after.get("effective"), before.get("effective"));
        assert_eq!(after.get("level"), before.get("level"));
        let slipway_after = rt
            .state
            .scenarios
            .iter()
            .find(|scene| scene.id == "minster-requiem")
            .and_then(|scene| scene.places.iter().find(|place| place.id == "the-dock"))
            .map(|place| place.climate.clone())
            .unwrap_or_default();
        assert_eq!(
            slipway_after, "lit",
            "opening the beat does not write fog onto the Slipway"
        );
        assert_eq!(
            rt.state.world_view()["climates"]["fog"]["vision"],
            authored_vision,
            "the test does not rewrite Fog"
        );
        assert!(rt.state.open_book_doc().unwrap().built_in);
        click(&mut rt, "world-test-held-0");
        assert_eq!(
            rt.state.world_test_item(),
            "",
            "a numbered light is not the Dock Lantern"
        );
        assert_eq!(rt.state.world_test().2, 0);
        let still_lit = rt
            .state
            .scenarios
            .iter()
            .find(|scene| scene.id == "minster-requiem")
            .and_then(|scene| scene.places.iter().find(|place| place.id == "the-dock"))
            .map(|place| place.climate.clone())
            .unwrap_or_default();
        assert_eq!(still_lit, "lit");
    }

    fn type_into(rt: &mut Runtime<Studio>, words: &str) {
        for ch in words.chars() {
            rt.key(KeyEvent {
                key: rune::Key::Text(ch.to_string()),
                mods: rune::Mods::default(),
            });
            rt.frame(1.0 / 60.0);
        }
    }

    fn press(rt: &mut Runtime<Studio>, key: rune::Key) {
        rt.key(KeyEvent {
            key,
            mods: rune::Mods::default(),
        });
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn search_opens_the_record_and_back_returns_to_where_it_began() {
        let mut rt = studio();
        rt.on_key = Some(on_key);
        rt.state.duplicate_ruleset("dicebound");
        click(&mut rt, "nav-design-overview");
        // Search is on the toolbar of every ruleset page, and it starts empty.
        // A 1200-wide test window with the inspector open crowds the toolbar band.
        rt.state.inspector.set_open(false);
        settle(&mut rt);
        click(&mut rt, "find");
        settle(&mut rt);
        assert!(rt.find("find-panel").is_some());
        assert!(
            rt.find("find-hit-0").is_none(),
            "an empty query lists nothing"
        );
        // Typing goes straight into the focused field: no click needed first.
        type_into(&mut rt, "bottle");
        let titles: Vec<String> = find::results(&rt.state)
            .into_iter()
            .map(|doc| doc.title)
            .collect();
        assert_eq!(
            titles.first().map(String::as_str),
            Some("Rinsed Bottle"),
            "{titles:?}"
        );
        assert!(rt.find("find-hit-0").is_some());
        click(&mut rt, "find-hit-0");
        settle(&mut rt);
        // The Kit opens on that template, the panel is gone, and Back offers the way home.
        assert!(rt.find("find-panel").is_none());
        assert_eq!(rt.state.design_tool(), Some(model::DesignTool::Kit));
        assert_eq!(
            rt.state.selection,
            model::Selection::KitEntry {
                kind: "items".into(),
                id: "bottle".into()
            }
        );
        assert!(rt.find("find-back").is_some());
        // A second jump keeps the first place, not the page in between.
        click(&mut rt, "find");
        type_into(&mut rt, "darkness");
        press(&mut rt, rune::Key::Enter);
        settle(&mut rt);
        assert_eq!(rt.state.design_tool(), Some(model::DesignTool::World));
        assert_eq!(rt.state.world_test().0, "darkness");
        click(&mut rt, "find-back");
        settle(&mut rt);
        assert_eq!(rt.state.design_tool(), Some(model::DesignTool::Overview));
        assert!(
            rt.find("find-back").is_none(),
            "Back is spent once it has returned"
        );
    }

    #[test]
    fn search_opens_a_procedure_and_the_keys_drive_the_panel() {
        let _older = crate::hold::older_games();
        let mut rt = studio();
        rt.on_key = Some(on_key);
        rt.state.duplicate_ruleset("dicebound");
        click(&mut rt, "nav-design-values");
        settle(&mut rt);
        // The slash key opens it outside a field; Escape closes it and keeps the page.
        press(&mut rt, rune::Key::Text("/".into()));
        assert!(find::is_open(&rt.state));
        press(&mut rt, rune::Key::Escape);
        assert!(!find::is_open(&rt.state));
        assert_eq!(rt.state.design_tool(), Some(model::DesignTool::Values));
        // A click outside the panel closes it too.
        press(&mut rt, rune::Key::Text("/".into()));
        assert!(find::is_open(&rt.state));
        rt.pointer_down(20.0, 700.0);
        rt.pointer_up(20.0, 700.0);
        rt.frame(1.0 / 60.0);
        assert!(!find::is_open(&rt.state));
        // Words with no match say so, and name what was asked.
        press(&mut rt, rune::Key::Text("/".into()));
        type_into(&mut rt, "zzzzqx");
        assert!(rt.find("find-empty").is_some());
        // Narrowing to one area drops the others.
        for _ in 0..6 {
            press(&mut rt, rune::Key::Backspace);
        }
        type_into(&mut rt, "pool");
        let all = find::results(&rt.state);
        assert!(all.iter().any(|doc| doc.kind == "Procedure"));
        click(&mut rt, "find-area-world");
        assert!(
            find::results(&rt.state)
                .iter()
                .all(|doc| doc.area == "World")
        );
        click(&mut rt, "find-area-all");
        // Down moves the highlight; Enter opens it.
        // Exact matches in the engine and book precede a partial title match.
        let docs = find::results(&rt.state);
        assert_eq!((docs[0].kind, docs[0].id.as_str()), ("Procedure", "pool"));
        assert_eq!((docs[1].kind, docs[1].id.as_str()), ("Entry", "pool"));
        assert_eq!(docs[2].title, "Open the pool");
        press(&mut rt, rune::Key::Down);
        assert_eq!(find::at(&rt.state), 1);
        press(&mut rt, rune::Key::Up);
        assert_eq!(find::at(&rt.state), 0);
        press(&mut rt, rune::Key::Down);
        press(&mut rt, rune::Key::Down);
        assert_eq!(find::at(&rt.state), 2);
        press(&mut rt, rune::Key::Enter);
        settle(&mut rt);
        assert!(!find::is_open(&rt.state));
        assert_eq!(rt.state.design_tool(), Some(model::DesignTool::Engine));
        assert_eq!(procedure_ui::hero_title(&rt.state).1, "Open the pool");
        // Back returns to the Values page the search began from.
        click(&mut rt, "find-back");
        settle(&mut rt);
        assert_eq!(rt.state.design_tool(), Some(model::DesignTool::Values));
    }

    #[test]
    fn engine_values_are_typed_and_the_page_knows_it_has_an_engine() {
        let _older = crate::hold::older_games();
        let mut rt = studio();
        rt.state.books_before_steps();
        rt.state.duplicate_ruleset("dicebound");
        click(&mut rt, "nav-design-values");
        settle(&mut rt);
        // A forked family runs its own engine: no starter to pick, no "No engine yet".
        for key in [
            "engine-start-authored-pool",
            "engine-start",
            "engine-start-cards",
            "engine-start-quorum",
        ] {
            assert!(
                rt.find(key).is_none(),
                "{key} offered on an engine that already runs"
            );
        }
        // Every value is a number box, a switch, a list or a table, never a JSON box.
        for key in [
            "ev:die_count",
            "ev:prof_cap",
            "ev-switch-improvised",
            "ev-list-attributes-0",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        assert!(
            rt.find("profile-false-attributes").is_none(),
            "attributes is still a JSON box"
        );
        assert!(rt.find("profile-false-labels").is_none());
        // The odds sit beside the values and can roll once.
        assert!(rt.find("engine-roll-sample").is_some());
        click(&mut rt, "engine-roll-sample");
        assert!(
            rt.state
                .engine_sample
                .as_deref()
                .is_some_and(|line| line.starts_with("Rolled"))
        );
        // Editing goes straight to the book, keeping its type and mirrored flags.
        click(&mut rt, "ev-switch-improvised");
        let book = rt.state.open_book_doc().unwrap();
        assert_eq!(book.mechanics["improvised"], serde_json::json!(false));
        assert_eq!(book.flags.get("improvised"), Some(&false));
        rt.state.mechanic_list_add("attributes", "Nerve");
        assert!(
            rt.state
                .mechanic_list("attributes")
                .contains(&"Nerve".to_string())
        );
        rt.state.set_mechanic("prof_cap", serde_json::json!(2));
        rt.state
            .set_mechanic("prof_cap", serde_json::json!("three"));
        assert_eq!(
            rt.state.mechanic("prof_cap"),
            Some(serde_json::json!(2)),
            "a number stays a number"
        );
        let odds = odds::blocks(rt.state.open_book_doc().unwrap());
        assert!(odds.iter().any(|block| {
            block
                .lines
                .iter()
                .any(|line| line.starts_with("Proficiency 2"))
        }));
        assert!(!odds.iter().any(|block| {
            block
                .lines
                .iter()
                .any(|line| line.starts_with("Proficiency 3"))
        }));
    }

    #[test]
    fn the_combat_lock_phases_are_bound_choices_not_text() {
        let _older = crate::hold::older_games();
        let mut rt = studio();
        rt.state.books_before_steps();
        rt.state.duplicate_ruleset("dicebound");
        click(&mut rt, "nav-design-values");
        settle(&mut rt);
        // Every verb the lock knows is three chips (combat, not in combat, either).
        for key in [
            "ev-phase-read-noncombat",
            "ev-phase-strike-combat",
            "ev-phase-look-either",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        assert!(
            rt.find("profile-false-verb_phase").is_none(),
            "verb_phase is a JSON box"
        );
        let before = rt.state.mechanic("verb_phase").unwrap();
        assert_eq!(before["read"], serde_json::json!("noncombat"));
        click(&mut rt, "ev-phase-read-either");
        let after = rt.state.mechanic("verb_phase").unwrap();
        assert_eq!(after["read"], serde_json::json!("either"));
        assert_eq!(
            after["talk"], before["talk"],
            "only the picked verb changes"
        );
        // An unknown phase never lands.
        rt.state
            .set_mechanic_entry("verb_phase", "read", Some(serde_json::json!("noncombat")));
        assert_eq!(
            rt.state.mechanic("verb_phase").unwrap()["read"],
            serde_json::json!("noncombat")
        );
    }

    #[test]
    fn the_reaction_limit_is_a_bound_number_not_text() {
        let _older = crate::hold::older_games();
        let mut rt = studio();
        rt.state.books_before_steps();
        rt.state.duplicate_ruleset("dicebound");
        click(&mut rt, "nav-design-values");
        settle(&mut rt);
        // One counter action a round is a number box, never a JSON box.
        assert!(
            rt.find("ev:reactions_per_round").is_some(),
            "missing the counter-action number"
        );
        assert!(
            rt.find("profile-false-reactions_per_round").is_none(),
            "it is a JSON box"
        );
        assert_eq!(
            rt.state.mechanic("reactions_per_round"),
            Some(serde_json::json!(1))
        );
        // A failed counter landing its blow at once is a bound switch, on by default.
        assert!(
            rt.find("ev-switch-failed_counter_resolves").is_some(),
            "missing the auto-resolve switch"
        );
        assert!(rt.find("profile-false-failed_counter_resolves").is_none());
        assert_eq!(
            rt.state.mechanic("failed_counter_resolves"),
            Some(serde_json::json!(true))
        );
        click(&mut rt, "ev-switch-failed_counter_resolves");
        assert_eq!(
            rt.state.mechanic("failed_counter_resolves"),
            Some(serde_json::json!(false))
        );
        click(&mut rt, "ev-switch-failed_counter_resolves");
        assert_eq!(
            rt.state.mechanic("failed_counter_resolves"),
            Some(serde_json::json!(true))
        );
        // The two lines the table says are word boxes, in the labels table.
        assert!(rt.find("ev-word-reaction_failed").is_some());
        assert!(rt.find("ev-word-reaction_spent").is_some());
        // Typed edit: it stays a number, and the book the engine reads follows.
        rt.state
            .set_mechanic("reactions_per_round", serde_json::json!(2));
        rt.state
            .set_mechanic("reactions_per_round", serde_json::json!("two"));
        assert_eq!(
            rt.state.mechanic("reactions_per_round"),
            Some(serde_json::json!(2))
        );
        let book = rt.state.open_book_doc().unwrap();
        assert_eq!(book.mechanics["reactions_per_round"], serde_json::json!(2));
        assert!(rt.state.dirty, "the edit is a draft to save");
        // Wording edits round-trip through the labels table.
        rt.state.set_mechanic_entry(
            "labels",
            "reaction_failed",
            Some(serde_json::json!("Too slow to {action}.")),
        );
        assert_eq!(
            rt.state.mechanic("labels").unwrap()["reaction_failed"],
            serde_json::json!("Too slow to {action}.")
        );
        // The ruleset's own guide lists it as a number and states the failure rule.
        let section = rt
            .state
            .open_book_doc()
            .unwrap()
            .ruling_sections
            .iter()
            .find(|section| section.id == "reaction_limit")
            .expect("the Engine guide has a counter-actions section")
            .clone();
        assert!(
            section.sentence.contains("the hit lands"),
            "{}",
            section.sentence
        );
        assert_eq!(section.fields[0].key, "reactions_per_round");
        assert_eq!(section.fields[0].kind, "int");
        assert_eq!(
            (
                section.fields[1].key.as_str(),
                section.fields[1].kind.as_str()
            ),
            ("failed_counter_resolves", "bool")
        );
    }

    #[test]
    fn the_sheet_opens_from_the_pool_and_a_test_roll_leaves_the_die() {
        let _older = crate::hold::older_games();
        let mut rt = studio();
        click(&mut rt, "nav-my-rules");
        click(&mut rt, "book-dicebound");
        click(&mut rt, "nav-design-overview");
        settle(&mut rt);
        rt.state.show_design(model::DesignTool::Engine);
        crate::procedure_ui::show_group(&mut rt.state, "Rounds and resolution");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-open_pool");
        settle(&mut rt);
        click(&mut rt, "engine-sheet");
        settle(&mut rt);
        assert!(
            rt.find("chargen-library-play-minster-requiem-pc").is_some(),
            "Charles is the scenario character"
        );
        assert!(
            rt.find("chargen-library-ship-ada-thorne").is_some(),
            "Ada is a catalogue character"
        );
        assert!(rt.find("chargen-open-pc").is_some());
        assert!(
            rt.find("chargen-die-iron").is_some(),
            "Charles's authored die"
        );
        let ada_dice = |rt: &Runtime<model::Studio>| {
            rt.state
                .books
                .iter()
                .find(|book| book.id == "dicebound")
                .and_then(|book| book.character_library.get("shipped"))
                .and_then(|rows| rows.as_array())
                .and_then(|rows| {
                    rows.iter()
                        .find(|row| row.get("id").and_then(|id| id.as_str()) == Some("ada-thorne"))
                })
                .and_then(|row| row.pointer("/sheet/dice").cloned())
        };
        let authored = ada_dice(&rt).expect("Ada's dice");
        click(&mut rt, "chargen-library-ship-ada-thorne");
        settle(&mut rt);
        assert!(rt.find("chargen-open-ada-thorne").is_some());
        assert!(rt.find("chargen-die-lens").is_some());
        assert!(
            rt.find("chargen-die-iron").is_none(),
            "Charles's die is not Ada's"
        );
        click(&mut rt, "chargen-run-pool");
        settle(&mut rt);
        assert!(
            rt.find("chargen-points-Insight-2").is_some(),
            "the first faces show two Insight"
        );
        assert!(rt.find("chargen-proficiency-Vision-4").is_some());
        click(&mut rt, "chargen-roll-next");
        settle(&mut rt);
        assert!(
            rt.find("chargen-points-Insight-2").is_none(),
            "the next face spends a different pool"
        );
        assert!(rt.find("chargen-points-Vision-2").is_some());
        assert!(
            rt.find("chargen-proficiency-Vision-4").is_some(),
            "proficiency stays on the die"
        );
        assert!(rt.find("chargen-die-lens").is_some());
        assert_eq!(
            ada_dice(&rt).as_ref(),
            Some(&authored),
            "the authored die is untouched"
        );
        click(&mut rt, "find-back");
        settle(&mut rt);
        assert!(
            rt.find("engine-procedure-open_pool").is_some(),
            "Back returns to the pool"
        );
        click(&mut rt, "engine-proc-back");
        settle(&mut rt);
        click(&mut rt, "procedure-check");
        settle(&mut rt);
        assert!(
            rt.find("engine-sheet").is_none(),
            "a check does not read the sheet"
        );
    }

    #[test]
    fn a_copied_reaction_limit_of_two_reopens_on_the_value() {
        let _older = crate::hold::older_games();
        let mut rt = studio();
        rt.state.duplicate_ruleset("dicebound");
        click(&mut rt, "nav-design-values");
        settle(&mut rt);
        assert!(
            rt.find("value-reactions-current-1").is_some(),
            "the copy opens at the default"
        );
        assert!(rt.find("value-reactions-inherited").is_some());
        assert!(rt.find("value-reactions-case-1").is_some());
        assert!(
            rt.find("engine-read-reactions_per_round-open_pool")
                .is_some(),
            "the pool reads the allowance"
        );
        rt.state
            .set_mechanic("reactions_per_round", serde_json::json!(2));
        rt.invalidate();
        settle(&mut rt);
        assert!(rt.find("value-reactions-type-number").is_some());
        assert!(
            rt.find("value-reactions-default-1").is_some(),
            "the default stays one"
        );
        assert!(rt.find("value-reactions-current-2").is_some());
        assert!(
            rt.find("value-reactions-step-2").is_some(),
            "the pool step explains two"
        );
        assert!(
            rt.find("value-reactions-case-2").is_some(),
            "two responses, then a refusal"
        );
        assert!(rt.find("value-reactions-override").is_some());
        assert!(rt.find("value-reactions-inherited").is_none());
        assert!(rt.find("value-reactions-current-1").is_none());
        let copy = rt.state.book.clone().expect("the copy is open");
        click(&mut rt, "design-change");
        click(&mut rt, "book-dicebound");
        click(&mut rt, "nav-design-values");
        settle(&mut rt);
        assert_eq!(
            rt.state.mechanic("reactions_per_round"),
            Some(serde_json::json!(1))
        );
        assert!(
            rt.find("value-reactions-current-1").is_some(),
            "the built-in stays at one"
        );
        assert!(rt.find("value-reactions-case-1").is_some());
        assert!(rt.find("value-reactions-inherited").is_some());
        assert!(rt.find("value-reactions-override").is_none());
        click(&mut rt, "design-change");
        click(&mut rt, &format!("book-{copy}"));
        click(&mut rt, "nav-design-values");
        settle(&mut rt);
        assert_eq!(
            rt.state.mechanic("reactions_per_round"),
            Some(serde_json::json!(2))
        );
        assert!(
            rt.find("value-reactions-step-2").is_some(),
            "reopening the copy keeps two"
        );
        assert!(rt.find("value-reactions-case-2").is_some());
    }

    #[test]
    fn a_catalog_ruleset_refuses_engine_edits() {
        let mut rt = studio();
        click(&mut rt, "nav-my-rules");
        click(&mut rt, "book-dicebound");
        click(&mut rt, "nav-design-engine");
        let before = rt.state.mechanic("die_count");
        rt.state.set_mechanic("die_count", serde_json::json!(9));
        assert_eq!(rt.state.mechanic("die_count"), before);
        assert!(rt.find("ownership-copy-toolbar").is_some());
        assert!(rt.find("save").is_none());
    }

    #[test]
    fn an_admin_edits_a_catalog_ruleset_in_place() {
        let mut rt = studio();
        rt.state.platform.session = Some(admin_session());
        click(&mut rt, "nav-my-rules");
        click(&mut rt, "book-dicebound");
        click(&mut rt, "nav-design-engine");
        settle(&mut rt);
        assert!(rt.state.open_book_doc().unwrap().built_in);
        assert!(rt.state.book_editable());
        assert!(rt.find("save").is_some());
        assert!(rt.find("ownership-copy-toolbar").is_none());
        let before = rt
            .state
            .mechanic("die_count")
            .and_then(|value| value.as_i64())
            .unwrap_or(0);
        rt.state
            .set_mechanic("die_count", serde_json::json!(before + 1));
        assert_eq!(
            rt.state.mechanic("die_count"),
            Some(serde_json::json!(before + 1))
        );
    }

    #[test]
    fn an_admin_renames_an_engine_value_group() {
        let mut rt = studio();
        rt.state.platform.session = Some(admin_session());
        click(&mut rt, "nav-my-rules");
        click(&mut rt, "book-dicebound");
        click(&mut rt, "nav-design-values");
        settle(&mut rt);
        let id = rt.state.open_book_doc().unwrap().ruling_sections[0]
            .id
            .clone();
        let before = rt.state.open_book_doc().unwrap().ruling_sections[0]
            .title
            .clone();
        rt.state.rename_ruling_section(&id, "The dice".into());
        let book = rt.state.open_book_doc().unwrap();
        assert!(book.ruling_custom);
        assert_eq!(book.ruling_sections[0].title, "The dice");
        assert_ne!(book.ruling_sections[0].title, before);
        rt.state.rename_ruling_section(&id, String::new());
        assert_eq!(
            rt.state.open_book_doc().unwrap().ruling_sections[0].title,
            "The dice"
        );
    }

    #[test]
    fn overview_leads_through_a_group_and_a_procedure_and_back() {
        let _older = crate::hold::older_games();
        use model::DesignTool;
        let mut rt = studio();
        rt.state.duplicate_ruleset("dicebound");
        rt.state.show_design(DesignTool::Overview);
        rt.invalidate();
        settle(&mut rt);
        // The overview is built from the document: counts, a first turn, and the groups.
        assert!(rt.find("summary-procedures").is_some());
        assert!(rt.find("summary-characters").is_some());
        assert!(rt.find("overview-start-steps").is_some());
        assert!(rt.find("overview-review").is_some());
        let rows = procedure_ui::rows(&rt.state);
        assert_eq!(rows.len(), 65);
        assert_eq!(rt.state.design_count(DesignTool::Engine), Some(rows.len()));
        // Combat is a group on the Engine, not a second list on the Overview.
        rt.state.show_design(DesignTool::Engine);
        crate::procedure_ui::show_group(&mut rt.state, "Combat");
        rt.invalidate();
        settle(&mut rt);
        assert_eq!(rt.state.design_tool(), Some(DesignTool::Engine));
        assert!(
            rt.find("procedure-attack").is_some(),
            "Combat lists its rules"
        );
        assert!(
            rt.find("procedure-check").is_none(),
            "other groups stay out of the list"
        );
        // Into a procedure, select a step, change tab and come back: the step is kept.
        click(&mut rt, "procedure-counter");
        settle(&mut rt);
        assert!(rt.find("engine-steps").is_some());
        click(&mut rt, "engine-step-1");
        settle(&mut rt);
        assert_eq!(
            rt.state.drafts.get("@engine.step").map(|e| e.text.as_str()),
            Some("1")
        );
        assert!(
            rt.find("engine-inspector-step").is_some(),
            "the inspector shows the selected step"
        );
        click(&mut rt, "engine-tab-connections");
        click(&mut rt, "engine-tab-steps");
        assert_eq!(
            rt.state.drafts.get("@engine.step").map(|e| e.text.as_str()),
            Some("1")
        );
        // Back returns to the same group, not the first one.
        click(&mut rt, "engine-proc-back");
        settle(&mut rt);
        assert!(rt.find("procedure-attack").is_some() && rt.find("procedure-check").is_none());
        // The Overview start row opens the first rule's steps.
        rt.state.show_design(DesignTool::Overview);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "overview-start-steps");
        settle(&mut rt);
        assert!(rt.find("engine-steps").is_some());
        assert_eq!(
            rt.state
                .drafts
                .get("@engine.group")
                .map(|e| e.text.as_str()),
            Some("Characters")
        );
        assert_eq!(rt.state.drafts["@engine.proc"].text, "bind");
        // Back returns to the Overview the journey left.
        crate::find::back(&mut rt.state);
        rt.invalidate();
        settle(&mut rt);
        assert_eq!(rt.state.design_tool(), Some(DesignTool::Overview));
        assert!(rt.find("overview-map").is_some());
    }

    #[test]
    fn a_new_ruleset_starts_from_the_index_without_an_empty_dicebound_summary() {
        use model::DesignTool;
        use rune::TextEdit;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_name = TextEdit::new("Overview Book");
        rt.state.write_ruleset();
        rt.state.show_design(DesignTool::Overview);
        rt.invalidate();
        settle(&mut rt);
        assert!(rt.find("overview-start-action").is_some(), "create action");
        assert!(
            rt.find("overview-start-object").is_some(),
            "define an object"
        );
        assert!(rt.find("overview-start-test").is_some(), "add a test");
        assert!(
            rt.find("summary-procedures").is_none(),
            "no empty procedure count"
        );
        assert!(
            rt.find("summary-values").is_none(),
            "no empty settings count"
        );
        assert!(rt.find("overview-group-0").is_none());
        assert!(
            rt.find("overview-review").is_none(),
            "no dicebound migration summary"
        );
        assert_eq!(rt.state.design_count(DesignTool::Engine), None);
        assert_eq!(rt.state.design_count(DesignTool::Values), None);
        click(&mut rt, "overview-start-action");
        settle(&mut rt);
        assert_eq!(rt.state.design_tool(), Some(DesignTool::Engine));
        rt.state.show_design(DesignTool::Overview);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "overview-start-object");
        settle(&mut rt);
        assert_eq!(rt.state.design_tool(), Some(DesignTool::Kit));
        rt.state.show_design(DesignTool::Overview);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "overview-start-test");
        settle(&mut rt);
        assert_eq!(rt.state.design_tool(), Some(DesignTool::TryIt));

        rt.state.set_mechanic("target", serde_json::json!(4));
        rt.state
            .set_mechanic("note", serde_json::json!({"label": "Fog"}));
        rt.state.set_mechanic(
            "procedures",
            serde_json::json!({
                "version": 1,
                "procedures": [{"id": "search", "label": "Search", "steps": []}]
            }),
        );
        rt.state.show_design(DesignTool::Overview);
        rt.invalidate();
        settle(&mut rt);
        assert_eq!(rt.state.design_count(DesignTool::Engine), Some(1));
        assert_eq!(rt.state.design_count(DesignTool::Values), Some(1));
        assert!(
            rt.find("summary-procedures").is_some(),
            "the procedure count comes from the index"
        );
        assert!(
            rt.find("summary-values").is_none(),
            "engine values stay off this summary"
        );
        assert!(rt.find("overview-start-action").is_none());
        assert!(rt.find("overview-start-steps").is_some());
    }

    #[test]
    fn a_generated_section_links_to_its_rule_and_stays_stale_when_the_rule_changes() {
        use model::DesignTool;
        use rune::TextEdit;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_name = TextEdit::new("Reading Book");
        rt.state.write_ruleset();
        rt.state.set_mechanic(
            "procedures",
            serde_json::json!({
                "version": 1,
                "procedures": [{
                    "id": "search",
                    "label": "Search",
                    "steps": [{"op": "set", "name": "total", "value": {"lit": 1}}]
                }]
            }),
        );
        rt.state.set_mechanic("target", serde_json::json!(4));
        rt.state.show_design(DesignTool::Book);
        rt.invalidate();
        settle(&mut rt);
        assert!(
            rt.find("book-open-search").is_some(),
            "the search section links to its procedure"
        );
        assert!(rt.find("book-owner-search").is_some());
        assert!(
            rt.find("book-open-target").is_some(),
            "the setting section links to its value"
        );
        assert!(
            rt.find("book-note-search").is_some(),
            "advice can be edited"
        );
        assert!(rt.find("book-stale-search").is_none());
        click(&mut rt, "book-open-search");
        settle(&mut rt);
        assert_eq!(rt.state.design_tool(), Some(DesignTool::Engine));
        assert_eq!(
            rt.state
                .drafts
                .get("@engine.proc")
                .map(|edit| edit.text.as_str()),
            Some("search")
        );
        rt.state.show_design(DesignTool::Book);
        rt.invalidate();
        settle(&mut rt);
        rt.state.draft_mut("@book.note.search").text = "Bring a lamp.".into();
        rt.state.write_book_note("search");
        rt.state.set_mechanic(
            "procedures",
            serde_json::json!({
                "version": 1,
                "procedures": [{
                    "id": "search",
                    "label": "Search",
                    "steps": [{"op": "set", "name": "total", "value": {"lit": 2}}]
                }]
            }),
        );
        rt.invalidate();
        settle(&mut rt);
        assert!(
            rt.find("book-stale-search").is_some(),
            "a changed rule marks the sentence stale"
        );
        assert!(
            rt.find("book-generated-search").is_some(),
            "the generated explanation stays beside it"
        );
        assert_eq!(rt.state.advice_text("search"), "Bring a lamp.");
        let stored = rt.state.mechanic("procedures").unwrap().to_string();
        assert!(
            !stored.contains("Bring a lamp"),
            "advice is not compiled into the procedure"
        );
        let generated = rt
            .state
            .generated_reading()
            .into_iter()
            .find(|section| section.id == "search")
            .expect("search stays on the book");
        assert!(
            generated.generated.contains("sets total to 2"),
            "the generated explanation follows the changed rule: {}",
            generated.generated
        );
        assert_eq!(generated.owner, "procedures.search");
    }

    /// A rule written as a topic or an alarm has its own words in the Book, and
    /// they open where it is edited.
    #[test]
    fn requirement_23_a_topic_and_an_alarm_are_read_in_the_book() {
        use serde_json::json;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("One Tide");
        rt.state.write_ruleset();
        rt.state.set_mechanic(
            "procedures",
            json!({
                "version": 1, "revision": "1", "procedures": [],
                "tracks": [{"id": "doom", "label": "Doom", "min": 0, "max": 4, "owner": "shared"}],
                "journeys": {
                    "version": 1,
                    "topics": [{"id": "tide", "label": "Ask about the tide", "person": "mara",
                                "gives": [{"do": "clock", "track": "doom", "by": 1}]}],
                    "alarms": [{"id": "bell", "label": "The bell", "track": "doom", "at": 4,
                                "gives": [], "resets": true}],
                },
            }),
        );
        let sections = rt.state.generated_reading();
        for (kind, says) in [
            ("derived", "raises Doom by 1"),
            ("automatic", "when Doom reaches 4"),
        ] {
            let section = sections.iter().find(|section| section.kind == kind);
            let section = section.expect(kind);
            assert!(section.generated.contains(says), "{}", section.generated);
            rt.state.open_reading(kind, &section.id);
            assert_eq!(rt.state.draft_mut("@engine.value_section").text, "play");
        }
    }

    /// One changed number: the readable rule follows it, the play changes, and only
    /// the advice and the test that belong to that rule are marked, also after a save.
    #[test]
    fn requirement_23_one_edit_reaches_its_words_its_play_and_only_its_evidence() {
        use model::DesignTool;
        use serde_json::json;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("One Edit");
        rt.state.write_ruleset();
        rt.state.set_mechanic("target", json!(1));
        rt.state.set_mechanic("price", json!(2));
        rt.state.set_mechanic(
            "procedures",
            json!({
                "version": 1, "revision": "1",
                "resources": [{"id": "gold", "label": "Gold", "min": 0, "max": 9, "initial": 5, "owner": "personal"}],
                "values": [
                    {"id": "target", "label": "Target", "type": "number", "initial": 1},
                    {"id": "price", "label": "Price", "type": "number", "initial": 2},
                ],
                "procedures": [
                    {"id": "search", "label": "Search", "actor": "self", "player_action": true, "inputs": [],
                     "outputs": [{"name": "success", "type": "boolean"}],
                     "steps": [
                        {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum",
                         "against": {"ref": "value.target"}},
                        {"op": "set", "name": "success", "type": "boolean", "value": {
                            "calc": "gte", "of": [{"read": "die", "reading": "margin"}, {"lit": 0}]}},
                     ]},
                    {"id": "shop", "label": "Shop", "actor": "self", "player_action": true, "inputs": [],
                     "outputs": [],
                     "steps": [{"op": "adjust", "resource": "gold", "amount": {
                        "calc": "sub", "of": [{"lit": 0}, {"ref": "value.price"}]}}]},
                ],
            }),
        );
        let found = |rt: &Runtime<Studio>| {
            procedure_ui::sample_procedure(&rt.state, "one-edit", "search").expect("play")["result"]
                ["outputs"]["success"]
                .clone()
        };
        for (id, words) in [("search", "Bring a lamp."), ("shop", "Haggle first.")] {
            rt.state.draft_mut(&format!("@book.note.{id}")).text = words.into();
            rt.state.write_book_note(id);
            procedure_ui::try_it(&mut rt.state, "one-edit", id);
            assert!(rt.state.try_evidence(id).expect("a result").1);
        }
        rt.state.show_design(DesignTool::Book);
        rt.invalidate();
        settle(&mut rt);
        assert!(rt.find("book-tested-search").is_some());
        assert!(rt.find("book-stale-search").is_none());
        assert_eq!(found(&rt), true);

        rt.state.set_mechanic("target", json!(21));
        rt.invalidate();
        settle(&mut rt);
        let words = |rt: &Runtime<Studio>, id: &str| {
            let sections = rt.state.generated_reading();
            let section = sections.iter().find(|section| section.id == id);
            section.expect("a section").generated.clone()
        };
        assert!(words(&rt, "search").contains("against Target (21)"));
        assert!(words(&rt, "shop").contains("Price (2)"));
        assert_eq!(found(&rt), false, "the edit changes the play");
        assert!(rt.find("book-stale-search").is_some());
        assert!(rt.find("book-untested-search").is_some());
        assert!(!rt.state.advice_is_stale("shop"));
        assert!(rt.state.try_evidence("shop").expect("a result").1);

        let dir = std::env::temp_dir().join(format!("studio-one-edit-{}", std::process::id()));
        let book = crate::rules_catalog::in_overlay(&dir, || {
            let mut book = rt.state.open_book_doc().unwrap().clone();
            book.revision = String::new();
            crate::rules_catalog::save(&book, false).expect("saved");
            let (_, books, _) = crate::rules_catalog::load();
            books
                .into_iter()
                .find(|book| book.id == "one-edit")
                .unwrap()
        });
        let _ = std::fs::remove_dir_all(&dir);
        *rt.state
            .books
            .iter_mut()
            .find(|held| held.id == "one-edit")
            .unwrap() = book;
        assert_eq!(rt.state.advice_text("search"), "Bring a lamp.");
        assert!(rt.state.advice_is_stale("search"));
        assert!(!rt.state.advice_is_stale("shop"));

        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "book-confirm-search");
        settle(&mut rt);
        assert!(rt.find("book-stale-search").is_none());
        click(&mut rt, "book-test-search");
        settle(&mut rt);
        assert!(rt.state.try_evidence("search").expect("a result").1);
    }

    #[test]
    fn requirement_23_an_entry_moves_to_the_engine_and_undo_puts_it_back() {
        use serde_json::json;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Moved Rule");
        rt.state.write_ruleset();
        rt.state.show_design(model::DesignTool::Book);
        rt.state.add_rule_chapter("resolution");
        rt.state.add_rule_entry(model::EntryKind::Resolution);
        let id = rt.state.selected_rule_entry().unwrap().id.clone();
        for (key, text) in [("die-sides", "20"), ("die-count", "1"), ("target", "12")] {
            let field = match key {
                "die-sides" => model::RuleField::DieSides,
                "die-count" => model::RuleField::DieCount,
                _ => model::RuleField::Target,
            };
            rt.state.set_draft(&field.key(), text);
            rt.state.write_rule_field(field);
        }
        rt.state.body_edit = rune::TextEdit::new("Climb when it matters.");
        rt.state.write_body();
        rt.state.inspector.set_open(true);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "entry-move-to-engine");
        settle(&mut rt);
        let entry = rt.state.selected_rule_entry().unwrap().clone();
        assert_eq!(entry.kind, "rule");
        assert_eq!(entry.text, "Climb when it matters.");
        assert!(entry.details.die_sides.is_empty() && entry.details.target.is_empty());
        let document = rt.state.mechanic("procedures").unwrap();
        assert_eq!(document["procedures"][0]["steps"][0]["sides"], 20);
        assert_eq!(
            document["presents"]["studio_book"][&id]["entry"],
            id.as_str()
        );
        assert!(rt.find("entry-move-to-engine").is_none());
        assert!(!rt.state.passage_is_stale("resolution", &id));
        let played = procedure_ui::sample_procedure(&rt.state, "moved-rule", &id).expect("play");
        assert!(
            played["result"]["outputs"]["success"].is_boolean(),
            "{played}"
        );

        rt.state.undo_book();
        assert_eq!(
            rt.state.selected_rule_entry().unwrap().details.die_sides,
            "20"
        );
        assert!(
            rt.state
                .mechanic("procedures")
                .is_none_or(|doc| { doc["procedures"].as_array().is_none_or(Vec::is_empty) })
        );
        rt.state.redo_book();
        assert_eq!(rt.state.selected_rule_entry().unwrap().kind, "rule");

        // The rule now changes in Engine alone. Its wording is flagged, and undo
        // does not write the rule a second time.
        let mut changed = rt.state.mechanic("procedures").unwrap();
        changed["procedures"][0]["steps"][0]["against"] = json!({"lit": 15});
        rt.state.set_mechanic("procedures", changed.clone());
        assert!(rt.state.passage_is_stale("resolution", &id));
        rt.invalidate();
        settle(&mut rt);
        assert!(rt.find("entry-passage-stale").is_some());
        rt.state.undo_book();
        assert_eq!(rt.state.mechanic("procedures").unwrap(), changed);
        assert_eq!(rt.state.selected_rule_entry().unwrap().kind, "rule");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "entry-passage-fits");
        assert!(!rt.state.passage_is_stale("resolution", &id));
    }

    #[test]
    fn a_changed_rule_drops_the_try_it_result_that_belonged_to_the_previous_rule() {
        use rune::TextEdit;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_name = TextEdit::new("Evidence Book");
        rt.state.write_ruleset();
        rt.state.set_mechanic(
            "procedures",
            serde_json::json!({
                "version": 1,
                "procedures": [{
                    "id": "search",
                    "label": "Search",
                    "steps": [{"op": "set", "name": "total", "value": {"lit": 1}}]
                }]
            }),
        );
        let book = rt.state.book.clone().expect("open book");
        rt.state
            .draft_mut(&format!("@try.{book}.search.result"))
            .text = "Resolved. total 1".into();
        rt.state.set_mechanic(
            "procedures",
            serde_json::json!({
                "version": 1,
                "procedures": [{
                    "id": "search",
                    "label": "Search",
                    "steps": [{"op": "set", "name": "total", "value": {"lit": 2}}]
                }]
            }),
        );
        assert!(
            rt.state
                .drafts
                .get(&format!("@try.{book}.search.result"))
                .is_none(),
            "the previous Try It result is gone"
        );
        let generated = rt
            .state
            .generated_reading()
            .into_iter()
            .find(|section| section.id == "search")
            .expect("search");
        assert!(generated.generated.contains("sets total to 2"));
    }

    #[test]
    fn a_paper_search_is_built_from_the_rules_pages_and_a_new_target_changes_play() {
        use model::DesignTool;
        use rune::TextEdit;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = TextEdit::new("Paper Search");
        rt.state.write_ruleset();
        assert_eq!(rt.state.book.as_deref(), Some("paper-search"));

        rt.state.show_characters();
        rt.invalidate();
        settle(&mut rt);
        assert!(rt.find("@character.field").is_some(), "a field has a name");
        assert!(rt.find("@character.track").is_some(), "a track has a name");
        rt.state.set_draft("@character.field", "Insight");
        rt.state.set_draft("@character.track", "Light");
        click(&mut rt, "character-add-field");
        click(&mut rt, "character-add-track");
        let sheet = rt.state.open_book_doc().unwrap().character.clone();
        assert!(
            sheet["fields"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "insight")
        );
        assert!(
            sheet["tracks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "light")
        );

        rt.state.show_design(DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        assert!(
            rt.find("@engine.value.name").is_some(),
            "an engine value has a name"
        );
        rt.state.set_draft("@engine.value.name", "target");
        rt.state.set_draft("@engine.value.amount", "4");
        click(&mut rt, "value-add-number");
        assert_eq!(
            rt.state.mechanic("target").and_then(|value| value.as_i64()),
            Some(4)
        );

        rt.state.show_design(DesignTool::World);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "world-add-place");
        let room = rt.state.open_book_doc().unwrap().world["places"]["room"]["name"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(room, "The room");

        rt.state.show_design(DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-search");
        let document = rt
            .state
            .mechanic("procedures")
            .unwrap_or(serde_json::json!({}));
        let search = document["procedures"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == "search"))
            .cloned()
            .unwrap_or(serde_json::json!({}));
        assert_eq!(search["cost"][0]["resource"], "light");
        assert_eq!(search["cost"][0]["amount"], 1);
        assert!(
            search.to_string().contains("value.target"),
            "the roll is against the engine value"
        );
        assert!(
            search.to_string().contains("\"sides\":6"),
            "the die has six faces"
        );
        assert_eq!(
            search["steps"][0]["mode"], "sum",
            "the die is read as a sum"
        );
        assert_eq!(search["steps"][0]["op"], "roll");
        assert_eq!(search["steps"][1]["op"], "set");
        assert_eq!(search["steps"][2]["op"], "compare");

        rt.state.set_procedures_intent("replace");
        let tie = play_editor_book(rt.state.open_book_doc().unwrap());
        assert_eq!(tie["mode"], "sum");
        assert_eq!(tie["steps"], serde_json::json!(["roll", "set", "compare"]));
        assert_eq!(tie["target"], 4);
        assert_eq!(tie["light_initial"], 1);
        assert_eq!(tie["hit"], true, "face 3 plus Insight 1 ties a target of 4");
        assert_eq!(tie["total"], 4);
        assert_eq!(tie["clue"], 1);
        assert_eq!(tie["light"], 0);
        assert_eq!(tie["reloaded"]["clue"], 1);
        assert_eq!(tie["reloaded"]["light"], 0);
        assert_eq!(tie["again"]["duplicate"], true);

        set_search_initial(&mut rt, "values", "target", 5);
        rt.state.set_mechanic("target", serde_json::json!(5));
        let miss = play_editor_book(rt.state.open_book_doc().unwrap());
        assert_eq!(miss["target"], 5);
        assert_eq!(miss["hit"], false, "a target of 5 is a one-point miss");
        assert_eq!(miss["clue"], 0);
        assert_eq!(miss["light"], 0);
        assert_eq!(miss["reloaded"]["clue"], 0);
        assert_eq!(miss["reloaded"]["light"], 0);

        set_search_initial(&mut rt, "values", "target", 4);
        set_search_initial(&mut rt, "resources", "light", 0);
        set_sheet_initial(&mut rt, "tracks", "light", 0);
        rt.state.set_mechanic("target", serde_json::json!(4));
        let dark = play_editor_book(rt.state.open_book_doc().unwrap());
        assert_eq!(dark["light_initial"], 0, "{dark}");
        assert_eq!(dark["hit"], serde_json::Value::Null);
        assert_eq!(dark["rolled"], false, "no Light rolls nothing");
        assert!(
            dark["refused"]
                .as_str()
                .unwrap_or("")
                .contains("Insufficient Light"),
            "{}",
            dark["refused"]
        );
        assert_eq!(dark["light"], 0);
        assert_eq!(dark["clue"], 0);
        assert_eq!(dark["reloaded"]["clue"], 0);
        assert_eq!(dark["reloaded"]["light"], 0);
        assert!(
            dark["again"]["refused"]
                .as_str()
                .unwrap_or("")
                .contains("Insufficient Light"),
            "{}",
            dark["again"]
        );

        set_search_initial(&mut rt, "resources", "light", 1);
        set_sheet_initial(&mut rt, "tracks", "light", 1);
        rt.state.show_table_designer();
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "designer-view-availability");
        assert!(
            rt.find("designer-open-search").is_some(),
            "the compiler offers the search"
        );

        {
            let id = rt.state.book.clone().expect("open book");
            let book = rt
                .state
                .books
                .iter_mut()
                .find(|book| book.id == id)
                .expect("open book");
            book.kit.items.insert(
                "lamp".into(),
                serde_json::json!({
                    "id": "lamp",
                    "name": "Lamp",
                    "plays": [{"name": "Shine", "cost": "one light"}]
                }),
            );
        }
        rt.invalidate();
        settle(&mut rt);
        assert!(
            rt.find("designer-compiler-INVALID").is_some(),
            "an invalid procedure is a compiler field error"
        );
        assert!(
            rt.find("designer-open-search").is_none(),
            "an uncompiled search is not offered"
        );
        {
            let id = rt.state.book.clone().expect("open book");
            let book = rt
                .state
                .books
                .iter_mut()
                .find(|book| book.id == id)
                .expect("open book");
            book.kit.items.remove("lamp");
        }
        rt.invalidate();
        settle(&mut rt);
        assert!(
            rt.find("designer-open-search").is_some(),
            "the search compiles once the prose cost is gone"
        );

        let played =
            procedure_ui::sample_procedure(&mut rt.state, "paper-search", "search").expect("play");
        let total = played["result"]["outputs"]["total"]
            .as_i64()
            .expect("total");
        rt.state.set_mechanic("target", serde_json::json!(total));
        let tied =
            procedure_ui::sample_procedure(&mut rt.state, "paper-search", "search").expect("tie");
        assert_eq!(tied["result"]["outputs"]["success"], true, "a tie succeeds");
        assert_eq!(tied["result"]["outputs"]["clues"], 1);
        rt.state
            .set_mechanic("target", serde_json::json!(total + 1));
        let missed =
            procedure_ui::sample_procedure(&mut rt.state, "paper-search", "search").expect("miss");
        assert_eq!(missed["result"]["outputs"]["success"], false);
        assert_eq!(missed["result"]["outputs"]["clues"], 0);
        assert_ne!(
            tied["result"]["outputs"]["success"],
            missed["result"]["outputs"]["success"]
        );

        rt.state.show_design(DesignTool::Book);
        rt.invalidate();
        settle(&mut rt);
        let line = rt
            .state
            .generated_reading()
            .into_iter()
            .find(|section| section.id == "target")
            .expect("the book names the target");
        assert_eq!(line.generated, format!("target starts at {}.", total + 1));
        assert_eq!(line.owner, "rules.target");
        assert!(
            rt.find("book-line-target").is_some(),
            "the generated line is on the book page"
        );
        assert!(
            rt.find("book-owner-room").is_some(),
            "the room is read, not authored, on the book"
        );

        let kept = seated::save_twice(rt.state.open_book_doc().unwrap());
        let reopened = serde_json::to_value(&kept).unwrap();
        assert_eq!(reopened["mechanics"]["target"], total + 1);
        assert!(
            reopened["character"]["fields"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "insight")
        );
        assert!(
            reopened["character"]["tracks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "light")
        );
        assert_eq!(reopened["world"]["places"]["room"]["name"], "The room");
        assert!(
            reopened["mechanics"]["procedures"]["procedures"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "search")
        );
        // The same throw against a target it ties, then against one more.
        let thrown = seated::run(&kept, "search", 1)["outputs"]["total"]
            .as_i64()
            .unwrap();
        for (target, hit) in [(thrown, true), (thrown + 1, false)] {
            let mut book = kept.clone();
            for row in book.mechanics.get_mut("procedures").unwrap()["values"]
                .as_array_mut()
                .unwrap()
            {
                if row["id"] == "target" {
                    row["initial"] = serde_json::json!(target);
                }
            }
            assert_eq!(seated::run(&book, "search", 1)["outputs"]["success"], hit);
        }
    }

    #[test]
    fn a_blank_project_plays_two_seats_through_gm_restart_and_replay() {
        use model::DesignTool;
        use rune::TextEdit;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = TextEdit::new("Blank Table");
        rt.state.write_ruleset();
        assert_eq!(rt.state.book.as_deref(), Some("blank-table"));

        rt.state.show_characters();
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@character.field", "Insight");
        rt.state.set_draft("@character.track", "Light");
        click(&mut rt, "character-add-field");
        click(&mut rt, "character-add-track");
        rt.state.set_draft("@character.person", "Ada");
        click(&mut rt, "character-add-person");
        rt.state.set_draft("@character.trait", "Curious");
        click(&mut rt, "character-trait-ada");
        rt.state.set_draft("@character.person", "Bo");
        click(&mut rt, "character-add-person");
        rt.state.set_draft("@character.trait", "Steady");
        click(&mut rt, "character-trait-bo");
        let people = rt.state.open_book_doc().unwrap().characters.clone();
        assert_eq!(
            people
                .iter()
                .map(|person| person["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["ada", "bo"]
        );
        assert_eq!(people[0]["traits"][0], "Curious");
        assert_eq!(people[1]["traits"][0], "Steady");

        rt.state.show_design(DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@engine.value.name", "target");
        rt.state.set_draft("@engine.value.amount", "4");
        click(&mut rt, "value-add-number");
        assert_eq!(
            rt.state.mechanic("target").and_then(|value| value.as_i64()),
            Some(4)
        );

        rt.state.show_design(DesignTool::World);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "world-add-place");
        assert_eq!(
            rt.state.open_book_doc().unwrap().world["places"]["room"]["name"],
            "The room"
        );

        rt.state.show_design(DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-search");
        let document = rt
            .state
            .mechanic("procedures")
            .unwrap_or(serde_json::json!({}));
        let search = document["procedures"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == "search"))
            .cloned()
            .unwrap_or(serde_json::json!({}));
        assert_eq!(search["steps"][0]["mode"], "sum", "M1-4 keeps the sum");
        assert_eq!(search["steps"][0]["op"], "roll");
        assert_eq!(search["steps"][1]["op"], "set");
        assert_eq!(search["steps"][2]["op"], "compare");

        click(&mut rt, "engine-proc-back");
        settle(&mut rt);
        click(&mut rt, "procedure-create");
        settle(&mut rt);
        click(&mut rt, "engine-tab-steps");
        settle(&mut rt);
        click(&mut rt, "procedure-add-effect");
        settle(&mut rt);
        click(&mut rt, "insert-0--condition-new");
        settle(&mut rt);
        click(&mut rt, "procedure-add-choice");
        settle(&mut rt);
        // The name sits above the steps, and a click at the top edge lands on
        // the chrome. Park the button in the page, then write the name, so the
        // scroll frames do not put the previous name back.
        for _ in 0..12 {
            let Some((x, y)) = rt.find("procedure-rename") else {
                break;
            };
            if (160.0..640.0).contains(&y) {
                break;
            }
            let dy = if y < 160.0 { 220.0 } else { -220.0 };
            rt.wheel(x.clamp(360.0, 860.0), 420.0, dy);
            rt.frame(1.0 / 60.0);
        }
        rt.state.set_draft("@engine.label", "Mark");
        click(&mut rt, "procedure-rename");
        settle(&mut rt);
        click(&mut rt, "engine-tab-authority");
        settle(&mut rt);
        click(&mut rt, "engine-automation-adjudicated");
        click(&mut rt, "role-true");
        settle(&mut rt);

        let document = rt.state.mechanic("procedures").unwrap();
        let mark = document["procedures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["label"] == "Mark")
            .cloned()
            .expect("the editor named the mark");
        assert_ne!(mark["id"], "search");
        assert_eq!(mark["player_action"], true);
        assert_eq!(mark["automation_level"], "adjudicated");
        let ops: Vec<_> = mark["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|step| step["op"].as_str().unwrap())
            .collect();
        assert!(ops.contains(&"condition"), "{ops:?}");
        assert!(ops.contains(&"choice"), "{ops:?}");
        assert!(!ops.contains(&"roll"), "{ops:?}");
        assert_eq!(
            document["procedures"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == "search")
                .unwrap()["steps"][0]["mode"],
            "sum"
        );

        rt.state.set_procedures_intent("replace");
        let shelf = seated::Folder::new();
        let kept = shelf.publish(rt.state.open_book_doc().unwrap());
        let mark = mark["id"].as_str().unwrap();
        let party: Vec<_> = kept
            .characters
            .iter()
            .map(|row| serde_json::json!({"id": row["id"], "name": row["name"], "hp": 10}))
            .collect();
        let mut table = shelf.open(&kept.id, serde_json::json!({"party": party}), 3);
        for seat in ["ada", "bo"] {
            assert_eq!(table.blocked(seat, "search"), "");
            assert_eq!(table.blocked(seat, mark), "");
            assert!(table.choices(seat).is_empty(), "nobody has acted yet");
        }

        // Ada's search spends her own light and nothing of Bo's.
        table.act("ada", "search", "seat-search").unwrap();
        let told = table.outputs();
        let hit = told["success"].as_bool().expect("hit");
        assert_eq!(
            hit,
            told["total"].as_i64().expect("total") >= 4,
            "Insight 1 plus the face against target 4"
        );
        let found = if hit { 1 } else { 0 };
        let balances = |table: &seated::Table| {
            ["ada", "bo"].map(|seat| (table.holds(seat, "light"), table.holds(seat, "clue")))
        };
        assert_eq!(balances(&table), [(0, found), (1, 0)]);
        assert_eq!(table.blocked("ada", "search"), "Insufficient Light");
        assert_eq!(table.blocked("bo", "search"), "");
        let before = table.session();
        let dark = table.act("ada", "search", "seat-dark").unwrap_err();
        assert!(dark.contains("Insufficient Light"), "{dark}");
        assert_eq!(table.session(), before);

        // Bo's mark waits for the GM, who alone may answer, and only in turn.
        table.act("bo", mark, "seat-mark").unwrap();
        let asked = table.asked();
        assert_eq!(asked["actor"], "bo");
        assert!(table.choices("ada").is_empty() && table.choices("bo").is_empty());
        let open = table.session();
        let other = table.act("ada", mark, "seat-take-mark").unwrap_err();
        assert!(other.contains("Resolve the open choice"), "{other}");
        let wrong = table.answer("nope", "gm-wrong").unwrap_err();
        assert!(wrong.contains("Approve"), "{wrong}");
        assert_eq!(table.session(), open);
        table = table.reload();
        assert_eq!(table.asked(), asked);
        assert_eq!(table.session(), open);
        table.answer("Approve", "gm-yes").unwrap();
        assert!(table.asked().is_null(), "nothing waits for the GM");
        let turns =
            |table: &seated::Table| table.session()["conditions"][0]["duration"]["turns"].clone();
        assert_eq!(turns(&table), 1);

        // The choice that follows is Bo's alone.
        assert!(table.choices("ada").is_empty());
        let choices = table.choices("bo");
        let choice = choices.first().expect("Bo chooses").clone();
        let stolen = table.act("ada", &choice, "seat-steal").unwrap_err();
        assert!(
            stolen.contains("only act as the seat it claimed"),
            "{stolen}"
        );
        assert_eq!(table.choices("bo"), choices);
        table.act("bo", &choice, "seat-answer").unwrap();
        assert!(table.choices("bo").is_empty());
        table = table.reload();
        assert_eq!(turns(&table), 1);
        assert_eq!(balances(&table), [(0, found), (1, 0)]);
        assert!(table.replays(), "the same requests make the same table");
    }

    #[test]
    fn a_blank_ruleset_uses_its_sheet_its_numbers_and_its_cards() {
        use rune::TextEdit;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = TextEdit::new("Any Game");
        rt.state.write_ruleset();
        assert_eq!(rt.state.book.as_deref(), Some("any-game"));

        rt.state.show_characters();
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@character.field", "Brawn");
        rt.state.set_draft("@character.person", "Mara");
        click(&mut rt, "character-add-field");
        click(&mut rt, "character-add-person");
        assert!(
            rt.find("character-person-mara").is_some(),
            "the character is on the sheet"
        );
        assert!(
            rt.find("character-mara-brawn").is_some(),
            "her Brawn can be changed"
        );

        rt.state.show_design(model::DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@engine.value.name", "target");
        rt.state.set_draft("@engine.value.amount", "12");
        click(&mut rt, "value-add-number");

        rt.state.show_kit();
        rt.state.open_kit_kind("cards");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "kit-add-first");

        rt.state.show_design(model::DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-new-check");
        settle(&mut rt);
        click(&mut rt, "engine-step-0");
        settle(&mut rt);
        click(&mut rt, "step-any-game-check-1-0-plus-brawn");
        click(&mut rt, "procedure-add-compare");
        settle(&mut rt);
        click(&mut rt, "procedure-add-draw");

        let doc = rt
            .state
            .mechanic("procedures")
            .unwrap_or(serde_json::json!({}));
        let resources = doc["resources"].as_array().cloned().unwrap_or_default();
        assert!(
            resources
                .iter()
                .any(|row| row["id"] == "brawn" && row["initial"] == 1)
        );
        assert!(
            doc["values"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "target" && row["initial"] == 12)
        );
        let draw = doc["zones"]
            .as_array()
            .unwrap()
            .iter()
            .find(|zone| zone["id"] == "draw")
            .unwrap();
        assert_eq!(draw["initial"][0]["id"], "new-card");
        let steps = doc["procedures"][0]["steps"].as_array().unwrap();
        assert!(
            steps
                .iter()
                .any(|step| step["op"] == "compare" && step["right"]["ref"] == "value.target")
        );
        assert!(steps.iter().any(|step| step["op"] == "draw"), "{steps:?}");
        let played = procedure_ui::sample_procedure(&mut rt.state, "any-game", "check-1");
        assert!(played.is_ok(), "{played:?}");
    }

    fn author_pile_game(rt: &mut Runtime<Studio>) {
        use rune::TextEdit;
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = TextEdit::new("Pile Game");
        rt.state.write_ruleset();
        rt.state.show_characters();
        rt.invalidate();
        settle(rt);
        rt.state.set_draft("@character.person", "Mara");
        click(rt, "character-add-person");
        rt.state.set_draft("@character.trait", "Curious");
        click(rt, "character-trait-mara");
        rt.state.set_draft("@character.person", "Guest");
        click(rt, "character-add-person");
        rt.state.set_draft("@character.trait", "Steady");
        click(rt, "character-trait-guest");
        rt.state.show_engine_values();
        rt.invalidate();
        settle(rt);
        click(rt, "values-tab-cards");
        settle(rt);
        click(rt, "value-create-card");
        settle(rt);
        click(rt, "definition-card-card-1-new-icon");
        settle(rt);
        type_into(rt, "scroll");
        settle(rt);
        click(rt, "definition-card-card-1-new-icon-add");
        settle(rt);
        click(rt, "definition-card-card-1-icon-scroll/stepper/increment");
        settle(rt);
        click(rt, "value-create-card");
        settle(rt);
        click(rt, "definition-card-card-2-new-icon");
        settle(rt);
        type_into(rt, "scroll");
        settle(rt);
        click(rt, "definition-card-card-2-new-icon-add");
        settle(rt);
        assert_eq!(
            rt.state
                .drafts
                .get("definition-card-card-1-name")
                .map(|edit| edit.text.as_str()),
            Some("Card 1")
        );
        rt.state.show_engine_values();
        rt.invalidate();
        settle(rt);
        assert_eq!(
            rt.state
                .drafts
                .get("definition-card-card-1-name")
                .map(|edit| edit.text.as_str()),
            Some("Card 1")
        );
        click(rt, "values-tab-cards");
        settle(rt);
        click(rt, "values-tab-piles");
        settle(rt);
        click(rt, "value-create-pile");
        settle(rt);
        click(rt, "value-create-pile");
        settle(rt);
        click(rt, "definition-zones-pile-1");
        settle(rt);
        click(rt, "definition-pile-pile-1-start-card-1");
        settle(rt);
        click(rt, "definition-pile-pile-1-start-card-2");
        settle(rt);
        click(rt, "definition-pile-pile-1-icon-scroll");
        settle(rt);
        click(rt, "definition-pile-pile-1-starts-mara-card-1");
        settle(rt);
        click(rt, "definition-pile-pile-1-starts-guest-card-2");
        settle(rt);
        rt.state.show_design(model::DesignTool::Engine);
        rt.invalidate();
        settle(rt);
        click(rt, "procedure-new");
        settle(rt);
        click(rt, "procedure-add-move");
        settle(rt);
        click(rt, "engine-step-0");
        settle(rt);
        click(rt, "engine-move-card-card-1");
        settle(rt);
        click(rt, "engine-move-from-pile-1");
        settle(rt);
        click(rt, "engine-move-to-pile-2");
        settle(rt);
        click(rt, "procedure-add-compare");
        settle(rt);
        click(rt, "engine-tab-authority");
        settle(rt);
        click(rt, "engine-acts-other");
        settle(rt);
    }

    fn assert_pile_game(doc: &serde_json::Value) {
        assert_eq!(doc["cards"][0]["icons"]["scroll"], 2);
        assert_eq!(doc["cards"][1]["icons"]["scroll"], 1);
        assert_eq!(
            doc["cards"][0]["icons"]
                .as_object()
                .map(|icons| icons.len()),
            Some(1),
            "typing an icon name adds that icon once: {}",
            doc["cards"][0]["icons"]
        );
        assert_eq!(doc["zones"][0]["opposed_icons"][0], "scroll");
        assert_eq!(doc["zones"][0]["starts"]["mara"][0], "card-1");
        assert_eq!(doc["zones"][0]["starts"]["guest"][0], "card-2");
        assert_eq!(doc["zones"][1]["id"], "pile-2");
        assert_eq!(doc["procedures"][0]["id"], "procedure-1");
        assert_eq!(doc["procedures"][0]["label"], "Procedure");
        let steps = doc["procedures"][0]["steps"].as_array().unwrap();
        assert!(
            steps.iter().all(|step| step["op"] != "roll"),
            "the blank plays a pile move, not the default Check: {steps:?}"
        );
        assert_eq!(steps[0]["op"], "move");
        assert_eq!(steps[0]["card"], "card-1");
        assert_eq!(steps[0]["from"], "pile-1");
        assert_eq!(steps[0]["to"], "pile-2");
        assert_eq!(steps[1]["op"], "compare");
        assert_eq!(steps[1]["left"]["ref"], "card.card-1");
        assert_eq!(steps[1]["left"]["at"]["lit"], "scroll");
        assert_eq!(steps[1]["right"]["ref"], "aim.zone.pile-1");
        assert_eq!(steps[1]["right"]["at"]["lit"], "scroll");
        assert!(
            doc["procedures"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["target"] == "other_actor")
        );
    }

    #[test]
    fn studio_authors_piles_cards_and_a_scene_target() {
        let mut rt = studio();
        author_pile_game(&mut rt);
        let stored = rt.state.mechanic("procedures").unwrap();
        assert_pile_game(&stored);
        let authored = rt.state.open_book_doc().unwrap().clone();

        let reopened = save_book(&authored);
        assert_eq!(reopened["compiled"]["ok"], true, "{}", reopened["compiled"]);
        let saved = reopened["book"]["mechanics"]["procedures"].clone();
        assert_pile_game(&saved);

        let book: model::Book =
            serde_json::from_value(reopened["book"].clone()).expect("reopened book");
        let book_id = book.id.clone();
        if let Some(slot) = rt.state.books.iter_mut().find(|row| row.id == book_id) {
            *slot = book;
        }
        rt.state.load_fields();
        rt.state.show_engine_values();
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-piles");
        settle(&mut rt);
        click(&mut rt, "definition-zones-pile-1");
        settle(&mut rt);
        assert!(
            rt.find("definition-pile-pile-1-starts-guest-card-2")
                .is_some(),
            "Guest's start is still on the reopened pile"
        );
        let restored = rt.state.mechanic("procedures").unwrap();
        assert_pile_game(&restored);

        let imported = enedi_core::migration::import_checks(&serde_json::json!({
            "family": "blank",
            "sheet": "written",
            "name": "Pile Game",
            "procedures": saved,
        }))
        .expect("import the Studio document");
        let host = enedi_core::document::host_plan(&imported["draft"]);
        assert_eq!(host["ok"], true, "{host}");
        let plan = &host["plan"];
        assert!(
            plan["cards"]
                .as_array()
                .unwrap()
                .iter()
                .any(|card| card["id"] == "card-1" && card["icons"]["scroll"] == 2)
        );
        let pile = plan["zones"]
            .as_array()
            .unwrap()
            .iter()
            .find(|zone| zone["id"] == "pile-1")
            .expect("authored pile");
        assert_eq!(pile["starts"]["guest"], serde_json::json!(["card-2"]));
        assert_eq!(plan["procedures"][0]["target"], "other_actor");
        assert_eq!(plan["procedures"][0]["steps"][0]["op"], "move");
        assert_eq!(
            plan["procedures"][0]["steps"][1]["right"]["ref"],
            "aim.zone.pile-1"
        );

        let rules: enedi_core::model::Ruleset =
            serde_json::from_value(imported["draft"].clone()).expect("rules");
        let refused = enedi_core::rehearsal::rehearse(
            &rules,
            serde_json::from_value(serde_json::json!({"seed": 1, "commands": [
                {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.procedure-1"}
            ]}))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(refused["receipts"][0]["accepted"], false);
        assert_eq!(refused["receipts"][0]["reason"], "no target");

        let played = enedi_core::rehearsal::rehearse(
            &rules,
            serde_json::from_value(serde_json::json!({
                "seed": 1,
                "target_view": {
                    "actor": "actor",
                    "kind": "pc",
                    "location": "try",
                    "alive": true,
                    "present": true,
                    "ended": false,
                    "scene_actors": [
                        {"id": "actor", "kind": "pc", "alive": true, "location": "try", "hidden": false},
                        {"id": "mara", "kind": "pc", "alive": true, "location": "try", "hidden": false},
                        {"id": "guest", "kind": "pc", "alive": true, "location": "try", "hidden": false}
                    ]
                },
                "commands": [{
                    "kind": "play",
                    "seat": "actor.seat.player",
                    "action": "actor.action.procedure-1",
                    "target": "guest"
                }]
            }))
            .unwrap(),
        )
        .unwrap();
        let receipt = &played["receipts"][0];
        assert_eq!(receipt["accepted"], true, "{receipt}");
        assert_eq!(
            receipt["state"]["zones"]["actor.zone.pile-1"],
            serde_json::json!(["card-2"])
        );
        assert_eq!(
            receipt["state"]["zones"]["actor.zone.pile-2"],
            serde_json::json!(["card-1"])
        );
        assert_eq!(
            receipt["state"]["zones"]["guest.zone.pile-1"],
            serde_json::json!(["card-2"])
        );
        assert!(
            receipt["trace"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|row| row["compare"] == "margin" && row["margin"] == 1),
            "opposed compare reads the target pile icon: {receipt}"
        );

        rt.state.show_design(model::DesignTool::Engine);
        rt.state.open_named_procedure("procedure-1");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "engine-tab-preview");
        settle(&mut rt);
        assert!(
            rt.elements().into_iter().any(|element| {
                element.key.as_deref() == Some("try-starting-balances")
                    || element.path.contains("try-starting-balances")
            }),
            "Try It names the starting balances without asking for a roll"
        );
        rt.state.show_try_it();
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "try-actor-mara");
        settle(&mut rt);
        click(&mut rt, "try-target-guest");
        settle(&mut rt);
        assert_eq!(
            rt.state
                .drafts
                .get("@try.target")
                .map(|edit| edit.text.as_str()),
            Some("guest")
        );
        click(&mut rt, "procedure-try");
        settle(&mut rt);
        let result_key = format!(
            "@try.{}.procedure-1.result",
            rt.state.book.as_deref().unwrap_or("")
        );
        let result = rt
            .state
            .drafts
            .get(&result_key)
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        assert!(
            result.contains("Resolved."),
            "Try It plays the authored pile move: {result}"
        );
        assert!(
            result.contains("mara/pile-1 · 1 → 0 cards")
                || result.contains("mara.zone.pile-1 · 1 → 0 cards"),
            "Try It draft names the source pile: {result}"
        );
        assert!(
            result.contains("mara/pile-2 · 0 → 1 cards")
                || result.contains("mara.zone.pile-2 · 0 → 1 cards"),
            "Try It draft names the destination pile: {result}"
        );
        assert!(
            result.contains("margin 1") || result.contains("Passed on margin 1"),
            "Try It draft names the compare margin: {result}"
        );
        let sampled = procedure_ui::sample_procedure(&rt.state, "pile-game", "procedure-1");
        assert!(sampled.is_ok(), "{sampled:?}");
        let sampled = sampled.unwrap();
        assert_eq!(sampled["result"]["status"], "completed");
        let zones = &sampled["result"]["zones"];
        let mara_hand = zones
            .get("mara.zone.pile-1")
            .or_else(|| zones.get("mara/pile-1"))
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let mara_spent = zones
            .get("mara.zone.pile-2")
            .or_else(|| zones.get("mara/pile-2"))
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let guest_hand = zones
            .get("guest.zone.pile-1")
            .or_else(|| zones.get("guest/pile-1"))
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        assert_eq!(mara_hand, serde_json::json!([]), "{sampled}");
        assert_eq!(mara_spent, serde_json::json!(["card-1"]), "{sampled}");
        assert_eq!(guest_hand, serde_json::json!(["card-2"]), "{sampled}");
        assert_eq!(sampled["result"]["outputs"]["margin"], 1, "{sampled}");

        play_pile_game(&authored);
    }

    /// Mara plays a card at Guest, whose own pile the comparison reads.
    fn play_pile_game(book: &model::Book) {
        use serde_json::json;
        let shelf = seated::Folder::new();
        let id = shelf.publish(book).id;
        let file = shelf.file(&id);
        let action = file["procedures"]["procedures"][0]["id"].as_str().unwrap();
        let people = json!({
            "party": [{"id": "mara", "name": "Mara", "hp": 10}],
            "npcs": [{"id": "guest", "name": "Guest", "location": "room"}],
        });
        let pile = |table: &seated::Table, at: &str| table.session()["zones"][at].clone();
        let margin = |table: &seated::Table| table.outputs()["margin"].clone();
        let throw = |table: &seated::Table, at: &str| table.aim("mara", action, json!(at), at);

        let table = shelf.open(&id, people.clone(), 7);
        assert_eq!(
            seated::row(&table.panel("mara")["zones"], "pile-1")["count"],
            1
        );
        let before = table.session();
        throw(&table, "mara").expect_err("nobody plays a card at themselves");
        assert_eq!(table.session(), before);
        let reply = throw(&table, "guest").unwrap();
        assert!(
            reply["result"]["outputs"].get("margin").is_none(),
            "the shared reply gives away a private pile: {reply}"
        );
        assert_eq!(margin(&table), 1);
        let table = table.reload();
        assert_eq!(pile(&table, "mara/pile-1"), json!([]));
        assert_eq!(pile(&table, "mara/pile-2"), json!(["card-1"]));
        assert_eq!(pile(&table, "guest/pile-1"), json!(["card-2"]));

        // The author's names carry nothing: every one of them may change.
        let mut renamed = file.to_string();
        for (from, to) in [
            ("pile-1", "grip"),
            ("pile-2", "used"),
            ("card-1", "note"),
            ("card-2", "mark"),
            ("scroll", "glyph"),
        ] {
            renamed = renamed.replace(from, to);
        }
        shelf.put("pile-renamed", serde_json::from_str(&renamed).unwrap());
        let table = shelf.open("pile-renamed", people.clone(), 7);
        throw(&table, "guest").unwrap();
        assert_eq!(pile(&table, "mara/used"), json!(["note"]));

        // A number that shares an icon's name is another thing.
        let mut reused = file.clone();
        let resources = &mut reused["procedures"]["resources"];
        if resources.is_null() {
            *resources = json!([]);
        }
        resources.as_array_mut().unwrap().push(json!({
            "id": "scroll", "label": "Scroll", "min": 0, "max": 9,
            "initial": 9, "owner": "personal",
        }));
        shelf.put("pile-reuse", reused);
        let table = shelf.open("pile-reuse", people.clone(), 7);
        throw(&table, "guest").unwrap();
        assert_eq!(pile(&table, "mara/pile-2"), json!(["card-1"]));
        assert_eq!(margin(&table), 1);

        let mut changed = file.clone();
        for card in changed["procedures"]["cards"].as_array_mut().unwrap() {
            card["icons"]["scroll"] = json!(if card["id"] == "card-1" { 1 } else { 2 });
        }
        shelf.put("pile-changed", changed);
        let table = shelf.open("pile-changed", people.clone(), 7);
        throw(&table, "guest").unwrap();
        assert_ne!(margin(&table), 1);

        // A hidden person cannot be aimed at.
        let mut hidden = people;
        hidden["npcs"][0]["hidden"] = json!(true);
        shelf.put("pile-hidden", file.clone());
        let table = shelf.open("pile-hidden", hidden, 7);
        let before = table.session();
        throw(&table, "guest").expect_err("a hidden person is nobody");
        assert_eq!(table.session(), before);
    }

    #[test]
    fn piles_cards_and_connections_stay_inside_1280() {
        let mut rt = studio();
        author_pile_game(&mut rt);
        rt.set_viewport((1280.0, 800.0), 2.0);
        rt.invalidate();
        settle(&mut rt);
        rt.state.show_engine_values();
        rt.invalidate();
        settle(&mut rt);
        click_view(&mut rt, "values-tab-piles", 1280.0, 800.0);
        settle(&mut rt);
        fully_inside(&rt, "engine-piles-lead", 1280.0, 800.0);
        fully_inside(&rt, "values-tab-piles", 1280.0, 800.0);
        fully_inside(&rt, "values-tab-cards", 1280.0, 800.0);
        fully_inside(&rt, "values-tab-rules", 1280.0, 800.0);
        click_view(&mut rt, "values-tab-cards", 1280.0, 800.0);
        settle(&mut rt);
        fully_inside(&rt, "engine-cards-lead", 1280.0, 800.0);
        rt.state.show_design(model::DesignTool::Engine);
        rt.state.open_named_procedure("procedure-1");
        rt.invalidate();
        settle(&mut rt);
        click_view(&mut rt, "engine-tab-connections", 1280.0, 800.0);
        settle(&mut rt);
        fully_inside(&rt, "engine-tab-connections", 1280.0, 800.0);
        fully_inside(&rt, "engine-tab-authority", 1280.0, 800.0);
    }

    #[test]
    fn keyboard_reaches_piles_cards_acts_on_and_try_target() {
        use rune::{Key, KeyEvent, Mods};
        let mut rt = studio();
        rt.set_full_keyboard_access(true);
        rt.on_key = Some(on_key);
        author_pile_game(&mut rt);
        fn press_key(rt: &mut Runtime<Studio>, key: Key) {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            rt.frame(1.0 / 60.0);
        }
        fn focused_on(rt: &Runtime<Studio>, key: &str) -> bool {
            if rt.presented_focus_key() == Some(key) {
                return true;
            }
            rt.elements().into_iter().any(|element| {
                element.focused
                    && !element.exiting
                    && (element.key.as_deref() == Some(key) || element.path.contains(key))
            })
        }
        fn tab_to(rt: &mut Runtime<Studio>, key: &str) {
            for _ in 0..400 {
                if focused_on(rt, key) {
                    for _ in 0..40 {
                        let Some((x, y)) = rt.find(key) else { break };
                        if (8.0..1192.0).contains(&x) && (8.0..752.0).contains(&y) {
                            break;
                        }
                        let dy = if y >= 752.0 { -480.0 } else { 480.0 };
                        rt.wheel(x.clamp(360.0, 860.0), 420.0, dy);
                        rt.frame(1.0 / 60.0);
                    }
                    return;
                }
                press_key(rt, Key::Tab);
            }
            panic!(
                "keyboard could not reach {key}, focus is {:?}",
                rt.presented_focus_key()
            );
        }
        rt.state.show_engine_values();
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-piles");
        settle(&mut rt);
        click(&mut rt, "definition-zones-pile-1");
        settle(&mut rt);
        tab_to(&mut rt, "values-tab-piles");
        assert_eq!(rt.presented_focus_key(), Some("values-tab-piles"));
        tab_to(&mut rt, "definition-pile-pile-1-icon-scroll");
        assert_eq!(
            rt.presented_focus_key(),
            Some("definition-pile-pile-1-icon-scroll")
        );
        tab_to(&mut rt, "definition-pile-pile-1-starts-guest-card-2");
        press_key(&mut rt, Key::Enter);
        settle(&mut rt);
        let toggled = rt.state.mechanic("procedures").unwrap();
        assert!(
            toggled["zones"][0]["starts"]["guest"]
                .as_array()
                .map(|rows| rows.is_empty())
                .unwrap_or(true),
            "keyboard clears Guest's start: {toggled}"
        );
        press_key(&mut rt, Key::Enter);
        settle(&mut rt);
        click(&mut rt, "values-tab-cards");
        settle(&mut rt);
        tab_to(&mut rt, "values-tab-cards");
        assert_eq!(rt.presented_focus_key(), Some("values-tab-cards"));
        tab_to(&mut rt, "definition-card-card-1-new-icon");
        rt.state.show_design(model::DesignTool::Engine);
        rt.state.open_named_procedure("procedure-1");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "engine-tab-authority");
        settle(&mut rt);
        tab_to(&mut rt, "engine-acts-other");
        assert_eq!(rt.presented_focus_key(), Some("engine-acts-other"));
        rt.state.show_try_it();
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "try-actor-mara");
        settle(&mut rt);
        assert!(
            rt.find("try-target-guest").is_some(),
            "Try It draws Guest as a target"
        );
        tab_to(&mut rt, "try-target-guest");
        press_key(&mut rt, Key::Text(" ".into()));
        settle(&mut rt);
        assert_eq!(
            rt.state
                .drafts
                .get("@try.target")
                .map(|edit| edit.text.as_str()),
            Some("guest")
        );
    }

    #[test]
    fn keyboard_reaches_move_and_target_pile_without_a_click() {
        use rune::{Key, KeyEvent, Mods};
        let mut rt = studio();
        rt.set_full_keyboard_access(true);
        rt.on_key = Some(on_key);
        author_pile_game(&mut rt);
        fn press_key(rt: &mut Runtime<Studio>, key: Key) {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            rt.frame(1.0 / 60.0);
        }
        fn focused_on(rt: &Runtime<Studio>, key: &str) -> bool {
            if rt.presented_focus_key() == Some(key) {
                return true;
            }
            rt.elements().into_iter().any(|element| {
                element.focused
                    && !element.exiting
                    && (element.key.as_deref() == Some(key) || element.path.contains(key))
            })
        }
        fn tab_to(rt: &mut Runtime<Studio>, key: &str) {
            for _ in 0..400 {
                if focused_on(rt, key) {
                    for _ in 0..40 {
                        let Some((x, y)) = rt.find(key) else { break };
                        if (8.0..1192.0).contains(&x) && (8.0..752.0).contains(&y) {
                            break;
                        }
                        let dy = if y >= 752.0 { -480.0 } else { 480.0 };
                        rt.wheel(x.clamp(360.0, 860.0), 420.0, dy);
                        rt.frame(1.0 / 60.0);
                    }
                    return;
                }
                press_key(rt, Key::Tab);
            }
            panic!(
                "keyboard could not reach {key}, focus is {:?}",
                rt.presented_focus_key()
            );
        }
        rt.state.show_design(model::DesignTool::Engine);
        rt.state.open_named_procedure("procedure-1");
        rt.invalidate();
        settle(&mut rt);
        tab_to(&mut rt, "engine-tab-steps");
        press_key(&mut rt, Key::Enter);
        settle(&mut rt);
        tab_to(&mut rt, "procedure-add-move");
        assert!(
            focused_on(&rt, "procedure-add-move"),
            "keyboard reaches Move a card"
        );
        tab_to(&mut rt, "engine-step-0");
        press_key(&mut rt, Key::Enter);
        settle(&mut rt);
        tab_to(&mut rt, "engine-move-card-card-1");
        assert!(
            focused_on(&rt, "engine-move-card-card-1"),
            "keyboard reaches the move card picker"
        );
        tab_to(&mut rt, "engine-move-from-pile-1");
        tab_to(&mut rt, "engine-move-to-pile-2");
        tab_to(&mut rt, "engine-step-1");
        press_key(&mut rt, Key::Enter);
        settle(&mut rt);
        tab_to(&mut rt, "engine-compare-right-aim.zone.pile-1.scroll");
        assert!(
            focused_on(&rt, "engine-compare-right-aim.zone.pile-1.scroll"),
            "keyboard reaches Target pile-1 · Scroll"
        );
    }

    #[test]
    fn draw_a_card_uses_engine_values_cards() {
        use rune::TextEdit;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = TextEdit::new("Draw Game");
        rt.state.write_ruleset();
        rt.state.show_engine_values();
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-cards");
        settle(&mut rt);
        click(&mut rt, "value-create-card");
        settle(&mut rt);
        rt.state.show_kit();
        rt.state.open_kit_kind("cards");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "kit-add-first");
        settle(&mut rt);
        rt.state.show_design(model::DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-new");
        settle(&mut rt);
        click(&mut rt, "procedure-add-draw");
        settle(&mut rt);
        let doc = rt.state.mechanic("procedures").unwrap();
        let draw = doc["zones"]
            .as_array()
            .unwrap()
            .iter()
            .find(|zone| zone["id"] == "draw")
            .expect("draw pile");
        assert_eq!(draw["initial"][0], "card-1", "{draw}");
        assert!(
            draw["initial"]
                .as_array()
                .unwrap()
                .iter()
                .all(|card| card.as_str() == Some("card-1")
                    || card.get("id").and_then(|id| id.as_str()) == Some("card-1")),
            "Draw a card fills from Engine values, not Kit: {draw}"
        );
    }

    #[test]
    fn a_phone_folds_the_navigation_and_keeps_its_toggle() {
        let mut rt = studio();
        assert!(rt.state.sidebar.is_open());
        rt.set_viewport((390.0, 844.0), 2.0);
        settle(&mut rt);
        assert!(!rt.state.sidebar.is_open(), "the page has the whole phone");
        rt.state.sidebar.set_open(true);
        rt.invalidate();
        settle(&mut rt);
        assert!(rt.state.sidebar.is_open(), "opened by hand, it stays");
    }

    /// Piles, cards, and a scene target on Engine values and the procedure.
    /// `cargo test shoot_m2_piles -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_m2_piles() {
        let mut rt = studio();
        author_pile_game(&mut rt);
        rt.state.show_engine_values();
        rt.invalidate();
        settle(&mut rt);
        rt.state.draft_mut("@engine.value_section").text = "piles".into();
        rt.set_viewport((1280.0, 1600.0), 1.0);
        paint_studio(&mut rt, 1280, 1600, "/tmp/m2-piles.png");
        rt.set_viewport((1440.0, 1600.0), 1.0);
        paint_studio(&mut rt, 1440, 1600, "/tmp/m2-piles-1440.png");
        rt.state.draft_mut("@engine.value_section").text = "cards".into();
        rt.set_viewport((1280.0, 1600.0), 1.0);
        paint_studio(&mut rt, 1280, 1600, "/tmp/m2-cards.png");
        rt.set_viewport((1440.0, 1600.0), 1.0);
        paint_studio(&mut rt, 1440, 1600, "/tmp/m2-cards-1440.png");
        rt.state.show_design(model::DesignTool::Engine);
        rt.state.open_named_procedure("procedure-1");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "engine-step-0");
        settle(&mut rt);
        rt.set_viewport((1280.0, 1600.0), 1.0);
        paint_studio(&mut rt, 1280, 1600, "/tmp/m2-move.png");
        rt.set_viewport((1440.0, 1600.0), 1.0);
        paint_studio(&mut rt, 1440, 1600, "/tmp/m2-move-1440.png");
        rt.set_viewport((1200.0, 760.0), 2.0);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "engine-step-1");
        settle(&mut rt);
        rt.set_viewport((1280.0, 1600.0), 1.0);
        paint_studio(&mut rt, 1280, 1600, "/tmp/m2-compare.png");
        rt.set_viewport((1440.0, 1600.0), 1.0);
        paint_studio(&mut rt, 1440, 1600, "/tmp/m2-compare-1440.png");
        rt.set_viewport((1200.0, 760.0), 2.0);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "engine-tab-authority");
        settle(&mut rt);
        rt.set_viewport((1280.0, 1600.0), 1.0);
        paint_studio(&mut rt, 1280, 1600, "/tmp/m2-acts-on.png");
        rt.set_viewport((1440.0, 1600.0), 1.0);
        paint_studio(&mut rt, 1440, 1600, "/tmp/m2-acts-on-1440.png");
        rt.set_viewport((1200.0, 760.0), 2.0);
        rt.state.show_try_it();
        rt.state.inspector.set_open(true);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "try-actor-mara");
        settle(&mut rt);
        click(&mut rt, "try-target-guest");
        settle(&mut rt);
        click(&mut rt, "procedure-try");
        settle(&mut rt);
        click(&mut rt, "engine-tab-preview");
        settle(&mut rt);
        rt.set_viewport((1280.0, 1600.0), 1.0);
        paint_studio(&mut rt, 1280, 1600, "/tmp/m2-try-target.png");
        rt.set_viewport((1440.0, 1600.0), 1.0);
        paint_studio(&mut rt, 1440, 1600, "/tmp/m2-try-target-1440.png");
    }

    #[test]
    fn a_blank_project_authors_sheet_bindings_and_publishes_them() {
        use model::DesignTool;
        use rune::TextEdit;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = TextEdit::new("Tide House");
        rt.state.write_ruleset();
        assert_eq!(rt.state.book.as_deref(), Some("tide-house"));

        rt.state.show_characters();
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@character.field", "Tide");
        rt.state.set_draft("@character.track", "Marks");
        click(&mut rt, "character-add-field");
        click(&mut rt, "character-add-track");
        rt.state.set_draft("@character.person", "Mara");
        click(&mut rt, "character-add-person");
        rt.state.set_draft("@character.trait", "Curious");
        click(&mut rt, "character-trait-mara");
        rt.state.set_draft("@character.person", "Bo");
        click(&mut rt, "character-add-person");
        rt.state.set_draft("@character.trait", "Steady");
        click(&mut rt, "character-trait-bo");
        assert!(rt.find("character-mara-tide").is_some());
        assert!(rt.find("character-bo-tide").is_some());

        rt.state.show_design(DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-tracks");
        settle(&mut rt);
        click(&mut rt, "definition-resources-tide");
        settle(&mut rt);
        assert!(
            rt.find("definition-tide-house-resources-tide-bind-field-tide")
                .is_some(),
            "the sheet field is offered by name"
        );
        click(
            &mut rt,
            "definition-tide-house-resources-tide-bind-field-tide",
        );
        settle(&mut rt);
        click(&mut rt, "definition-tide-house-resources-tide-name");
        settle(&mut rt);
        type_into(&mut rt, "Sounding");
        settle(&mut rt);
        click(&mut rt, "definition-tide-house-resources-tide-other-write");
        settle(&mut rt);
        click(
            &mut rt,
            "definition-tide-house-resources-tide-visibility-owner",
        );
        settle(&mut rt);
        click(
            &mut rt,
            "definition-tide-house-resources-tide-missing-required",
        );
        settle(&mut rt);
        click(&mut rt, "definition-tide-house-resources-tide-read-seed");
        settle(&mut rt);
        click(&mut rt, "value-create-fact");
        settle(&mut rt);
        click(&mut rt, "definition-tide-house-facts-fact-1-name");
        settle(&mut rt);
        type_into(&mut rt, "Harbour mark");
        settle(&mut rt);
        click(&mut rt, "value-create-resource");
        settle(&mut rt);
        let created = rt
            .state
            .drafts
            .get("@engine.definition")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        assert!(
            created.starts_with("resource-"),
            "creating a resource selects it: {created}"
        );
        click(
            &mut rt,
            &format!("definition-tide-house-resources-{created}-bind-field-tide"),
        );
        settle(&mut rt);

        let authored = rt.state.mechanic("procedures").expect("procedures");
        let sounding = authored["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "tide")
            .expect("tide resource");
        assert_eq!(sounding["label"], "Sounding");
        assert_eq!(sounding["sheet"]["field"], "tide");
        assert_eq!(sounding["other_write"], true);
        assert_eq!(sounding["owner"], "personal");
        assert_eq!(sounding["type"], "number");
        assert_eq!(sounding["visibility"], "owner");
        assert_eq!(sounding["missing"], "required");
        assert_eq!(sounding["read"], "seed");
        let facts = authored["facts"].as_array().cloned().unwrap_or_default();
        assert!(
            facts.iter().any(|row| row["label"] == "Harbour mark"),
            "the fact keeps the name the author typed: {facts:?}"
        );
        let pool = authored["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == created)
            .expect("created resource");
        assert_eq!(pool["sheet"]["field"], "tide");

        rt.state.show_design(DesignTool::Book);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "add-entry-Rule");
        settle(&mut rt);
        rt.state.inspector.set_open(true);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "entry-title");
        settle(&mut rt);
        type_into(&mut rt, "Sound the tide");
        settle(&mut rt);
        click(&mut rt, "entry-create-action");
        settle(&mut rt);
        let linked = rt
            .state
            .drafts
            .get("@engine.proc")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        assert!(!linked.is_empty(), "the Book created a linked check");
        click(&mut rt, "engine-tab-authority");
        settle(&mut rt);
        click(&mut rt, "engine-cost-resource-tide");
        settle(&mut rt);
        click(&mut rt, "engine-cost-charge");
        settle(&mut rt);
        let charged = rt.state.mechanic("procedures").unwrap();
        let procedure = charged["procedures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == linked)
            .expect("linked procedure");
        assert_eq!(procedure["cost"][0]["resource"], "tide");
        assert_eq!(procedure["id"], linked);

        click(&mut rt, "engine-tab-connections");
        settle(&mut rt);
        assert!(
            rt.find("engine-bindings").is_some(),
            "Engine names the consumers"
        );
        assert!(rt.find("engine-consumer-resources-tide").is_some());

        rt.state.show_design(DesignTool::Overview);
        rt.invalidate();
        settle(&mut rt);
        assert!(rt.find("overview-bindings").is_some());
        assert!(rt.find("overview-consumer-resources-tide").is_some());
        assert!(rt.find("overview-seat-mara-resources-tide").is_some());
        assert!(rt.find("overview-seat-bo-resources-tide").is_some());
        assert!(
            rt.find("overview-compiler-ready").is_some(),
            "the blank project publishes"
        );

        rt.state.show_design(DesignTool::Book);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "book-tab-connections");
        settle(&mut rt);
        assert!(rt.find("book-bindings").is_some());
        assert!(rt.find(&format!("book-connection-{linked}")).is_some());
        assert!(rt.find("book-consumer-resources-tide").is_some());

        rt.state.show_design(DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-tracks");
        settle(&mut rt);
        click(&mut rt, "definition-resources-tide");
        settle(&mut rt);
        click(&mut rt, "definition-tide-house-resources-tide-remove");
        settle(&mut rt);
        assert!(
            rt.state.status.contains("still reads"),
            "a referenced value stays until the reader is repaired: {}",
            rt.state.status
        );
        let kept = rt.state.mechanic("procedures").unwrap();
        assert!(
            kept["resources"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "tide" && row["label"] == "Sounding")
        );

        // The number can also stay on the sheet, and publishes and plays that way.
        for read in ["linked", "seed"] {
            // Bring the choices out from under the page header.
            rt.wheel(530.0, 420.0, 240.0);
            settle(&mut rt);
            click(
                &mut rt,
                &format!("definition-tide-house-resources-tide-read-{read}"),
            );
            settle(&mut rt);
            let doc = rt.state.mechanic("procedures").unwrap();
            let rows = doc["resources"].as_array().unwrap();
            let tide = rows.iter().find(|row| row["id"] == "tide").unwrap();
            assert_eq!(tide["read"], read);
            let played = procedure_ui::sample_procedure(&mut rt.state, "tide-house", &linked);
            assert!(played.is_ok(), "{played:?}");
        }

        match crate::compiler_status::view(&rt.state) {
            crate::compiler_status::CompilerView::Ready { procedures, .. } => {
                assert!(procedures >= 1);
            }
            crate::compiler_status::CompilerView::Faults(faults) => {
                panic!("blank publication failed: {faults:?}");
            }
            crate::compiler_status::CompilerView::Unavailable => {
                panic!("blank publication was unavailable");
            }
        }
        let played = procedure_ui::sample_procedure(&mut rt.state, "tide-house", &linked);
        assert!(played.is_ok(), "{played:?}");

        let reopened = save_book(&rt.state.open_book_doc().unwrap().clone());
        let saved = reopened["book"]["mechanics"]["procedures"]["resources"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let saved_tide = saved
            .iter()
            .find(|row| row["id"] == "tide")
            .expect("saved sounding");
        assert_eq!(saved_tide["label"], "Sounding");
        assert_eq!(saved_tide["sheet"]["field"], "tide");
        assert_eq!(saved_tide["other_write"], true);
        assert_eq!(saved_tide["visibility"], "owner");
        assert_eq!(saved_tide["missing"], "required");
        assert_eq!(saved_tide["read"], "seed");
        let entry_id = reopened["book"]["mechanics"]["procedures"]["presents"]["studio_book"]
            [&linked]["entry"]
            .as_str()
            .unwrap_or("");
        assert!(!entry_id.is_empty());
        let titles: Vec<String> = reopened["book"]["chapters"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|chapter| chapter["entries"].as_array().cloned().unwrap_or_default())
            .filter_map(|entry| entry["title"].as_str().map(str::to_string))
            .collect();
        assert!(
            titles.iter().any(|title| title == "Sound the tide"),
            "the Book entry keeps the name the author typed: {titles:?}"
        );
        assert_eq!(reopened["compiled"]["ok"], true, "{}", reopened["compiled"]);
    }

    #[test]
    fn keyboard_authors_sheet_source_and_visibility() {
        use model::DesignTool;
        use rune::{Key, KeyEvent, Mods, TextEdit};
        let mut rt = studio();
        rt.set_full_keyboard_access(true);
        rt.on_key = Some(on_key);
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = TextEdit::new("Key House");
        rt.state.write_ruleset();
        rt.state.show_characters();
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@character.field", "Tide");
        click(&mut rt, "character-add-field");
        rt.state.show_design(DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-tracks");
        settle(&mut rt);
        click(&mut rt, "definition-resources-tide");
        settle(&mut rt);
        fn press_key(rt: &mut Runtime<Studio>, key: Key) {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            rt.frame(1.0 / 60.0);
        }
        fn tab_to(rt: &mut Runtime<Studio>, key: &str) {
            for _ in 0..80 {
                if rt.presented_focus_key() == Some(key) {
                    for _ in 0..40 {
                        let Some((x, y)) = rt.find(key) else { break };
                        if (8.0..1192.0).contains(&x) && (8.0..752.0).contains(&y) {
                            break;
                        }
                        let dy = if y >= 752.0 { -480.0 } else { 480.0 };
                        rt.wheel(x.clamp(360.0, 860.0), 420.0, dy);
                        rt.frame(1.0 / 60.0);
                    }
                    return;
                }
                press_key(rt, Key::Tab);
            }
            panic!(
                "keyboard could not reach {key}, focus is {:?}",
                rt.presented_focus_key()
            );
        }
        tab_to(&mut rt, "definition-key-house-resources-tide-bind-none");
        press_key(&mut rt, Key::Enter);
        settle(&mut rt);
        let cleared = procedures_doc(&rt);
        let tide = cleared["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "tide")
            .expect("tide");
        assert!(
            tide.get("sheet").is_none() || tide["sheet"].is_null(),
            "keyboard clears the sheet source: {tide}"
        );
        tab_to(
            &mut rt,
            "definition-key-house-resources-tide-bind-field-tide",
        );
        press_key(&mut rt, Key::Enter);
        settle(&mut rt);
        tab_to(
            &mut rt,
            "definition-key-house-resources-tide-visibility-public",
        );
        press_key(&mut rt, Key::Enter);
        settle(&mut rt);
        tab_to(
            &mut rt,
            "definition-key-house-resources-tide-missing-optional",
        );
        press_key(&mut rt, Key::Enter);
        settle(&mut rt);
        tab_to(
            &mut rt,
            "definition-key-house-resources-tide-read-execution",
        );
        press_key(&mut rt, Key::Enter);
        settle(&mut rt);
        let authored = rt.state.mechanic("procedures").expect("procedures");
        let tide = authored["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "tide")
            .expect("tide");
        assert_eq!(tide["sheet"]["field"], "tide");
        assert_eq!(tide["visibility"], "public", "{tide}");
        assert_eq!(tide["missing"], "optional");
        assert_eq!(tide["read"], "execution");
    }

    fn blank_sheet_house(name: &str) -> Runtime<Studio> {
        use rune::TextEdit;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = TextEdit::new(name);
        rt.state.write_ruleset();
        rt.state.show_characters();
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@character.field", "Tide");
        rt.state.set_draft("@character.track", "Marks");
        click(&mut rt, "character-add-field");
        click(&mut rt, "character-add-track");
        rt
    }

    fn procedures_doc(rt: &Runtime<Studio>) -> serde_json::Value {
        rt.state
            .mechanic("procedures")
            .unwrap_or_else(|| serde_json::json!({}))
    }

    fn number_action(name: &str, version: Option<i64>) -> Runtime<Studio> {
        let mut rt = blank_sheet_house(name);
        let mut doc = serde_json::json!({"version":1,"revision":"1",
            "resources":[
                {"id":"force","label":"Force","min":0,"max":9,"initial":4,"owner":"personal"},
                {"id":"focus","label":"Focus","min":0,"max":9,"initial":2,"owner":"personal"},
                {"id":"store","label":"Store","min":0,"max":99,"initial":0,"owner":"shared"}],
            "values":[{"id":"limit","label":"Limit","type":"number","initial":7}],
            "procedures":[{"id":"push","label":"Push","player_action":true,
                "inputs":[{"name":"force","type":"number"}],"outputs":[],
                "steps":[{"op":"adjust","resource":"store","amount":{"ref":"input.force"}}]}]});
        if let Some(version) = version {
            doc["binding_version"] = serde_json::json!(version);
        }
        rt.state.set_mechanic("procedures", doc);
        rt.state.open_named_procedure("push");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "engine-tab-authority");
        settle(&mut rt);
        rt
    }

    fn number_source(rt: &Runtime<Studio>) -> serde_json::Value {
        procedures_doc(rt)["procedures"][0]["inputs"][0]["source"].clone()
    }

    #[test]
    fn choose_and_clear_a_numeric_input_source() {
        use crate::compiler_status::{CompilerView, view as compiled};
        let mut rt = number_action("Source House", Some(2));
        assert!(number_source(&rt).is_null());
        match compiled(&rt.state) {
            CompilerView::Faults(faults) => assert!(
                faults
                    .iter()
                    .any(|fault| fault.path == "procedures.push.inputs.force.source"),
                "{faults:?}"
            ),
            _ => panic!("a resource with the input's name must not fill it"),
        }
        for (reference, stored) in [
            ("value.limit", 7),
            ("resource.focus", 2),
            ("resource.force", 4),
        ] {
            click(&mut rt, &format!("bind-input-force-{reference}"));
            settle(&mut rt);
            assert_eq!(number_source(&rt)["ref"], reference);
            assert!(matches!(compiled(&rt.state), CompilerView::Ready { .. }));
            let house = rt.state.book.clone().unwrap();
            let played = procedure_ui::sample_procedure(&rt.state, &house, "push").unwrap();
            assert_eq!(
                sample_change(&played, "Store"),
                format!("Store · 0 → {stored}"),
                "{played}"
            );
        }
        // The sheet lists this number before the document stores it.
        click(&mut rt, "bind-input-force-resource.tide");
        settle(&mut rt);
        let rows = procedures_doc(&rt)["resources"].clone();
        assert!(
            rows.as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "tide")
        );
        click(&mut rt, "unbind-input-force");
        settle(&mut rt);
        assert!(number_source(&rt).is_null());

        click(&mut rt, "bind-input-force-value.limit");
        settle(&mut rt);
        click(&mut rt, "role-false");
        settle(&mut rt);
        assert!(number_source(&rt).is_null(), "a caller supplies the number");
    }

    #[test]
    fn an_older_book_can_turn_shared_names_into_chosen_sources() {
        let mut rt = number_action("Older House", None);
        assert!(rt.find("unbind-input-force").is_none());
        assert!(procedures_doc(&rt).get("binding_version").is_none());
        click(&mut rt, "choose-input-sources");
        settle(&mut rt);
        assert_eq!(procedures_doc(&rt)["binding_version"], 2);
        assert_eq!(number_source(&rt)["ref"], "resource.force");
        assert!(rt.find("unbind-input-force").is_some());
        let saved = save_book(&rt.state.open_book_doc().unwrap().clone());
        assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
        let kept = &saved["book"]["mechanics"]["procedures"];
        assert_eq!(
            kept["procedures"][0]["inputs"][0]["source"]["ref"],
            "resource.force"
        );
    }

    #[test]
    fn sheet_track_resource_keeps_its_own_editor() {
        use model::DesignTool;
        let mut rt = blank_sheet_house("Marks House");
        rt.state.show_design(DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-tracks");
        settle(&mut rt);
        click(&mut rt, "definition-resources-marks");
        settle(&mut rt);
        assert!(
            rt.find("definition-marks-house-resources-marks-other-write")
                .is_some(),
            "the sheet track resource keeps other-write"
        );
        assert!(
            rt.find("definition-marks-house-resources-marks-bind-track-marks")
                .is_some(),
            "the sheet track resource keeps its sheet source"
        );
        click(&mut rt, "definition-tracks-marks");
        settle(&mut rt);
        assert!(
            rt.find("definition-marks-house-tracks-marks-remove")
                .is_some(),
            "the track form is the track editor"
        );
        assert!(
            rt.find("definition-marks-house-tracks-marks-other-write")
                .is_none(),
            "the track editor does not show resource controls"
        );
        click(&mut rt, "definition-resources-marks");
        settle(&mut rt);
        click(&mut rt, "definition-marks-house-resources-marks-remove");
        settle(&mut rt);
        let kept = procedures_doc(&rt);
        assert!(
            kept["tracks"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|row| row["id"] == "marks"),
            "removing the resource leaves the track: {kept}"
        );
        assert!(
            !kept["resources"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|row| row["id"] == "marks"),
            "the resource stays removed: {kept}"
        );
    }

    #[test]
    fn deleted_sheet_value_stays_gone_after_save() {
        use model::DesignTool;
        let mut rt = blank_sheet_house("Omit House");
        rt.state.show_design(DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-tracks");
        settle(&mut rt);
        click(&mut rt, "definition-resources-tide");
        settle(&mut rt);
        click(&mut rt, "definition-omit-house-resources-tide-remove");
        settle(&mut rt);
        let kept = procedures_doc(&rt);
        assert!(
            !kept["resources"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|row| row["id"] == "tide"),
            "the deleted sheet field stays gone: {kept}"
        );
        assert!(
            rt.find("definition-resources-tide").is_none(),
            "the omitted sheet field does not return to the list"
        );
        let reopened = save_book(&rt.state.open_book_doc().unwrap().clone());
        let saved = reopened["book"]["mechanics"]["procedures"]["resources"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            !saved.iter().any(|row| row["id"] == "tide"),
            "save and reload keep the sheet field omitted: {saved:?}"
        );
    }

    #[test]
    fn unlisted_fact_requirement_stays_visible() {
        use model::DesignTool;
        let mut rt = blank_sheet_house("Fact House");
        rt.state.show_design(DesignTool::Book);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "add-entry-Rule");
        settle(&mut rt);
        rt.state.inspector.set_open(true);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "entry-create-action");
        settle(&mut rt);
        let linked = rt
            .state
            .drafts
            .get("@engine.proc")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        let mut doc = procedures_doc(&rt);
        if let Some(proc) = doc["procedures"]
            .as_array_mut()
            .and_then(|rows| rows.iter_mut().find(|row| row["id"] == linked))
        {
            proc["available"] = serde_json::json!({"fact": "harbour-mark"});
        }
        rt.state.set_mechanic("procedures", doc);
        rt.state.open_named_procedure(&linked);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "engine-tab-authority");
        settle(&mut rt);
        assert!(
            rt.find("guard-fact-harbour-mark").is_some(),
            "an unlisted required fact still appears"
        );
        assert!(
            rt.find("guard-fact-unlisted").is_some(),
            "the editor names the missing fact"
        );
    }

    #[test]
    fn other_write_writes_the_personal_owner_the_form_shows() {
        use model::DesignTool;
        let mut rt = blank_sheet_house("Owner House");
        rt.state.show_design(DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-tracks");
        settle(&mut rt);
        click(&mut rt, "definition-resources-tide");
        settle(&mut rt);
        let mut doc = procedures_doc(&rt);
        if let Some(row) = doc["resources"]
            .as_array_mut()
            .and_then(|rows| rows.iter_mut().find(|row| row["id"] == "tide"))
        {
            row.as_object_mut().unwrap().remove("owner");
            row.as_object_mut().unwrap().remove("other_write");
        }
        rt.state.set_mechanic("procedures", doc);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "definition-owner-house-resources-tide-other-write");
        settle(&mut rt);
        let authored = procedures_doc(&rt);
        let tide = authored["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "tide")
            .expect("tide");
        assert_eq!(tide["owner"], "personal");
        assert_eq!(tide["other_write"], true);
        match crate::compiler_status::view(&rt.state) {
            crate::compiler_status::CompilerView::Ready { .. } => {}
            crate::compiler_status::CompilerView::Faults(faults) => {
                panic!("other-write without a stored owner must still publish: {faults:?}")
            }
            crate::compiler_status::CompilerView::Unavailable => {
                panic!("other-write publication was unavailable")
            }
        }
    }

    #[test]
    fn a_shared_resource_publishes_from_the_table_choice() {
        use model::DesignTool;
        let mut rt = blank_sheet_house("Table House");
        rt.state.show_design(DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-tracks");
        settle(&mut rt);
        click(&mut rt, "value-create-resource");
        settle(&mut rt);
        let created = rt
            .state
            .drafts
            .get("@engine.definition")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        click(
            &mut rt,
            &format!("definition-table-house-resources-{created}-shared"),
        );
        settle(&mut rt);
        let row = procedures_doc(&rt)["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == created)
            .cloned()
            .expect("shared resource");
        assert_eq!(row["owner"], "shared");
        assert!(
            row.get("other_write").is_none(),
            "sharing a value does not store other-write: {row}"
        );
        match crate::compiler_status::view(&rt.state) {
            crate::compiler_status::CompilerView::Ready { .. } => {}
            crate::compiler_status::CompilerView::Faults(faults) => {
                panic!("a table-owned resource must publish: {faults:?}")
            }
            crate::compiler_status::CompilerView::Unavailable => {
                panic!("table-owned publication was unavailable")
            }
        }
        rt.state.show_design(DesignTool::Book);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "add-entry-Rule");
        settle(&mut rt);
        rt.state.inspector.set_open(true);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "entry-create-action");
        settle(&mut rt);
        match crate::compiler_status::view(&rt.state) {
            crate::compiler_status::CompilerView::Ready { .. } => {}
            crate::compiler_status::CompilerView::Faults(faults) => {
                panic!("a table-owned resource must publish with a rule: {faults:?}")
            }
            crate::compiler_status::CompilerView::Unavailable => {
                panic!("table-owned publication was unavailable")
            }
        }
        let reopened = save_book(&rt.state.open_book_doc().unwrap().clone());
        assert_eq!(reopened["compiled"]["ok"], true, "{}", reopened["compiled"]);
    }

    #[test]
    fn renaming_a_string_fact_keeps_the_typed_name() {
        use model::DesignTool;
        let mut rt = blank_sheet_house("Rename House");
        let mut doc = procedures_doc(&rt);
        doc["facts"] = serde_json::json!(["harbour-mark"]);
        rt.state.set_mechanic("procedures", doc);
        rt.state.show_design(DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-tracks");
        settle(&mut rt);
        click(&mut rt, "definition-facts-harbour-mark");
        settle(&mut rt);
        click(&mut rt, "definition-rename-house-facts-harbour-mark-name");
        settle(&mut rt);
        type_into(&mut rt, "Harbour mark");
        settle(&mut rt);
        let facts = procedures_doc(&rt)["facts"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let renamed = facts
            .iter()
            .find(|row| row.as_str() == Some("harbour-mark") || row["id"] == "harbour-mark");
        let renamed = renamed.expect("harbour-mark");
        assert_eq!(
            renamed["label"].as_str().or(renamed.as_str()),
            Some("Harbour mark"),
            "rename writes the typed name: {facts:?}"
        );
        assert_ne!(
            renamed.as_str(),
            Some("harbour-mark"),
            "a renamed string fact is stored with its new label: {facts:?}"
        );
    }

    #[test]
    fn rehearsal_and_live_play_follow_an_edited_sheet_value() {
        let mut rt = authored_tide_house();
        rt.state.set_draft("@try.actor", "mara");
        set_character_number(&mut rt, "mara", "tide", 1);
        let linked = rt
            .state
            .drafts
            .get("@engine.proc")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        let first = procedure_ui::sample_procedure(&mut rt.state, "tide-house", &linked)
            .expect("first rehearsal");
        let first_change = sample_change(&first, "Sounding");
        assert_eq!(first_change, "Sounding · 1 → 0", "{first}");

        set_character_number(&mut rt, "mara", "tide", 4);
        let edited = procedure_ui::sample_procedure(&mut rt.state, "tide-house", &linked)
            .expect("edited rehearsal");
        assert_eq!(
            sample_change(&edited, "Sounding"),
            "Sounding · 4 → 3",
            "rehearsal follows the edited sheet value: {edited}"
        );

        set_character_number(&mut rt, "mara", "tide", 0);
        let refused = procedure_ui::sample_procedure(&mut rt.state, "tide-house", &linked)
            .expect("refused rehearsal");
        assert_eq!(
            refused["result"]["status"].as_str(),
            Some("refused"),
            "{refused}"
        );
        assert_eq!(character_number(&rt, "mara", "tide"), 0);
        let stored = procedures_doc(&rt)["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "tide")
            .unwrap()["initial"]
            .as_i64();
        assert_eq!(stored, Some(1), "a refused play leaves the authored start");
    }

    #[test]
    fn m2_blank_studio_book_runs_on_the_installed_seat() {
        let mut rt = authored_tide_house();
        set_character_number(&mut rt, "mara", "tide", 1);
        rt.state.show_design(model::DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-tracks");
        settle(&mut rt);
        click(&mut rt, "definition-resources-tide");
        settle(&mut rt);
        click(
            &mut rt,
            "definition-tide-house-resources-tide-visibility-owner",
        );
        settle(&mut rt);

        let book = rt.state.open_book_doc().expect("blank ruleset draft");
        let shelf = seated::Folder::new();
        let kept = shelf.publish(book);
        let file = shelf.file(&kept.id);
        assert_eq!(seated::compiled(&kept)["ok"], true);
        let rules = &file["procedures"];
        let links = rules["presents"]["studio_book"].as_object().unwrap();
        assert_eq!(links.len(), 1);
        let action = links.keys().next().unwrap().as_str();
        let sounding = &seated::row(&rules["resources"], "tide");
        assert_eq!(sounding["label"], "Sounding");
        assert_eq!(sounding["sheet"]["field"], "tide");
        assert_eq!(sounding["visibility"], "owner");
        assert_eq!(
            seated::row(&rules["procedures"], action)["cost"],
            serde_json::json!([{"resource": "tide", "amount": 1}])
        );
        let mara = seated::row(&file["characters"], "mara");
        let party = serde_json::json!({"party": [
            {"id": "mara", "name": "Mara", "fields": {"tide": mara["tide"]}},
            {"id": "bo", "name": "Bo", "fields": {"tide": 0}},
        ]});
        for (face, hit) in [(5, false), (15, true)] {
            let mut table = shelf.open(&kept.id, party.clone(), face as u64);
            table.dice(&[face]);
            let shows = |table: &seated::Table, seat| {
                (
                    table.blocked(seat, action).is_empty(),
                    table.holds(seat, "tide"),
                )
            };
            assert_eq!(shows(&table, "mara"), (true, 1));
            assert_eq!(shows(&table, "bo"), (false, 0));
            let sees = |table: &seated::Table| {
                let panel = table.panel("bo");
                ["resources", "tracks", "zones", "actions"].map(|part| panel[part].clone())
            };
            let before = sees(&table);
            let empty = table.session();
            table.act("bo", action, "unaffordable").unwrap_err();
            assert_eq!(table.session(), empty);
            table.act("mara", action, "sound").unwrap();
            assert_eq!(table.outputs()["success"], hit);
            assert_eq!(shows(&table, "mara"), (false, 0));
            assert_eq!(sees(&table), before);
            let kept = table.session();
            table = table.reload();
            assert_eq!(sees(&table), before);
            table.act("mara", action, "sound").unwrap();
            assert_eq!(table.session(), kept, "a repeated press throws nothing");
        }
        assert_eq!(
            Some(action),
            rt.state
                .drafts
                .get("@engine.proc")
                .map(|edit| edit.text.as_str())
        );
    }

    fn set_character_number(rt: &mut Runtime<Studio>, person: &str, field: &str, value: i64) {
        let book_id = rt.state.book.clone().unwrap_or_default();
        if let Some(book) = rt.state.books.iter_mut().find(|book| book.id == book_id) {
            if let Some(row) = book.characters.iter_mut().find(|row| row["id"] == person) {
                row[field] = serde_json::json!(value);
            }
        }
    }

    fn character_number(rt: &Runtime<Studio>, person: &str, field: &str) -> i64 {
        rt.state
            .open_book_doc()
            .and_then(|book| {
                book.characters
                    .iter()
                    .find(|row| row["id"] == person)
                    .and_then(|row| row[field].as_i64())
            })
            .unwrap_or(-1)
    }

    fn sample_change(body: &serde_json::Value, label: &str) -> String {
        body["result"]["changes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row.as_str())
            .find(|line| line.starts_with(label))
            .unwrap_or("")
            .to_string()
    }

    #[test]
    fn adding_a_string_fact_does_not_duplicate_it() {
        use model::DesignTool;
        let mut rt = blank_sheet_house("String House");
        rt.state.show_design(DesignTool::Book);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "add-entry-Rule");
        settle(&mut rt);
        rt.state.inspector.set_open(true);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "entry-create-action");
        settle(&mut rt);
        let linked = rt
            .state
            .drafts
            .get("@engine.proc")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        let mut doc = procedures_doc(&rt);
        doc["facts"] = serde_json::json!(["harbour-mark"]);
        rt.state.set_mechanic("procedures", doc);
        rt.state.open_named_procedure(&linked);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "engine-tab-authority");
        settle(&mut rt);
        let fact_key = format!("guard-fact-string-house-{linked}");
        click(&mut rt, &fact_key);
        settle(&mut rt);
        type_into(&mut rt, "Harbour mark");
        settle(&mut rt);
        click(&mut rt, "guard-fact");
        settle(&mut rt);
        let facts = procedures_doc(&rt)["facts"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let matches = facts
            .iter()
            .filter(|row| row.as_str() == Some("harbour-mark") || row["id"] == "harbour-mark")
            .count();
        assert_eq!(matches, 1, "the same fact is not appended twice: {facts:?}");
    }

    #[test]
    fn dangling_resource_is_not_hidden_by_a_suffix() {
        use model::DesignTool;
        let mut rt = blank_sheet_house("Suffix House");
        let mut doc = procedures_doc(&rt);
        doc["procedures"] = serde_json::json!([{
            "id": "check-1",
            "label": "Check",
            "player_action": true,
            "cost": [{"resource": "sounding-pool", "amount": 1}],
            "steps": [{"op": "adjust", "resource": "pool", "amount": {"lit": 1}}]
        }]);
        rt.state.set_mechanic("procedures", doc);
        rt.state.show_design(DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-tracks");
        settle(&mut rt);
        assert!(
            rt.find("values-dangling-cost-check-1-sounding-pool")
                .is_some(),
            "the missing cost resource is named"
        );
        assert!(
            rt.find("values-dangling-resource-pool").is_some(),
            "a later missing resource is not hidden by a suffix match"
        );
    }

    #[test]
    fn book_reads_keep_resource_and_track_kinds_apart() {
        use model::DesignTool;
        let mut rt = blank_sheet_house("Read House");
        rt.state.show_design(DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-tracks");
        settle(&mut rt);
        click(&mut rt, "definition-resources-marks");
        settle(&mut rt);
        rt.state.show_design(DesignTool::Book);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "add-entry-Rule");
        settle(&mut rt);
        let entry_id = rt
            .state
            .selected_rule_entry()
            .map(|entry| entry.id.clone())
            .expect("the new rule is selected");
        rt.state.inspector.set_open(true);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "entry-create-action");
        settle(&mut rt);
        let linked = rt
            .state
            .drafts
            .get("@engine.proc")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        let mut doc = procedures_doc(&rt);
        if let Some(proc) = doc["procedures"]
            .as_array_mut()
            .and_then(|rows| rows.iter_mut().find(|row| row["id"] == linked))
        {
            proc["cost"] = serde_json::json!([{"resource": "marks", "amount": 1}]);
            proc["available"] = serde_json::json!({
                "calc": "gte",
                "of": [{"ref": "track.marks"}, {"lit": 1}]
            });
        }
        rt.state.set_mechanic("procedures", doc);
        rt.state.show_design(DesignTool::Book);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, &format!("entry-{entry_id}"));
        settle(&mut rt);
        rt.state.inspector.set_open(true);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "book-tab-entry");
        settle(&mut rt);
        assert!(
            rt.find("book-reads-resources-marks").is_some(),
            "the Book names the resource read"
        );
        assert!(
            rt.find("book-reads-tracks-marks").is_some(),
            "the Book names the track read separately"
        );
    }

    fn authored_tide_house() -> Runtime<Studio> {
        use model::DesignTool;
        use rune::TextEdit;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = TextEdit::new("Tide House");
        rt.state.write_ruleset();
        rt.state.show_characters();
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@character.field", "Tide");
        click(&mut rt, "character-add-field");
        rt.state.set_draft("@character.person", "Mara");
        click(&mut rt, "character-add-person");
        rt.state.set_draft("@character.trait", "Curious");
        click(&mut rt, "character-trait-mara");
        rt.state.show_design(DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-tracks");
        settle(&mut rt);
        click(&mut rt, "definition-resources-tide");
        settle(&mut rt);
        click(
            &mut rt,
            "definition-tide-house-resources-tide-bind-field-tide",
        );
        settle(&mut rt);
        click(&mut rt, "definition-tide-house-resources-tide-name");
        settle(&mut rt);
        type_into(&mut rt, "Sounding");
        settle(&mut rt);
        rt.state.show_design(DesignTool::Book);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "add-entry-Rule");
        settle(&mut rt);
        rt.state.inspector.set_open(true);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "entry-title");
        settle(&mut rt);
        type_into(&mut rt, "Sound the tide");
        settle(&mut rt);
        click(&mut rt, "entry-create-action");
        settle(&mut rt);
        click(&mut rt, "engine-tab-authority");
        settle(&mut rt);
        click(&mut rt, "engine-cost-resource-tide");
        settle(&mut rt);
        click(&mut rt, "engine-cost-charge");
        settle(&mut rt);
        rt
    }

    pub(crate) fn paint_studio(rt: &mut Runtime<Studio>, w: u32, h: u32, path: &str) {
        use rune::render::cpu_boot::{Scene, Target, attach_text, fill_masks, paint};
        attach_text(&mut rt.text.atlas);
        rt.invalidate();
        settle(rt);
        fill_masks(&mut rt.text.atlas, 1);
        let scene =
            Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (w, h), [0.0; 4]).lcd(false);
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        paint(&scene, &mut Target::new(&mut pixels, w, h), 1).unwrap();
        for px in pixels.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        rune::render::write_png(std::path::Path::new(path), w, h, &pixels).unwrap();
    }

    /// Engine values, Overview, Book, and Engine after a blank sheet binding.
    /// `cargo test shoot_m2_bindings -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_m2_bindings() {
        use model::DesignTool;
        for (w, h, name, tool) in [
            (1280u32, 900u32, "values", DesignTool::Values),
            (1280, 900, "overview", DesignTool::Overview),
            (1280, 900, "book", DesignTool::Book),
            (1280, 900, "engine", DesignTool::Engine),
            (960, 800, "values-narrow", DesignTool::Values),
        ] {
            let mut authored = authored_tide_house();
            authored.state.show_design(tool);
            if tool == DesignTool::Values {
                authored
                    .state
                    .drafts
                    .entry("@engine.value_section".into())
                    .or_insert_with(|| rune::TextEdit::new(""))
                    .text = "resources".into();
                authored
                    .state
                    .drafts
                    .entry("@engine.definition".into())
                    .or_insert_with(|| rune::TextEdit::new(""))
                    .text = "tide".into();
            }
            if tool == DesignTool::Book {
                authored.state.set_book_page("connections");
            }
            if tool == DesignTool::Engine {
                let procedure = authored
                    .state
                    .mechanic("procedures")
                    .and_then(|doc| {
                        doc["procedures"]
                            .as_array()
                            .and_then(|rows| rows.first())
                            .and_then(|row| row["id"].as_str().map(str::to_string))
                    })
                    .unwrap_or_default();
                authored.state.open_named_procedure(&procedure);
                authored
                    .state
                    .drafts
                    .entry("@engine.tab".into())
                    .or_insert_with(|| rune::TextEdit::new(""))
                    .text = "connections".into();
            }
            let mut rt = Runtime::new(
                authored.state,
                view,
                (w as f32, h as f32),
                Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
            if name == "values-narrow" {
                rt.invalidate();
                settle(&mut rt);
                rt.set_wheel_glide(false);
                let key = "definition-tide-house-resources-tide-bind-field-tide";
                let mut visible = false;
                for _ in 0..40 {
                    let (x, y) = rt
                        .find(key)
                        .unwrap_or_else(|| panic!("missing {key} on the 960 values view"));
                    if (8.0..792.0).contains(&y) {
                        visible = true;
                        break;
                    }
                    let dy = if y >= 792.0 { -360.0 } else { 360.0 };
                    rt.wheel(x.clamp(280.0, 860.0), 420.0, dy);
                    rt.frame(1.0 / 60.0);
                }
                assert!(
                    visible,
                    "Sheet source stayed off the 960 Engine values view"
                );
            }
            paint_studio(&mut rt, w, h, &format!("/tmp/enedi-m2-{name}.png"));
        }
    }

    #[test]
    fn blank_book_authors_a_pinned_check_and_card_piles() {
        use model::DesignTool;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Pile House");
        rt.state.write_ruleset();
        rt.state.show_design(DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-check");
        settle(&mut rt);
        click(&mut rt, "pinned-check-start");
        settle(&mut rt);
        let check = rt.state.mechanic("pinned_check").expect("pinned check");
        assert_eq!(check["version"], 1);
        assert_eq!(check["setup"][0][0], "target");
        click(&mut rt, "values-tab-piles");
        settle(&mut rt);
        rt.state.set_draft("@engine.piles.add-zone", "Warrant pile");
        click(&mut rt, "@engine.piles.add-zone-add");
        settle(&mut rt);
        rt.state
            .set_draft("@engine.piles.add-card", "Sealed warrant");
        click(&mut rt, "@engine.piles.add-card-add");
        settle(&mut rt);
        click(&mut rt, "definition-zones-warrant-pile");
        settle(&mut rt);
        click(&mut rt, "pile-owner-personal");
        settle(&mut rt);
        click(&mut rt, "pile-visibility-owner");
        settle(&mut rt);
        let doc = rt.state.mechanic("procedures").expect("procedures");
        assert_eq!(doc["zones"][0]["owner"], "personal");
        assert_eq!(doc["zones"][0]["visibility"], "owner");
        assert_eq!(doc["cards"][0]["label"], "Sealed warrant");
        assert!(doc["zones"][0]["id"].as_str().is_some());
        rt.state.set_draft("@engine.piles.add-card", "Open warrant");
        click(&mut rt, "@engine.piles.add-card-add");
        settle(&mut rt);
        click(&mut rt, "pile-select-cards-sealed-warrant");
        settle(&mut rt);
        click(&mut rt, "pile-card-gap");
        settle(&mut rt);
        click(&mut rt, "pile-card-cite-open-warrant");
        settle(&mut rt);
        let cited = rt.state.mechanic("procedures").expect("procedures");
        assert_eq!(cited["cards"][0]["gap"], true);
        assert_eq!(cited["cards"][0]["cites"][0], "open-warrant");
        let neighbour = rt.state.mechanic("reactions_per_round");
        rt.state.set_mechanic("pinned_check", {
            let mut next = check.clone();
            next["setup"][0][1] = serde_json::json!(12);
            next
        });
        assert_eq!(
            rt.state.mechanic("pinned_check").unwrap()["setup"][0][1],
            12
        );
        assert_eq!(rt.state.mechanic("reactions_per_round"), neighbour);
        assert_eq!(
            rt.state.mechanic("procedures").unwrap()["zones"][0]["owner"],
            "personal"
        );
    }

    #[test]
    fn blank_book_authors_combined_dice_faces() {
        use model::DesignTool;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Dice House");
        rt.state.write_ruleset();
        rt.state.mechanic_list_add("attributes", "Brawn");
        rt.state.mechanic_list_add("attributes", "Insight");
        rt.state.show_design(DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "values-tab-dice");
        settle(&mut rt);
        rt.state.set_draft("@engine.dice.add-die", "Iron");
        click(&mut rt, "@engine.dice.add-die-add");
        settle(&mut rt);
        click(&mut rt, "die-select-iron");
        settle(&mut rt);
        click(&mut rt, "die-attr-Brawn");
        settle(&mut rt);
        click(&mut rt, "die-attr-Insight");
        settle(&mut rt);
        let doc = rt.state.mechanic("procedures").expect("procedures");
        assert_eq!(doc["dice"][0]["id"], "iron");
        assert_eq!(doc["dice"][0]["cap"], 3);
        assert_eq!(doc["dice"][0]["faces"][0]["Brawn"], 1);
        assert_eq!(doc["dice"][0]["faces"][0]["Insight"], 1);
        let neighbour = rt.state.mechanic("reactions_per_round");
        rt.state.set_mechanic("procedures", {
            let mut next = doc.clone();
            next["dice"][0]["cap"] = serde_json::json!(3);
            next["dice"][0]["faces"][0]["Brawn"] = serde_json::json!(2);
            next
        });
        let saved = rt.state.mechanic("procedures").unwrap();
        assert_eq!(saved["dice"][0]["faces"][0]["Brawn"], 2);
        assert_eq!(saved["dice"][0]["faces"][0]["Insight"], 1);
        assert_eq!(rt.state.mechanic("reactions_per_round"), neighbour);
    }

    #[test]
    fn blank_book_authors_wave3_expressions() {
        use model::DesignTool;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Wave House");
        rt.state.write_ruleset();
        rt.state.show_design(DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-new-check");
        settle(&mut rt);
        click(&mut rt, "engine-step-1");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/1/value/form");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/1/value/form/gt");
        settle(&mut rt);
        click(
            &mut rt,
            "w3-wave-house-check-1/steps/1/value/of/1/number/stepper/increment",
        );
        settle(&mut rt);
        let success = rt.state.mechanic("procedures").unwrap()["procedures"][0]["steps"][1].clone();
        assert_eq!(success["value"]["calc"], "gt");
        assert_eq!(success["value"]["of"][1]["lit"], 1);
        click(&mut rt, "engine-step-0");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/0/mode");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/0/mode/highest");
        settle(&mut rt);
        click(
            &mut rt,
            "w3-wave-house-check-1/steps/0/count/number/stepper/increment",
        );
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/0/mode");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/0/mode/successes");
        settle(&mut rt);
        click(
            &mut rt,
            "w3-wave-house-check-1/steps/0/success_at/number/stepper/increment",
        );
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/0/keep");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/0/keep/highest");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/0/mode");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/0/mode/pool");
        settle(&mut rt);
        assert_eq!(
            rt.state.mechanic("procedures").unwrap()["procedures"][0]["steps"][0]["mode"],
            "pool"
        );
        click(&mut rt, "w3-wave-house-check-1/steps/0/mode");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/0/mode/successes");
        settle(&mut rt);
        click(
            &mut rt,
            "w3-wave-house-check-1/steps/0/success_at/number/stepper/increment",
        );
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/0/cancel-ones");
        settle(&mut rt);
        let roll = rt.state.mechanic("procedures").unwrap()["procedures"][0]["steps"][0].clone();
        assert_eq!(roll["mode"], "successes");
        assert_eq!(roll["count"]["lit"], 2);
        assert_eq!(roll["success_at"]["lit"], 7);
        assert_eq!(roll["keep"], "highest");
        assert_eq!(roll["keep_n"], 1);
        assert_eq!(roll["cancel_ones"], true);
        click(&mut rt, "w3-wave-house-check-1/add-step");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/add-step/compare");
        settle(&mut rt);
        click(&mut rt, "engine-step-2");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/2/left/form");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/2/left/form/read");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/2/left/reading");
        settle(&mut rt);
        click(
            &mut rt,
            "w3-wave-house-check-1/steps/2/left/reading/highest",
        );
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/2/lower-wins");
        settle(&mut rt);
        let compare = rt.state.mechanic("procedures").unwrap()["procedures"][0]["steps"][2].clone();
        assert_eq!(compare["op"], "compare");
        assert_eq!(compare["left"]["read"], "roll");
        assert_eq!(compare["left"]["reading"], "highest");
        assert_eq!(compare["lower_wins"], true);
        click(&mut rt, "w3-wave-house-check-1/add-step");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/add-step/set");
        settle(&mut rt);
        click(&mut rt, "engine-step-3");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/3/value/form");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/3/value/form/add");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/3/value/form");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/3/value/form/half");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/3/value/form");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/3/value/form/cap");
        settle(&mut rt);
        let stored = rt.state.mechanic("procedures").unwrap()["procedures"][0]["steps"][3].clone();
        assert_eq!(stored["op"], "set");
        assert_eq!(stored["value"]["calc"], "cap");
        assert_eq!(stored["value"]["of"].as_array().map(Vec::len), Some(2));
        click(&mut rt, "engine-tab-authority");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/add-availability");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/available/form");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/available/form/gte");
        settle(&mut rt);
        let available =
            rt.state.mechanic("procedures").unwrap()["procedures"][0]["available"].clone();
        assert_eq!(available["calc"], "gte");
        let neighbour = rt.state.mechanic("reactions_per_round");
        let reopened = save_book(&rt.state.open_book_doc().unwrap().clone());
        let saved = &reopened["book"]["mechanics"]["procedures"]["procedures"][0];
        assert_eq!(saved["steps"][0]["mode"], "successes");
        assert_eq!(saved["steps"][0]["count"]["lit"], 2);
        assert_eq!(saved["steps"][0]["success_at"]["lit"], 7);
        assert_eq!(saved["steps"][0]["keep"], "highest");
        assert_eq!(saved["steps"][0]["cancel_ones"], true);
        assert_eq!(saved["steps"][1]["value"]["calc"], "gt");
        assert_eq!(saved["steps"][1]["value"]["of"][1]["lit"], 1);
        assert_eq!(saved["steps"][2]["left"]["reading"], "highest");
        assert_eq!(saved["steps"][3]["value"]["calc"], "cap");
        assert_eq!(saved["available"]["calc"], "gte");
        assert_eq!(rt.state.mechanic("reactions_per_round"), neighbour);
        match crate::compiler_status::view(&rt.state) {
            crate::compiler_status::CompilerView::Ready { procedures, .. } => {
                assert!(procedures >= 1);
            }
            crate::compiler_status::CompilerView::Faults(faults) => {
                panic!("a Wave 3 procedure document must stay ready: {faults:?}");
            }
            crate::compiler_status::CompilerView::Unavailable => {
                panic!("Wave 3 publication was unavailable");
            }
        }
        assert_eq!(reopened["compiled"]["ok"], true, "{}", reopened["compiled"]);
    }

    fn value_initial(procedures: &serde_json::Value, id: &str) -> Option<i64> {
        let rows = procedures["values"].as_array().into_iter().flatten();
        rows.into_iter()
            .find(|row| row["id"] == id)
            .and_then(|row| row["initial"].as_i64())
    }

    #[test]
    fn keyboard_starts_a_ruleset_from_a_shipped_game_and_edits_its_value() {
        use rune::{Key, KeyEvent, Mods};
        fn press_key(rt: &mut Runtime<Studio>, key: Key) {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            rt.frame(1.0 / 60.0);
        }
        fn tab_to(rt: &mut Runtime<Studio>, key: &str) {
            for _ in 0..320 {
                if rt.presented_focus_key() == Some(key) {
                    for _ in 0..40 {
                        let Some((x, y)) = rt.find(key) else { break };
                        if (8.0..1192.0).contains(&x) && (8.0..752.0).contains(&y) {
                            break;
                        }
                        let dy = if y >= 752.0 { -480.0 } else { 480.0 };
                        let at = if x < 240.0 { x } else { x.clamp(360.0, 860.0) };
                        rt.wheel(at, 420.0, dy);
                        rt.frame(1.0 / 60.0);
                    }
                    return;
                }
                press_key(rt, Key::Tab);
            }
            panic!(
                "keyboard could not reach {key}, focus is {:?}",
                rt.presented_focus_key()
            );
        }
        fn nudge_focused_number(rt: &mut Runtime<Studio>, id: &str, key: &str, down: bool) -> bool {
            for _ in 0..320 {
                if rt.presented_focus_key() == Some(key) {
                    let before = rt.state.mechanic(id).and_then(|value| value.as_i64());
                    press_key(rt, if down { Key::Down } else { Key::Up });
                    settle(rt);
                    let after = rt.state.mechanic(id).and_then(|value| value.as_i64());
                    let expected = if down {
                        before.map(|value| value - 1)
                    } else {
                        before.map(|value| value + 1)
                    };
                    if after == expected {
                        return true;
                    }
                    if after != before {
                        press_key(rt, if down { Key::Up } else { Key::Down });
                        settle(rt);
                    }
                }
                press_key(rt, Key::Tab);
            }
            false
        }
        let mut keyboard = studio();
        keyboard.state.show_my_rules();
        // Every shipped game with a number of its own among the Engine values.
        let games: Vec<(String, String)> = keyboard
            .state
            .starting_books()
            .filter_map(|book| {
                let values = book.mechanics["procedures"]["values"].as_array()?;
                let id = values.iter().find(|row| row["initial"].is_i64())?["id"].as_str()?;
                Some((book.id.clone(), id.to_string()))
            })
            .collect();
        assert!(!games.is_empty());
        for (family, id) in &games {
            let mut rt = studio();
            rt.set_full_keyboard_access(true);
            rt.on_key = Some(on_key);
            rt.state.ask_new_ruleset();
            rt.invalidate();
            settle(&mut rt);
            rt.state.draft_name = rune::TextEdit::new("Night Watch");
            tab_to(&mut rt, &format!("start-from-{family}"));
            press_key(&mut rt, Key::Enter);
            settle(&mut rt);
            tab_to(&mut rt, "write-ruleset");
            press_key(&mut rt, Key::Enter);
            settle(&mut rt);
            assert_eq!(
                rt.state.open_book_doc().map(|book| book.id.as_str()),
                Some("night-watch"),
                "{family}"
            );
            tab_to(&mut rt, "nav-design-values");
            press_key(&mut rt, Key::Enter);
            settle(&mut rt);
            let (edited_id, edited_initial) = {
                if rt.find("values-tab-rules").is_some() {
                    tab_to(&mut rt, "values-tab-rules");
                    press_key(&mut rt, Key::Enter);
                    settle(&mut rt);
                }
                let procedures = rt.state.mechanic("procedures").expect("overlay procedures");
                let id = id.clone();
                let before = value_initial(&procedures, &id).expect("the game's value");
                let value_key = format!("ev:{id}");
                tab_to(&mut rt, &value_key);
                assert_eq!(
                    rt.presented_focus_key(),
                    Some(value_key.as_str()),
                    "{family} number field is unnamed"
                );
                assert_ne!(
                    rt.presented_focus_key(),
                    Some("input"),
                    "{family} number field still focuses as input"
                );
                assert!(
                    nudge_focused_number(&mut rt, &id, &value_key, true),
                    "{family} keyboard did not edit {id}"
                );
                let procedures = rt.state.mechanic("procedures").expect("edited procedures");
                let next = value_initial(&procedures, &id).expect("edited value");
                assert_eq!(next, before - 1, "{family}");
                (id, next)
            };
            tab_to(&mut rt, "save");
            press_key(&mut rt, Key::Enter);
            settle(&mut rt);
            let book = rt.state.open_book_doc().unwrap().clone();
            let book_id = book.id.clone();
            let overlay = std::env::temp_dir().join(format!(
                "studio-keyboard-overlay-{family}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&overlay);
            std::fs::create_dir(&overlay).expect("overlay");
            // The game that was copied sits on the same shelf.
            let shipped = crate::hold::rulesets_dir().join(format!("{family}.json"));
            std::fs::copy(&shipped, overlay.join(format!("{family}.json"))).expect("shelf");
            let saved = crate::rules_catalog::in_overlay(&overlay, || {
                crate::catalog::save_rules(&book, false).expect("save")
            });
            assert_eq!(saved.id, book_id, "{family}");
            drop(rt);
            let mut fresh = Studio::sample();
            fresh.books = crate::rules_catalog::in_overlay(&overlay, crate::catalog::rules).1;
            let mut rt = Runtime::new(
                fresh,
                view,
                (1200.0, 760.0),
                Env {
                    system_dark: true,
                    scale: 2.0,
                },
            );
            rt.frame(0.0);
            rt.set_full_keyboard_access(true);
            rt.on_key = Some(on_key);
            rt.state.show_my_rules();
            rt.invalidate();
            settle(&mut rt);
            tab_to(&mut rt, &format!("book-{book_id}"));
            press_key(&mut rt, Key::Enter);
            settle(&mut rt);
            assert_eq!(
                rt.state.book.as_deref(),
                Some(book_id.as_str()),
                "{family} fresh window did not open the saved overlay"
            );
            assert_eq!(
                value_initial(
                    &rt.state.mechanic("procedures").unwrap_or_default(),
                    &edited_id
                ),
                Some(edited_initial),
                "{family} fresh window lost the saved value"
            );
            assert_eq!(
                rt.state
                    .mechanic(&edited_id)
                    .and_then(|value| value.as_i64()),
                Some(edited_initial),
                "{family} fresh window lost the Engine value"
            );
            let _ = std::fs::remove_dir_all(&overlay);
            tab_to(&mut rt, "nav-design-engine");
            press_key(&mut rt, Key::Enter);
            settle(&mut rt);
            let steps = rt.state.mechanic("procedures").unwrap_or_default();
            let procedure = steps["procedures"][0]["id"].as_str().unwrap().to_string();
            tab_to(&mut rt, &format!("procedure-{procedure}"));
            press_key(&mut rt, Key::Enter);
            settle(&mut rt);
            tab_to(&mut rt, "native-run");
            press_key(&mut rt, Key::Enter);
            settle(&mut rt);
            let preview = rt
                .state
                .drafts
                .values()
                .map(|edit| edit.text.clone())
                .find(|text| text.contains("Ran ·") || text.contains("Waiting ·"))
                .unwrap_or_default();
            assert!(
                preview.contains("Ran · completed") || preview.contains("Waiting ·"),
                "{family} keyboard native preview did not complete: {preview} {}",
                rt.state.status
            );
        }
    }

    /// `cargo test shoot_m2_keyboard_focus -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_m2_keyboard_focus() {
        use rune::{Key, KeyEvent, Mods};
        fn press_key(rt: &mut Runtime<Studio>, key: Key) {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            rt.frame(1.0 / 60.0);
        }
        fn tab_to(rt: &mut Runtime<Studio>, key: &str) {
            for _ in 0..320 {
                if rt.presented_focus_key() == Some(key) {
                    for _ in 0..40 {
                        let Some((x, y)) = rt.find(key) else { break };
                        if (8.0..1272.0).contains(&x) && (80.0..640.0).contains(&y) {
                            break;
                        }
                        let dy = if y >= 640.0 { -480.0 } else { 480.0 };
                        let at = if x < 240.0 { x } else { x.clamp(360.0, 860.0) };
                        rt.wheel(at, 420.0, dy);
                        rt.frame(1.0 / 60.0);
                    }
                    return;
                }
                press_key(rt, Key::Tab);
            }
            panic!(
                "keyboard could not reach {key}, focus is {:?}",
                rt.presented_focus_key()
            );
        }
        let mut rt = Runtime::new(
            Studio::sample(),
            view,
            (1280.0, 800.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        rt.set_full_keyboard_access(true);
        rt.on_key = Some(on_key);
        rt.state.ask_new_ruleset();
        rt.invalidate();
        settle(&mut rt);
        tab_to(&mut rt, "start-from-quorum");
        paint_studio(
            &mut rt,
            1280,
            800,
            "/tmp/enedi-m2-studio-keyboard-shelf.png",
        );
        press_key(&mut rt, Key::Enter);
        settle(&mut rt);
        rt.state.draft_name = rune::TextEdit::new("Night Watch");
        tab_to(&mut rt, "write-ruleset");
        press_key(&mut rt, Key::Enter);
        settle(&mut rt);
        tab_to(&mut rt, "nav-design-values");
        press_key(&mut rt, Key::Enter);
        settle(&mut rt);
        if rt.find("values-tab-rules").is_some() {
            tab_to(&mut rt, "values-tab-rules");
            press_key(&mut rt, Key::Enter);
            settle(&mut rt);
        }
        let procedures = rt.state.mechanic("procedures").expect("overlay procedures");
        let id = procedures["values"][0]["id"]
            .as_str()
            .expect("overlay value id")
            .to_string();
        let value_key = format!("ev:{id}");
        tab_to(&mut rt, &value_key);
        assert_eq!(rt.presented_focus_key(), Some(value_key.as_str()));
        paint_studio(
            &mut rt,
            1280,
            800,
            "/tmp/enedi-m2-studio-keyboard-focus.png",
        );
    }

    /// `cargo test shoot_start_from_a_shipped_game -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_start_from_a_shipped_game() {
        let mut shelf = studio();
        shelf.state.ask_new_ruleset();
        shelf.invalidate();
        settle(&mut shelf);
        let mut shelf_wide = Runtime::new(
            shelf.state,
            view,
            (1680.0, 1000.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        shelf_wide.frame(0.0);
        paint_studio(&mut shelf_wide, 1680, 1000, "/tmp/enedi-start-from.png");
        let mut rt = studio();
        rt.state.ask_new_ruleset();
        rt.invalidate();
        settle(&mut rt);
        rt.state.draft_name = rune::TextEdit::new("Night Watch");
        click(&mut rt, "start-from-d20");
        click(&mut rt, "write-ruleset");
        settle(&mut rt);
        click(&mut rt, "procedure-save");
        settle(&mut rt);
        click(&mut rt, "engine-step-0");
        settle(&mut rt);
        click(&mut rt, "native-run");
        settle(&mut rt);
        let mut opened = Runtime::new(
            rt.state,
            view,
            (1680.0, 1000.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        opened.frame(0.0);
        for _ in 0..20 {
            if let Some((_, y)) = opened.find("native-result") {
                if (8.0..992.0).contains(&y) {
                    break;
                }
            }
            opened.wheel(1500.0, 500.0, -480.0);
            opened.frame(1.0 / 60.0);
        }
        paint_studio(&mut opened, 1680, 1000, "/tmp/enedi-start-from-engine.png");
    }

    /// Gear offers weapons, tools and armour, and Items every other kind, so choosing a
    /// kind never takes the open item out of the list beside it.
    #[test]
    fn an_items_kinds_are_the_ones_its_own_tab_lists() {
        let mut rt = studio();
        let id = rt.state.scenarios[0].id.clone();
        rt.state.scenarios[0].built_in = false;
        rt.state.open_scenario_board(&id);
        rt.invalidate();
        settle(&mut rt);
        let gear = ["weapon", "tool", "armor"];
        let other = ["document", "clue", "collectable", "consumable", "generic"];
        for (section, add, kinds) in [
            (model::Section::Items, "add-item", &other[..]),
            (model::Section::Weapons, "add-weapon", &gear[..]),
        ] {
            click(&mut rt, &format!("section-{}", section.index()));
            settle(&mut rt);
            click(&mut rt, add);
            settle(&mut rt);
            let model::Selection::Item(item) = rt.state.selection.clone() else {
                panic!("the new item is open");
            };
            for (index, wanted) in kinds.iter().enumerate() {
                click(&mut rt, "inspect-select-kind-trigger");
                settle(&mut rt);
                assert!(rt.find(&format!("option{}", kinds.len())).is_none());
                click(&mut rt, &format!("option{index}"));
                settle(&mut rt);
                let scene = rt.state.open_scenario().unwrap();
                let held = scene.items.iter().find(|held| held.id == item).unwrap();
                assert_eq!(held.kind, *wanted);
                assert_eq!(rt.state.section, section);
                assert!(rt.find(&format!("item-{item}")).is_some(), "{wanted}");
            }
        }
    }

    /// `cargo test shoot_m2_studio_authoring -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_m2_studio_authoring() {
        use model::DesignTool;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Pile House");
        rt.state.write_ruleset();
        rt.state.show_design(DesignTool::Values);
        rt.state.draft_mut("@engine.value_section").text = "piles".into();
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@engine.piles.add-zone", "Warrant pile");
        click(&mut rt, "@engine.piles.add-zone-add");
        settle(&mut rt);
        click(&mut rt, "definition-zones-warrant-pile");
        settle(&mut rt);
        rt.state.mechanic_list_add("attributes", "Brawn");
        rt.state.mechanic_list_add("attributes", "Insight");
        rt.state.draft_mut("@engine.value_section").text = "dice".into();
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@engine.dice.add-die", "Iron");
        click(&mut rt, "@engine.dice.add-die-add");
        settle(&mut rt);
        click(&mut rt, "die-select-iron");
        settle(&mut rt);
        click(&mut rt, "die-attr-Brawn");
        settle(&mut rt);
        click(&mut rt, "die-attr-Insight");
        settle(&mut rt);
        rt.state.draft_mut("@engine.value_section").text = "piles".into();
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "definition-zones-warrant-pile");
        settle(&mut rt);
        let mut wide = Runtime::new(
            rt.state,
            view,
            (1680.0, 1000.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        paint_studio(&mut wide, 1680, 1000, "/tmp/enedi-m2-studio-piles.png");
        wide.state.draft_mut("@engine.value_section").text = "check".into();
        wide.state.set_mechanic("pinned_check", serde_json::json!({
            "version": 1,
            "setup": [["target", 4]],
            "draws": [{"count": 1, "sides": 6}],
            "resolve": [["rolled", ["sum", "$faces"]], ["margin", ["sub", "$rolled", "$target"]]],
            "report": {
                "success": ["gte", "$margin", 0], "natural": "$rolled", "total": "$rolled",
                "modifier": 0, "difficulty": "$target", "margin": "$margin", "dice": "$faces",
                "level": ["if", ["gte", "$margin", 0], "Success", "Miss"], "detail": {}
            }
        }));
        paint_studio(&mut wide, 1680, 1000, "/tmp/enedi-m2-studio-check.png");
        wide.state.draft_mut("@engine.value_section").text = "dice".into();
        wide.state.draft_mut("@engine.dice.selection").text = "iron".into();
        wide.invalidate();
        settle(&mut wide);
        paint_studio(&mut wide, 1680, 1000, "/tmp/enedi-m2-studio-dice.png");
    }

    /// `cargo test shoot_m2_wave3 -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_m2_wave3() {
        use model::DesignTool;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Wave House");
        rt.state.write_ruleset();
        rt.state.show_design(DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-new-check");
        settle(&mut rt);
        click(&mut rt, "engine-step-0");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/0/mode");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/0/mode/successes");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/0/keep");
        settle(&mut rt);
        click(&mut rt, "w3-wave-house-check-1/steps/0/keep/highest");
        settle(&mut rt);
        let mut wide = Runtime::new(
            rt.state,
            view,
            (1680.0, 1000.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        paint_studio(&mut wide, 1680, 1000, "/tmp/enedi-m2-studio-wave3.png");
        wide.state.draft_mut("@engine.step").text = "1".into();
        wide.invalidate();
        settle(&mut wide);
        paint_studio(&mut wide, 1680, 1000, "/tmp/enedi-m2-studio-wave3-set.png");
    }

    #[test]
    fn native_automation_level_is_saved_on_the_procedure() {
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Signal House");
        rt.state.write_ruleset();
        rt.state.show_design(model::DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-new-check");
        settle(&mut rt);
        click(&mut rt, "engine-tab-authority");
        settle(&mut rt);
        click(&mut rt, "engine-automation-manual");
        settle(&mut rt);
        let saved = rt.state.mechanic("procedures").unwrap();
        assert_eq!(saved["procedures"][0]["automation_level"], "manual");
        click(&mut rt, "engine-automation-automated");
        settle(&mut rt);
        let saved = rt.state.mechanic("procedures").unwrap();
        assert!(saved["procedures"][0].get("automation_level").is_none());
    }

    #[test]
    fn native_bound_check_tracks_edits_across_engine_and_try_it() {
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Signal House");
        rt.state.write_ruleset();
        rt.state.show_design(model::DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@engine.value.name", "target");
        rt.state.set_draft("@engine.value.amount", "15");
        click(&mut rt, "value-add-number");
        rt.state.show_design(model::DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-new-check");
        settle(&mut rt);
        click(&mut rt, "engine-step-0");
        settle(&mut rt);
        click(&mut rt, "dc-0-target");
        let original = rt.state.mechanic("procedures").unwrap();
        assert_eq!(
            original["procedures"][0]["steps"][0]["against"]["ref"],
            "value.target"
        );
        rt.state.show_try_it();
        rt.state
            .set_draft("@try.signal-house.check-1.face-roll", "14");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "native-run");
        let key = "@try.signal-house.check-1.native";
        assert!(
            rt.state.drafts[key]
                .text
                .contains("Failed · rolled 14 against 15"),
            "{}",
            rt.state.drafts[key].text
        );
        click(&mut rt, "native-values");
        settle(&mut rt);
        assert!(rt.find("engine-read-target-check-1").is_some());
        rt.state.set_mechanic("target", serde_json::json!(14));
        click(&mut rt, "engine-read-target-check-1");
        settle(&mut rt);
        assert!(rt.find("native-stale").is_some());
        click(&mut rt, "native-run");
        assert!(
            rt.state.drafts[key]
                .text
                .contains("Passed · rolled 14 against 14")
        );
        assert_eq!(original, rt.state.mechanic("procedures").unwrap());

        // Never silently drop an unsupported effect or reuse the previous pass.
        let mut changed = original;
        changed["procedures"][0]["steps"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"op":"adjust","resource":"oil","amount":{"lit":-1}}));
        rt.state.set_mechanic("procedures", changed);
        rt.invalidate();
        settle(&mut rt);
        assert!(rt.find("native-stale").is_some());
        click(&mut rt, "native-run");
        assert!(
            rt.state.drafts[key]
                .text
                .contains("Cannot rehearse this draft")
        );
        assert!(!rt.state.drafts[key].text.contains("Passed ·"));
    }

    fn expansion_editor() -> Runtime<Studio> {
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Soundings");
        rt.state.write_ruleset();
        rt.state.show_design(model::DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-new-check");
        settle(&mut rt);
        click(&mut rt, "engine-step-0");
        settle(&mut rt);
        click(&mut rt, "step-soundings-check-1-0-expand");
        settle(&mut rt);
        rt
    }

    #[test]
    fn a_check_can_add_and_remove_extra_faces() {
        let mut rt = expansion_editor();
        let doc = rt.state.mechanic("procedures").unwrap();
        let step = &doc["procedures"][0]["steps"][0];
        assert_eq!(step["again"], step["sides"]);
        assert!(step["again"].as_i64().is_some());
        assert!(crate::procedure_ui::roll_odds(step).contains("roll again"));
        click(&mut rt, "step-soundings-check-1-0-expand");
        let doc = rt.state.mechanic("procedures").unwrap();
        assert!(doc["procedures"][0]["steps"][0].get("again").is_none());
    }

    #[test]
    #[ignore]
    fn shoot_expansion_editor() {
        capture_inspector("expansion", expansion_editor, |doc| {
            doc["procedures"][0]["steps"][0]["sides"] = serde_json::json!(6)
        });
    }

    fn other_editor() -> Runtime<Studio> {
        let mut rt = expansion_editor();
        let mut doc = rt.state.mechanic("procedures").unwrap();
        doc["resources"] = serde_json::json!([{"id":"grain","label":"Grain","owner":"personal","min":0,"max":5,"initial":1}]);
        doc["procedures"][0]
            .as_object_mut()
            .unwrap()
            .remove("outputs");
        doc["procedures"][0]["steps"] =
            serde_json::json!([{"op":"adjust","resource":"grain","amount":{"lit":1}}]);
        rt.state.set_mechanic("procedures", doc);
        rt.invalidate();
        settle(&mut rt);
        rt
    }

    #[test]
    fn other_editor_requires_a_separate_permission() {
        let mut rt = other_editor();
        let toggle = "step-soundings-check-1-0-permit";
        click(&mut rt, toggle);
        settle(&mut rt);
        let doc = rt.state.mechanic("procedures").unwrap();
        assert_eq!(doc["resources"][0]["other_write"], true);
        assert!(doc["procedures"][0]["steps"][0].get("target").is_none());
        click(&mut rt, "step-soundings-check-1-0-other");
        settle(&mut rt);
        let doc = rt.state.mechanic("procedures").unwrap();
        assert_eq!(doc["procedures"][0]["steps"][0]["target"], "other");
        click(&mut rt, toggle);
        settle(&mut rt);
        let doc = rt.state.mechanic("procedures").unwrap();
        assert_eq!(doc["resources"][0]["other_write"], false);
        assert_eq!(doc["procedures"][0]["steps"][0]["target"], "other");
        click(&mut rt, "step-soundings-check-1-0-self");
        let doc = rt.state.mechanic("procedures").unwrap();
        assert!(doc["procedures"][0]["steps"][0].get("target").is_none());
    }

    #[test]
    #[ignore]
    fn shoot_other_editor() {
        capture_inspector("other", other_editor, |doc| {
            doc["procedures"][0]["steps"][0]["target"] = serde_json::json!("other")
        });
    }

    fn capture_inspector(
        prefix: &str,
        editor: fn() -> Runtime<Studio>,
        invalidate: fn(&mut serde_json::Value),
    ) {
        use rune::render::cpu_boot::{Scene, Target, attach_text, fill_masks, paint};
        for (w, h, name) in [
            (1280u32, 900u32, "desktop"),
            (1024, 800, "narrow"),
            (1024, 800, "invalid"),
        ] {
            let mut state = editor().state;
            if name == "invalid" {
                let mut doc = state.mechanic("procedures").unwrap();
                invalidate(&mut doc);
                state.set_mechanic("procedures", doc);
            }
            let mut rt = Runtime::new(
                state,
                view,
                (w as f32, h as f32),
                Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
            attach_text(&mut rt.text.atlas);
            rt.invalidate();
            settle(&mut rt);
            fill_masks(&mut rt.text.atlas, 1);
            let scene =
                Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (w, h), [0.0; 4]).lcd(false);
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            paint(&scene, &mut Target::new(&mut pixels, w, h), 1).unwrap();
            for px in pixels.chunks_exact_mut(4) {
                px.swap(0, 2);
            }
            rune::render::write_png(
                std::path::Path::new(&format!("/tmp/enedi-{prefix}-{name}.png")),
                w,
                h,
                &pixels,
            )
            .unwrap();
        }
    }

    #[test]
    fn native_instrument_and_success_effect() {
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Lantern Row");
        rt.state.write_ruleset();
        assert_eq!(rt.state.book.as_deref(), Some("lantern-row"));

        rt.state.show_characters();
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@character.field", "Hope");
        click(&mut rt, "character-add-field");

        rt.state.show_design(model::DesignTool::Values);
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@engine.value.name", "target");
        rt.state.set_draft("@engine.value.amount", "15");
        click(&mut rt, "value-add-number");

        rt.state.show_design(model::DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-new-check");
        settle(&mut rt);
        click(&mut rt, "engine-step-0");
        settle(&mut rt);
        click(&mut rt, "dc-0-target");
        click(&mut rt, "instrument-use");
        let doc = rt.state.mechanic("procedures").unwrap();
        assert_eq!(doc["instruments"][0]["id"], "die-1");
        assert_eq!(doc["procedures"][0]["steps"][0]["instrument"], "die-1");
        assert_eq!(doc["procedures"][0]["steps"][0]["sides"], 20);

        click(&mut rt, "procedure-route-result");
        settle(&mut rt);
        click(&mut rt, "engine-step-2");
        settle(&mut rt);
        click(&mut rt, "insert-2-then-resources-hope");
        rt.state.show_try_it();
        rt.state
            .set_draft("@try.lantern-row.check-1.face-roll", "14");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "native-run");
        let key = "@try.lantern-row.check-1.native";
        assert!(
            rt.state.drafts[key]
                .text
                .contains("Failed · rolled 14 against 15"),
            "{}",
            rt.state.drafts[key].text
        );
        assert!(
            !rt.state.drafts[key].text.contains('→'),
            "{}",
            rt.state.drafts[key].text
        );

        rt.state.set_mechanic("target", serde_json::json!(14));
        rt.invalidate();
        settle(&mut rt);
        assert!(rt.find("native-stale").is_some());
        click(&mut rt, "native-run");
        assert!(
            rt.state.drafts[key]
                .text
                .contains("Passed · rolled 14 against 14"),
            "{}",
            rt.state.drafts[key].text
        );
        assert!(
            rt.state.drafts[key].text.contains("Hope 1 → 2"),
            "{}",
            rt.state.drafts[key].text
        );

        rt.state.open_named_procedure("check-1");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "engine-step-0");
        settle(&mut rt);
        click(&mut rt, "instrument-add-symbol");
        rt.state.show_try_it();
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "native-run");
        assert!(
            rt.state.drafts[key].text.contains("NON_NUMERIC_DIE"),
            "{}",
            rt.state.drafts[key].text
        );
        assert!(
            !rt.state.drafts[key].text.contains("Passed ·"),
            "{}",
            rt.state.drafts[key].text
        );

        rt.state.open_named_procedure("check-1");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "engine-step-0");
        settle(&mut rt);
        click(&mut rt, "instrument-remove-face");
        rt.state.show_try_it();
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "native-run");
        assert!(
            rt.state.drafts[key]
                .text
                .contains("Passed · rolled 14 against 14"),
            "{}",
            rt.state.drafts[key].text
        );
    }

    #[test]
    fn native_choice_answer_changes_the_resource() {
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Answer Bell");
        rt.state.write_ruleset();
        assert_eq!(rt.state.book.as_deref(), Some("answer-bell"));

        rt.state.show_characters();
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@character.field", "Hope");
        click(&mut rt, "character-add-field");

        rt.state.show_design(model::DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-new-check");
        settle(&mut rt);
        click(&mut rt, "procedure-add-choice");
        settle(&mut rt);
        click(&mut rt, "engine-step-3");
        settle(&mut rt);
        click(&mut rt, "insert-3-then-resources-hope");

        rt.state.show_try_it();
        rt.state
            .set_draft("@try.answer-bell.check-1.face-roll", "10");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "native-run");
        let key = "@try.answer-bell.check-1.native";
        assert!(
            rt.state.drafts[key]
                .text
                .contains("Waiting · Accept or refuse?"),
            "{}",
            rt.state.drafts[key].text
        );

        click(&mut rt, "native-option-accept");
        settle(&mut rt);
        assert!(rt.find("native-stale").is_some());
        click(&mut rt, "native-run");
        assert!(
            rt.state.drafts[key]
                .text
                .contains("Failed · rolled 10 against 14"),
            "{}",
            rt.state.drafts[key].text
        );
        assert!(
            rt.state.drafts[key].text.contains("Hope 1 → 2"),
            "{}",
            rt.state.drafts[key].text
        );

        click(&mut rt, "native-option-refuse");
        settle(&mut rt);
        click(&mut rt, "native-run");
        assert!(
            rt.state.drafts[key]
                .text
                .contains("Failed · rolled 10 against 14"),
            "{}",
            rt.state.drafts[key].text
        );
        assert!(
            !rt.state.drafts[key].text.contains('→'),
            "{}",
            rt.state.drafts[key].text
        );
    }

    fn simultaneous_editor() -> Runtime<Studio> {
        use model::DesignTool;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Together");
        rt.state.write_ruleset();
        rt.state.show_characters();
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@character.person", "Ada");
        click(&mut rt, "character-add-person");
        rt.state.set_draft("@character.person", "Bo");
        click(&mut rt, "character-add-person");
        rt.state.show_design(DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-new-check");
        settle(&mut rt);
        click(&mut rt, "procedure-add-simultaneous");
        settle(&mut rt);
        click(&mut rt, "engine-step-2");
        settle(&mut rt);
        rt
    }

    #[test]
    fn studio_names_the_seats_on_a_simultaneous_choice() {
        let mut rt = simultaneous_editor();
        assert!(rt.find("engine-choice-seat-ada").is_some());
        assert!(rt.find("engine-choice-seat-bo").is_some());
        click(&mut rt, "engine-choice-seat-ada");
        settle(&mut rt);
        click(&mut rt, "engine-choice-seat-bo");
        settle(&mut rt);
        let doc = rt.state.mechanic("procedures").unwrap();
        let step = &doc["procedures"][0]["steps"][2];
        assert_eq!(step["participants"], serde_json::json!(["ada", "bo"]));
        assert_eq!(step["prompt"], "Choose at the same time.");

        rt.state.show_try_it();
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "native-run");
        let key = "@try.together.check-1.native";
        assert!(
            rt.state.drafts[key]
                .text
                .contains("Waiting · Choose at the same time."),
            "{}",
            rt.state.drafts[key].text
        );
        click(&mut rt, "native-option-ada-yes");
        settle(&mut rt);
        click(&mut rt, "native-option-bo-no");
        settle(&mut rt);
        click(&mut rt, "native-run");
        assert!(
            !rt.state.drafts[key].text.contains("Waiting"),
            "{}",
            rt.state.drafts[key].text
        );
        assert!(
            rt.state.drafts[key].text.contains("rolled"),
            "{}",
            rt.state.drafts[key].text
        );
    }

    fn simultaneous_empty_editor() -> Runtime<Studio> {
        use model::DesignTool;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Alone");
        rt.state.write_ruleset();
        rt.state.show_design(DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-new-check");
        settle(&mut rt);
        click(&mut rt, "procedure-add-simultaneous");
        settle(&mut rt);
        click(&mut rt, "engine-step-2");
        settle(&mut rt);
        rt
    }

    #[test]
    #[ignore]
    fn shoot_simultaneous_choice() {
        capture_inspector("simultaneous", simultaneous_named_editor, |doc| {
            doc["procedures"][0]["steps"][2]["participants"] = serde_json::json!(["ada"]);
        });
        capture_inspector("simultaneous-empty", simultaneous_empty_editor, |_| {});
    }

    fn simultaneous_named_editor() -> Runtime<Studio> {
        let mut rt = simultaneous_editor();
        click(&mut rt, "engine-choice-seat-ada");
        settle(&mut rt);
        click(&mut rt, "engine-choice-seat-bo");
        settle(&mut rt);
        rt
    }

    fn window_editor() -> Runtime<Studio> {
        use model::DesignTool;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Windows");
        rt.state.write_ruleset();
        rt.state.show_characters();
        rt.invalidate();
        settle(&mut rt);
        rt.state.set_draft("@character.track", "Light");
        click(&mut rt, "character-add-track");
        rt.state.show_design(DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-create");
        settle(&mut rt);
        click(&mut rt, "engine-tab-steps");
        settle(&mut rt);
        click(&mut rt, "procedure-add-effect");
        settle(&mut rt);
        click(&mut rt, "insert-0--tracks-light");
        settle(&mut rt);
        click(&mut rt, "engine-proc-back");
        settle(&mut rt);
        click(&mut rt, "procedure-new-check");
        settle(&mut rt);
        click(&mut rt, "procedure-add-before");
        settle(&mut rt);
        click(&mut rt, "engine-step-2");
        settle(&mut rt);
        rt
    }

    fn window_empty_editor() -> Runtime<Studio> {
        use model::DesignTool;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Alone");
        rt.state.write_ruleset();
        rt.state.show_design(DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-new-check");
        settle(&mut rt);
        click(&mut rt, "procedure-add-before");
        settle(&mut rt);
        click(&mut rt, "engine-step-2");
        settle(&mut rt);
        rt
    }

    #[test]
    fn studio_authors_a_before_or_after_window() {
        let mut rt = window_editor();
        assert!(rt.find("engine-window-before").is_some());
        assert!(rt.find("engine-window-after").is_some());
        assert!(rt.find("engine-window-reaction").is_some());
        assert!(rt.find("procedure-add-reaction").is_some());
        assert!(rt.find("engine-window-procedure-action-1").is_some());
        click(&mut rt, "engine-window-procedure-action-1");
        settle(&mut rt);
        click(&mut rt, "engine-window-after");
        settle(&mut rt);
        let doc = rt.state.mechanic("procedures").unwrap();
        let search = doc["procedures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| {
                row["steps"]
                    .as_array()
                    .is_some_and(|steps| steps.iter().any(|step| step["op"] == "wait"))
            })
            .unwrap();
        assert_eq!(search["id"], "check-2");
        let step = search["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step["op"] == "wait")
            .unwrap();
        assert_eq!(step["kind"], "after");
        assert_eq!(step["procedure"], "action-1");
        assert_eq!(step["optional"], true);
        let sentence = crate::procedure_ui::step_sentence(step);
        assert!(sentence.contains("after"), "{sentence}");
        assert!(!sentence.contains("action-1"), "{sentence}");

        rt.state.show_try_it();
        rt.state.set_draft("@try.windows.check-2.face-roll", "10");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "native-run");
        let key = "@try.windows.check-2.native";
        assert!(
            rt.state.drafts[key]
                .text
                .contains("Waiting · Play after this step or pass."),
            "{}",
            rt.state.drafts[key].text
        );
        click(&mut rt, "native-window-pass");
        settle(&mut rt);
        click(&mut rt, "native-run");
        assert!(
            !rt.state.drafts[key].text.contains("Waiting"),
            "{}",
            rt.state.drafts[key].text
        );
        assert!(
            rt.state.drafts[key].text.contains("rolled"),
            "{}",
            rt.state.drafts[key].text
        );
        click(&mut rt, "native-window-play");
        settle(&mut rt);
        click(&mut rt, "native-run");
        assert!(
            rt.state.drafts[key].text.contains("Light"),
            "{}",
            rt.state.drafts[key].text
        );
    }

    #[test]
    fn studio_authors_a_reaction_wait() {
        let mut rt = window_editor();
        click(&mut rt, "engine-step-2");
        settle(&mut rt);
        click(&mut rt, "engine-window-reaction");
        settle(&mut rt);
        click(&mut rt, "engine-window-procedure-action-1");
        settle(&mut rt);
        assert!(rt.find("engine-window-optional").is_some());
        let doc = rt.state.mechanic("procedures").unwrap();
        let search = doc["procedures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| {
                row["steps"]
                    .as_array()
                    .is_some_and(|steps| steps.iter().any(|step| step["op"] == "wait"))
            })
            .unwrap();
        let step = search["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step["op"] == "wait")
            .unwrap();
        assert_eq!(step["kind"], "reaction");
        assert_eq!(step["procedure"], "action-1");
        assert_eq!(step["optional"], true);
        let sentence = crate::procedure_ui::step_sentence(step);
        assert!(sentence.contains("reaction"), "{sentence}");
        assert!(!sentence.contains("action-1"), "{sentence}");

        click(&mut rt, "engine-window-optional");
        settle(&mut rt);
        let doc = rt.state.mechanic("procedures").unwrap();
        let step = doc["procedures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == search["id"])
            .unwrap()["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step["op"] == "wait")
            .unwrap()
            .clone();
        assert_eq!(step["optional"], false);

        rt.state.show_try_it();
        rt.state.set_draft("@try.windows.check-2.face-roll", "10");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "native-run");
        let key = "@try.windows.check-2.native";
        assert!(
            rt.state.drafts[key]
                .text
                .contains("Waiting · Play a reaction."),
            "{}",
            rt.state.drafts[key].text
        );
        assert!(rt.find("native-window-pass").is_none());
        click(&mut rt, "native-window-play");
        settle(&mut rt);
        click(&mut rt, "native-run");
        assert!(
            rt.state.drafts[key].text.contains("Light"),
            "{}",
            rt.state.drafts[key].text
        );
    }

    #[test]
    #[ignore]
    fn shoot_timing_window() {
        capture_inspector("window", window_named_editor, |doc| {
            if let Some(steps) = doc["procedures"].as_array_mut().and_then(|rows| {
                rows.iter_mut()
                    .find(|row| {
                        row["steps"]
                            .as_array()
                            .is_some_and(|steps| steps.iter().any(|step| step["op"] == "wait"))
                    })
                    .and_then(|row| row["steps"].as_array_mut())
            }) {
                if let Some(step) = steps.iter_mut().find(|step| step["op"] == "wait") {
                    step["procedure"] = serde_json::json!("");
                }
            }
        });
        capture_inspector("window-empty", window_empty_editor, |_| {});
        capture_inspector("reaction", reaction_named_editor, |doc| {
            if let Some(steps) = doc["procedures"].as_array_mut().and_then(|rows| {
                rows.iter_mut()
                    .find(|row| {
                        row["steps"]
                            .as_array()
                            .is_some_and(|steps| steps.iter().any(|step| step["op"] == "wait"))
                    })
                    .and_then(|row| row["steps"].as_array_mut())
            }) {
                if let Some(step) = steps.iter_mut().find(|step| step["op"] == "wait") {
                    step["procedure"] = serde_json::json!("");
                }
            }
        });
    }

    fn reaction_named_editor() -> Runtime<Studio> {
        let mut rt = window_editor();
        click(&mut rt, "engine-window-reaction");
        settle(&mut rt);
        click(&mut rt, "engine-window-procedure-action-1");
        settle(&mut rt);
        rt
    }

    fn window_named_editor() -> Runtime<Studio> {
        let mut rt = window_editor();
        click(&mut rt, "engine-window-procedure-action-1");
        settle(&mut rt);
        rt
    }

    #[test]
    fn native_compiler_counts_actions_and_field_errors() {
        use model::DesignTool;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Counted House");
        rt.state.write_ruleset();
        rt.state.set_mechanic(
            "procedures",
            serde_json::json!({
                "version": 1,
                "revision": "1",
                "procedures": [{
                    "id": "glance",
                    "label": "Glance",
                    "steps": [{"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6}]
                }]
            }),
        );
        rt.state.show_design(DesignTool::Overview);
        rt.invalidate();
        settle(&mut rt);
        assert_eq!(rt.state.rules_index().map(|row| row.procedures), Some(1));
        assert_eq!(rt.state.design_count(DesignTool::Engine), Some(1));
        assert!(
            rt.find("overview-compiler-ready").is_some(),
            "overview counts come from the compiler"
        );
        rt.state.show_table_designer();
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "designer-view-availability");
        assert!(
            rt.find("designer-open-glance").is_some(),
            "the compiler offers the roll"
        );
        assert!(
            rt.find("designer-open-extra").is_none(),
            "a catalogue id is not an offered action"
        );

        rt.state.set_mechanic(
            "procedures",
            serde_json::json!({
                "version": 1,
                "revision": "1",
                "instruments": [{
                    "id": "omen",
                    "faces": [
                        {"value": {"symbol": "omen"}, "weight": 1},
                        {"value": {"number": 1}, "weight": 1}
                    ]
                }],
                "procedures": [{
                    "id": "glance",
                    "label": "Glance",
                    "outputs": [{"name": "success", "type": "boolean"}],
                    "steps": [
                        {
                            "op": "roll",
                            "as": "die",
                            "count": {"lit": 1},
                            "sides": 2,
                            "instrument": "omen",
                            "against": {"lit": 1}
                        },
                        {
                            "op": "set",
                            "name": "success",
                            "type": "boolean",
                            "value": {"calc": "gte", "of": [{"read": "die", "reading": "margin"}, {"lit": 0}]}
                        }
                    ]
                }]
            }),
        );
        rt.state.show_design(DesignTool::Overview);
        rt.invalidate();
        settle(&mut rt);
        assert!(
            rt.find("overview-compiler-NON_NUMERIC_DIE").is_some(),
            "the die error is on the overview"
        );
        rt.state.show_design(DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        assert!(
            rt.find("engine-compiler-NON_NUMERIC_DIE").is_some(),
            "the die error is on the engine page"
        );

        rt.state.duplicate_ruleset("dicebound");
        rt.state.show_design(DesignTool::Overview);
        rt.invalidate();
        settle(&mut rt);
        assert!(
            rt.find("overview-compiler-unavailable").is_none(),
            "a copy of a shipped game is checked like any other book"
        );
        // A book from before books held their steps has nothing to compile.
        let id = rt.state.book.clone().expect("open copy");
        let older = rt
            .state
            .books
            .iter_mut()
            .find(|book| book.id == id)
            .expect("copy");
        older.mechanics.remove("procedures");
        rt.state.show_design(DesignTool::Overview);
        rt.invalidate();
        settle(&mut rt);
        assert!(
            rt.find("overview-compiler-unavailable").is_some(),
            "a family ruleset names the missing compiler"
        );
        // With no steps there is nothing to list or to count.
        assert!(procedure_ui::rows(&rt.state).is_empty());
        assert_eq!(rt.state.design_count(DesignTool::Engine), None);
    }

    #[test]
    fn native_try_it_opens_the_selected_procedure() {
        use model::DesignTool;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Two Doors");
        rt.state.write_ruleset();
        rt.state.set_mechanic(
            "procedures",
            serde_json::json!({
                "version": 1,
                "procedures": [
                    {"id": "glance", "label": "Glance", "steps": [{"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6}]},
                    {"id": "listen", "label": "Listen", "steps": [{"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6}]}
                ]
            }),
        );
        rt.state.show_design(DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-listen");
        settle(&mut rt);
        assert_eq!(
            rt.state
                .drafts
                .get("@engine.proc")
                .map(|edit| edit.text.as_str()),
            Some("listen")
        );
        click(&mut rt, "nav-design-try");
        settle(&mut rt);
        assert_eq!(
            rt.state
                .drafts
                .get("@engine.proc")
                .map(|edit| edit.text.as_str()),
            Some("listen")
        );
        assert!(
            rt.find("try-procedure-listen").is_some(),
            "Try It lists the selected procedure"
        );
    }

    #[test]
    fn native_adjust_compare_and_draw_controls_change_the_step() {
        use model::DesignTool;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = rune::TextEdit::new("Shift");
        rt.state.write_ruleset();
        rt.state.set_mechanic(
            "procedures",
            serde_json::json!({
                "version": 1,
                "resources": [
                    {"id": "oil", "label": "Oil", "min": 0, "max": 6, "initial": 3, "owner": "personal"},
                    {"id": "hope", "label": "Hope", "min": 0, "max": 6, "initial": 3, "owner": "personal"}
                ],
                "values": [
                    {"id": "target", "label": "Target", "type": "number", "initial": 4},
                    {"id": "noise", "label": "Noise", "type": "number", "initial": 1}
                ],
                "zones": [
                    {"id": "draw", "initial": []},
                    {"id": "hand", "initial": []}
                ],
                "procedures": [{
                    "id": "shift",
                    "label": "Shift",
                    "steps": [
                        {"op": "adjust", "resource": "oil", "amount": {"lit": 1}},
                        {"op": "compare", "as": "margin", "left": {"ref": "value.target"}, "right": {"lit": 10}},
                        {"op": "draw", "as": "drawn", "from": "draw", "to": "hand", "count": 1}
                    ]
                }]
            }),
        );
        rt.state.show_design(DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-shift");
        settle(&mut rt);
        click(&mut rt, "engine-step-0");
        settle(&mut rt);
        click(&mut rt, "engine-adjust-resource-hope");
        click(&mut rt, "engine-adjust-amount/stepper/increment");
        settle(&mut rt);
        click(&mut rt, "engine-step-1");
        settle(&mut rt);
        click(&mut rt, "engine-compare-left-noise");
        click(&mut rt, "engine-compare-right-target");
        settle(&mut rt);
        click(&mut rt, "engine-step-2");
        settle(&mut rt);
        click(&mut rt, "engine-draw-from-hand");
        click(&mut rt, "engine-draw-to-draw");
        settle(&mut rt);
        let steps = rt.state.mechanic("procedures").unwrap()["procedures"][0]["steps"].clone();
        assert_eq!(steps[0]["resource"], "hope");
        assert_eq!(steps[0]["amount"]["lit"], 2);
        assert_eq!(steps[1]["left"]["ref"], "value.noise");
        assert_eq!(steps[1]["right"]["ref"], "value.target");
        assert_eq!(steps[2]["from"], "hand");
        assert_eq!(steps[2]["to"], "draw");
    }

    #[test]
    fn a_prose_cost_is_not_saved_as_a_rule() {
        use model::{DesignTool, EntryKind, RuleField};
        use rune::TextEdit;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = TextEdit::new("Spent Oil");
        rt.state.write_ruleset();
        rt.state.set_mechanic(
            "procedures",
            serde_json::json!({
                "version": 1,
                "resources": [{"id": "oil", "label": "Oil", "min": 0, "max": 3, "initial": 1, "owner": "personal"}],
                "procedures": []
            }),
        );
        rt.state.show_design(DesignTool::Book);
        rt.invalidate();
        settle(&mut rt);
        rt.state.add_rule_chapter("sheet");
        rt.state.add_rule_entry(EntryKind::Card);
        rt.state.update_rule_list("plays", None);
        rt.invalidate();
        settle(&mut rt);
        assert!(
            rt.find("play-cost-0").is_none(),
            "a blank play has no prose cost"
        );
        rt.state.draft_mut("play-cost-0").text = "two candles".into();
        rt.state.write_rule_field(RuleField::PlayCost(0));
        let stored =
            serde_json::to_string(&rt.state.selected_rule_entry().unwrap().details.plays[0])
                .unwrap();
        assert!(
            !stored.contains("two candles"),
            "prose is not stored as the cost"
        );
        click(&mut rt, "play-0-cost-oil");
        click(&mut rt, "play-0-amount-1");
        click(&mut rt, "play-0-effect-adjust");
        settle(&mut rt);
        let play = &rt.state.selected_rule_entry().unwrap().details.plays[0];
        assert_eq!(play.spend(), Some(("oil", 1)));
        assert_eq!(play.effect.operation(), Some("adjust"));
    }

    #[test]
    fn a_blank_world_edits_places_and_reports_missing_records() {
        use model::DesignTool;
        use rune::TextEdit;
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = TextEdit::new("Fog Rooms");
        rt.state.write_ruleset();
        rt.state.show_design(DesignTool::World);
        rt.invalidate();
        settle(&mut rt);
        assert!(
            rt.find("world-model-gap").is_some(),
            "missing condition, clock and table records are named"
        );
        click(&mut rt, "world-add-place");
        rt.state.world_row_add("climates", "Dim");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "world-place-room-climate-dim");
        click(&mut rt, "world-add-place");
        settle(&mut rt);
        click(&mut rt, "world-place-room-to-hall");
        settle(&mut rt);
        let places = rt.state.open_book_doc().unwrap().world["places"].clone();
        assert_eq!(places["room"]["name"], "The room");
        assert_eq!(places["room"]["climate"], "dim");
        assert_eq!(places["room"]["connections"][0]["to"], "hall");
        assert_eq!(places["hall"]["name"], "The hall");
    }

    fn set_search_initial(rt: &mut Runtime<Studio>, kind: &str, id: &str, initial: i64) {
        let mut document = rt
            .state
            .mechanic("procedures")
            .unwrap_or_else(|| serde_json::json!({}));
        if let Some(rows) = document
            .get_mut(kind)
            .and_then(|value| value.as_array_mut())
        {
            for row in rows.iter_mut() {
                if row.get("id").and_then(|value| value.as_str()) == Some(id) {
                    row["initial"] = serde_json::json!(initial);
                }
            }
        }
        rt.state.set_mechanic("procedures", document);
    }

    fn set_sheet_initial(rt: &mut Runtime<Studio>, kind: &str, id: &str, initial: i64) {
        let Some(book_id) = rt.state.book.clone() else {
            return;
        };
        let Some(book) = rt.state.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        if let Some(rows) = book
            .character
            .get_mut(kind)
            .and_then(|value| value.as_array_mut())
        {
            for row in rows {
                if row.get("id").and_then(|value| value.as_str()) == Some(id) {
                    row["initial"] = serde_json::json!(initial);
                }
            }
        }
    }

    /// A saved book: one search by one seat, whose die falls on 3, and again after a reload.
    fn play_editor_book(book: &model::Book) -> serde_json::Value {
        use serde_json::json;
        let shelf = seated::Folder::new();
        let id = shelf.publish(book).id;
        let document = shelf.file(&id)["procedures"].clone();
        let steps = &document["procedures"][0]["steps"];
        assert!(
            steps[0].get("against").is_none(),
            "the difficulty stays off the roll: {steps}"
        );
        let party = json!({"party": [{"id": "pc", "name": "Charles", "hp": 10}]});
        let mut table = shelf.open(&id, party, 3);
        table.dice(&[3]);
        let search = |table: &seated::Table| table.act("pc", "search", "editor-search");
        let held = |table: &seated::Table| json!({"light": table.holds("pc", "light"), "clue": table.holds("pc", "clue")});
        let played = search(&table);
        let outputs = table.outputs();
        let first = held(&table);
        table = table.reload();
        let kept = held(&table);
        let again = match search(&table) {
            Ok(_) => json!({"duplicate": held(&table) == kept && table.outputs() == outputs}),
            Err(why) => json!({"refused": why}),
        };
        json!({
            "mode": steps[0]["mode"],
            "steps": [steps[0]["op"], steps[1]["op"], steps[2]["op"]],
            "target": seated::row(&document["values"], "target")["initial"],
            "light_initial": seated::row(&document["resources"], "light")["initial"],
            "hit": outputs["success"],
            "total": outputs["total"],
            "rolled": played.is_ok(),
            "refused": played.err(),
            "light": first["light"],
            "clue": first["clue"],
            "reloaded": kept,
            "again": again,
        })
    }

    fn save_book(book: &model::Book) -> serde_json::Value {
        let saved = seated::save_twice(book);
        serde_json::json!({"book": saved, "compiled": seated::compiled(&saved)})
    }

    /// The status a book of an older family was saved with once it held an action.
    fn saved_with_its_older_status(rt: &mut Runtime<Studio>) {
        let id = rt.state.book.clone().expect("open copy");
        let books = &mut rt.state.books;
        let book = books.iter_mut().find(|book| book.id == id).expect("copy");
        book.runtime_status = "authored".into();
    }

    #[test]
    fn a_check_target_updates_the_odds_and_one_undo_restores_them() {
        let _older = crate::hold::older_games();
        use model::DesignTool;
        let mut rt = studio();
        rt.state.duplicate_ruleset("dicebound");
        saved_with_its_older_status(&mut rt);
        rt.state.show_design(DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-new-check");
        settle(&mut rt);
        click(&mut rt, "engine-step-0");
        settle(&mut rt);
        assert!(rt.find("check-odds").is_some());
        assert_eq!(rt.state.check_study.reading().percent, 40);
        assert!(!rt.state.check_study.dirty);
        click(&mut rt, "check-target");
        settle(&mut rt);
        assert_eq!(rt.state.check_study.reading().percent, 35);
        assert!(rt.state.check_study.reading().book.contains("35%"));
        assert!(rt.state.check_study.dirty);
        click(&mut rt, "check-book");
        settle(&mut rt);
        assert!(rt.find("check-book-text").is_some());
        click(&mut rt, "check-book-back");
        settle(&mut rt);
        assert!(rt.find("check-book-text").is_none());
        click(&mut rt, "check-undo");
        settle(&mut rt);
        let restored = rt.state.check_study.reading();
        assert_eq!(restored.percent, 40);
        assert!(restored.trace.contains("against 14"));
        assert!(!rt.state.check_study.dirty);
        assert!(rt.state.dirty, "the new check is still unsaved");
    }

    #[test]
    fn the_reaction_allowance_returns_to_the_same_step() {
        let _older = crate::hold::older_games();
        use model::DesignTool;
        let mut rt = studio();
        rt.state.duplicate_ruleset("dicebound");
        rt.state.show_design(DesignTool::Engine);
        crate::procedure_ui::show_group(&mut rt.state, "Combat");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-counter");
        settle(&mut rt);
        click(&mut rt, "engine-step-0");
        settle(&mut rt);
        click(&mut rt, "engine-tab-authority");
        settle(&mut rt);
        click(&mut rt, "engine-cost-reaction");
        settle(&mut rt);
        assert!(
            rt.find("definition-resources-reaction").is_some(),
            "the allowance is the balance the cost is paid from"
        );
        assert!(rt.find("engine-steps").is_none());
        click(&mut rt, "find-back");
        settle(&mut rt);
        assert!(rt.find("engine-procedure-counter").is_some());
        assert_eq!(
            rt.state
                .drafts
                .get("@engine.proc")
                .map(|edit| edit.text.as_str()),
            Some("counter")
        );
        assert_eq!(
            rt.state
                .drafts
                .get("@engine.step")
                .map(|edit| edit.text.as_str()),
            Some("0")
        );
    }

    #[test]
    fn an_open_branch_stays_open_after_the_check_is_undone() {
        let _older = crate::hold::older_games();
        use model::DesignTool;
        let mut rt = studio();
        rt.state.duplicate_ruleset("dicebound");
        saved_with_its_older_status(&mut rt);
        rt.state.show_design(DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-new-check");
        settle(&mut rt);
        click(&mut rt, "procedure-add-branch");
        settle(&mut rt);
        click(&mut rt, "engine-step-2");
        settle(&mut rt);
        assert!(
            rt.find("engine-branch-2-then-0").is_some(),
            "the nested step is visible"
        );
        click(&mut rt, "engine-step-0");
        settle(&mut rt);
        click(&mut rt, "check-target");
        settle(&mut rt);
        assert_eq!(rt.state.check_study.reading().percent, 35);
        click(&mut rt, "check-undo");
        settle(&mut rt);
        assert_eq!(rt.state.check_study.reading().percent, 40);
        assert!(
            rt.find("engine-branch-2-then-0").is_some(),
            "undo does not close the branch"
        );
    }

    #[test]
    fn the_counters_settlement_names_the_same_step_from_both_sides() {
        let _older = crate::hold::older_games();
        use model::DesignTool;
        let mut rt = studio();
        rt.state.duplicate_ruleset("dicebound");
        rt.state.show_design(DesignTool::Engine);
        crate::procedure_ui::show_group(&mut rt.state, "Combat");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-counter");
        settle(&mut rt);
        click(&mut rt, "engine-tab-connections");
        settle(&mut rt);
        assert!(
            rt.find("engine-settle-gate-4").is_some(),
            "the roll settles through the gate"
        );
        click(&mut rt, "engine-settle-gate-4");
        settle(&mut rt);
        assert_eq!(
            rt.state
                .drafts
                .get("@engine.proc")
                .map(|edit| edit.text.as_str()),
            Some("gate")
        );
        assert!(
            rt.find("engine-settled-by-counter-4").is_some(),
            "the gate names the counter's roll"
        );
        click(&mut rt, "engine-settled-by-counter-4");
        settle(&mut rt);
        assert_eq!(
            rt.state
                .drafts
                .get("@engine.proc")
                .map(|edit| edit.text.as_str()),
            Some("counter")
        );
        assert_eq!(
            rt.state
                .drafts
                .get("@engine.step")
                .map(|edit| edit.text.as_str()),
            Some("4")
        );
        assert!(rt.find("engine-step-4").is_some());
        rt.state
            .drafts
            .insert("@engine.label".into(), rune::TextEdit::new("Reply"));
        click(&mut rt, "procedure-rename");
        settle(&mut rt);
        let doc = rt.state.mechanic("procedures").expect("procedures");
        let counter = doc["procedures"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == "counter"))
            .expect("counter");
        assert_eq!(counter["id"], "counter");
        assert_eq!(counter["label"], "Reply");
        rt.state
            .drafts
            .insert("@engine.label".into(), rune::TextEdit::new("   "));
        click(&mut rt, "procedure-rename");
        settle(&mut rt);
        let doc = rt.state.mechanic("procedures").expect("procedures");
        let counter = doc["procedures"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == "counter"))
            .expect("counter");
        assert_eq!(
            counter["label"], "Reply",
            "a blank name does not replace the rule"
        );
        click(&mut rt, "engine-tab-connections");
        settle(&mut rt);
        click(&mut rt, "engine-settle-gate-4");
        settle(&mut rt);
        assert!(
            rt.find("engine-settled-by-counter-4").is_some(),
            "the link follows the id, not the name"
        );
    }

    #[test]
    fn the_pool_fixture_keeps_its_record_when_a_face_is_edited() {
        let _older = crate::hold::older_games();
        use model::DesignTool;
        let mut rt = studio();
        rt.state.duplicate_ruleset("dicebound");
        rt.state.show_design(DesignTool::Overview);
        rt.invalidate();
        settle(&mut rt);
        rt.state.show_design(model::DesignTool::Engine);
        crate::procedure_ui::show_group(&mut rt.state, "Rounds and resolution");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-open_pool");
        settle(&mut rt);
        click(&mut rt, "engine-tab-preview");
        settle(&mut rt);
        click(&mut rt, "pool-fixture-open");
        settle(&mut rt);
        assert!(rt.find("pool-recorded-label").is_some());
        assert!(
            rt.find("pool-recorded-in-brawn-3").is_some(),
            "the sample inputs"
        );
        assert!(
            rt.find("pool-recorded-out-brawn-3").is_some(),
            "the sample outputs"
        );
        assert!(rt.find("pool-recorded-out-vision-2").is_some());
        assert!(rt.find("pool-draft-label").is_none());
        click(&mut rt, "pool-edit-face");
        settle(&mut rt);
        assert!(rt.find("pool-face-2").is_some());
        click(&mut rt, "pool-run");
        settle(&mut rt);
        assert!(
            rt.find("pool-recorded-out-brawn-3").is_some(),
            "the recorded result stays"
        );
        assert!(rt.find("pool-recorded-in-brawn-3").is_some());
        assert!(
            rt.find("pool-draft-label").is_some(),
            "the new run is labelled Draft"
        );
        assert!(rt.find("pool-draft-in-brawn-2").is_some());
        assert!(rt.find("pool-draft-out-brawn-2").is_some());
        assert!(rt.find("pool-draft-out-brawn-3").is_none());
    }

    #[test]
    fn a_renamed_reordered_rule_keeps_its_source_and_a_new_setting_is_stale() {
        let _older = crate::hold::older_games();
        use model::DesignTool;
        let mut rt = studio();
        rt.state.duplicate_ruleset("dicebound");
        rt.state.show_design(DesignTool::Overview);
        rt.invalidate();
        settle(&mut rt);
        rt.state.show_design(model::DesignTool::Engine);
        crate::procedure_ui::show_group(&mut rt.state, "Rounds and resolution");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "procedure-open_pool");
        settle(&mut rt);
        click(&mut rt, "engine-tab-connections");
        settle(&mut rt);
        click(&mut rt, "engine-source-read");
        settle(&mut rt);
        assert!(rt.find("engine-source-id-open_pool").is_some());
        assert!(rt.find("engine-source-fresh").is_some());
        assert!(rt.find("engine-source-line").is_none());
        let hit = rt.state.source_hit.clone().expect("a source");
        assert_eq!(hit.path, "procedures.open_pool");
        assert!(!hit.path.starts_with('/'));
        assert!(!hit.path.contains("Users"));
        let index = hit.index;
        rt.state
            .drafts
            .insert("@engine.label".into(), rune::TextEdit::new("The pool"));
        click(&mut rt, "procedure-rename");
        settle(&mut rt);
        click(&mut rt, "engine-tab-steps");
        settle(&mut rt);
        click(&mut rt, &format!("engine-step-{index}"));
        settle(&mut rt);
        click(&mut rt, "procedure-move-up");
        settle(&mut rt);
        rt.state
            .set_mechanic("reactions_per_round", serde_json::json!(2));
        rt.state.draft_mut("@engine.tab").text = "sources".into();
        rt.invalidate();
        settle(&mut rt);
        assert!(
            rt.find("engine-procedure-open_pool").is_some(),
            "the rule stays open"
        );
        click(&mut rt, "engine-source-read");
        settle(&mut rt);
        let again = rt.state.source_hit.clone().expect("the same source");
        assert_eq!(again.id, "open_pool");
        assert_eq!(again.identity, hit.identity);
        assert_eq!(again.index, index - 1);
        assert!(again.stale);
        assert!(rt.find("engine-source-stale").is_some());
        assert!(rt.find("engine-source-fresh").is_none());
        assert!(rt.find("engine-source-line").is_none());
        let doc = rt.state.mechanic("procedures").expect("procedures");
        let label = doc["procedures"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == "open_pool"))
            .and_then(|row| row["label"].as_str());
        assert_eq!(label, Some("The pool"));
    }

    #[test]
    fn building_a_ruleset_has_an_order_and_says_where_you_are() {
        let mut rt = studio();
        rt.state.duplicate_ruleset("dicebound");
        // The build guide is on Review: the sidebar is the only list of tools.
        scroll_sidebar(&mut rt, "nav-design-review");
        click(&mut rt, "nav-design-review");
        settle(&mut rt);
        let steps: Vec<_> = rt
            .state
            .build_steps()
            .iter()
            .map(|step| step.title)
            .collect();
        assert_eq!(
            steps,
            [
                "How it rolls",
                "The table",
                "Characters",
                "The world",
                "The kit",
                "The book"
            ]
        );
        for index in 0..6 {
            assert!(
                rt.find(&format!("build-step-{index}")).is_some(),
                "step {index} is not in the rail"
            );
        }
        click(&mut rt, "build-step-3");
        settle(&mut rt);
        assert_eq!(rt.state.design_tool(), Some(model::DesignTool::World));
        rt.state.show_rules_review();
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "build-step-2");
        settle(&mut rt);
        assert_eq!(rt.state.design_tool(), Some(model::DesignTool::Characters));
        rt.state.show_rules_review();
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "build-step-5");
        settle(&mut rt);
        assert_eq!(rt.state.design_tool(), Some(model::DesignTool::Book));
    }

    #[test]
    fn the_authoring_rail_lists_twelve_destinations_and_book_undoes_a_decision() {
        use model::DesignTool;
        let mut rt = studio();
        click(&mut rt, "nav-my-rules");
        click(&mut rt, "book-dicebound");
        for tool in DesignTool::ORDER {
            assert!(
                rt.find(tool.key()).is_some(),
                "sidebar lacks {}",
                tool.label()
            );
        }
        click(&mut rt, "nav-design-gm");
        assert_eq!(rt.state.design_tool(), Some(DesignTool::GmDesk));
        assert!(rt.find("gm-desk-page").is_some());
        rt.state.duplicate_ruleset("dicebound");
        rt.invalidate();
        settle(&mut rt);
        assert_eq!(rt.state.design_tool(), Some(DesignTool::Book));
        click(&mut rt, "book-tab-authority");
        settle(&mut rt);
        assert_eq!(rt.state.book_page(), "authority");
        click(&mut rt, "book-add-decision");
        settle(&mut rt);
        let decisions = |rt: &Runtime<Studio>| {
            rt.state
                .open_book_doc()
                .unwrap()
                .chapters
                .iter()
                .flat_map(|chapter| &chapter.entries)
                .filter(|entry| entry.details.authority == "decision")
                .count()
        };
        assert_eq!(decisions(&rt), 1);
        assert_eq!(rt.state.selected_rule_entry().unwrap().details.job, "gm");
        click(&mut rt, "book-decision-role-player");
        settle(&mut rt);
        assert_eq!(
            rt.state.selected_rule_entry().unwrap().details.job,
            "player"
        );
        click(&mut rt, "toolbar-undo");
        settle(&mut rt);
        assert_eq!(rt.state.selected_rule_entry().unwrap().details.job, "gm");
        click(&mut rt, "toolbar-undo");
        settle(&mut rt);
        assert_eq!(decisions(&rt), 0);
        click(&mut rt, "toolbar-redo");
        settle(&mut rt);
        assert_eq!(decisions(&rt), 1);
    }

    #[test]
    fn the_book_says_which_entries_are_the_engine_and_which_are_written() {
        let mut rt = studio();
        rt.state.duplicate_ruleset("dicebound");
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "chapter-sheet");
        settle(&mut rt);
        assert!(
            rt.find("chapter-open-engine").is_some(),
            "the chapter does not explain its engine entries"
        );
        click(&mut rt, "chapter-play");
        settle(&mut rt);
        assert!(
            rt.find("chapter-open-engine").is_none(),
            "a written chapter shouldn't carry the engine note"
        );
    }

    #[test]
    fn table_settings_tabs_are_labelled_buttons() {
        let mut rt = studio();
        rt.state.duplicate_ruleset("dicebound");
        click(&mut rt, "nav-design-table");
        settle(&mut rt);
        for tab in [
            "Cover",
            "Tabs",
            "Dice",
            "Mechanics",
            "Waiting",
            "Characters",
        ] {
            click(&mut rt, &format!("settings-tab-{tab}"));
            settle(&mut rt);
            assert_eq!(
                rt.state
                    .drafts
                    .get("@screens.settings_tab")
                    .map(|e| e.text.as_str()),
                Some(tab)
            );
        }
    }

    #[test]
    fn kit_templates_that_share_a_name_are_told_apart() {
        let mut rt = studio();
        rt.state.duplicate_ruleset("dicebound");
        click(&mut rt, "nav-design-kit");
        settle(&mut rt);
        let book = rt.state.open_book_doc().unwrap();
        let twins: Vec<_> = book
            .kit
            .table("items")
            .iter()
            .filter(|(_, row)| row["name"] == "Chapel Gate Key")
            .map(|(id, _)| id.clone())
            .collect();
        assert!(twins.len() > 1, "fixture lost its duplicate names");
        for id in twins {
            assert!(rt.find(&format!("card-tpl-items-{id}")).is_some());
        }
        rt.state.open_kit_kind("puzzles");
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("kit-add-first").is_some(),
            "an empty library says how to start it"
        );
    }

    #[test]
    fn decipher_on_a_copy_keeps_the_card_the_procedure_and_the_override_apart() {
        let _older = crate::hold::older_games();
        let mut rt = studio();
        // This older book held an action of its own beside the abilities on its cards.
        let cards = crate::rules_catalog::kit_before_steps("dicebound").unwrap();
        let books = &mut rt.state.books;
        books
            .iter_mut()
            .find(|book| book.id == "dicebound")
            .unwrap()
            .kit = cards;
        rt.state.duplicate_ruleset("dicebound");
        click(&mut rt, "nav-design-kit");
        settle(&mut rt);
        assert!(rt.find("card-tpl-items-lantern").is_some());
        assert!(rt.find("card-tpl-items-dock-lantern").is_some());
        click(&mut rt, "card-tpl-items-lantern");
        settle(&mut rt);
        let before = rt
            .state
            .scenarios
            .iter()
            .find(|scene| scene.id == "minster-requiem")
            .and_then(|scene| scene.items.iter().find(|item| item.id == "lantern"))
            .map(|item| item.abilities.clone())
            .expect("slipway lantern");
        for key in [
            "kit-template-lantern",
            "kit-card-preview",
            "kit-face-label-decipher",
            "kit-face-dc-12",
            "kit-exec-decipher",
            "kit-rule-dc-12",
            "kit-open-procedure",
            "kit-link-hands",
            "kit-link-payment",
            "kit-cost-Vision-1",
            "kit-link-outcome",
            "kit-effect-success-journal",
            "kit-effect-success-learn-sigil-true",
            "kit-effect-success-sanity-1",
            "kit-effect-partial-journal",
            "kit-effect-fail-sanity-down",
            "kit-link-light",
            "kit-light-2",
            "kit-test-default",
            "kit-test-dc-12",
            "kit-partial-3",
            "kit-scenario-override",
            "kit-placed-the-dock-lantern",
            "kit-override-dc-12",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        rt.state.set_kit_ability_field(0, "label", "Read the mark");
        rt.state.set_kit_ability_field(0, "check_dc", "14");
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("kit-face-label-read-the-mark").is_some());
        assert!(rt.find("kit-face-label-decipher").is_none());
        assert!(
            rt.find("kit-exec-decipher").is_some(),
            "the label renamed the ability"
        );
        assert!(rt.find("kit-face-dc-14").is_some());
        assert!(rt.find("kit-rule-dc-14").is_some());
        assert!(rt.find("kit-test-dc-14").is_some());
        assert!(rt.find("kit-test-dc-12").is_none());
        assert!(
            rt.find("kit-override-dc-12").is_some(),
            "the scenario copy followed the template"
        );
        let ability = rt
            .state
            .open_book_doc()
            .unwrap()
            .kit
            .table("items")
            .get("lantern")
            .unwrap()["abilities"][0]
            .clone();
        assert_eq!(ability["name"], "decipher");
        assert_eq!(ability["label"], "Read the mark");
        assert_eq!(ability["check"]["dc"], 14);
        let after = rt
            .state
            .scenarios
            .iter()
            .find(|scene| scene.id == "minster-requiem")
            .and_then(|scene| scene.items.iter().find(|item| item.id == "lantern"))
            .map(|item| item.abilities.clone())
            .unwrap();
        assert_eq!(after, before);
        click(&mut rt, "kit-open-procedure");
        settle(&mut rt);
        assert!(rt.find("engine-procedure-gate").is_some());
        click(&mut rt, "find-back");
        settle(&mut rt);
        assert!(rt.find("kit-template-lantern").is_some());
        assert!(rt.find("kit-exec-decipher").is_some());
        assert!(rt.find("kit-override-dc-12").is_some());
        click(&mut rt, "kit-open-face");
        settle(&mut rt);
        click(&mut rt, "card-slot-pick-abilities");
        rt.state.set_card_slot_label("Plays");
        rt.invalidate();
        rt.frame(0.0);
        let slot = rt
            .state
            .open_book_doc()
            .unwrap()
            .kit
            .face_for("items")
            .unwrap()
            .slots
            .iter()
            .find(|slot| slot.id == "abilities")
            .unwrap();
        assert_eq!(slot.label, "Plays");
        assert_eq!(slot.bind, "abilities");
        assert!(rt.find("card-slot-label-plays").is_some());
        click(&mut rt, "kit-face-back");
        settle(&mut rt);
        assert!(rt.find("kit-template-lantern").is_some());
        click(&mut rt, "card-tpl-items-dock-lantern");
        settle(&mut rt);
        assert!(rt.find("kit-template-dock-lantern").is_some());
        assert!(rt.find("kit-template-lantern").is_none());
        assert!(rt.find("kit-exec-decipher").is_some());
        assert!(rt.find("kit-effect-success-learn-sigil-true").is_none());
        assert!(rt.find("kit-effect-partial-none").is_some());
        assert!(rt.find("kit-placed-the-dock-lantern").is_none());
        assert!(rt.find("kit-override-none").is_some());
    }

    #[test]
    fn kit_entries_edit_with_typed_controls() {
        use model::Selection;
        let mut rt = studio();
        rt.state.books_before_steps();
        rt.state.duplicate_ruleset("dicebound");
        click(&mut rt, "nav-design-kit");
        let pick = |rt: &mut Runtime<Studio>, kind: &str, id: &str| {
            rt.state.open_kit_kind(kind);
            rt.state.selection = Selection::KitEntry {
                kind: kind.into(),
                id: id.into(),
            };
            rt.state.load_fields();
            rt.invalidate();
            rt.frame(0.0);
        };
        pick(&mut rt, "items", "knife");
        for key in [
            "kit-pick-kind",
            "kit:light",
            "kit:ab.0.check_dc",
            "kit-pick-ab.0.status",
            "kit-sides-ab.0.damage",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        for key in [
            "kit-area-effect",
            "kit-field-effect",
            "kit-area-ab.0.extra_effect",
            "kit-field-ab.0.cost",
        ] {
            assert!(rt.find(key).is_none(), "{key} is still a free-text box");
        }
        pick(&mut rt, "enemies", "writhing-mass");
        for key in [
            "kit:hp",
            "kit:ac",
            "kit:to_hit",
            "kit-sides-damage",
            "kit-pairadd-er.vuln",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        assert!(rt.find("kit-area-er.resist").is_none());
    }

    /// Renders the builder screens to PNGs for a look. `cargo test shoot_builder -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_builder_screens() {
        use model::Selection;
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let gpu = Gpu::headless();
        let (w, h) = (2800u32, 4400u32);
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(Studio::sample(), view, (1400.0, 2200.0), env);
        rt.frame(0.0);
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let target = Offscreen::new(&gpu.device, w, h);
        let mut shoot = |rt: &mut Runtime<Studio>, name: &str| {
            for _ in 0..90 {
                rt.frame(1.0 / 60.0);
            }
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, rt);
            let rgba = target.read(&gpu.device);
            rune::render::write_png(
                std::path::Path::new(&format!("/tmp/shots/{name}.png")),
                w,
                h,
                &rgba,
            )
            .expect("png");
        };
        rt.state.duplicate_ruleset("dicebound");
        click(&mut rt, "nav-design-world");
        shoot(&mut rt, "world");
        click(&mut rt, "nav-design-kit");
        rt.state.open_kit_kind("items");
        rt.state.selection = Selection::KitEntry {
            kind: "items".into(),
            id: "knife".into(),
        };
        rt.state.load_fields();
        rt.invalidate();
        shoot(&mut rt, "kit-item");
        rt.state.open_kit_kind("enemies");
        rt.state.selection = Selection::KitEntry {
            kind: "enemies".into(),
            id: "writhing-mass".into(),
        };
        rt.state.load_fields();
        rt.invalidate();
        shoot(&mut rt, "kit-enemy");
        click(&mut rt, "nav-design-table");
        shoot(&mut rt, "table");
    }

    /// Every page reached from the navigation, at a laptop's size, for looking at how the
    /// pages sit together. `cargo test shoot_platform_tour -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_platform_tour() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let dir = std::env::var("ENEDI_TOUR_DIR").unwrap_or_else(|_| "/tmp/tour".into());
        std::fs::create_dir_all(&dir).expect("tour folder");
        let gpu = Gpu::headless();
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(Studio::sample(), view, (1440.0, 900.0), env);
        // The shipped faces, as `main` loads them. Without them every label is a stand-in.
        for font in [
            &include_bytes!("../assets/fonts/IMFeENrm28P.ttf")[..],
            include_bytes!("../assets/fonts/IMFeENsc28P.ttf"),
            include_bytes!("../assets/fonts/Alegreya-Regular.ttf"),
            include_bytes!("../assets/fonts/Alegreya-Medium.ttf"),
        ] {
            rt.add_font(font.to_vec());
        }
        rt.set_font_families("Alegreya", "ui-monospace");
        // A Mac window keeps room for its three buttons. ENEDI_TOUR_FULL draws full screen.
        if std::env::var("ENEDI_TOUR_FULL").is_err() {
            rt.set_titlebar_inset(CHROME.titlebar_inset());
        }
        rt.frame(0.0);
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let target = Offscreen::new(&gpu.device, 2880, 1800);
        let mut n = 0;
        let mut shoot = |rt: &mut Runtime<Studio>, name: &str| {
            rt.invalidate();
            // Long enough for panes to slide and settle.
            for _ in 0..20 {
                rt.frame(1.0 / 30.0);
            }
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, rt);
            let rgba = target.read(&gpu.device);
            n += 1;
            let path = format!("{dir}/{n:02}-{name}.png");
            rune::render::write_png(std::path::Path::new(&path), 2880, 1800, &rgba).expect("png");
        };
        rt.state.show_news();
        shoot(&mut rt, "news");
        rt.state.show_play();
        shoot(&mut rt, "play");
        rt.state.show_exchange();
        shoot(&mut rt, "shop");
        rt.state.show_library();
        shoot(&mut rt, "shop-scenarios");
        rt.state.show_rules();
        shoot(&mut rt, "shop-rules");
        rt.state.show_shop(model::ShopSection::Assets);
        shoot(&mut rt, "shop-assets");
        rt.state.show_custom();
        shoot(&mut rt, "scenarios");
        rt.state.open_board();
        shoot(&mut rt, "board");
        rt.state.show_my_rules();
        shoot(&mut rt, "rules");
        rt.state.show_assets(true, model::AssetKind::Shelf);
        shoot(&mut rt, "assets");
        rt.state.show_pack_import();
        shoot(&mut rt, "pack-import");
        rt.state.show_account();
        shoot(&mut rt, "account");
        rt.state.show_my_rules();
        rt.state.ask_new_ruleset();
        shoot(&mut rt, "new-ruleset");
        rt.state.duplicate_ruleset("dicebound");
        for tool in model::DesignTool::ORDER {
            rt.state.show_design(tool);
            shoot(&mut rt, &format!("edit-{}", tool.key()));
        }
        rt.state.open_named_procedure("counter");
        shoot(&mut rt, "procedure");
    }

    /// The frame in a small window, a laptop's and a phone's.
    /// `cargo test shoot_frame_sizes -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_frame_sizes() {
        for (name, width, height) in [
            ("small", 1024, 700),
            ("laptop", 1440, 900),
            ("phone", 390, 844),
        ] {
            for page in ["shelf", "question", "engine", "book"] {
                let env = Env {
                    system_dark: true,
                    scale: 1.0,
                };
                let size = (width as f32, height as f32);
                let mut rt = Runtime::new(Studio::sample(), view, size, env);
                rt.frame(0.0);
                match page {
                    "shelf" => rt.state.show_my_rules(),
                    "question" => rt.state.ask_new_ruleset(),
                    _ => {
                        rt.state.duplicate_ruleset("dicebound");
                        rt.state.show_design(if page == "engine" {
                            model::DesignTool::Engine
                        } else {
                            model::DesignTool::Book
                        });
                    }
                }
                rt.invalidate();
                settle(&mut rt);
                paint_studio(
                    &mut rt,
                    width,
                    height,
                    &format!("/tmp/enedi-frame-{name}-{page}.png"),
                );
            }
        }
    }

    /// Every ruleset-nav page on Dicebound, for comparing with the studio map.
    /// `cargo test shoot_ruleset_nav -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_ruleset_nav() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let gpu = Gpu::headless();
        let (w, h) = (2560u32, 1600u32);
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(Studio::sample(), view, (1280.0, 800.0), env);
        rt.frame(0.0);
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let target = Offscreen::new(&gpu.device, w, h);
        std::fs::create_dir_all("/tmp/nav").ok();
        let mut n = 0;
        let mut shoot = |rt: &mut Runtime<Studio>, name: &str| {
            for _ in 0..90 {
                rt.frame(1.0 / 60.0);
            }
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, rt);
            let rgba = target.read(&gpu.device);
            n += 1;
            rune::render::write_png(
                std::path::Path::new(&format!("/tmp/nav/{n:02}-{name}.png")),
                w,
                h,
                &rgba,
            )
            .expect("png");
        };
        rt.state.show_design(model::DesignTool::Overview);
        rt.state.open_rules_book("dicebound");
        rt.invalidate();
        shoot(&mut rt, "overview");
        for (tool, name) in [
            (model::DesignTool::Engine, "engine"),
            (model::DesignTool::Values, "values"),
            (model::DesignTool::Scenario, "scenario"),
            (model::DesignTool::Review, "review"),
            (model::DesignTool::Characters, "characters"),
            (model::DesignTool::Kit, "kit"),
            (model::DesignTool::World, "world"),
        ] {
            rt.state.show_design(tool);
            rt.invalidate();
            shoot(&mut rt, name);
            if name == "engine" {
                rt.state.open_named_procedure("counter");
                rt.invalidate();
                shoot(&mut rt, "procedure");
            }
        }
    }

    /// Quorum Engine editor with the Move name field. `cargo test shoot_quorum_move_name -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_quorum_move_name() {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(Studio::sample(), view, (1400.0, 1600.0), env);
        rt.frame(0.0);
        rt.state.show_my_rules();
        rt.state.draft_name = rune::TextEdit::new("Rename Quorum");
        rt.state.write_ruleset();
        rt.state.show_design(model::DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        rt.state.start_engine_named(model::EngineSpec::QUORUM);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "quorum-choose-propose");
        settle(&mut rt);
        std::fs::create_dir_all("/tmp/engine").ok();
        paint_studio(&mut rt, 2800, 3200, "/tmp/engine/quorum-move-name.png");
        click(&mut rt, "quorum-move-id");
        press(&mut rt, rune::Key::End);
        for _ in 0..16 {
            press(&mut rt, rune::Key::Backspace);
        }
        type_into(&mut rt, "lodge");
        click(&mut rt, "quorum-choose-cite");
        settle(&mut rt);
        click(&mut rt, "quorum-choose-lodge");
        settle(&mut rt);
        paint_studio(&mut rt, 2800, 3200, "/tmp/engine/quorum-move-renamed.png");
        click(&mut rt, "quorum-move-id");
        press(&mut rt, rune::Key::End);
        for _ in 0..16 {
            press(&mut rt, rune::Key::Backspace);
        }
        type_into(&mut rt, "Lodge Move");
        rt.state.check();
        rt.invalidate();
        settle(&mut rt);
        paint_studio(&mut rt, 2800, 3200, "/tmp/engine/quorum-move-invalid.png");

        rt.state.surface = model::Surface::Desk;
        rt.state.table_state = Some(serde_json::json!({
            "status":"active",
            "pc":{"role":"Archivist","attention":2,"refresh_attention":3},
            "system":{"id":"quorum","family":"quorum","sheet":"quorum","hands":true,
                "rail":{"play":"Frame","you":"Role","pack":"Ledger","hands":"Pulse"},
                "layout":{"player":{"play":["actions"],"hero":["sheet"],"pack":["pack"],"hands":["hands"]}}},
            "quorum":{"frame":[{"id":"w1","text":"Protect the signal","cites":["f1"]}],
                 "ledger":[{"id":"f1","text":"The beacon is active"}],"cache_remaining":1,
                 "offers":[
                    {"id":"lodge","op":"insert_warrant"},
                    {"id":"contest","op":"open_challenge"},
                    {"id":"ground","op":"add_cites"},
                    {"id":"rewrite","op":"amend_warrant"},
                    {"id":"fetch","op":"reveal_fact"},
                    {"id":"bind","op":"seal_frame"},
                    {"id":"hold","op":"wait"}
                 ],
                 "desk":{"frame_label":"Frame","ledger_label":"Ledger",
                    "frame_summary":"Frame: 1 warrant","ledger_summary":"Ledger: 1 fact",
                    "frame_count":1,"ledger_count":1,"visible":true}}
        }));
        rt.invalidate();
        settle(&mut rt);
        paint_studio(&mut rt, 2800, 3200, "/tmp/engine/quorum-desk-renamed.png");

        rt.state.table_state = Some(serde_json::json!({
            "status":"active",
            "pc":{"role":"Archivist","attention":2,"refresh_attention":3},
            "system":{"id":"quorum","family":"quorum","sheet":"quorum","hands":true,
                "rail":{"play":"Frame","you":"Role","pack":"Ledger","hands":"Pulse"},
                "layout":{"player":{"play":["actions"],"hero":["sheet"],"pack":["pack"],"hands":["hands"]}}},
            "quorum":{"frame":[{"id":"w1","text":"Protect the signal","cites":["f1"]}],
                 "ledger":[{"id":"f1","text":"The beacon is active"}],"cache_remaining":1,
                 "desk":{"frame_label":"Frame","ledger_label":"Ledger",
                    "frame_summary":"Frame: 1 warrant","ledger_summary":"Ledger: 1 fact",
                    "frame_count":1,"ledger_count":1,"visible":true}}
        }));
        rt.invalidate();
        settle(&mut rt);
        paint_studio(&mut rt, 2800, 3200, "/tmp/engine/quorum-desk-revise.png");
    }

    /// The Engine page for a few families, tall. `cargo test shoot_engine_values -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_engine_values() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let gpu = Gpu::headless();
        let (w, h) = (2800u32, 4400u32);
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(Studio::sample(), view, (1400.0, 2200.0), env);
        rt.frame(0.0);
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let target = Offscreen::new(&gpu.device, w, h);
        std::fs::create_dir_all("/tmp/engine").ok();
        for name in [
            "Dicebound",
            "Call of Cthulhu",
            "Ember-Lite",
            "Forged in the Dark",
            "GURPS",
        ] {
            let Some(id) = rt
                .state
                .books
                .iter()
                .find(|b| b.name == name)
                .map(|b| b.id.clone())
            else {
                continue;
            };
            rt.state.duplicate_ruleset(&id);
            rt.invalidate();
            click(&mut rt, "nav-design-engine");
            for _ in 0..90 {
                rt.frame(1.0 / 60.0);
            }
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
            let rgba = target.read(&gpu.device);
            rune::render::write_png(
                std::path::Path::new(&format!("/tmp/engine/{}.png", id)),
                w,
                h,
                &rgba,
            )
            .expect("png");
        }
    }

    /// Every Rules page, for a hand review. `cargo test shoot_every_rules -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_every_rules_page() {
        use model::Selection;
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let gpu = Gpu::headless();
        let (w, h) = (2800u32, 2000u32);
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(Studio::sample(), view, (1400.0, 1000.0), env);
        rt.frame(0.0);
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let target = Offscreen::new(&gpu.device, w, h);
        let mut n = 0;
        let mut shoot = |rt: &mut Runtime<Studio>, name: &str| {
            for _ in 0..90 {
                rt.frame(1.0 / 60.0);
            }
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, rt);
            let rgba = target.read(&gpu.device);
            n += 1;
            rune::render::write_png(
                std::path::Path::new(&format!("/tmp/rules/{n:02}-{name}.png")),
                w,
                h,
                &rgba,
            )
            .expect("png");
        };
        settle(&mut rt);
        click(&mut rt, "nav-my-rules");
        shoot(&mut rt, "shelf");
        rt.state.duplicate_ruleset("dicebound");
        rt.invalidate();
        shoot(&mut rt, "book-cover");
        let chapters: Vec<String> = rt
            .state
            .open_book_doc()
            .unwrap()
            .chapters
            .iter()
            .map(|c| c.id.clone())
            .collect();
        for id in chapters {
            rt.state.open_chapter(&id);
            let first = rt.state.open_book_doc().and_then(|b| {
                b.chapters
                    .iter()
                    .find(|c| c.id == id)
                    .and_then(|c| c.entries.first().map(|e| e.id.clone()))
            });
            if let (Some(book), Some(entry)) = (rt.state.book.clone(), first) {
                rt.state.selection = Selection::Entry {
                    book,
                    chapter: id.clone(),
                    id: entry,
                };
                rt.state.load_fields();
            }
            rt.invalidate();
            shoot(&mut rt, &format!("chapter-{id}"));
        }
        click(&mut rt, "nav-design-table");
        shoot(&mut rt, "table-designer");
        for tab in [
            "Cover",
            "Tabs",
            "Dice",
            "Mechanics",
            "Waiting",
            "Characters",
        ] {
            rt.state
                .drafts
                .insert("@screens.settings_tab".into(), rune::TextEdit::new(tab));
            rt.invalidate();
            shoot(&mut rt, &format!("table-{tab}"));
        }
        click(&mut rt, "nav-design-kit");
        for kind in ["items", "npcs", "enemies", "puzzles", "tokens"] {
            rt.state.open_kit_kind(kind);
            rt.invalidate();
            shoot(&mut rt, &format!("kit-{kind}"));
        }
        click(&mut rt, "nav-design-engine");
        shoot(&mut rt, "engine");
        click(&mut rt, "nav-design-world");
        shoot(&mut rt, "world");
    }

    #[test]
    fn home_sets_a_solo_table_with_the_ai_gm() {
        let mut rt = studio();
        assert_eq!(rt.state.surface, model::Surface::Play);
        assert_eq!(rt.state.table.company, Some(model::Company::Solo));
        assert_eq!(rt.state.table.guide, model::Guide::Ai);
        rt.state.hold.scenarios.clear();
        rt.invalidate();
        rt.frame(0.0);
        click(&mut rt, "play-card-ember-hollow");
        // Solo refuses a Human GM — the control is visible, the pick is ignored.
        click(&mut rt, "table-guide/segment1");
        assert_eq!(rt.state.table.guide, model::Guide::Ai);
        assert!(rt.state.status.contains("AI GM"), "{}", rt.state.status);
        click(&mut rt, "set-table");
        assert!(rt.state.status.contains("Solo"), "{}", rt.state.status);
        assert!(rt.state.status.contains("AI GM"), "{}", rt.state.status);
    }

    #[test]
    fn the_shop_sends_a_scenario_to_play_to_start() {
        let mut rt = studio();
        if let Some(scene) = rt
            .state
            .scenarios
            .iter_mut()
            .find(|scene| scene.id == "minster-requiem")
        {
            scene.built_in = true;
        }
        rt.state.show_library();
        rt.invalidate();
        rt.frame(0.0);
        click(&mut rt, "scenario-minster-requiem");
        assert!(
            rt.find("play-solo").is_none(),
            "the shop does not start tables"
        );
        click(&mut rt, "shop-open-play");
        assert_eq!(rt.state.surface, model::Surface::Play);
        assert_eq!(rt.state.table.scenario.as_deref(), Some("minster-requiem"));
        click(&mut rt, "set-table");
        assert!(rt.state.status.contains("Bell"), "{}", rt.state.status);
        assert!(rt.state.status.contains("Solo"), "{}", rt.state.status);
    }

    #[test]
    fn the_shop_holds_store_work_and_play_holds_what_you_can_start() {
        let mut rt = studio();
        rt.state.hold.scenarios.clear();
        if let Some(scene) = rt
            .state
            .scenarios
            .iter_mut()
            .find(|scene| scene.id == "ember-hollow")
        {
            scene.built_in = true;
        }
        let custom = rt
            .state
            .scenarios
            .iter()
            .find(|scene| !scene.built_in && !scene.file.is_empty())
            .map(|scene| scene.id.clone())
            .expect("a custom scenario");
        let catalog = rt
            .state
            .scenarios
            .iter()
            .find(|scene| scene.built_in && !scene.file.is_empty())
            .map(|scene| scene.id.clone())
            .expect("a catalog scenario");
        rt.state.show_exchange();
        rt.state.show_shop(model::ShopSection::Rules);
        rt.frame(1.0 / 60.0);
        click(&mut rt, "shop-section/segment0");
        assert!(rt.find(&format!("scenario-{catalog}")).is_some());
        assert!(
            rt.find(&format!("scenario-{custom}")).is_none(),
            "your own work reaches the Shop only through review"
        );

        click(&mut rt, "scenario-vestry-lamp");
        click(&mut rt, "shop-buy-vestry-lamp");
        assert!(
            rt.find("scenario-vestry-lamp").is_some(),
            "a purchase stays on the shelf"
        );
        assert!(rt.find("shop-owned-vestry-lamp").is_some());
        assert!(
            rt.find("play-join").is_none(),
            "joining a table is not a shop item"
        );

        click(&mut rt, &format!("scenario-{catalog}"));
        click(&mut rt, "shop-open-play");
        assert_eq!(rt.state.surface, model::Surface::Play);
        assert_eq!(rt.state.table.scenario.as_deref(), Some(catalog.as_str()));
        assert!(rt.find(&format!("play-card-{custom}")).is_some());
        assert!(
            rt.find("play-card-vestry-lamp").is_none(),
            "previews cannot be started"
        );
        let join = rt.find("play-join").expect("join sits on Play");
        assert!(
            join.1 > 760.0 * 0.8,
            "join is pinned to the bottom of the shelf: {join:?}"
        );
        let setup = rt.find("play-setup").expect("setup panel");
        assert!(
            join.0 < setup.0,
            "join belongs to the shelf, not the scenario panel"
        );

        rt.state.show_library();
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.surface, model::Surface::Library);
        assert!(
            rt.find("play-join").is_none(),
            "Shop scenarios have no join"
        );
    }

    #[test]
    fn a_planned_price_can_be_typed_and_a_wrong_one_stops_the_submission() {
        let mut rt = studio();
        demo::submit(&mut rt.state);
        rt.invalidate();
        rt.frame(0.0);
        click(&mut rt, "submit-price");
        rt.paste("4.505");
        rt.frame(0.0);
        let draft = rt.state.platform.store.submit.as_mut().unwrap();
        assert_eq!(draft.price.text, "4.505");
        (
            draft.owns_rights,
            draft.credits_sources,
            draft.accepts_terms,
        ) = (true, true, true);
        rt.state.send_submission();
        let draft = rt.state.platform.store.submit.as_ref().unwrap();
        assert!(draft.error.contains("planned price"), "{}", draft.error);
        assert!(!draft.sending, "nothing was sent");
    }

    #[test]
    fn a_listing_shows_its_planned_price_in_the_buyers_currency_and_stays_free() {
        let mut rt = studio();
        demo::community(&mut rt.state);
        let line = |rt: &mut Runtime<Studio>| {
            rt.invalidate();
            rt.frame(0.0);
            assert!(rt.find("community-add").is_some(), "it can still be added");
            assert!(rt.find("community-price").is_some());
            {
                let listing = &rt.state.platform.store.listings[0];
                community::free_line(
                    &rt.state,
                    "The seller",
                    listing.price_minor,
                    &listing.price_currency,
                )
            }
        };
        rt.state.account.currency = "GBP".into();
        assert!(
            line(&mut rt).ends_with("plans to ask $4.50 USD later."),
            "with no rate, the seller's own price"
        );
        rt.state.platform.rates.seed(&[("USD", 1.0), ("GBP", 0.8)]);
        let shown = line(&mut rt);
        assert!(shown.starts_with("Free while"), "{shown}");
        assert!(shown.contains("about £3.60 GBP ($4.50 USD)"), "{shown}");
        rt.state.account.currency = "USD".into();
        assert!(line(&mut rt).ends_with("plans to ask $4.50 USD later."));
        rt.state.platform.store.listings[0].price_minor = 0;
        assert_eq!(line(&mut rt), "Free while the store is in early access.");
    }

    #[test]
    fn a_seller_picks_the_currency_of_the_price() {
        let mut rt = studio();
        rt.state.account.currency = "GBP".into();
        demo::submit(&mut rt.state);
        rt.invalidate();
        rt.frame(0.0);
        let code = |rt: &Runtime<Studio>| {
            let draft = rt.state.platform.store.submit.as_ref().unwrap();
            draft.currency.code
        };
        assert_eq!(code(&rt), "GBP", "it starts as the seller's own");
        click(&mut rt, "submit-currency-trigger");
        rt.frame(1.0);
        assert_eq!(rt.state.audio_menu, "submit-currency", "the list opens");
        click(&mut rt, "option1");
        rt.frame(1.0);
        assert_eq!(code(&rt), "EUR");
        assert!(rt.state.audio_menu.is_empty());
    }

    #[test]
    fn the_exchange_lists_and_adds_without_charging() {
        let mut rt = studio();
        rt.state.hold.scenarios.clear();
        click(&mut rt, "nav-custom");
        click(&mut rt, "submit-scenario-ember-hollow");
        assert!(
            rt.find("submit-sheet").is_some(),
            "selling opens the review submission sheet"
        );
        let draft = rt.state.platform.store.submit.as_ref().unwrap();
        assert!(
            !draft.credits().is_empty(),
            "credits carry over from the scenario: {:?}",
            draft.credits()
        );
        click(&mut rt, "submit-close");
        assert!(rt.find("submit-sheet").is_none());
        click(&mut rt, "open-exchange");
        assert_eq!(rt.state.surface, model::Surface::Library);
        click(&mut rt, "scenario-vestry-lamp");
        click(&mut rt, "shop-buy-vestry-lamp");
        assert!(
            rt.state
                .scenarios
                .iter()
                .any(|scene| scene.id == "vestry-lamp")
        );
        assert!(rt.state.status.contains("Added"), "{}", rt.state.status);
        click(&mut rt, "shop-section/segment1");
        click(&mut rt, "book-card-struggle");
        click(&mut rt, "shop-buy-card-struggle");
        assert!(
            rt.state
                .books
                .iter()
                .any(|book| book.id == "card-struggle" && !book.runs)
        );
    }

    #[test]
    fn choosing_library_art_sets_the_scenario_draft_and_does_not_write() {
        let before = scenario_disk();
        let mut rt = studio();
        rt.state.hold.scenarios.clear();
        click(&mut rt, "nav-custom");
        click(&mut rt, "custom-ember-hollow");
        click(&mut rt, "edit-scenario");
        assert!(
            matches!(rt.state.selection, model::Selection::Scenario(_)),
            "the open scenario is selected"
        );
        let first = crate::assets::on_machine(&rt.state.scenarios)
            .into_iter()
            .find(|file| file.art || file.portrait)
            .expect("a library image");
        let open_file = rt
            .state
            .open_scenario()
            .map(|scene| scene.file.clone())
            .expect("open scenario");
        // Foreign/library picks are copied beside the open scenario.
        let expected = format!("{open_file}|{}", first.name);
        let adopted = crate::audio::beside_kind(&open_file, "art").map(|dir| dir.join(&first.name));
        let already_shelved = adopted.as_ref().is_some_and(|path| path.is_file());
        click(&mut rt, "pick-art-trigger");
        assert_eq!(rt.state.audio_menu, "pick-art");
        click(&mut rt, "option1");
        let draft = rt
            .state
            .drafts
            .get("art")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        assert_eq!(draft, expected);
        assert_eq!(
            rt.state
                .open_scenario()
                .map(|scene| scene.art.clone())
                .unwrap_or_default(),
            expected
        );
        assert!(
            adopted.as_ref().is_some_and(|path| path.is_file()),
            "cover art is adopted into the open scenario .art shelf"
        );
        click(&mut rt, "save");
        assert!(
            rt.state.status.starts_with("Not written."),
            "{}",
            rt.state.status
        );
        if let Some(path) = adopted.as_ref().filter(|_| !already_shelved) {
            let _ = std::fs::remove_file(path);
            if let Some(dir) = path.parent() {
                let _ = std::fs::remove_dir(dir);
            }
        }
        assert_eq!(scenario_disk(), before);
    }

    /// Opens the desk on `state` with a new character in the builder.
    fn building(rt: &mut Runtime<Studio>, state: &str) {
        rt.set_wheel_glide(false);
        rt.state.surface = model::Surface::Desk;
        rt.state.desk_face = model::DeskFace::Player;
        rt.state.table_state = Some(serde_json::from_str(state).unwrap());
        chargen::sync(&mut rt.state);
        chargen::start_from_pick(&mut rt.state);
        rt.invalidate();
        settle(rt);
    }

    /// Scrolls the page under `x` until a menu's button is clear of the foot of the
    /// window, then presses it.
    fn open_menu(rt: &mut Runtime<Studio>, menu: &str, x: f32) {
        let trigger = format!("{menu}-trigger");
        for _ in 0..30 {
            let (_, y) = rt
                .find(&trigger)
                .unwrap_or_else(|| panic!("missing {trigger}"));
            if y < 660.0 {
                break;
            }
            rt.wheel(x, 420.0, -120.0);
            rt.frame(1.0 / 60.0);
        }
        click(rt, &trigger);
        settle(rt);
    }

    /// Presses a menu open and picks its nth option, both with the mouse.
    fn pick_by_mouse(rt: &mut Runtime<Studio>, menu: &str, option: usize) {
        open_menu(rt, menu, 500.0);
        let option = format!("option{option}");
        fully_inside(rt, &option, 1200.0, 760.0);
        let (x, y) = rt.find(&option).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
        assert!(rt.find(&option).is_none(), "{menu} stayed open");
    }

    #[test]
    fn a_new_character_picks_a_weapon_and_armour_by_mouse() {
        let mut rt = studio();
        building(&mut rt, include_str!("../assets/demo/chargen-ember.json"));
        click(&mut rt, "chargen-reset");
        settle(&mut rt);
        assert_eq!(rt.state.chargen.draft, serde_json::json!({}));
        pick_by_mouse(&mut rt, "chargen-weapon", 1);
        pick_by_mouse(&mut rt, "chargen-armour", 2);
        assert_eq!(rt.state.chargen.draft["weapon"], "Short sword");
        assert_eq!(rt.state.chargen.draft["armour"], "Mail");
    }

    #[test]
    fn the_builder_keeps_its_fields_apart_beside_an_open_sidebar() {
        let state = include_str!("../assets/demo/chargen-ember.json");
        for (width, height) in [(1200.0, 760.0), (1440.0, 900.0)] {
            for open in [false, true] {
                let env = Env {
                    system_dark: true,
                    scale: 1.0,
                };
                let mut rt = Runtime::new(Studio::sample(), view, (width, height), env);
                building(&mut rt, state);
                rt.state.inspector.set_open(open);
                rt.invalidate();
                settle(&mut rt);
                let rect = |key: &str| {
                    rt.presented(key)
                        .unwrap_or_else(|| panic!("missing {key}"))
                        .0
                };
                let form = rect("chargen-form");
                let right = form[0] + form[2];
                for key in [
                    "chargen-field-background",
                    "chargen-field-look",
                    "chargen-list-gear-0",
                    "chargen-rate-abilities.DEX",
                ] {
                    let [x, _, w, _] = rect(key);
                    assert!(w > 90.0 && x + w <= right, "{key} at {width}, {open}");
                }
                let (a, b) = (
                    rect("chargen-rate-abilities.STR"),
                    rect("chargen-rate-abilities.DEX"),
                );
                assert!(
                    b[1] >= a[1] + a[3] || b[0] >= a[0] + a[2] + 40.0,
                    "STR and DEX overlap at {width}, {open}: {a:?} {b:?}"
                );
            }
        }
    }

    #[test]
    fn the_gm_moves_someone_by_mouse() {
        let mut rt = studio();
        demo::gm_foe(&mut rt.state);
        rt.invalidate();
        settle(&mut rt);
        let id = rt.state.gm_world.as_ref().unwrap()["enemies"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["alive"].as_bool().unwrap_or(true))
            .and_then(|row| row["id"].as_str())
            .unwrap()
            .to_string();
        let menu = format!("gm-place-{id}");
        open_menu(&mut rt, &menu, 1050.0);
        fully_inside(&rt, "option0", 1200.0, 760.0);
    }

    #[test]
    fn return_sends_the_line_and_keeps_the_box_ready() {
        let mut rt = studio();
        rt.state.enter_surface(model::Surface::Desk);
        rt.state.desk_face = model::DeskFace::Player;
        rt.invalidate();
        settle(&mut rt);
        let (x, y) = rt.find("desk-dictate").unwrap();
        rt.pointer_down(x - 90.0, y);
        rt.pointer_up(x - 90.0, y);
        rt.frame(1.0 / 60.0);
        for line in ["look around", "open the door"] {
            rt.paste(line);
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.desk_line.text, line);
            rt.key(KeyEvent {
                key: rune::Key::Enter,
                mods: rune::Mods::default(),
            });
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.desk_line.text, "");
        }
    }

    #[test]
    fn the_occupation_menu_picks_by_mouse() {
        let mut rt = studio();
        building(&mut rt, include_str!("../assets/demo/chargen-coc7.json"));
        let before = rt.state.chargen.draft["occupation"].clone();
        pick_by_mouse(&mut rt, "chargen-occupation", 0);
        assert_ne!(rt.state.chargen.draft["occupation"], before);
    }

    #[test]
    fn a_new_run_asks_who_you_are() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.desk_face = model::DeskFace::Player;
        let state: serde_json::Value =
            serde_json::from_str(include_str!("../assets/demo/chargen-coc7.json")).unwrap();
        rt.state.table_state = Some(state);
        chargen::sync(&mut rt.state);
        rt.invalidate();
        settle(&mut rt);
        assert_eq!(rt.state.chargen.pick, "eleanor-vance");
        for key in [
            "chargen-card-eleanor-vance",
            "chargen-card-tom-brennan",
            "chargen-card-written",
            "chargen-play",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        click(&mut rt, "chargen-card-tom-brennan");
        assert_eq!(rt.state.chargen.pick, "tom-brennan");

        click(&mut rt, "chargen-customise");
        settle(&mut rt);
        assert!(rt.state.chargen.building);
        assert_eq!(rt.state.chargen.draft["name"], "Thomas Brennan");
        assert!(rt.state.chargen.draft.get("id").is_none());
        for key in [
            "chargen-field-name",
            "chargen-field-occupation",
            "chargen-roll-characteristics",
            "chargen-build-play",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        let rev = rt.state.chargen.rev;
        click(&mut rt, "chargen-pick-occupation_skills-Spot Hidden");
        assert!(rt.state.chargen.rev > rev);

        click(&mut rt, "chargen-reset");
        assert_eq!(rt.state.chargen.draft, serde_json::json!({}));
        click(&mut rt, "chargen-tab-cast");
        assert!(!rt.state.chargen.building);

        rt.state.table_state.as_mut().unwrap()["character_choice"] = serde_json::Value::Null;
        chargen::sync(&mut rt.state);
        assert!(rt.state.chargen.key.is_empty());
    }

    /// The Play panel over real tables at small windows.
    /// `DM_DEMO_STATES=folder cargo test shoot_play_panel -- --ignored` draws its `play-*.json`.
    #[test]
    #[ignore]
    fn shoot_play_panel() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let demo = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/demo");
        let dir = std::env::var("DM_DEMO_STATES").unwrap_or(demo.into());
        let gpu = Gpu::headless();
        std::fs::create_dir_all("/tmp/play-panel").ok();
        for (width, height, scale) in [(1440u32, 900u32, 1u32), (1440, 900, 2), (1100, 640, 1)] {
            let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
            let (w, h) = (width * scale, height * scale);
            let target = Offscreen::new(&gpu.device, w, h);
            for entry in std::fs::read_dir(&dir).expect("states").flatten() {
                let name = entry
                    .path()
                    .file_stem()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                let Some(name) = name.strip_prefix("play-") else {
                    continue;
                };
                let state = std::fs::read_to_string(entry.path()).unwrap();
                let mut rt = playing(&state, (width as f32, height as f32), scale as f32);
                renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
                rune::render::write_png(
                    std::path::Path::new(&format!("/tmp/play-panel/{name}-{width}@{scale}.png")),
                    w,
                    h,
                    &target.read(&gpu.device),
                )
                .expect("png");
            }
        }
    }

    /// The planned price where it is typed, shown and reviewed.
    /// `cargo test shoot_shop_price -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_shop_price() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let gpu = Gpu::headless();
        std::fs::create_dir_all("/tmp/shop-price").ok();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let target = Offscreen::new(&gpu.device, 2880, 1800);
        for (name, scene, menu) in [
            ("submit", demo::submit as fn(&mut Studio), false),
            ("submit-menu", demo::submit, true),
            ("community", demo::community, false),
            ("review", demo::review, false),
            ("account", Studio::show_account, false),
        ] {
            let env = Env {
                system_dark: true,
                scale: 2.0,
            };
            let mut rt = Runtime::new(Studio::sample(), view, (1440.0, 900.0), env);
            scene(&mut rt.state);
            if let Some(draft) = rt.state.platform.store.submit.as_mut() {
                draft.price = rune::TextEdit::new("4.50");
            }
            rt.state.account.currency = "GBP".into();
            rt.state.platform.rates.seed(&[("USD", 1.0), ("GBP", 0.78)]);
            if menu {
                rt.state.audio_menu = "submit-currency".into();
            }
            rt.invalidate();
            rt.frame(1.0 / 60.0);
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
            rune::render::write_png(
                std::path::Path::new(&format!("/tmp/shop-price/{name}.png")),
                2880,
                1800,
                &target.read(&gpu.device),
            )
            .expect("png");
        }
    }

    /// Scrolls the Play panel's exits, actions and dice until `key` is in view.
    fn scroll_foot_to(rt: &mut Runtime<Studio>, key: &str) {
        rt.set_wheel_glide(false);
        for _ in 0..40 {
            let ([x, y, w, h], _) = rt.presented("play-foot").unwrap();
            let ([_, top, _, tall], _) = rt.presented(key).unwrap();
            if top >= y && top + tall <= y + h {
                return;
            }
            let step = if top < y { 40.0 } else { -40.0 };
            rt.wheel(x + w / 2.0, y + h / 2.0, step);
            rt.frame(1.0 / 60.0);
        }
        panic!("{key} cannot be scrolled into view");
    }

    /// A player's desk on `state`, with the Play panel open.
    fn playing(state: &str, (width, height): (f32, f32), scale: f32) -> Runtime<Studio> {
        let env = Env {
            system_dark: true,
            scale,
        };
        let mut rt = Runtime::new(Studio::sample(), view, (width, height), env);
        rt.set_wheel_glide(false);
        rt.state.enter_surface(model::Surface::Desk);
        rt.state.desk_face = model::DeskFace::Player;
        rt.state.table_state = Some(serde_json::from_str(state).unwrap());
        rt.state.inspector.set_open(true);
        rt.invalidate();
        settle(&mut rt);
        rt
    }

    #[test]
    fn a_short_window_keeps_every_play_action_in_reach() {
        let dicebound = include_str!("../assets/demo/play-dicebound.json");
        let coc7 = include_str!("../assets/demo/play-coc7.json");
        // An ordinary screen (scale 1) also draws the interface larger.
        for (width, height, scale) in [
            (1440.0, 900.0, 1.0),
            (1440.0, 900.0, 2.0),
            (1100.0, 640.0, 1.0),
            (1100.0, 640.0, 2.0),
        ] {
            // The table after its first round: the next one is always in view.
            let mut rt = playing(dicebound, (width, height), scale);
            fully_inside(&rt, "roll-pool", width, height);
            let (x, y) = rt.find("roll-pool").unwrap();
            assert!(rt.state.dice_until.is_none());
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
            assert!(rt.state.dice_until.is_some(), "{width}x{height}");

            // A long list of skills scrolls to its end, and so does the dice pool.
            for (state, end) in [(coc7, "roll-tray-split"), (dicebound, "dice-well-split")] {
                let mut rt = playing(state, (width, height), scale);
                let ([x, y, w, h], _) = rt.presented("play-foot").unwrap();
                assert!(y >= 100.0 && y + h <= height + 0.5, "{width}x{height}");
                for _ in 0..20 {
                    rt.wheel(x + w / 2.0, y + h / 2.0, -120.0);
                    rt.frame(1.0 / 60.0);
                }
                settle(&mut rt);
                let ([_, line, _, _], _) = rt.presented(end).unwrap();
                assert!(line < y + h, "{end} at {line} in {width}x{height}");
            }
        }
    }

    /// Ember Hollow as an author's own adventure, on Wren's character sheet.
    fn wrens_sheet(width: f32, height: f32) -> Runtime<Studio> {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(Studio::sample(), view, (width, height), env);
        rt.state.open_scenario_board("ember-hollow");
        let scene = rt.state.open_scenario_mut().unwrap();
        scene.built_in = false;
        // The shipped sheets are full, and these tests fill in empty ones.
        for person in &mut scene.people {
            person.sheet = Default::default();
        }
        rt.state.open_character_sheet("wren");
        rt.invalidate();
        settle(&mut rt);
        rt
    }

    fn wren(rt: &Runtime<Studio>) -> &crate::model::Person {
        let people = &rt.state.open_scenario().unwrap().people;
        people.iter().find(|person| person.id == "wren").unwrap()
    }

    #[test]
    fn a_character_sheet_is_filled_in_and_saved_with_the_adventure() {
        let mut rt = wrens_sheet(1200.0, 760.0);
        // `click` would press a control that lies under the toolbar.
        let show = |rt: &mut Runtime<Studio>, key: &str| {
            let key = key.to_string();
            rt.update(|_, tx| tx.scroll_into_view(key));
            settle(rt);
        };
        show(&mut rt, "link-halven");
        click(&mut rt, "link-halven");
        settle(&mut rt);
        let knows = &wren(&rt).sheet.rows["knows"][0];
        assert_eq!(knows["person"], "halven");
        assert_eq!(knows["tie"], "sister of Guard Halven");
        assert_eq!(wren(&rt).relationships, "", "the note moved to the row");
        assert!(rt.find("link-halven").is_none());

        for (key, words) in [
            ("who.voice", "Low and fast."),
            ("who.knows.0.feels", "Angry."),
            ("who.knows.0.theirs", "Ashamed."),
            ("who.place.the-square", "Too open."),
        ] {
            show(&mut rt, key);
            click(&mut rt, key);
            type_into(&mut rt, words);
        }
        show(&mut rt, "add-known_places-place");
        click(&mut rt, "add-known_places-place");
        settle(&mut rt);
        let at = wren(&rt).sheet.rows["known_places"].len() - 1;
        let row = [("place", "the-hollow")];
        rt.state.set_character_cells("known_places", at, &row);
        rt.state
            .add_character_row("hidden_things", &[("name", "Frost"), ("where", "behind")]);
        // A row that was only added is not written.
        rt.state.add_character_row("secrets", &[("text", "")]);
        rt.invalidate();
        settle(&mut rt);
        assert_eq!(wren(&rt).sheet.words["voice"], "Low and fast.");

        let root = std::env::temp_dir().join(format!("enedi-sheet-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let scene = rt.state.open_scenario().unwrap().clone();
        std::fs::write(root.join(&scene.file), &scene.source_yaml).unwrap();
        let saved = catalog::apply_board_in(&scene, false, true, &root).unwrap();
        assert_eq!(saved["ok"], true, "{saved}");
        let file = std::fs::read_to_string(root.join(&scene.file)).unwrap();
        std::fs::remove_dir_all(&root).ok();
        let read: serde_json::Value =
            serde_json::from_str(&enedi_core::content::import_scenario(&file)).unwrap();
        let person = |id: &str| {
            let people = read["document"]["npcs"].as_array().unwrap();
            people.iter().find(|row| row["id"] == id).unwrap().clone()
        };
        let saved = person("wren");
        assert_eq!(saved["voice"], "Low and fast.");
        assert_eq!(saved["knows"][0]["feels"], "Angry.");
        assert_eq!(
            saved["known_places"],
            serde_json::json!([{"place": "the-square", "note": "Too open."},
                               {"place": "the-hollow", "how": "well"}])
        );
        assert_eq!(saved["hidden_things"][0]["name"], "Frost");
        assert!(saved.get("secrets").is_none());
        assert_eq!(
            person("halven")["knows"],
            serde_json::json!([{"person": "wren", "feels": "Ashamed."}])
        );
    }

    #[test]
    fn a_player_character_says_how_they_look() {
        let mut rt = wrens_sheet(1200.0, 760.0);
        rt.state.set_section(crate::model::Section::Sheets.index());
        rt.state.draft_mut("sheet.appearance").text = "Tall.".into();
        rt.state.commit_selection();
        let sheet = &rt.state.open_scenario().unwrap().sheets[0];
        let looks = sheet.fields.iter().find(|field| field.key == "appearance");
        assert_eq!(looks.unwrap().value, "Tall.");
        assert!(!sheet.has("clothing"), "a blank field is not added");
    }

    /// The character sheet, for a look. `cargo test shoot_character_sheet -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_character_sheet() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let gpu = Gpu::headless();
        std::fs::create_dir_all("/tmp/sheet").ok();
        for (name, width, height, filled) in [
            ("empty", 1440u32, 900u32, false),
            ("filled", 1440, 3300, true),
            ("window", 1100, 760, true),
            ("phone", 420, 4200, true),
        ] {
            let mut rt = wrens_sheet(width as f32, height as f32);
            for font in [
                &include_bytes!("../assets/fonts/IMFeENrm28P.ttf")[..],
                include_bytes!("../assets/fonts/IMFeENsc28P.ttf"),
                include_bytes!("../assets/fonts/Alegreya-Regular.ttf"),
                include_bytes!("../assets/fonts/Alegreya-Medium.ttf"),
            ] {
                rt.add_font(font.to_vec());
            }
            rt.set_font_families("Alegreya", "ui-monospace");
            rt.invalidate();
            settle(&mut rt);
            if filled {
                let people = &mut rt.state.open_scenario_mut().unwrap().people;
                let wren = people.iter_mut().find(|row| row.id == "wren").unwrap();
                for (key, words) in [
                    ("pronouns", "she/her"),
                    ("age", "Nineteen"),
                    ("origin", "Ember Hollow"),
                    (
                        "short_description",
                        "The guard’s missing sister, back from the Hollow.",
                    ),
                    (
                        "appearance",
                        "Slight, frost-pale, dark hair cut short with a knife.",
                    ),
                    ("clothing", "A borrowed shawl over a torn coat."),
                    ("voice", "Low and fast. Short sentences."),
                    ("mannerisms", "Looks at the fire before she answers."),
                    ("dialogue_exemplars", "Shut the door. Please. It gets in."),
                    ("false_beliefs", "The guardian can’t leave the Hollow."),
                ] {
                    wren.sheet.words.insert(key.into(), words.into());
                }
                for (list, cells) in [
                    (
                        "knows",
                        vec![
                            ("person", "maren"),
                            ("tie", "shelter"),
                            ("feels", "Trusts her"),
                        ],
                    ),
                    ("knows", vec![("person", "pc"), ("tie", "a stranger")]),
                    (
                        "known_places",
                        vec![
                            ("place", "the-hollow"),
                            ("how", "well"),
                            ("note", "Terrified of it"),
                        ],
                    ),
                    (
                        "secrets",
                        vec![("text", "She left someone behind"), ("needs", "passage")],
                    ),
                    (
                        "orders",
                        vec![("text", "Stay by the hearth"), ("ends", "passage")],
                    ),
                    (
                        "hidden_things",
                        vec![("item", "warm-stone"), ("where", "carried")],
                    ),
                    (
                        "hidden_things",
                        vec![
                            ("name", "The frost on the window"),
                            ("where", "behind"),
                            ("note", "It is spreading"),
                        ],
                    ),
                ] {
                    rt.state.add_character_row(list, &cells);
                }
                rt.invalidate();
                settle(&mut rt);
            }
            let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
            let target = Offscreen::new(&gpu.device, width * 2, height * 2);
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
            rune::render::write_png(
                std::path::Path::new(&format!("/tmp/sheet/{name}.png")),
                width * 2,
                height * 2,
                &target.read(&gpu.device),
            )
            .expect("png");
        }
    }

    /// The scenario board's Playtest page: loaded, empty, failed, and one playthrough.
    /// `cargo test shoot_playtest_page -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_playtest_page() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let runs: Vec<_> = (0..9)
            .map(|n| {
                serde_json::json!({
                    "id": format!("run-{n}"),
                    "outcome": (["won", "lost", "incomplete"][n % 3]),
                    "play_source": if n % 2 == 0 { "scripted" } else { "human" },
                    "deterministic": n % 2 == 0,
                    "last_location_name": "The Harbour Inn", "revision_short": "3f2a91c",
                    "action_count": 12 + n, "roll_count": n,
                })
            })
            .collect();
        let loaded = serde_json::json!({
            "empty": false,
            "kpi": {"runs": 9, "win_rate": 33.3, "loss_rate": 33.3, "incomplete_rate": 33.4,
                    "median_events": 14, "p90_events": 20, "deterministic_pct": 55.6},
            "outcomes": {"won": 3, "lost": 3, "incomplete": 3},
            "routes": [{"name": "The Harbour Inn", "rate": 100.0}, {"name": "The Square", "rate": 66.7},
                       {"name": "The Warehouse", "rate": 22.2}],
            "discoveries": [{"name": "Loose plank", "rate": 44.4}],
            "stuck": [{"kind": "locked door", "count": 5}, {"kind": "out of reach", "count": 2}],
            "versions": [{"revision_short": "3f2a91c", "play_count": 6, "win_rate": 50.0, "is_live": true},
                         {"revision_short": "91bc04e", "play_count": 3, "win_rate": 0.0}],
            "playthroughs": runs,
        });
        let empty = serde_json::json!({"empty": true, "playthroughs": []});
        let run = serde_json::json!({
            "header": {"outcome": "won", "play_source": "scripted", "deterministic": true,
                       "last_location_name": "The Harbour Inn", "revision_short": "3f2a91c",
                       "replayable": true},
            "path": [{"name": "The Square"}, {"name": "The Harbour Inn"}],
            "timeline": [{"kind": "action", "type": "travel"}, {"kind": "event", "type": "arrived"}],
            "rolls": [{"purpose": "Notice", "formula": "1d20+2", "total": 15, "outcome": "success"}],
            "blocked": [{"kind": "locked door", "reason": "It needs a key."}],
            "objectives": [{"name": "Find the ledger", "status": "done"}],
        });
        let gpu = Gpu::headless();
        std::fs::create_dir_all("/tmp/playtest").ok();
        for (width, height) in [(1440u32, 900u32), (1024, 1400)] {
            let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
            let target = Offscreen::new(&gpu.device, width * 2, height * 2);
            for shot in ["loaded", "focused", "empty", "failed", "run"] {
                let env = Env {
                    system_dark: true,
                    scale: 2.0,
                };
                let size = (width as f32, height as f32);
                let mut rt = Runtime::new(Studio::sample(), view, size, env);
                rt.state.surface = crate::model::Surface::Board;
                rt.state.section = crate::model::Section::Stats;
                rt.state.selection = crate::model::Selection::StatsOverview;
                match shot {
                    "empty" => rt.state.stats_dashboard = Some(empty.clone()),
                    "failed" => rt.state.stats_jobs.fail("The campaign file is locked."),
                    "run" => {
                        rt.state.selection = crate::model::Selection::Playthrough("run-0".into());
                        rt.state.stats_dossier = Some(run.clone());
                    }
                    _ => {
                        rt.state.stats_dashboard = Some(loaded.clone());
                        if shot == "focused" {
                            rt.state.stats_focus_campaign = Some("run-1".into());
                        }
                    }
                }
                rt.invalidate();
                settle(&mut rt);
                renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
                rune::render::write_png(
                    std::path::Path::new(&format!("/tmp/playtest/{shot}-{width}.png")),
                    width * 2,
                    height * 2,
                    &target.read(&gpu.device),
                )
                .expect("png");
            }
        }
    }

    /// The builder with its sidebar shut and open. `cargo test shoot_character_builder -- --ignored`.
    /// `DM_DEMO_STATES` names another folder of `chargen-*.json` table states to draw.
    #[test]
    #[ignore]
    fn shoot_character_builder() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let demo = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/demo");
        let dir = std::env::var("DM_DEMO_STATES").unwrap_or(demo.into());
        let mut states = Vec::new();
        for entry in std::fs::read_dir(dir).expect("states").flatten() {
            let name = entry
                .path()
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            if let Some(name) = name.strip_prefix("chargen-") {
                states.push((
                    name.to_string(),
                    std::fs::read_to_string(entry.path()).unwrap(),
                ));
            }
        }
        let gpu = Gpu::headless();
        std::fs::create_dir_all("/tmp/chargen").ok();
        for (width, height) in [(1200u32, 760u32), (1440, 900)] {
            let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
            let target = Offscreen::new(&gpu.device, width, height);
            for (name, state) in &states {
                for open in [false, true] {
                    let env = Env {
                        system_dark: true,
                        scale: 1.0,
                    };
                    let size = (width as f32, height as f32);
                    let mut rt = Runtime::new(Studio::sample(), view, size, env);
                    building(&mut rt, state);
                    rt.state.inspector.set_open(open);
                    rt.invalidate();
                    settle(&mut rt);
                    let side = if open { "open" } else { "shut" };
                    let mut shoot = |rt: &mut Runtime<Studio>, part: &str| {
                        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, rt);
                        rune::render::write_png(
                            std::path::Path::new(&format!(
                                "/tmp/chargen/{name}-{width}-{side}-{part}.png"
                            )),
                            width,
                            height,
                            &target.read(&gpu.device),
                        )
                        .expect("png");
                    };
                    shoot(&mut rt, "top");
                    for menu in ["chargen-weapon", "chargen-occupation"] {
                        if rt.find(&format!("{menu}-trigger")).is_some() {
                            open_menu(&mut rt, menu, 500.0);
                            shoot(&mut rt, "menu");
                            rt.state.audio_menu.clear();
                            rt.invalidate();
                        }
                    }
                    for part in ["middle", "end"] {
                        let (x, y) = rt.find("chargen-form").expect("form");
                        rt.wheel(x, y.clamp(300.0, 500.0), -480.0);
                        settle(&mut rt);
                        shoot(&mut rt, part);
                    }
                }
            }
        }
    }

    #[test]
    fn a_procedure_table_says_where_the_party_is_and_offers_the_scenario() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.desk_face = model::DeskFace::Player;
        rt.state.table_state = Some(serde_json::json!({
            "scenario": "The Harbour",
            "ruleset": "harbour-rules",
            "seat": "ada",
            "location": {
                "name": "The Quay",
                "description": "Wet boards.",
                "exits": [{"id": "lane", "name": "Unknown", "known": false}]
            },
            "pc": {"name": "Ada"},
            "places": [{"id": "crate", "name": "A crate"}],
            "ground": [{"id": "lamp", "name": "Lamp"}],
            "authored": {"actions": [], "resources": [], "tracks": []},
            "transcript": []
        }));
        rt.invalidate();
        rt.frame(0.0);
        for key in ["block-scene", "exit-lane", "examine-crate", "take-lamp"] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
    }

    #[test]
    fn the_player_and_gm_desks_are_in_the_studio() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.desk_face = model::DeskFace::Player;
        rt.state.table_state = Some(serde_json::json!({
            "scenario": "Ember Hollow",
            "location": {
                "name": "The vestry",
                "description": "A sealed letter lies on the table.",
                "exits": [{"id": "nave", "name": "Nave"}]
            },
            "pc": {"name": "Mara", "hp": 4, "max_hp": 6},
            "places": [{"id": "letter", "name": "Letter"}],
            "ground": [{"id": "lamp", "name": "Lamp"}],
            "transcript": [
                {"role": "system", "text": "You are in the vestry."},
                {"role": "gm", "text": "The letter is a trap."}
            ]
        }));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("desk-main").is_some());
        assert!(rt.find("desk-say").is_some());
        assert!(rt.find("rail-play").is_some());
        assert!(rt.find("rail-you").is_some());
        assert!(rt.find("rail-pack").is_some());
        assert!(rt.find("rail-journal").is_some());
        assert!(rt.find("exit-nave").is_some());
        assert!(rt.find("examine-letter").is_some());
        assert!(rt.find("take-lamp").is_some());
        click(&mut rt, "rail-you");
        assert!(rt.find("block-sheet").is_some());
        click(&mut rt, "rail-pack");
        assert!(rt.find("block-pack").is_some());
        click(&mut rt, "rail-journal");
        assert!(rt.find("journal-tab-scenario").is_some());
        assert!(rt.find("desk-gm").is_none());
        rt.state.set_company(model::Company::Group);
        rt.state.surface = model::Surface::Desk;
        rt.invalidate();
        rt.frame(0.0);
        click(&mut rt, "desk-gm");
        assert_eq!(rt.state.desk_face, model::DeskFace::Gm);
        assert_eq!(rt.state.surface, model::Surface::Desk);
        click(&mut rt, "gm-stage-table");
        assert!(rt.find("rail-scene").is_some() || rt.find("rail-table").is_some());
    }

    #[test]
    fn a_running_scenario_folds_the_app_navigation_and_leaving_restores_it() {
        let mut rt = studio();
        rt.state.sidebar.set_open(true);
        rt.state.enter_surface(model::Surface::Desk);
        rt.invalidate();
        rt.frame(0.0);
        assert!(!rt.state.sidebar.is_open(), "the table gets the window");
        rt.state.show_library();
        assert!(
            rt.state.sidebar.is_open(),
            "the navigation comes back after the scenario"
        );
        rt.state.sidebar.set_open(false);
        rt.state.enter_surface(model::Surface::Desk);
        rt.state.show_library();
        assert!(
            !rt.state.sidebar.is_open(),
            "a navigation the user closed stays closed"
        );
    }

    #[test]
    fn the_gm_workspace_links_the_whole_world() {
        let mut rt = studio();
        demo::gm(&mut rt.state);
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            !rt.state.sidebar.is_open(),
            "the GM workspace takes the whole window"
        );
        let world = demo::gm_fixture()["world"].clone();
        for section in [
            "party",
            "locations",
            "npcs",
            "enemies",
            "encounters",
            "items",
            "facts",
            "objectives",
            "clocks",
        ] {
            assert!(
                rt.find(&format!("gm-section-{section}")).is_some(),
                "missing {section}"
            );
        }
        let here = world["here"].as_str().unwrap().to_string();
        click(&mut rt, &format!("gm-row-locations-{here}"));
        assert_eq!(rt.state.gm.pick, Some(("locations".into(), here.clone())));
        assert!(rt.find(&format!("gm-inspect-locations-{here}")).is_some());
        let foe = world["enemies"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["location"] == here)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        click(&mut rt, &format!("gm-link-enemies-{foe}"));
        assert!(
            rt.find(&format!("gm-inspect-enemies-{foe}")).is_some(),
            "the place links to its foes"
        );
        // Five tabs hold the nine pages. A tab opens on its first page, and the others are
        // one press away on the switch under the tabs.
        for (tab, pages) in [
            ("table", &["tables", "sound", "show", "table"][..]),
            ("combat", &["battle", "combat"][..]),
            ("map", &[][..]),
            ("notes", &[][..]),
            ("story", &[][..]),
        ] {
            click(&mut rt, &format!("gm-stage-{tab}"));
            assert_eq!(rt.state.gm.stage, tab);
            assert_eq!(
                rt.find("gm-page-switch").is_some(),
                !pages.is_empty(),
                "only a tab with several pages shows a switch: {tab}"
            );
            for page in pages {
                click(&mut rt, &format!("gm-page-{page}"));
                assert_eq!(rt.state.gm.stage, *page);
            }
        }
        for gone in ["battle", "tables", "sound", "show"] {
            assert!(rt.find(&format!("gm-stage-{gone}")).is_none());
        }
    }

    #[test]
    fn the_gm_stages_render_engine_data() {
        let mut rt = studio();
        demo::gm_battle(&mut rt.state);
        rt.invalidate();
        rt.frame(0.0);
        let world = demo::gm_fixture()["world"].clone();
        let here = world["here"].as_str().unwrap();
        let board = &world["battles"][here];
        for token in board["tokens"].as_array().unwrap() {
            let (x, y) = (token["x"].as_i64().unwrap(), token["y"].as_i64().unwrap());
            assert!(
                rt.find(&format!("gm-cell-{x}-{y}")).is_some(),
                "{} sits on the grid",
                token["name"]
            );
        }
        demo::gm_notes(&mut rt.state);
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("gm-link-locations-the-dock").is_some(),
            "[[The Slipway]] links the place"
        );
        assert!(
            rt.find("gm-link-enemies-enemy-Red Townsman").is_some(),
            "[[Red Townsman]] links the foe"
        );
        demo::gm_show(&mut rt.state);
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("gm-preview").is_some(),
            "the GM sees what the players see"
        );
    }

    #[test]
    fn players_see_what_the_gm_shows() {
        let mut rt = studio();
        demo::gm_player(&mut rt.state);
        rt.invalidate();
        rt.frame(0.0);
        assert_eq!(rt.state.desk_face, model::DeskFace::Player);
        assert!(
            rt.find("player-screen").is_some(),
            "the handout sits on the player's story"
        );
        assert!(rt.find("player-screen-clock").is_some());
        assert!(
            rt.find("gm-stages").is_none(),
            "players never get the GM workspace"
        );
    }

    #[test]
    fn foes_in_the_fight_are_cards_above_the_composer_and_open_the_journal() {
        let mut rt = studio();
        demo::fight(&mut rt.state);
        rt.invalidate();
        rt.frame(0.0);
        let (_, card_y) = rt
            .find("foe-card-enemy-abomata")
            .expect("enemy card on the desk");
        assert!(rt.find("foe-card-enemy-red-townsman").is_some());
        let (_, say_y) = rt.find("desk-say").expect("composer");
        assert!(
            card_y < say_y,
            "cards sit above the line the player types on"
        );
        click(&mut rt, "foe-card-enemy-abomata");
        assert_eq!(rt.state.desk_tab, "journal");
        assert_eq!(rt.state.desk_journal, "enemies");
        assert!(rt.find("journal-enemy-enemy:sealed-abomata").is_some());
        assert!(rt.find("journal-enemy-enemy:red-townsman").is_some());
    }

    #[test]
    fn the_card_designer_uses_the_shared_card_and_keeps_catalog_books_clean() {
        let mut rt = studio();
        demo::cards(&mut rt.state);
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("card-canvas-enemies").is_some());
        assert!(rt.find("card-slot-attacks").is_some());
        assert!(!rt.state.dirty);
    }

    #[test]
    fn the_play_rail_follows_the_rules_and_the_scene() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.desk_face = model::DeskFace::Player;
        rt.state.table_state = Some(serde_json::json!({
            "scenario": "Ember Hollow",
            "system": {
                "id": "ember-lite",
                "family": "ember",
                "sheet": "d20",
                "pool": false,
                "hands": false,
                "improvised": false,
                "reactions": false,
                "conditions": false,
                "attributes": ["STR", "DEX", "WIS", "INT", "CHA"],
                "labels": {"look": "Search"},
                "layout": {
                    "player": {
                        "play": ["scene", "seen", "actions"],
                        "hero": ["sheet"],
                        "pack": ["pack"],
                        "journal": ["journal"],
                        "hands": [],
                        "off": ["reactions", "conditions", "hands"]
                    }
                },
                "rail": {"play": "Play", "you": "You", "pack": "Pack", "journal": "Journal", "hands": null}
            },
            "location": {
                "name": "The Square",
                "description": "A square of packed earth.",
                "environment": "dim",
                "exits": [
                    {"id": "lane", "name": "Lane", "known": true},
                    {"id": "crypt", "name": "Unknown", "known": false}
                ]
            },
            "scene": {"needs_glance": false},
            "pc": {"name": "Mara", "hp": 8, "max_hp": 8, "abilities": {"STR": 2, "DEX": 1}},
            "places": [{"id": "letter", "name": "Letter"}],
            "ground": [{"id": "lamp", "name": "Lamp"}]
        }));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("block-scene").is_some());
        assert!(rt.find("block-seen").is_none());
        // The Ember browser panel mounts its ability, attack, and Search chips
        // in the play strip even when there are no pool or reaction controls.
        assert!(rt.find("block-actions").is_some());
        assert!(rt.find("block-reactions").is_none());
        assert!(rt.find("check-str").is_some());
        assert!(rt.find("desk-search").is_some());
        assert!(rt.find("desk-look").is_none());
        assert!(rt.find("exit-crypt").is_some());
        assert!(rt.find("exit-lane").is_some());
        assert!(rt.find("examine-letter").is_none());
        assert!(rt.find("take-lamp").is_some());
        assert!(rt.find("desk-say").is_some());
    }

    #[test]
    fn other_ruleset_sheets_mount_in_the_same_rail() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.desk_face = model::DeskFace::Player;
        let layout = serde_json::json!({"player": {"hero": ["sheet"], "play": ["scene"]}});
        for (sheet, pc) in [
            (
                "percentile",
                serde_json::json!({
                    "name": "Detective",
                    "hp": 11, "max_hp": 12,
                    "characteristics": {"STR": 60, "CON": 55, "SIZ": 65, "DEX": 50, "APP": 45, "INT": 70, "POW": 60, "EDU": 80},
                    "skills": {"Spot Hidden": 50, "Library Use": 40, "Listen": 35, "Dodge": 25, "Fighting": 30, "Firearms": 20, "Psychology": 15, "Stealth": 20, "First Aid": 30},
                    "backstory": {"Description": "A tired private detective."},
                    "mov": 8, "luck": 45
                }),
            ),
            (
                "fudge",
                serde_json::json!({
                    "name": "Ada",
                    "skills": {"Athletics": 2, "Notice": 3},
                    "aspects": ["A careful archivist"],
                    "fate_points": 3, "refresh": 3
                }),
            ),
            (
                "d20",
                serde_json::json!({
                    "name": "Vessa",
                    "hp": 12, "max_hp": 12,
                    "abilities": {"STR": 2, "DEX": 1, "WIS": 3, "INT": 2, "CHA": 1},
                    "ac": 12
                }),
            ),
        ] {
            rt.state.table_state = Some(serde_json::json!({
                "scenario": "Sheet check",
                "system": {"id": sheet, "family": sheet, "sheet": sheet, "sanity": true, "layout": layout},
                "pc": pc
            }));
            rt.state.desk_tab.clear();
            rt.invalidate();
            rt.frame(0.0);
            click(&mut rt, "rail-you");
            assert!(
                rt.find("block-sheet").is_some(),
                "{sheet} sheet did not mount"
            );
        }
    }

    #[test]
    fn representative_family_suggestions_fill_the_draft() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        for (family, pc, index, phrase) in [
            ("tiny", serde_json::json!({}), 4, "I focus"),
            (
                "fitd",
                serde_json::json!({"actions":{"Skirmish":2}}),
                1,
                "I resist with",
            ),
            (
                "gumshoe",
                serde_json::json!({"investigative":{"Research":2}}),
                0,
                "Spend 1 Research",
            ),
            ("osr", serde_json::json!({}), 1, "Search the room"),
        ] {
            rt.state.table_state = Some(serde_json::json!({
                "pc":pc, "system":{"id":family,"family":family,"layout":{"player":{"play":["actions"]}}}
            }));
            rt.invalidate();
            rt.frame(0.0);
            assert!(rt.find(&format!("moves-{family}")).is_some());
            click(&mut rt, &format!("move-{family}-{index}"));
            assert!(rt.state.desk_line.text.contains(phrase));
        }
    }

    #[test]
    fn gumshoe_and_fourth_hands_use_family_controls() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.table_state = Some(serde_json::json!({
            "pc":{"investigative":{"Research":2},"general":{"Athletics":5,"Health":7}},
            "system":{"id":"gumshoe","family":"gumshoe","hands":true,"labels":{"hands":"Pools"},
                "layout":{"player":{"hands":["hands"],"pack":["pack"]}}}
        }));
        rt.invalidate();
        rt.frame(0.0);
        click(&mut rt, "rail-hands");
        assert!(rt.find("gumshoe-hands").is_some());
        assert!(rt.find("gumshoe-spend-research").is_some());
        click(&mut rt, "gumshoe-spend-research");
        assert!(rt.state.desk_line.text.contains("Spend 1 Research"));
        rt.state.table_state = Some(serde_json::json!({
            "pc":{"surges":2,"max_surges":4,"powers":["Tide of Iron"],
                "stats":{"AC":18,"Fort":14,"Ref":12,"Will":13}},
            "system":{"id":"fourth","family":"fourth","sheet":"d20","hands":true,
                "layout":{"player":{"hands":["hands"],"hero":["sheet"]}}}
        }));
        rt.invalidate();
        rt.frame(0.0);
        click(&mut rt, "rail-hands");
        assert!(rt.find("fourth-hands").is_some());
        assert!(rt.find("fourth-surge").is_some());
        assert!(rt.find("fourth-power-0").is_some());
        click(&mut rt, "rail-you");
        assert!(rt.find("table-panel").is_some());
    }

    #[test]
    fn brp_and_fate_expose_different_mechanics() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.table_state = Some(serde_json::json!({
            "pc":{"skills":{"Spot Hidden":60},"luck":40},
            "system":{"id":"coc7","family":"brp","sheet":"percentile","layout":{"player":{"play":["actions"]}}}
        }));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("check-spot-hidden").is_some());
        assert!(rt.find("brp-luck").is_some());
        click(&mut rt, "brp-sanity");
        assert!(rt.state.desk_line.text.contains("Sanity cost"));
        rt.state.table_state = Some(serde_json::json!({
            "pc":{"skills":{"Athletics":3},"fate_points":1,"aspects":["Fast on my feet"]},
            "system":{"id":"contextbound","family":"fate","sheet":"fudge","hands":true,
                "layout":{"player":{"play":["actions"],"hands":["hands"]}}}
        }));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("fate-create").is_some());
        assert!(rt.find("fate-invoke-0").is_some());
        assert!(rt.find("brp-luck").is_none());
        click(&mut rt, "rail-hands");
        click(&mut rt, "fate-compel-0");
        assert!(rt.state.desk_line.text.contains("Fast on my feet"));
    }

    #[test]
    fn the_full_skill_list_narrows_by_name() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.table_state = Some(serde_json::json!({
            "pc":{"id":"finder","name":"Finder","skills":{
                "Listen":45,"Library Use":70,"Dodge":30,"Spot Hidden":20,"Psychology":25,
                "Stealth":35,"Persuade":40,"Medicine":66,"History":55,"Charm":5}},
            "system":{"id":"house","family":"brp","sheet":"percentile",
                "layout":{"player":{"play":["actions"]}}}
        }));
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("checks-find").is_none(),
            "the short list needs no find box"
        );
        click(&mut rt, "checks-more");
        assert!(rt.find("checks-find").is_some());
        assert!(rt.find("check-charm").is_some());
        let find = "desk-checks-find:finder\u{1f}Finder";
        rt.state.set_draft(find, "li");
        rt.invalidate();
        rt.frame(0.0);
        for (skill, shown) in [("listen", true), ("library-use", true), ("charm", false)] {
            assert_eq!(
                rt.find(&format!("check-{skill}")).is_some(),
                shown,
                "{skill}"
            );
        }
        assert!(rt.find("brp-sanity").is_none());
        rt.state.set_draft(find, "san");
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("brp-sanity").is_some() && rt.find("checks-none").is_none(),
            "Sanity is found by name like any skill"
        );
        rt.state.set_draft(find, "zz");
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("checks-none").is_some());
        assert!(
            rt.find("checks-more").is_some(),
            "the way back stays on show"
        );
        click(&mut rt, "checks-more");
    }

    #[test]
    fn quorum_rail_shows_ledger_pulse_and_gated_protocol_moves() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.table_state = Some(serde_json::json!({
            "status":"active",
            "pc":{"role":"Archivist","attention":2,"refresh_attention":3},
            "system":{"id":"quorum","family":"quorum","sheet":"quorum","hands":true,
                "rail":{"play":"Frame","you":"Role","pack":"Ledger","hands":"Pulse"},
                "layout":{"player":{"play":["actions"],"hero":["sheet"],"pack":["pack"],"hands":["hands"]}}},
            "quorum":{"frame":[{"id":"w1","text":"Protect the signal","cites":["f1"]}],
                 "ledger":[{"id":"f1","text":"The beacon is active"}],"cache_remaining":1,
                 "desk":{"frame_label":"Frame","ledger_label":"Ledger",
                    "frame_summary":"Frame: 1 warrant","ledger_summary":"Ledger: 1 fact",
                    "frame_count":1,"ledger_count":1,"visible":true}}
        }));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("quorum-protocol-cue").is_some());
        assert!(rt.find("quorum-cue-frame").is_some());
        assert!(rt.find("quorum-cue-ledger").is_some());
        assert!(rt.find("quorum-frame").is_some());
        assert!(rt.find("quorum-challenge-w1").is_some());
        assert!(rt.find("quorum-revise-w1").is_some());
        assert!(rt.find("quorum-retrieve").is_some());
        click(&mut rt, "quorum-propose");
        assert!(rt.state.desk_line.text.contains("propose a warrant"));
        click(&mut rt, "quorum-revise-w1");
        assert!(rt.state.desk_line.text.contains("revise warrant w1"));
        click(&mut rt, "quorum-cue-ledger");
        assert_eq!(rt.state.desk_tab, "pack");
        assert!(rt.find("quorum-ledger").is_some());
        click(&mut rt, "rail-hands");
        assert!(rt.find("quorum-pulse").is_some());
        click(&mut rt, "quorum-cue-frame");
        assert_eq!(rt.state.desk_tab, "play");
        assert!(rt.find("quorum-frame").is_some());
        rt.state.table_state.as_mut().unwrap()["quorum"]["locked"] = true.into();
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("quorum-frame").is_some());
        assert!(rt.find("quorum-pass").is_none());
    }

    #[test]
    fn quorum_desk_uses_the_authored_move_names() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.table_state = Some(serde_json::json!({
            "status":"active",
            "pc":{"role":"Archivist","attention":2,"refresh_attention":3},
            "system":{"id":"quorum","family":"quorum","sheet":"quorum","hands":true,
                "rail":{"play":"Frame","you":"Role","pack":"Ledger","hands":"Pulse"},
                "layout":{"player":{"play":["actions"],"hero":["sheet"],"pack":["pack"],"hands":["hands"]}}},
            "quorum":{"frame":[{"id":"w1","text":"Protect the signal","cites":["f1"]}],
                 "ledger":[{"id":"f1","text":"The beacon is active"}],"cache_remaining":1,
                 "offers":[
                    {"id":"lodge","op":"insert_warrant"},
                    {"id":"contest","op":"open_challenge"},
                    {"id":"ground","op":"add_cites"},
                    {"id":"rewrite","op":"amend_warrant"},
                    {"id":"fetch","op":"reveal_fact"},
                    {"id":"bind","op":"seal_frame"},
                    {"id":"hold","op":"wait"}
                 ],
                 "desk":{"frame_label":"Frame","ledger_label":"Ledger",
                    "frame_summary":"Frame: 1 warrant","ledger_summary":"Ledger: 1 fact",
                    "frame_count":1,"ledger_count":1,"visible":true}}
        }));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("quorum-lodge").is_some());
        assert!(rt.find("quorum-contest-w1").is_some());
        assert!(rt.find("quorum-rewrite-w1").is_some());
        assert!(rt.find("quorum-fetch").is_some());
        assert!(rt.find("quorum-bind").is_some());
        assert!(rt.find("quorum-hold").is_some());
        assert!(rt.find("quorum-propose").is_none());
        assert!(rt.find("quorum-revise-w1").is_none());
        click(&mut rt, "quorum-lodge");
        assert!(rt.state.desk_line.text.contains("lodge a warrant"));
        click(&mut rt, "quorum-rewrite-w1");
        assert!(rt.state.desk_line.text.contains("rewrite warrant w1"));
    }

    #[test]
    fn quorum_engine_renames_a_move_from_the_name_field() {
        let mut rt = studio();
        rt.state.show_my_rules();
        rt.state.draft_name = rune::TextEdit::new("Rename Quorum");
        rt.state.write_ruleset();
        rt.state.show_design(model::DesignTool::Engine);
        rt.invalidate();
        settle(&mut rt);
        rt.state.start_engine_named(model::EngineSpec::QUORUM);
        rt.invalidate();
        settle(&mut rt);
        click(&mut rt, "quorum-choose-propose");
        settle(&mut rt);
        assert!(rt.find("quorum-move-id").is_some());
        click(&mut rt, "quorum-move-id");
        press(&mut rt, rune::Key::End);
        for _ in 0..16 {
            press(&mut rt, rune::Key::Backspace);
        }
        type_into(&mut rt, "lodge");
        click(&mut rt, "quorum-choose-cite");
        settle(&mut rt);
        let draft = rt.state.engine_draft().unwrap();
        let lodge = draft
            .quorum
            .as_ref()
            .unwrap()
            .moves
            .iter()
            .find(|row| row.id == "lodge")
            .unwrap();
        assert_eq!(lodge.op.as_deref(), Some("insert_warrant"));
        assert!(rt.find("quorum-choose-lodge").is_some());
        assert!(rt.find("quorum-choose-propose").is_none());
        click(&mut rt, "quorum-choose-lodge");
        settle(&mut rt);
        click(&mut rt, "quorum-move-id");
        press(&mut rt, rune::Key::End);
        for _ in 0..16 {
            press(&mut rt, rune::Key::Backspace);
        }
        type_into(&mut rt, "Lodge Move");
        click(&mut rt, "quorum-check");
        settle(&mut rt);
        assert!(rt.find("engine-note").is_some());
        assert!(rt.state.engine_draft().unwrap().note.contains("Lodge Move"));
        assert_eq!(
            rt.state
                .engine_draft()
                .unwrap()
                .quorum
                .as_ref()
                .unwrap()
                .moves
                .iter()
                .find(|row| row.op.as_deref() == Some("insert_warrant"))
                .unwrap()
                .id,
            "lodge"
        );
    }

    #[test]
    fn terminal_desk_preserves_story_and_asks_before_restarting() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.table_state = Some(serde_json::json!({
            "status":"lost", "pc":{"dead":true}, "transcript": [],
        }));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("desk-terminal").is_some());
        assert!(rt.find("desk-say").is_none());
        click(&mut rt, "desk-new-campaign");
        assert!(rt.state.desk_reset_confirm);
        rt.state.desk_reset_confirm = false;
        rt.state.desk_terminal_dismissed = true;
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("desk-terminal").is_none());
        assert!(rt.find("desk-new-campaign").is_some());
        assert!(rt.find("desk-say").is_none());
    }

    #[test]
    fn unseated_player_sees_roster_instead_of_composer() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.desk_face = model::DeskFace::Player;
        rt.state.table_state = Some(serde_json::json!({
            "scenario": "Signal Accord", "seated": false,
            "seats": [
                {"id": "alpha", "name": "Alpha", "open": true},
                {"id": "beta", "name": "Beta", "open": false}
            ]
        }));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("desk-claim-alpha").is_some());
        assert!(rt.find("desk-claim-beta").is_some());
        assert!(rt.find("desk-say").is_none());
    }

    #[test]
    fn look_closer_waits_until_the_player_has_looked_around() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.desk_face = model::DeskFace::Player;
        rt.state.table_state = Some(serde_json::json!({
            "system": {"id": "dicebound-test", "sheet": "dice", "pool": true,
                "layout": {"player": {"play": ["actions"]}}},
            "pc": {"pool": {"Brawn": 0, "Vision": 1}},
            "scene": {"needs_glance": true},
            "places": [
                {"id": "barrel", "name": "Red-marked Barrel", "closer": true,
                    "hint": "Iron Wedge · Brawn 2", "affordable": false,
                    "requires_item": "wedge", "cost": {"Brawn": 2}},
                {"id": "receipt-nail", "name": "The Nail Board", "closer": true}
            ]
        }));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("desk-look").is_some());
        assert!(rt.find("examine-barrel").is_none());
        assert!(rt.find("examine-receipt-nail").is_none());

        rt.state.table_state.as_mut().unwrap()["scene"]["needs_glance"] = serde_json::json!(false);
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("desk-look").is_none());
        assert!(rt.find("examine-barrel").is_some());
        assert!(rt.find("examine-receipt-nail").is_some());
    }

    #[test]
    fn hands_slots_wrap_long_item_names() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.desk_face = model::DeskFace::Player;
        rt.state.table_state = Some(serde_json::json!({
            "system": {"id": "dicebound-test", "sheet": "dice", "pool": true, "hands": true,
                "rules": {"hand_slots": 2},
                "layout": {"player": {"hands": ["hands"]}},
                "rail": {"play": "Play", "hands": "Hands", "you": "You"}},
            "pc": {"hands": [
                {"id": "lantern", "name": "Dock Lantern", "ready": true},
                {"id": "receipt", "name": "Lodging Receipt", "ready": true}
            ]},
            "hand": []
        }));
        rt.invalidate();
        rt.frame(0.0);
        click(&mut rt, "rail-hands");
        assert!(rt.find("stow-lantern").is_some());
        assert!(rt.find("stow-receipt").is_some());
    }

    #[test]
    fn dicebound_exposes_ready_stow_and_affordable_strikes() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.desk_face = model::DeskFace::Player;
        rt.state.table_state = Some(serde_json::json!({
            "system": {"id": "dicebound-test", "sheet": "dice", "pool": true, "hands": true,
                "improvised": true, "layout": {"player": {
                    "play": ["actions", "improvised", "reactions"], "hands": ["hands"], "hero": ["sheet"]}},
                "rail": {"play": "Play", "hands": "Hands", "you": "You"}},
            "pc": {"in_combat": true, "pool": {"Finesse": 4},
                "face_points": 1, "dice_unlocked": 1,
                "dice": [{"id": "First", "faces": [{"Brawn": 3}, {}]},
                         {"id": "Locked", "faces": [{}]}],
                "hands": [{"id": "knife", "name": "Knife", "ready": true}]},
            "hand": [
                {"id": "knife", "name": "Knife", "kind": "weapon", "abilities": [
                    {"name": "Cut", "needs_target": true, "affordable": true,
                        "cost": {"Finesse": 1}, "check": {"ability": "Finesse"}}
                ]},
                {"id": "club", "name": "Club", "kind": "weapon"},
                {"id": "letter", "name": "Letter", "kind": "document"}
            ],
            "enemies": [{"id": "foe", "name": "Foe", "hp": 2}],
            "improvised": [{"id": "bottle", "name": "Bottle", "abilities": [
                {"name": "Throw", "needs_target": true, "affordable": true}
            ]}],
            "scene": {"needs_glance": true}
        }));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("desk-look").is_some());
        assert!(rt.find("desk-strike-foe").is_some());
        assert!(rt.find("attack-foe").is_none());
        assert!(rt.find("improvise-bottle-throw-foe").is_some());
        click(&mut rt, "ability-knife-cut");
        scroll_foot_to(&mut rt, "ability-pour-3");
        click(&mut rt, "ability-pour-3");
        assert_eq!(rt.state.desk_ability.as_ref().unwrap().extra, 3);
        assert_eq!(
            rt.state.desk_ability.as_ref().unwrap().target.as_deref(),
            Some("foe")
        );
        assert!(rt.find("ability-commit").is_some());
        // The confirm row sits under the bottom bar until the panel is scrolled to it.
        scroll_foot_to(&mut rt, "ability-cancel");
        click(&mut rt, "ability-cancel");
        assert!(rt.state.desk_ability.is_none());
        click(&mut rt, "rail-hands");
        assert!(rt.find("stow-knife").is_some());
        assert!(rt.find("ready-club").is_some());
        assert!(rt.find("ready-letter").is_none());
        click(&mut rt, "rail-you");
        assert!(rt.find("upgrade-0-1-brawn").is_some());
        assert!(rt.find("upgrade-0-0-brawn").is_none());
        assert!(rt.find("upgrade-1-0-brawn").is_none());
        click(&mut rt, "rail-play");
        let state = rt.state.table_state.as_mut().unwrap();
        state["last_gate"] =
            serde_json::json!({"action": "Strike", "natural": 17, "outcome": "hit"});
        state["last_incoming"] =
            serde_json::json!({"action": "Foe strikes", "natural": 14, "outcome": "success"});
        state["pc"]["pending_attack"] = serde_json::json!({
            "attacker_name":"Foe", "d20":14, "effective_ac":14, "would_hit":true,
            "used":["cover"],
            "reactions":[
                {"id":"dodge","name":"Dodge","defence":2,"cost":{"Finesse":1}},
                {"id":"cover","name":"Cover","defence":2},
                {"id":"block","name":"Block","defence":2,"cost":{"Brawn":1}}
            ]
        });
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("block-reactions").is_none());
        click(&mut rt, "theater-continue");
        assert!(rt.find("block-reactions").is_none());
        click(&mut rt, "theater-continue");
        assert!(rt.find("theater-continue").is_none());
        assert!(rt.find("block-reactions").is_some());
        // Cover was already used. Block wants Brawn and the pool is Finesse.
        assert!(rt.find("react-cover").is_none());
        assert!(rt.find("react-block").is_none());
        assert!(rt.state.desk_reaction.is_none());
        click(&mut rt, "react-dodge");
        assert_eq!(rt.state.desk_reaction.as_deref(), Some("dodge"));
        assert!(rt.find("react-confirm").is_some());
        click(&mut rt, "react-cancel");
        assert!(rt.state.desk_reaction.is_none());
        let state = rt.state.table_state.as_mut().unwrap();
        let mut repeated = state["last_gate"].clone();
        repeated["event_id"] = "next-strike".into();
        state["last_theater"] = repeated;
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("theater-continue").is_some());
    }

    #[test]
    fn a_spent_or_failed_counter_offers_no_second_try() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.desk_face = model::DeskFace::Player;
        let blow = |extra: serde_json::Value| {
            let mut pending = serde_json::json!({
                "attacker_name": "Foe", "d20": 14, "to_hit": 0, "ac": 10, "effective_ac": 10,
                "would_hit": true, "defence": 0, "used": [],
                "reactions": [
                    {"id": "dodge", "name": "Dodge", "defence": 2, "cost": {"Finesse": 1}},
                    {"id": "block", "name": "Block", "defence": 2, "cost": {"Brawn": 1}}
                ]
            });
            if let (Some(base), Some(more)) = (pending.as_object_mut(), extra.as_object()) {
                base.extend(more.clone());
            }
            pending
        };
        let state = |pending: serde_json::Value, reaction: serde_json::Value| {
            serde_json::json!({
                "system": {"id": "dicebound-test", "sheet": "dice", "pool": true, "hands": true,
                    "improvised": true, "layout": {"player": {
                        "play": ["actions", "improvised", "reactions"], "hands": ["hands"], "hero": ["sheet"]}},
                    "rail": {"play": "Play", "hands": "Hands", "you": "You"}},
                "pc": {"in_combat": true, "pool": {"Finesse": 1, "Brawn": 1}, "hp": 10, "max_hp": 10,
                    "pending_attack": pending, "phase": {"reaction": reaction}},
                "hand": [], "enemies": [{"id": "foe", "name": "Foe", "hp": 2}],
                "scene": {"needs_glance": false}
            })
        };
        // Open round: every affordable counter is offered, and the blow can be taken.
        rt.state.table_state = Some(state(
            blow(serde_json::json!({})),
            serde_json::json!({
            "allowed": true, "reason": null, "code": null, "used": 0, "limit": 1, "remaining": 1}),
        ));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("react-dodge").is_some() && rt.find("react-block").is_some());
        assert!(rt.find("reaction-spent").is_none());
        // Held once: the round is spent. No counter buttons, the reason is said, the blow can be taken.
        rt.state.table_state = Some(state(
            blow(serde_json::json!({"defence": 2, "effective_ac": 12, "used": ["block"]})),
            serde_json::json!({"allowed": false, "reason": "You have already reacted this round.",
                "code": "spent", "used": 1, "limit": 1, "remaining": 0, "spent": true}),
        ));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("react-dodge").is_none() && rt.find("react-block").is_none());
        assert!(rt.find("reaction-spent").is_some());
        assert!(rt.find("resolve-blow").is_some());
        // Failed: the engine's line, no counter buttons, and nothing that hints at another try.
        rt.state.table_state = Some(state(
            blow(
                serde_json::json!({"hit_lands": true, "hit_text": "You failed to dodge — the blow lands.",
                "used": ["dodge"]}),
            ),
            serde_json::json!({"allowed": false, "reason": "You failed to dodge — the blow lands.",
                "code": "failed", "used": 1, "limit": 1, "remaining": 0, "spent": true}),
        ));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("react-dodge").is_none() && rt.find("react-block").is_none());
        assert!(
            rt.find("reaction-spent").is_none(),
            "the failed line is the verdict, not a second note"
        );
        assert!(rt.find("resolve-blow").is_some());
        assert!(rt.state.desk_reaction.is_none());
        // Switched on (the default) a failed counter lands its blow in the same call, so the
        // table comes back with no pending blow: no counter buttons and no "Take the blow".
        let landed = {
            let mut table = state(
                serde_json::Value::Null,
                serde_json::json!({
                "allowed": false, "reason": "You have no incoming attack.", "code": "none_incoming",
                "used": 1, "limit": 1, "remaining": 0, "spent": true,
                "last": {"reaction": "dodge", "success": false,
                         "text": "You failed to dodge — the blow lands."}}),
            );
            table["last_attack"] =
                serde_json::json!({"hit": true, "damage": 3, "attacker_name": "Foe"});
            table
        };
        rt.state.table_state = Some(landed);
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("resolve-blow").is_none(),
            "nothing is left to take after a failed counter"
        );
        assert!(rt.find("react-dodge").is_none() && rt.find("react-block").is_none());
    }

    #[test]
    fn hiding_a_player_component_leaves_the_gm_layout_and_the_reaction() {
        let _older = crate::hold::older_games();
        let mut rt = studio();
        let zone = |rt: &Runtime<Studio>, face: model::DeskFace, id: &str| -> Vec<String> {
            rt.state
                .open_book_doc()
                .and_then(|book| {
                    book.screens
                        .zones(face)
                        .iter()
                        .find(|zone| zone.id == id)
                        .map(|zone| zone.blocks.iter().map(|block| block.id.clone()).collect())
                })
                .unwrap_or_default()
        };
        click(&mut rt, "nav-my-rules");
        click(&mut rt, "book-dicebound");
        click(&mut rt, "nav-design-table");
        settle(&mut rt);
        let catalog_play = zone(&rt, model::DeskFace::Player, "play");
        assert!(
            catalog_play.iter().any(|id| id == "reactions"),
            "Dicebound plays with Reactions"
        );
        click(&mut rt, "designer-hide-reactions");
        assert_eq!(
            zone(&rt, model::DeskFace::Player, "play"),
            catalog_play,
            "a catalog layout is not edited in place"
        );
        rt.state.duplicate_ruleset("dicebound");
        click(&mut rt, "nav-design-table");
        settle(&mut rt);
        let copy = rt.state.book.clone().expect("the copy");
        assert_ne!(copy, "dicebound");
        let gm_scene = zone(&rt, model::DeskFace::Gm, "scene");
        let gm_table = zone(&rt, model::DeskFace::Gm, "table");
        assert!(
            gm_scene.iter().any(|id| id == "advance"),
            "the GM scene still carries Advance: {gm_scene:?}"
        );
        click(&mut rt, "designer-hide-reactions");
        assert!(
            !zone(&rt, model::DeskFace::Player, "play")
                .iter()
                .any(|id| id == "reactions")
        );
        assert!(
            zone(&rt, model::DeskFace::Player, "off")
                .iter()
                .any(|id| id == "reactions")
        );
        assert_eq!(zone(&rt, model::DeskFace::Gm, "scene"), gm_scene);
        assert_eq!(zone(&rt, model::DeskFace::Gm, "table"), gm_table);
        click(&mut rt, "designer-gm");
        assert!(
            rt.find("designer-preview-gm").is_some(),
            "the GM view is its own layout"
        );
        assert_eq!(zone(&rt, model::DeskFace::Gm, "scene"), gm_scene);
        click(&mut rt, "designer-view-availability");
        assert!(
            rt.find("designer-open-counter").is_some(),
            "a reaction is the engine's procedure"
        );
        click(&mut rt, "designer-view-player");
        rt.state.surface = model::Surface::Desk;
        rt.state.desk_face = model::DeskFace::Player;
        rt.state.desk_tab = "play".into();
        let pending = serde_json::json!({
            "attacker_name": "Foe", "d20": 14, "to_hit": 0, "ac": 10, "effective_ac": 10,
            "would_hit": true, "defence": 0, "used": [],
            "reactions": [{"id": "dodge", "name": "Dodge", "defence": 2, "cost": {"Finesse": 1}}]
        });
        rt.state.table_state = Some(serde_json::json!({
            "system": {"id": copy, "reactions": true, "pool": true, "sheet": "dice",
                "rail": {"play": "Play", "you": "You"}},
            "seat": "ada",
            "pc": {"id": "pc", "name": "Charles Mayhew", "pool": {"Finesse": 1}, "pending_attack": pending}
        }));
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("standard-answer").is_none(),
            "Ada is not the person the blow belongs to"
        );
        assert!(rt.find("react-dodge").is_none());
        rt.state.table_state.as_mut().unwrap()["seat"] = serde_json::json!("pc");
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("block-reactions").is_none(),
            "a hidden reaction control stays hidden"
        );
        assert!(
            rt.find("standard-answer").is_some(),
            "the layout still owes Charles an answer"
        );
        click(&mut rt, "react-dodge");
        assert_eq!(rt.state.desk_reaction.as_deref(), Some("dodge"));
        rt.state.desk_face = model::DeskFace::Gm;
        rt.state.desk_tab = "scene".into();
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("gm-stages").is_some(),
            "the GM desk is its own view"
        );
        assert!(
            rt.find("react-dodge").is_none(),
            "the GM does not take Charles's reaction"
        );
        assert!(rt.find("standard-answer").is_none());
        click(&mut rt, "gm-stage-table");
        assert!(
            rt.find("block-advance").is_some(),
            "the GM table still has Advance"
        );
        assert!(rt.find("react-dodge").is_none());
        rt.state.desk_face = model::DeskFace::Player;
        rt.state.desk_tab = "play".into();
        {
            let book = rt
                .state
                .books
                .iter_mut()
                .find(|book| book.id == copy)
                .expect("copy");
            let kept = book
                .screens
                .player
                .iter()
                .find(|zone| zone.id == "off")
                .and_then(|zone| zone.blocks.iter().find(|block| block.id == "reactions"))
                .cloned()
                .expect("reactions stayed off");
            book.screens
                .player
                .iter_mut()
                .find(|zone| zone.id == "play")
                .unwrap()
                .blocks
                .push(kept);
        }
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("block-reactions").is_none(),
            "off the desk wins over a second placement"
        );
        assert!(rt.find("standard-answer").is_some());
        {
            let book = rt
                .state
                .books
                .iter_mut()
                .find(|book| book.id == copy)
                .unwrap();
            book.screens
                .player
                .iter_mut()
                .find(|zone| zone.id == "off")
                .unwrap()
                .blocks
                .retain(|block| block.id != "reactions");
        }
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.find("block-reactions").is_some(),
            "the reaction control shows once it is back on the layout"
        );
        assert!(rt.find("standard-answer").is_none());
    }

    #[test]
    fn dicebound_opens_on_the_binding_screen() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.table_state = Some(serde_json::json!({
            "scenario": "Nightmare",
            "scenario_description": "1920, Boston. A landlord named Mr. Knott has hired a small team of professional and amateur investigators to examine the Corbitt House in central Boston — an old, unsaleable house with a terrible reputation, where the Macario family met their end. The owner wants the mystery cleared and the house's name restored.",
            "intro": "You wake with the dice still warm.",
            "system": {"pool": true, "name": "Dicebound", "sheet": "dice"},
            "pc": {
                "name": "Charles",
                "vitals_chosen": false,
                "dice_chosen": false,
                "vitals_budget": 25,
                "hp": 15,
                "sanity": 10,
                "background": "I stand as a man haunted, yet driven—a seeker of truths that most would flee from. I wear the weight of London's shadows upon me, an ever-growing burden of memories better left buried."
            }
        }));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("create-case").is_some());
        assert!(rt.find("create-case-synopsis").is_some());
        assert!(rt.find("create-case-investigator").is_some());
        assert!(rt.find("forge-skip").is_some());
        assert!(rt.find("forge-go").is_some());
        assert!(rt.find("forge-chip-iron-0").is_some());
        assert!(rt.find("desk-say").is_none());
    }

    fn open_forge(rt: &mut Runtime<Studio>) {
        rt.state.surface = model::Surface::Desk;
        rt.state.table_state = Some(serde_json::json!({
            "scenario": "Nightmare",
            "ruleset": "dicebound",
            "system": {"id": "dicebound", "pool": true, "name": "Dicebound", "sheet": "dice"},
            "pc": {
                "name": "Charles",
                "vitals_chosen": false,
                "dice_chosen": false,
                "vitals_budget": 25,
                "hp": 15,
                "sanity": 10
            }
        }));
        rt.invalidate();
        rt.frame(0.0);
    }

    #[test]
    fn the_forge_face_editor_keeps_a_positive_count_within_the_cap() {
        let mut rt = studio();
        open_forge(&mut rt);
        assert!(rt.find("forge-face-editor").is_some());
        assert!(rt.find("forge-face-attr-Brawn").is_some());
        assert!(rt.find("forge-face-count-Brawn").is_some());
        assert!(rt.find("forge-face-count-Finesse").is_some());
        assert!(rt.find("forge-face-count-Vision").is_some());
        assert!(rt.find("forge-face-count-Insight").is_some());
        click(&mut rt, "forge-chip-iron-0");
        rt.state.set_forge_face_count("Brawn", 1);
        assert_eq!(rt.state.forge_face_count("Brawn"), 1);
        assert_eq!(rt.state.forge_face_sum(), 1);
        let cap = rt.state.forge_shape().2 as i64;
        rt.state.set_forge_face_count("Insight", cap);
        assert_eq!(rt.state.forge_face_count("Insight"), 0);
        assert!(rt.state.status.contains("at most"));
        rt.invalidate();
        rt.frame(0.0);
        rt.state.set_forge_face_count("Brawn", 0);
        assert_eq!(rt.state.forge_face_sum(), 0);
        rt.state.set_forge_face_count("Brawn", -1);
        assert_eq!(rt.state.forge_face_count("Brawn"), 0);
    }

    #[test]
    fn the_forge_face_editor_uses_the_book_attribute_list() {
        let mut rt = studio();
        if let Some(book) = rt
            .state
            .books
            .iter_mut()
            .find(|book| book.id == "dicebound")
        {
            book.mechanics.insert(
                "attributes".into(),
                serde_json::json!(["Might", "Grace", "Sight", "Memory"]),
            );
        }
        open_forge(&mut rt);
        assert_eq!(
            rt.state.forge_attrs(),
            vec!["Might", "Grace", "Sight", "Memory"]
        );
        assert!(rt.find("forge-face-count-Might").is_some());
        assert!(rt.find("forge-face-count-Grace").is_some());
        assert!(rt.find("forge-face-count-Sight").is_some());
        assert!(rt.find("forge-face-count-Memory").is_some());
        assert!(rt.find("forge-face-count-Brawn").is_none());
    }

    /// The forge face editor. `cargo test shoot_forge_faces -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_forge_faces() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let gpu = Gpu::headless();
        let (w, h) = (2400u32, 2400u32);
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(Studio::sample(), view, (1200.0, 1200.0), env);
        open_forge(&mut rt);
        rt.state.set_forge_face_count("Brawn", 1);
        rt.invalidate();
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let target = Offscreen::new(&gpu.device, w, h);
        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
        let rgba = target.read(&gpu.device);
        std::fs::create_dir_all("/tmp/forge").ok();
        rune::render::write_png(std::path::Path::new("/tmp/forge/faces.png"), w, h, &rgba)
            .expect("png");
        let cap = rt.state.forge_shape().2 as i64;
        rt.state.set_forge_face_count("Insight", cap);
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.state.status.contains("at most"));
        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
        let rgba = target.read(&gpu.device);
        rune::render::write_png(
            std::path::Path::new("/tmp/forge/faces-over-cap.png"),
            w,
            h,
            &rgba,
        )
        .expect("png");
    }

    #[test]
    fn a_passing_note_sits_low_and_covers_no_title_or_toolbar() {
        let mut rt = studio();
        rt.state.status = "Copied the link.".to_string();
        rt.invalidate();
        rt.frame(0.0);
        let (note, _) = rt
            .presented("flash-banner")
            .expect("the note is on the window");
        assert!(
            note[1] > 760.0 / 2.0,
            "the note keeps to the lower half, below every title and toolbar: {note:?}"
        );
        assert!(
            note[1] + note[3] <= 760.0 - shell::FLASH_FOOT + 1.0,
            "and stays clear of a message box or bar at the foot: {note:?}"
        );
    }

    #[test]
    fn the_story_column_switches_and_the_editor_lists_every_tab() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.desk_face = model::DeskFace::Player;
        rt.state.table_state = Some(serde_json::json!({
            "location": {"id": "dock", "name": "The Slipway"},
            "system": {
                "journal": ["scenario", "locations", "help"],
                "wait": {"talk": "You speak, waiting on an answer.", "idle": "The fog holds."}
            },
            "pc": {"name": "Charles"},
            "transcript": [{
                "role": "gm",
                "text": "You unfold the letter.",
                "page_name": "Jamerson's Letter",
                "page": "Minster-on-Sea\n\nCharles, my dearest friend —\n\n— Jamerson",
                "meta": {"kind": "read"}
            }]
        }));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("narrative-view").is_some());
        assert!(rt.find("log-view").is_some());
        assert!(rt.find("desk-say").is_some());
        assert!(rt.find("edit-mode").is_some());
        assert!(rt.find("letter-plate").is_some());
        assert_eq!(rt.state.desk_story, "narrative");
        click(&mut rt, "log-view");
        assert_eq!(rt.state.desk_story, "log");
        assert_eq!(
            crate::desk::wait_line(
                &serde_json::json!({"wait": {"talk": "You speak, waiting on an answer.", "idle": "The fog holds."}}),
                &serde_json::json!({"transcript": []}),
                "/api/turn",
                r#"{"text":"I ask the keeper"}"#
            ),
            "You speak, waiting on an answer."
        );
        rt.state.editor_doc = Some(serde_json::json!({
            "title": "Nightmare",
            "locations": [{"id": "dock", "name": "The Slipway", "features": [], "clock": []}],
            "items": [],
            "npcs": [],
            "objectives": [],
            "journal": []
        }));
        rt.state.editor_open = true;
        rt.state.seed_editor_fields();
        rt.invalidate();
        rt.frame(0.0);
        for tab in [
            "place", "beds", "features", "items", "people", "aims", "journal", "scenario",
        ] {
            assert!(
                rt.find(&format!("design-tab-{tab}")).is_some(),
                "missing {tab}"
            );
        }
        assert!(rt.find("design-save").is_some());
        assert!(rt.find("design-close").is_some());
        // The game stays on screen beside the editor: the story and the message box.
        assert!(rt.find("desk-main").is_some(), "the story is hidden");
        let (say, _) = rt.presented("desk-say").expect("the message box is hidden");
        let (main, _) = rt.presented("desk-main").expect("the story");
        assert!(main[2] >= 240.0, "the story has no room: {main:?}");
        let (sheet, _) = rt.presented("design-sheet").expect("the editor");
        assert!(
            say[0] + say[2] <= sheet[0],
            "the editor covers the message box"
        );
        // The editor's own buttons stay inside it.
        let (close, _) = rt.presented("design-close").expect("the editor's Close");
        assert!(
            close[0] + close[2] <= sheet[0] + sheet[2] + 0.5,
            "Close is cut off: {close:?} in {sheet:?}"
        );
        assert!(rt.find("design-field-place.name").is_some());
        click(&mut rt, "design-tab-aims");
        assert!(rt.find("design-add-aim").is_some());
        click(&mut rt, "design-tab-journal");
        assert!(rt.find("design-add-journal").is_some());
        click(&mut rt, "design-tab-scenario");
        assert!(rt.find("design-builder").is_some());
    }

    #[test]
    fn audio_cards_keep_the_mixer_behind_edit() {
        let mut rt = studio();
        // The section opens with a short animation; the rows below it (Design) move while it runs.
        settle(&mut rt);
        click(&mut rt, "nav-assets");
        let audio = crate::assets::on_machine(&rt.state.scenarios)
            .into_iter()
            .find(|file| {
                !file.portrait
                    && !file.art
                    && !file.location
                    && !file.doc
                    && !rt.state.asset_archived(&file.file, &file.name)
            })
            .expect("an audio file");
        let edit = format!("edit-asset-{}-{}", audio.file, audio.name);
        let mixer = format!("loop-asset-{}-{}", audio.file, audio.name);
        assert!(rt.find(&mixer).is_none(), "mixer is open before Edit");
        click(&mut rt, &edit);
        assert!(rt.find(&mixer).is_some(), "Edit did not open the mixer");
        click(&mut rt, &edit);
        assert!(rt.find(&mixer).is_none(), "Done left the mixer open");
    }

    #[test]
    fn the_account_page_chooses_where_the_gm_runs() {
        let mut rt = studio();
        click(&mut rt, "nav-account");
        assert_eq!(rt.state.surface, model::Surface::Account);
        assert!(rt.find("model-home/segment0").is_some());
        assert!(rt.find("model-home/segment1").is_some());
        click(&mut rt, "model-home/segment1");
        assert_eq!(rt.state.account.home, crate::account::ModelHome::Api);
        click(&mut rt, "model-home/segment2");
        assert_eq!(rt.state.account.home, crate::account::ModelHome::Offline);
        click(&mut rt, "model-home/segment0");
        assert_eq!(rt.state.account.home, crate::account::ModelHome::Local);
        assert!(rt.find("look-models").is_some());
    }

    fn scenario_disk() -> Vec<(String, Vec<u8>)> {
        let root = crate::hold::source_tree().join("../engine/scenarios");
        let mut found = Vec::new();
        fn walk(dir: &std::path::Path, root: &std::path::Path, found: &mut Vec<(String, Vec<u8>)>) {
            let mut entries: Vec<_> = std::fs::read_dir(dir)
                .unwrap_or_else(|err| panic!("read {dir:?}: {err}"))
                .map(|entry| entry.expect("scenario entry").path())
                .collect();
            entries.sort();
            for path in entries {
                if path.is_dir() {
                    walk(&path, root, found);
                    continue;
                }
                let rel = path
                    .strip_prefix(root)
                    .expect("path inside scenarios")
                    .to_string_lossy()
                    .replace('\\', "/");
                let yaml = path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| {
                        ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml")
                    });
                let bytes = if yaml {
                    std::fs::read(&path).unwrap_or_else(|err| panic!("read {path:?}: {err}"))
                } else {
                    Vec::new()
                };
                found.push((rel, bytes));
            }
        }
        walk(&root, &root, &mut found);
        found
    }
}
