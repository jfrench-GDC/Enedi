//! The documents the studio edits: a scenario graph and a rules book.
//!
//! These are the same shapes the browser editors already save. Nothing here is
//! written to disk; Check only looks at the copy in the window.

pub use live_words::{Heard, LiveWords};
use std::collections::HashMap;

use rune::{Drag, Phase, Player, PointerPress, TextEdit};
use rune_kit::NumberFieldState;
use rune_kit::shell::PaneState;
#[path = "../rulebook_model.rs"]
mod rulebook;
pub use rulebook::{EntryFields, EntryKind, LANDS_ON, RuleField, SHAPES};

mod assets;
mod board;
mod board_history;
mod book;
mod cards;
mod character;
mod check;
mod clips;
mod dice;
mod dictation;
mod drafts;
mod engine;
mod entities;
mod fields;
mod files;
mod gm;
mod kernel;
mod kit;
mod kit_rows;
mod kit_stamp;
mod live_words;
mod navigation;
mod pairs;
mod reading;
mod rules_rail;
mod rulings;
mod samples;
mod scenario;
mod scene_audio;
mod screens;
mod shop;
mod surfaces;
mod table;
mod timers;
mod world;
use crate::shelf_files::Incoming;
pub use assets::*;
pub use board::*;
pub use book::*;
use book::{
    KIT_EFFECT_EXTRA_KEYS, KIT_EFFECT_SCALAR_KEYS, format_id_list, format_tag_map,
    free_kit_table_id, patch_effect_field, patch_effect_list_field, valid_kit_entry_id,
};
pub use character::{cell_key, place_key, word_key};
#[cfg(test)]
use check::scenario_knowledge;
use kernel::engine_number;
pub use kernel::*;
pub use pairs::*;
pub(crate) use reading::typed_setting;
pub use samples::*;
pub use scenario::*;
use scene_audio::*;
pub use shop::CatalogItem;
pub use surfaces::*;

pub struct AbilityDraft {
    pub item: String,
    pub ability: String,
    pub target: Option<String>,
    pub extra: i64,
}

