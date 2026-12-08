//! Enedi Studio. Home, play, authoring, the exchange, and the live desks.
//!
//! `cargo run` opens the window. `cargo test` drives it headless.
//! `-- --snap home.png --scene home` renders one surface to a PNG.

mod account;
mod assets;
mod audio;
mod board;
mod catalog;
mod design;
mod desk;
mod exchange;
mod hold;
mod home;
mod inspect;
mod icons;
mod library;
mod model;
mod pages;
mod pack_import;
mod invite_qr;
mod pictures;
mod play;
mod rules;
mod shell;
mod stats;
mod stats_jobs;
mod table;
mod voice;
mod recording;
mod wave;

use model::Studio;
use rune::{AppSpec, Chrome, Cx, El, KeyEvent, Keybind, Tx};

fn view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    let auto = shell::ui_zoom(s.ui_zoom.get(), cx.env().scale, cx.window_size());
    let zoom = shell::applied_ui_zoom(auto, s.ui_zoom_user);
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
    cx.help_look(shell::help_look(&k));
    let mut layer = Vec::new();
    let (sidebar, main, inspector) = match s.surface {
        model::Surface::Home => home::panes(s, &k),
        model::Surface::Play => play::panes(s, &k),
        model::Surface::Exchange => exchange::panes(s, &k),
        model::Surface::Library => library::panes(s, &k),
        model::Surface::Board => board::panes(s, &k, &mut layer),
        model::Surface::Rules => rules::panes(s, &k, &mut layer),
        model::Surface::News => pages::news(s, &k),
        model::Surface::Custom => pages::custom(s, &k),
        model::Surface::Assets => pages::assets(s, &k),
        model::Surface::PackImport => pack_import::page(s, &k),
        model::Surface::Account => account::page(s, &k),
        model::Surface::Desk => desk::panes(s, &k),
    };
    if let Some(pill) = shell::flash_pill(s, &k, cx.window_size().0) {
        layer.push(pill);
    }
    rune::el()
        .w_full()
        .h_full()
        .child(shell::frame(s, cx, &k, sidebar, main, inspector))
        .children(layer)
        .on_layout_tx(|s: &mut Studio, size, tx: &mut Tx| {
            if cfg!(test) || s.display_fit {
                return;
            }
            s.display_fit = true;
            let width = size[2];
            let height = size[3];
            if tx.scale() < 1.25 && width < 1400.0 && height < 900.0 {
                tx.resize_window_instant((2160.0, 1280.0));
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
        && s.desk_recording.is_some()
    {
        s.cancel_recording();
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
            Key::Delete | Key::Backspace
                if s.graph_edge.is_some() && s.board_draft.is_none() =>
            {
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

fn poll(s: &mut Studio, _time: f64, tx: &mut Tx) -> bool {
    let flashed = s.promote_flash_status();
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
        if (s.table_state.is_none() || due) && s.refresh_desk() {
            s.desk_at = Some(std::time::Instant::now());
        }
        s.ensure_theater_tumble();
        if s.tick_dice_sfx() {
            tx.wake_after(std::time::Duration::from_millis(16));
            desk = true;
        }
        let dice_spinning = s
            .dice_until
            .is_some_and(|until| std::time::Instant::now() < until)
            || s.theater_dice_until
                .is_some_and(|until| std::time::Instant::now() < until);
        if dice_spinning {
            tx.wake_after(std::time::Duration::from_millis(16));
            desk = true;
        } else if crate::table::busy() || s.table_state.is_none() {
            tx.wake_after(std::time::Duration::from_millis(200));
        } else {
            tx.wake_after(std::time::Duration::from_secs(2));
        }
    }
    let models = s.take_model_discovery();
    if s.model_discovery.is_some() {
        tx.wake_after(std::time::Duration::from_millis(100));
    }
    let voice = s.take_transcription();
    let recording = s.poll_recording();
    if s.desk_transcription.is_some() || s.desk_recording.is_some() {
        tx.wake_after(std::time::Duration::from_millis(100));
    }
    let stats = crate::stats::poll(s);
    playing
        || desk
        || models
        || stats
        || voice
        || recording
        || flashed
        || flash_alive
        || crate::wave::take_fresh()
}

fn main() {
    let chrome = Chrome {
        full_size_content: true,
        traffic_lights: Some((16.0, 25.0)),
        drag_regions: true,
    };
    rune::App::new(AppSpec {
        scenes: &[
            ("home", |s: &mut Studio| s.show_home()),
            ("play", |s: &mut Studio| s.show_play()),
            ("library", |s: &mut Studio| s.show_library()),
            ("board", |s: &mut Studio| s.open_board()),
            ("rules", |s: &mut Studio| s.show_rules()),
            ("book", |s: &mut Studio| s.open_rules_book("ember-lite")),
            ("exchange", |s: &mut Studio| s.show_exchange()),
        ],
        // Enedi brand faces (site) + Unifraktur for diegetic omen flourishes.
        fonts: &[
            include_bytes!("../assets/fonts/Fraunces.ttf"),
            include_bytes!("../assets/fonts/Outfit.ttf"),
            include_bytes!("../assets/fonts/UnifrakturMaguntia-Book.ttf"),
        ],
        families: ("Outfit", "ui-monospace"),
        on_key: Some(on_key),
        setup: Some(|s, wake| {
            s.stats_jobs.wake = Some(wake.clone());
            crate::wave::set_waker(wake.clone());
            crate::pictures::set_waker(wake);
        }),
        poll: Some(poll),
        ..AppSpec::new("Enedi", (2160.0, 1280.0), Studio::sample, view)
    })
    .chrome(chrome)
    .run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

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
        rt.set_wheel_glide(false);
        for _ in 0..40 {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            if (8.0..1192.0).contains(&x) && (8.0..752.0).contains(&y) {
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.frame(1.0 / 60.0);
                return;
            }
            let dy = if y >= 752.0 { -480.0 } else { 480.0 };
            rt.wheel(x.clamp(360.0, 860.0), 420.0, dy);
            rt.frame(1.0 / 60.0);
        }
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        panic!("{key} stayed off screen at {x},{y}");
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
        click(&mut rt, "Your Stuff/section-header");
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
    fn check_names_the_starting_place_and_save_does_not_write() {
        let mut rt = studio();
        rt.state.hold.scenarios.clear();
        click(&mut rt, "Your Stuff/section-header");
        click(&mut rt, "nav-custom");
        click(&mut rt, "custom-ember-hollow");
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
        assert!(rt.find("scenario-ember-hollow").is_some());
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
        assert!(rt.find("scenario-ember-hollow").is_none());
        click(&mut rt, "Your Stuff/section-header");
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
        click(&mut rt, "Your Stuff/section-header");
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
            assert!(
                rt.find(&format!("book-{id}")).is_some(),
                "missing {id}"
            );
        }
    }

    #[test]
    fn the_shelf_opens_the_ember_lite_book() {
        let mut rt = studio();
        click(&mut rt, "nav-rules");
        assert_eq!(rt.state.surface, model::Surface::Rules);
        click(&mut rt, "book-ember-lite");
        assert_eq!(rt.state.book.as_deref(), Some("ember-lite"));
        assert!(rt.find("chapter-resolution").is_some());
        click(&mut rt, "chapter-sheet");
        assert_eq!(rt.state.chapter, "sheet");
        assert!(rt.find("entry-sheet").is_some());
    }

    #[test]
    fn home_sets_a_solo_table_with_the_ai_gm() {
        let mut rt = studio();
        assert_eq!(rt.state.surface, model::Surface::Library);
        click(&mut rt, "play-solo");
        assert_eq!(rt.state.surface, model::Surface::Play);
        assert_eq!(rt.state.table.company, Some(model::Company::Solo));
        assert_eq!(rt.state.table.guide, model::Guide::Ai);
        // Solo refuses a Human GM — the control is visible, the pick is ignored.
        click(&mut rt, "table-guide/segment1");
        assert_eq!(rt.state.table.guide, model::Guide::Ai);
        assert!(rt.state.status.contains("AI GM"), "{}", rt.state.status);
        click(&mut rt, "set-table");
        assert!(rt.state.status.contains("Solo"), "{}", rt.state.status);
        assert!(rt.state.status.contains("AI GM"), "{}", rt.state.status);
    }

    #[test]
    fn the_library_desk_runs_the_scenario_on_screen() {
        let mut rt = studio();
        click(&mut rt, "scenario-minster-requiem");
        click(&mut rt, "play-solo");
        assert_eq!(
            rt.state.table.scenario.as_deref(),
            Some("minster-requiem")
        );
        assert!(
            rt.state.status.contains("Bell"),
            "{}",
            rt.state.status
        );
        assert!(rt.state.status.contains("Solo"), "{}", rt.state.status);
    }

    #[test]
    fn the_exchange_lists_and_adds_without_charging() {
        let mut rt = studio();
        rt.state.hold.scenarios.clear();
        click(&mut rt, "Your Stuff/section-header");
        click(&mut rt, "nav-custom");
        click(&mut rt, "list-ember-hollow");
        assert!(rt.state.is_listed("scenario:ember-hollow"));
        assert!(rt.state.status.contains("listed"), "{}", rt.state.status);
        click(&mut rt, "open-exchange");
        assert_eq!(rt.state.surface, model::Surface::Exchange);
        // Listing is held on `listed`; opening Exchange clears the status line.
        assert!(rt.state.is_listed("scenario:ember-hollow"));
        click(&mut rt, "shelf-vestry-lamp");
        click(&mut rt, "add-vestry-lamp");
        assert!(
            rt.state
                .scenarios
                .iter()
                .any(|scene| scene.id == "vestry-lamp")
        );
        assert!(rt.state.status.contains("Added"), "{}", rt.state.status);
        click(&mut rt, "shop-section/segment1");
        click(&mut rt, "shelf-card-struggle");
        click(&mut rt, "add-card-struggle");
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
        click(&mut rt, "Your Stuff/section-header");
        click(&mut rt, "nav-custom");
        click(&mut rt, "custom-ember-hollow");
        click(&mut rt, "edit-scenario");
        assert!(
            matches!(rt.state.selection, model::Selection::Scenario(_)),
            "the open scenario is selected"
        );
        let first = crate::assets::on_machine(&rt.state.scenarios)
            .into_iter()
            .find(|file| file.portrait)
            .expect("a library image");
        let open_file = rt
            .state
            .open_scenario()
            .map(|scene| scene.file.clone())
            .expect("open scenario");
        // Foreign/library picks are copied beside the open scenario.
        let expected = format!("{open_file}|{}", first.name);
        let adopted = crate::audio::beside_kind(&open_file, "art").map(|dir| dir.join(&first.name));
        if let Some(path) = adopted.as_ref() {
            let _ = std::fs::remove_file(path);
        }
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
        if let Some(path) = adopted.as_ref() {
            let _ = std::fs::remove_file(path);
            if let Some(dir) = path.parent() {
                let _ = std::fs::remove_dir(dir);
            }
        }
        assert_eq!(scenario_disk(), before);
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
        click(&mut rt, "desk-gm");
        assert_eq!(rt.state.desk_face, model::DeskFace::Gm);
        assert_eq!(rt.state.surface, model::Surface::Desk);
        assert!(rt.find("rail-scene").is_some() || rt.find("rail-table").is_some());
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
            assert!(rt.find("block-sheet").is_some(), "{sheet} sheet did not mount");
        }
    }

    #[test]
    fn representative_family_suggestions_fill_the_draft() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        for (family, pc, index, phrase) in [
            ("tiny", serde_json::json!({}), 4, "I focus"),
            ("fitd", serde_json::json!({"actions":{"Skirmish":2}}), 1, "I resist with"),
            ("gumshoe", serde_json::json!({"investigative":{"Research":2}}), 0, "Spend 1 Research"),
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
        assert!(rt.find("quorum-retrieve").is_some());
        click(&mut rt, "quorum-propose");
        assert!(rt.state.desk_line.text.contains("propose a warrant"));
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
        click(&mut rt, "ability-pour-3");
        assert_eq!(rt.state.desk_ability.as_ref().unwrap().extra, 3);
        assert_eq!(rt.state.desk_ability.as_ref().unwrap().target.as_deref(), Some("foe"));
        assert!(rt.find("ability-commit").is_some());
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
        state["last_gate"] = serde_json::json!({"action": "Strike", "natural": 17, "outcome": "hit"});
        state["last_incoming"] = serde_json::json!({"action": "Foe strikes", "natural": 14, "outcome": "success"});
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
    fn dicebound_opens_on_the_binding_screen() {
        let mut rt = studio();
        rt.state.surface = model::Surface::Desk;
        rt.state.table_state = Some(serde_json::json!({
            "scenario": "Nightmare",
            "scenario_description": "A letter waits on the slipway.",
            "intro": "You wake with the dice still warm.",
            "system": {"pool": true, "name": "Dicebound", "sheet": "dice"},
            "pc": {
                "name": "Charles",
                "vitals_chosen": false,
                "dice_chosen": false,
                "vitals_budget": 25,
                "hp": 15,
                "sanity": 10,
                "background": "A clerk from Minster."
            }
        }));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("create-case").is_some());
        assert!(rt.find("forge-skip").is_some());
        assert!(rt.find("forge-go").is_some());
        assert!(rt.find("forge-chip-iron-0").is_some());
        assert!(rt.find("desk-say").is_none());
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
                "page": "Harbour Inn, Minster-on-Sea\n\nCharles, my dearest friend —\n\n— Jamerson",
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
        for tab in ["place", "beds", "features", "items", "people", "aims", "journal", "scenario"] {
            assert!(rt.find(&format!("design-tab-{tab}")).is_some(), "missing {tab}");
        }
        assert!(rt.find("design-save").is_some());
        assert!(rt.find("design-close").is_some());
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
        click(&mut rt, "Your Stuff/section-header");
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
        let root =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype/scenarios");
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
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml"));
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