pub struct Studio {
    pub surface: Surface,
    pub scenarios: Vec<Scenario>,
    pub scenario: Option<String>,
    pub section: Section,
    pub selection: Selection,
    /// Stats dashboard: source filter (`all` / `human` / `cursor` / `scripted` / `unknown`).
    pub stats_filter: String,
    /// Stats dashboard: dice filter (`all` / `det` / `live`).
    pub stats_dice_filter: String,
    /// Selected playthrough id that filters aggregate panels (table stays full cohort).
    pub stats_focus_campaign: Option<String>,
    pub stats_dashboard: Option<serde_json::Value>,
    pub stats_dossier: Option<serde_json::Value>,
    pub(crate) stats_jobs: crate::stats::Jobs,
    /// The engine's reading of the World page's test place; the newest request wins.
    pub(crate) world_light: rune::Latest<Result<serde_json::Value, String>>,
    /// Where a ruleset search began, so Back returns there after a jump.
    pub(crate) find_return: Option<crate::find::Return>,
    /// Pages left by a cross-link, most recent last. Back pops one.
    pub(crate) trail: Vec<crate::find::Return>,
    pub stats_n_det: i32,
    pub stats_n_live: i32,
    /// Whether the board inspector was open before entering Stats (restored on leave).
    pub stats_inspector_was_open: bool,
    pub books: Vec<Book>,
    pub book: Option<String>,
    pub chapter: String,
    /// The open book is showing Screens, the player and GM desks, rather than a chapter.
    pub screens: bool,
    pub designer: ScreenDesigner,
    /// Chapter snapshots for Book edits. Undo restores one; redo keeps the other direction.
    book_undo: Vec<rulebook::BookSnap>,
    book_redo: Vec<rulebook::BookSnap>,
    /// The field whose keystrokes share the latest undo snapshot.
    book_coalesce: Option<String>,
    pub engine: bool,
    /// The open book is showing the World catalog (climates, clocks, triggers).
    pub world: bool,
    /// The open book is showing the Kit (reusable content templates).
    pub kit: bool,
    /// The open book is showing its map: counts, procedures, and the scenario that runs it.
    pub overview: bool,
    /// A Design tool was chosen in the sidebar before any ruleset was open: the shelf
    /// asks which ruleset to open it on.
    pub design_pick: Option<DesignTool>,
    /// Active Kit subsection: items, npcs, enemies, puzzles, tokens.
    pub kit_kind: String,
    /// Substring filter for kit libraries and templates.
    pub kit_filter: TextEdit,
    /// Number fields in the ruleset builder, by key (see `pickers::number`).
    pub rules_numbers: HashMap<String, NumberFieldState>,
    /// Selected slot on the kit card face designer.
    pub card_slot: Option<String>,
    pub kernel_catalog: KernelCatalog,
    engine_drafts: HashMap<String, EngineDraft>,
    pub rules_rail_drafts: HashMap<String, TextEdit>,
    pub rules_value_drafts: HashMap<(bool, String), TextEdit>,
    /// The last sample roll shown beside the Engine values.
    pub engine_sample: Option<String>,
    pub rule_size_edit: NumberFieldState,
    /// Your own rulesets, rather than the shop's rule sets.
    pub rules_mine: bool,
    pub asset: AssetKind,
    /// Your own asset library, rather than the shop's assets.
    pub assets_mine: bool,
    /// The asset filter while the shop is on Assets.
    pub shop_asset: AssetKind,
    /// The shop work open in the side panel.
    pub shop_pick: Option<String>,
    /// Rule / scenario / asset ids queued from Shop (local cart; nothing is charged).
    pub shop_cart: Vec<String>,
    /// The Community branch of the nav is open.
    /// The New ruleset question is over the shelf.
    pub new_ruleset: bool,
    /// The New scenario question is open, with the ruleset it would use.
    pub new_scenario: Option<String>,
    /// The ruleset that question offered first.
    pub scenario_start: String,
    /// Play was pressed on a scenario that already has a saved game.
    pub ask_replay: bool,
    /// Community Scenarios side panel is the guest-invite join form.
    /// Who sits at this machine, and which model the next table asks.
    pub account: crate::account::Account,
    pub account_name: TextEdit,
    pub ollama_url: TextEdit,
    pub narrator: TextEdit,
    pub decider: TextEdit,
    pub api_url: TextEdit,
    pub api_model: TextEdit,
    pub api_key: TextEdit,
    pub google_drive_token: TextEdit,
    /// Pack Import source (Drive URL/id or local path).
    pub pack_source: TextEdit,
    pub pack_ruleset: String,
    /// Whether the Account page shows its advanced model settings.
    pub account_advanced: bool,
    pub pack_session: Option<crate::pack_import::PackSession>,
    /// Review row id currently open for Remap controls.
    pub pack_remap_row: Option<String>,
    /// Models the last lookup found on this machine. Session only.
    pub found_models: Vec<String>,
    pub model_note: String,
    pub account_save_error: String,
    pub model_discovery: Option<crate::account::ModelDiscovery>,
    /// News feed, Enedi account, and the admin editor.
    pub platform: crate::platform::Platform,
    /// Shelves are showing archived things.
    pub archived_view: bool,
    /// The last Delete press, waiting for a second press.
    pub pending_delete: Option<String>,
    pub hold: crate::hold::Hold,
    /// An edit in this window has not been written to the scenario file.
    pub dirty: bool,
    /// The action study beside a selected roll: target, odds, and one undo.
    pub check_study: crate::odds::CheckStudy,
    /// The recorded pool fixture, and a later run that does not replace it.
    pub pool_probe: crate::procedure_ui::PoolProbe,
    /// The last source reading. Identity stays on the procedure id and the step.
    pub source_hit: Option<crate::procedure_ui::SourceHit>,
    /// A place opened on the board. Empty is the map of every location.
    pub focus: String,
    pub draft_name: TextEdit,
    pub draft_family: String,
    pub families: Vec<Family>,
    pub name_edit: TextEdit,
    pub body_edit: TextEdit,
    /// Inspector drafts for the selected scenario entity, keyed by field.
    pub drafts: HashMap<String, TextEdit>,
    /// Which audio menu is open, by its select key.
    pub audio_menu: String,
    /// How wide the page of a character sheet is. A narrow one stacks its fields.
    pub sheet_width: f32,
    /// Links that a character sheet offered and the author turned down.
    pub declined_links: std::collections::HashSet<(String, String)>,
    /// The audio card whose mixer is open. Empty leaves every card on play and the wave.
    pub audio_edit: String,
    /// The loop currently playing, which scenario it belongs to, and its filename.
    preview: Option<Player>,
    /// Filtered preview. Used while a tone filter is on, so the cutoff can move without a restart.
    filter_voice: Option<crate::voice::Voice>,
    preview_owner: String,
    preview_file: String,
    /// The take inside a playlist that is actually playing. Empty for a single file.
    preview_take: String,
    /// Last take played, so the next play of that playlist picks a different one.
    last_take: String,
    /// Playback rate and gain multiplier rolled for this preview.
    preview_rate: f32,
    preview_level: f32,
    /// File the preview players share. The second player is the incoming half of a crossfade.
    preview_path: std::path::PathBuf,
    preview_next: Option<Player>,
    /// Outgoing playhead when the overlap began.
    preview_seam: Option<f64>,
    /// Completed loop passes. Fade in applies to the first pass only.
    preview_laps: u32,
    scrub_want: Option<f32>,
    scrub_exact: bool,
    pub table: TablePlan,
    pub confirm_new_for: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    pub backups: Option<crate::backups::Open>,
    #[cfg(not(target_arch = "wasm32"))]
    pub problem: Option<crate::problems::Open>,
    pub status: String,
    /// Last status text seen by `poll`, and the page that was open when it appeared.
    status_seen: String,
    status_page: Surface,
    /// Top-center one-shot note. Fades in, holds, fades out — never sticky page copy.
    pub flash: Option<FlashNotice>,
    flash_seq: u64,
    pub desk: Option<crate::table::Desk>,
    /// Face and title of a table server still starting in the background.
    pub starting_table: Option<(DeskFace, String)>,
    /// A close or quit was refused once because of unsaved work; the next one goes through.
    pub confirm_quit: bool,
    /// A scenario the Board was asked to open while the current one has unsaved edits.
    pub confirm_leave: Option<String>,
    /// First-run setup, shown until the player has a settings file.
    pub welcome: Option<crate::welcome::Welcome>,
    pub desk_face: DeskFace,
    /// The last table state drawn on the desk.
    pub table_state: Option<serde_json::Value>,
    /// Set once the screen has been handed to another player.
    pub hand: crate::handover::Hand,
    pub desk_line: TextEdit,
    pub desk_invite: TextEdit,
    pub uploads: Vec<(crate::shelf_files::Reading, Upload)>,
    pub desk_transcription: Option<(
        u16,
        serde_json::Value,
        DeskFace,
        std::sync::mpsc::Receiver<Result<String, String>>,
    )>,
    pub desk_recording: Option<(u16, serde_json::Value, crate::recording::Recording)>,
    /// The words of the dictation under way, until its last decode is in the box.
    pub desk_live: Option<LiveWords>,
    pub desk_voice_note: String,
    pub desk_ability: Option<AbilityDraft>,
    pub desk_theater_seen: [Option<String>; 2],
    pub desk_reaction: Option<String>,
    pub desk_terminal_dismissed: bool,
    pub desk_reset_confirm: bool,
    pub desk_at: Option<web_time::Instant>,
    /// The open page of the player rail or the GM desk. Empty uses that face's first page.
    pub desk_tab: String,
    /// The GM workspace: the whole world, linked, as the table last reported it.
    pub gm_world: Option<serde_json::Value>,
    pub gm: GmScreen,
    /// RHSP attention pulses — new pack / journal / vitals while another tab is open.
    pub rail_pulse: HashMap<String, u32>,
    /// Last attention fingerprint acknowledged per rail tab.
    pub rail_ack: HashMap<String, String>,
    /// Prior table snapshot used to detect new pack items, journal rows, etc.
    pub rail_snap: Option<crate::desk::RailSnap>,
    /// The open page inside the journal.
    pub desk_journal: String,
    /// Narrative or log. Session only. Narrative is the default.
    pub desk_story: String,
    /// Journal rows open this session.
    pub desk_open: Vec<String>,
    /// Gear kind filter on the journal gear page. Session only.
    pub desk_gear: String,
    /// Pack kind filter. `all` or `unread` or an item kind. Session only.
    pub desk_pack: String,
    /// Pack name filter. Session only.
    pub desk_pack_find: TextEdit,
    /// Transcript keys already shown in full, so a reload does not retype history.
    pub desk_seen: Vec<String>,
    pub desk_typed_primed: bool,
    pub desk_type_key: String,
    pub desk_type_at: Option<web_time::Instant>,
    /// In-play scenario editor. Session only; the document is saved through the table API.
    pub editor_open: bool,
    pub editor_tab: String,
    pub editor_doc: Option<serde_json::Value>,
    pub editor_revision: Option<String>,
    pub editor_files: Vec<String>,
    pub editor_dirty: bool,
    pub editor_status: String,
    pub editor_confirm: bool,
    pub editor_menu: String,
    pub editor_text: HashMap<String, TextEdit>,
    scene_beds: Vec<SceneBed>,
    pub scene_muted: bool,
    scene_shot: Option<Player>,
    /// A cue louder than the recording. The clip player cannot carry that gain.
    scene_boost: Option<crate::voice::Voice>,
    scene_shot_source: String,
    scene_mark: String,
    scene_place: String,
    scene_sfx: String,
    /// Overlapping pool-roll layers (Voice carries pitch/gain from LoopSpan).
    dice_voices: Vec<crate::voice::Voice>,
    /// Shared tumble clock — animation and SFX both key off this Instant.
    dice_tumble_at: Option<web_time::Instant>,
    /// Staggered layer starts: when to fire which take at what gain.
    dice_sfx_due: Vec<(web_time::Instant, String, f32)>,
    last_dice_take: String,
    /// Dicebound creation. Two dice, six faces, three icon slots.
    pub forge_hp: i32,
    pub forge_sanity: i32,
    pub forge_slots: Vec<String>,
    pub forge_die: usize,
    pub forge_face: usize,
    pub forge_seeded: bool,
    /// "Who are you" at the start of a run: premade, as written, or built.
    pub chargen: crate::chargen::Chargen,
    /// How wide the character builder was last laid out.
    pub chargen_width: f32,
    /// Fingerprint of the dice last drawn, and when the *pool* tumble should finish.
    pub dice_mark: String,
    pub dice_until: Option<web_time::Instant>,
    /// When the theater d20 tumble should finish (separate from the pool well).
    pub theater_dice_until: Option<web_time::Instant>,
    /// How many dice the current tumble SFX layers for (pool, theater, or boss pair).
    dice_sfx_count: usize,
    /// Pool cascade vs single/heavy d20 voice.
    dice_sfx_kind: crate::desk::DiceSfxKind,
    /// Theater / incoming roll key that already kicked a tumble.
    theater_dice_mark: Option<String>,
    /// UI zoom last applied. The reported scale already includes it, so the next frame
    /// divides it back out before choosing the zoom again.
    pub ui_zoom: std::cell::Cell<f32>,
    /// User preference on top of display-fit zoom. ⌘=/⌘− nudge this; ⌘0 resets to 1.
    pub ui_zoom_user: f32,
    /// Last laid-out width of the cover shelf (`cover-shelf`). Drives column count.
    pub cover_shelf_w: std::cell::Cell<f32>,
    /// The first frame may grow a tiny restored window on an unscaled display. Once.
    pub display_fit: bool,
    /// The window is phone-narrow: one pane at a time, set each frame.
    pub phone: std::cell::Cell<bool>,
    /// The navigation was folded for the phone-narrow window now shown.
    pub phone_folded: bool,
    /// On a phone, the side panel fills the screen in place of the main pane.
    pub phone_side: bool,
    pub sidebar: PaneState,
    pub inspector: PaneState,
    /// Inspector width to restore when leaving the table.
    pub inspector_before_desk: Option<f32>,
    /// The app navigation's open state from before a scenario folded it away.
    pub nav_before_desk: Option<bool>,
    /// Board camera. 1 is the size the cards are laid out at. Pan is in view points.
    pub graph_zoom: f32,
    pub graph_pan: (f32, f32),
    /// The canvas size in its own points, from the last layout. Used to fit and to drop cards.
    pub graph_view: [f32; 4],
    /// World bounds of the cards last drawn: min x, min y, max x, max y.
    pub graph_bounds: [f32; 4],
    /// Which board view has already been fitted into the canvas. A pan or zoom keeps it.
    graph_fit_for: String,
    /// Where a card sits, keyed `scenario|kind:id`. Absent uses the laid-out spot.
    pub node_pos: HashMap<String, (f32, f32)>,
    /// A card is being dragged and has left where it was.
    pub node_moving: bool,
    pub(crate) board_history: board_history::BoardHistory,
    pan_grab: Option<(f32, f32)>,
    node_grab: Option<(String, f32, f32)>,
    /// Port-drag / click-to-connect in progress on the Places map.
    pub board_connect: Option<BoardConnect>,
    /// After a one-way link, offer linking the return exit.
    pub board_reverse: Option<(String, String)>,
    /// Inline “new place” draft on the canvas.
    pub board_draft: Option<BoardDraft>,
    /// Selected map wire as `(from_place_id, to_place_id)`.
    pub graph_edge: Option<(String, String)>,
    /// Focus breadcrumb; `focus` is the current (last) entry when non-empty.
    pub focus_stack: Vec<String>,
    /// Map filter: show only places involved in a locked exit.
    pub board_filter_locked: bool,
    /// Saved camera per scenario id.
    pub board_views: HashMap<String, BoardView>,
    /// Branded right-click menu on the board canvas.
    pub board_menu: Option<BoardMenu>,
    /// Compact View ▾ menu on the camera strip.
    pub board_view_menu: bool,
}

pub const CHAPTERS: &[(&str, &str, &str)] = &[
    ("sheet", "Sheet", "What a character is made of."),
    ("resolution", "Resolution", "How an attempt is rolled."),
    ("reading", "Reading", "What the result means."),
    ("price", "Price", "What it costs, and what gets hurt."),
    ("turn", "Turn", "Who acts, and how much they get."),
    ("clocks", "Other clocks", "What else is counting."),
    ("growth", "Growth", "How a character changes."),
    ("scene", "Scene", "What a room is made of."),
    ("play", "How to play", "Sitting at this table as a player."),
    ("run", "How to run", "Preparing and running the session."),
];

fn dice_mark_of(state: &serde_json::Value) -> String {
    let Some(shown) = state.get("last_shown").and_then(|value| value.as_array()) else {
        return String::new();
    };
    shown
        .iter()
        .map(|die| {
            let id = die
                .get("die")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            let face = die
                .get("value")
                .and_then(|value| value.as_i64())
                .unwrap_or(0);
            format!("{id}:{face}")
        })
        .collect::<Vec<_>>()
        .join("|")
}

fn json_text(value: &serde_json::Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(|item| item.as_str())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// The ruleset an import starts on: Dicebound, then Ember-Lite, then the first that runs.
pub fn default_pack_ruleset(books: &[Book]) -> String {
    ["dicebound", "ember-lite"]
        .iter()
        .find(|id| books.iter().any(|book| book.id == **id && book.runs))
        .map(|id| id.to_string())
        .or_else(|| {
            books
                .iter()
                .find(|book| book.runs)
                .map(|book| book.id.clone())
        })
        .unwrap_or_else(|| "ember-lite".into())
}

/// The counts a compiled ruleset publishes. A stored key counts only when it is a typed value.
pub struct RulesIndex {
    pub procedures: usize,
    pub values: usize,
    pub characters: usize,
    pub objects: usize,
    pub world: usize,
    pub book: usize,
}

const VOICE_ASKING: &str = "Waiting for you to allow the microphone… Esc cancels.";
const VOICE_EDITED: &str =
    "You changed the line, so it stays as you wrote it. The last words you said may be missing.";
const VOICE_LISTENING: &str = "Listening… click the mic or press ⇧⌘D again when done. Esc cancels.";

impl Studio {
    pub fn sample() -> Studio {
        let account = crate::account::Account::load();
        let account_name = TextEdit::new(&account.name);
        let ollama_url = TextEdit::new(&account.ollama_url);
        let narrator = TextEdit::new(&account.narrator);
        let decider = TextEdit::new(&account.decider);
        let api_url = TextEdit::new(&account.api_url);
        let api_model = TextEdit::new(&account.api_model);
        let api_key = TextEdit::new(&account.api_key);
        let google_drive_token = TextEdit::new(&account.google_drive_token);
        let mut scenarios = crate::catalog::scenarios();
        // Unit tests mutate the open board; unlock shipped catalog copies in-memory only.
        if cfg!(test) {
            for scene in &mut scenarios {
                scene.built_in = false;
            }
        }
        let (families, books, kernel_catalog) = crate::catalog::rules();
        let pack_ruleset = default_pack_ruleset(&books);
        let open = scenarios
            .iter()
            .find(|scene| scene.id == "ember-hollow")
            .or_else(|| scenarios.first())
            .map(|scene| scene.id.clone());
        let mut studio = Studio {
            surface: Surface::Play,
            scenarios,
            scenario: open.clone(),
            section: Section::Locations,
            selection: open
                .clone()
                .map(Selection::Scenario)
                .unwrap_or(Selection::None),
            stats_filter: "all".into(),
            stats_dice_filter: "all".into(),
            stats_focus_campaign: None,
            stats_dashboard: None,
            stats_dossier: None,
            stats_jobs: crate::stats::Jobs::default(),
            world_light: rune::Latest::default(),
            find_return: None,
            trail: Vec::new(),
            stats_n_det: 5,
            stats_n_live: 5,
            stats_inspector_was_open: true,
            books,
            book: None,
            chapter: "resolution".into(),
            screens: false,
            designer: ScreenDesigner::default(),
            book_undo: Vec::new(),
            book_redo: Vec::new(),
            book_coalesce: None,
            engine: false,
            world: false,
            kit: false,
            overview: false,
            design_pick: None,
            kit_kind: "items".into(),
            kit_filter: TextEdit::new(""),
            rules_numbers: HashMap::new(),
            card_slot: None,
            kernel_catalog,
            engine_drafts: HashMap::new(),
            rules_rail_drafts: HashMap::new(),
            rules_value_drafts: HashMap::new(),
            engine_sample: None,
            rule_size_edit: NumberFieldState::default(),
            rules_mine: false,
            asset: AssetKind::Shelf,
            assets_mine: false,
            shop_asset: AssetKind::Shelf,
            shop_pick: None,
            shop_cart: Vec::new(),
            new_ruleset: false,
            new_scenario: None,
            scenario_start: String::new(),
            ask_replay: false,
            account,
            account_name,
            ollama_url,
            narrator,
            decider,
            api_url,
            api_model,
            api_key,
            google_drive_token,
            pack_source: TextEdit::new(""),
            pack_ruleset,
            account_advanced: false,
            pack_session: None,
            pack_remap_row: None,
            found_models: Vec::new(),
            model_note: String::new(),
            account_save_error: String::new(),
            model_discovery: None,
            platform: crate::platform::Platform::new(),
            archived_view: false,
            pending_delete: None,
            hold: crate::hold::Hold::load(),
            dirty: false,
            check_study: crate::odds::CheckStudy::default(),
            pool_probe: crate::procedure_ui::PoolProbe::default(),
            source_hit: None,
            focus: String::new(),
            draft_name: TextEdit::new(""),
            draft_family: "blank".into(),
            families,
            name_edit: TextEdit::new(""),
            body_edit: TextEdit::new(""),
            drafts: HashMap::new(),
            audio_menu: String::new(),
            sheet_width: 1000.0,
            declined_links: Default::default(),
            audio_edit: String::new(),
            preview: None,
            filter_voice: None,
            preview_owner: String::new(),
            preview_file: String::new(),
            preview_take: String::new(),
            last_take: String::new(),
            preview_rate: 1.0,
            preview_level: 1.0,
            preview_path: std::path::PathBuf::new(),
            preview_next: None,
            preview_seam: None,
            preview_laps: 0,
            scrub_want: None,
            scrub_exact: false,
            table: TablePlan {
                company: Some(Company::Solo),
                guide: Guide::Ai,
                scenario: open,
            },
            confirm_new_for: None,
            #[cfg(not(target_arch = "wasm32"))]
            backups: None,
            #[cfg(not(target_arch = "wasm32"))]
            problem: None,
            status: String::new(),
            status_seen: String::new(),
            status_page: Surface::Home,
            starting_table: None,
            confirm_quit: false,
            confirm_leave: None,
            welcome: None,
            flash: None,
            flash_seq: 0,
            desk: None,
            desk_face: DeskFace::Player,
            table_state: None,
            hand: Default::default(),
            desk_line: TextEdit::new(""),
            desk_invite: TextEdit::new(""),
            uploads: Vec::new(),
            desk_transcription: None,
            desk_recording: None,
            desk_live: None,
            desk_voice_note: String::new(),
            desk_ability: None,
            desk_theater_seen: [None, None],
            desk_reaction: None,
            desk_terminal_dismissed: false,
            desk_reset_confirm: false,
            desk_at: None,
            desk_tab: String::new(),
            gm_world: None,
            gm: GmScreen::default(),
            rail_pulse: HashMap::new(),
            rail_ack: HashMap::new(),
            rail_snap: None,
            desk_journal: "scenario".into(),
            desk_story: "narrative".into(),
            desk_open: Vec::new(),
            desk_gear: "all".into(),
            desk_pack: "all".into(),
            desk_pack_find: TextEdit::new(""),
            desk_seen: Vec::new(),
            desk_typed_primed: false,
            desk_type_key: String::new(),
            desk_type_at: None,
            editor_open: false,
            editor_tab: "place".into(),
            editor_doc: None,
            editor_revision: None,
            editor_files: Vec::new(),
            editor_dirty: false,
            editor_status: String::new(),
            editor_confirm: false,
            editor_menu: String::new(),
            editor_text: HashMap::new(),
            scene_beds: Vec::new(),
            scene_muted: false,
            scene_shot_source: String::new(),
            scene_shot: None,
            scene_boost: None,
            scene_mark: String::new(),
            scene_place: String::new(),
            scene_sfx: String::new(),
            dice_voices: Vec::new(),
            dice_tumble_at: None,
            dice_sfx_due: Vec::new(),
            last_dice_take: String::new(),
            forge_hp: 15,
            forge_sanity: 10,
            forge_slots: Vec::new(),
            forge_die: 0,
            forge_face: 0,
            forge_seeded: false,
            chargen: crate::chargen::Chargen::default(),
            chargen_width: 0.0,
            dice_mark: String::new(),
            dice_until: None,
            theater_dice_until: None,
            dice_sfx_count: 4,
            dice_sfx_kind: crate::desk::DiceSfxKind::Pool,
            theater_dice_mark: None,
            ui_zoom: std::cell::Cell::new(1.0),
            ui_zoom_user: 1.0,
            cover_shelf_w: std::cell::Cell::new(560.0),
            display_fit: false,
            phone: std::cell::Cell::new(false),
            phone_folded: false,
            phone_side: false,
            sidebar: PaneState::new(220.0).range(200.0, 480.0),
            // The player and GM rail starts at the wide end of its range.
            inspector: PaneState::new(360.0).range(260.0, 480.0),
            inspector_before_desk: None,
            nav_before_desk: None,
            graph_zoom: 1.0,
            graph_pan: (24.0, 12.0),
            graph_view: [0.0, 0.0, 0.0, 0.0],
            graph_bounds: [0.0, 0.0, 640.0, 480.0],
            graph_fit_for: String::new(),
            node_pos: HashMap::new(),
            node_moving: false,
            board_history: Default::default(),
            pan_grab: None,
            node_grab: None,
            board_connect: None,
            board_reverse: None,
            board_draft: None,
            graph_edge: None,
            focus_stack: Vec::new(),
            board_filter_locked: false,
            board_views: HashMap::new(),
            board_menu: None,
            board_view_menu: false,
        };
        studio.load_fields();
        if !cfg!(test) && !crate::account::settings_exist() {
            studio.begin_welcome();
        }
        studio
    }

    /// A ruleset's display name, never its id.
    pub fn ruleset_label(&self, id: &str) -> String {
        self.books
            .iter()
            .find(|book| book.id == id)
            .map(|book| book.name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| self.family_name(id))
    }

    pub fn family_name(&self, id: &str) -> String {
        self.families
            .iter()
            .find(|family| family.id == id)
            .map(|family| family.name.clone())
            .unwrap_or_else(|| id.to_string())
    }

    pub fn toolbar_title(&self) -> String {
        match self.surface {
            Surface::Home => "Home".into(),
            Surface::Play => "Play".into(),
            Surface::Exchange => "Shop".into(),
            Surface::Library => "Shop".into(),
            Surface::News => "News".into(),
            Surface::Custom => "Scenarios".into(),
            Surface::Assets => "Assets".into(),
            Surface::PackImport => "Import a scenario".into(),
            Surface::Account => "Account".into(),
            Surface::Users => "Users".into(),
            Surface::Review => "Store review".into(),
            Surface::Desk => self.desk_heading(),
            Surface::Board => self
                .open_scenario()
                .map(|s| s.title.clone())
                .unwrap_or_else(|| "Scenario".into()),
            Surface::Rules if !self.rules_mine => "Shop".into(),
            Surface::Rules => self
                .open_book_doc()
                .map(|b| b.name.clone())
                .unwrap_or_else(|| "Rulesets".into()),
        }
    }
}

pub(crate) fn fresh_id(existing: &[String], prefix: &str) -> String {
    let mut n = existing.len() + 1;
    loop {
        let id = format!("{prefix}-{n}");
        if !existing.iter().any(|row| row == &id) {
            return id;
        }
        n += 1;
    }
}

pub(crate) fn slug(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !out.is_empty() && !dash {
            out.push('-');
            dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

pub(crate) fn empty_chapters() -> Vec<Chapter> {
    CHAPTERS
        .iter()
        .map(|(id, title, about)| Chapter {
            id: (*id).into(),
            title: (*title).into(),
            about: (*about).into(),
            entries: Vec::new(),
            required: false,
            audience: String::new(),
        })
        .collect()
}

const DESK_PANEL_W: f32 = 440.0;
const GM_PANEL_W: f32 = 360.0;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
